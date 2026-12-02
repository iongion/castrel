//! A broadcast from Start to Stop: runs the line ([`Broadcaster`]), judges the link once a second
//! from the sink's byte counter, lowers the encoder's rate while the link falls behind (dynamic
//! bitrate, [`Adapt`]), reconnects after a lost link with OBS's backoff, and shows it all on the
//! Broadcast page. A first connection that never comes up is a hard stop with an alert, as
//! in OBS: a wrong URL or key does not get better by retrying. Docs: docs/broadcast.md.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use castrel_core::area::Rect;
use castrel_core::broadcast::{
    Adapt, CALM_FOR, Change, HEALTHY_AFTER, Link, LinkState, MAX_RETRIES, Rate, STALL_AFTER, retry_delay,
};
use castrel_core::controls;
use castrel_core::pipeline::Launch;
use gtk::glib;

use crate::broadcaster::{Broadcaster, Secrets};
use crate::feed::Feed;
use crate::feedback::Feedback;
use crate::i18n::tr;
use crate::log;
use crate::pages::broadcast::{BroadcastPage, LiveState, LiveView};
use crate::recorder::Recorder;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// A run is up, its link not yet.
    Connecting,
    Live,
    /// The link was lost; the next run starts when `retry_in` reaches zero.
    Waiting,
    Stopping,
    Ended,
}

/// Hooks a pipeline's halo (`overlaycomposition name=halo`) to the pointer source.
pub type HaloHook = Rc<dyn Fn(&gst::Element)>;

/// Where a session shows itself: the Broadcast page and the window's feedback in the app
/// ([`OnPage`]), printed lines in `examples/broadcast_smoke`.
pub trait Show {
    /// The running view: the destination as it may be shown, the link's state and numbers.
    fn live(&self, server: &str, view: &LiveView);
    /// The stream is being ended.
    fn stopping(&self);
    /// A passing note: the link lost, or back.
    fn note(&self, text: &str);
    /// A hard stop: the first connection never came up, or every reconnect failed.
    fn failure(&self, heading: &str, body: &str);
}

/// The app's [`Show`]: the Broadcast page, toasts, and an alert (with a notification while the window is hidden).
pub struct OnPage {
    pub page: Rc<BroadcastPage>,
    pub feedback: Feedback,
}

impl Show for OnPage {
    fn live(&self, server: &str, view: &LiveView) {
        self.page.show_live(server, view);
    }

    fn stopping(&self) {
        self.page.show_stopping();
    }

    fn note(&self, text: &str) {
        self.feedback.toast(text, None);
    }

    fn failure(&self, heading: &str, body: &str) {
        if self.feedback.hidden() {
            self.feedback.notify("castrel-broadcast", heading, body, None, &[]);
        }
        self.feedback.alert(heading, body);
    }
}

/// What the session is given.
pub struct Plan {
    pub launch: Launch,
    pub secrets: Secrets,
    pub area: Option<Rect>,
    /// The destination as it may be shown (credentials masked).
    pub server: String,
    /// An SRT listener waits for a caller rather than connecting.
    pub listener: bool,
    /// The video rate set on the page, when it may step down on a slow link (dynamic bitrate).
    pub dynamic_bitrate: Option<u32>,
    /// Record While Broadcasting: the recording that hands its frames to each run.
    pub feed: Option<Feed>,
    pub recording: Option<Recorder>,
    /// Draws the halo on each run (not when a recording feeds the frames: it draws it).
    pub halo: Option<HaloHook>,
    /// Also used by each new broadcast run after a reconnect.
    pub camera: Option<crate::camera_tile::CameraOverlay>,
}

pub struct Session {
    plan: Plan,
    show: Box<dyn Show>,
    run: RefCell<Option<Broadcaster>>,
    link: RefCell<Link>,
    rate: RefCell<Rate>,
    bitrate: Cell<Option<u32>>,
    /// Dynamic bitrate; kept across reconnects, so a new run starts at the lowered rate.
    adapt: RefCell<Option<Adapt>>,
    /// The sender's dropped-packet counter at the last tick of the current run.
    sender_dropped: Cell<u64>,
    phase: Cell<Phase>,
    /// Reconnect attempts since the link was last healthy.
    attempt: Cell<u32>,
    retry_in: Cell<u64>,
    /// Seconds since the link first came up; the time on the page.
    seconds: Cell<u64>,
    ever_live: Cell<bool>,
    /// Seconds live in the current run.
    healthy: Cell<u64>,
    frames_seen: Cell<u64>,
    /// Frames and drops of the runs before the current one.
    frames_before: Cell<u64>,
    dropped_before: Cell<u64>,
    clock: Instant,
    on_end: RefCell<Option<Box<dyn FnOnce()>>>,
    ticker: RefCell<Option<glib::SourceId>>,
}

impl Session {
    pub(crate) fn pipeline(&self) -> Option<gst::Element> {
        self.run.borrow().as_ref().map(Broadcaster::pipeline)
    }

    /// Start broadcasting; `on_end` runs once it is over (stopped, failed or given up).
    pub fn start(plan: Plan, show: impl Show + 'static, on_end: impl FnOnce() + 'static) -> Rc<Self> {
        let adapt = RefCell::new(plan.dynamic_bitrate.map(Adapt::new));
        let this = Rc::new(Self {
            plan,
            show: Box::new(show),
            run: RefCell::default(),
            link: RefCell::default(),
            rate: RefCell::default(),
            bitrate: Cell::new(None),
            adapt,
            sender_dropped: Cell::new(0),
            phase: Cell::new(Phase::Connecting),
            attempt: Cell::new(0),
            retry_in: Cell::new(0),
            seconds: Cell::new(0),
            ever_live: Cell::new(false),
            healthy: Cell::new(0),
            frames_seen: Cell::new(0),
            frames_before: Cell::new(0),
            dropped_before: Cell::new(0),
            clock: Instant::now(),
            on_end: RefCell::new(Some(Box::new(on_end))),
            ticker: RefCell::default(),
        });
        log::line(format!("Start broadcast with: {}", this.plan.secrets.mask(&this.plan.launch.describe())));
        this.connect();
        let weak = Rc::downgrade(&this);
        let ticker = glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(this) = weak.upgrade() else { return glib::ControlFlow::Break };
            this.tick();
            glib::ControlFlow::Continue
        });
        *this.ticker.borrow_mut() = Some(ticker);
        this
    }

    /// A new run of the line.
    fn connect(self: &Rc<Self>) {
        *self.link.borrow_mut() = Link::default();
        *self.rate.borrow_mut() = Rate::default();
        self.bitrate.set(None);
        self.sender_dropped.set(0);
        self.healthy.set(0);
        self.frames_seen.set(0);
        self.phase.set(Phase::Connecting);
        let weak = Rc::downgrade(self);
        let feed = self.plan.feed.as_ref();
        let started = Broadcaster::start(
            &self.plan.launch,
            &self.plan.secrets,
            self.plan.area,
            feed,
            self.plan.camera.as_ref(),
            move |error| {
                // Out of the bus watch first: the run is dropped below.
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(this) = weak.upgrade() {
                        this.failed(&error);
                    }
                });
            },
        );
        match started {
            Ok(run) => {
                if let Some(halo) = &self.plan.halo {
                    halo(&run.pipeline());
                }
                self.start_dynamic_bitrate(&run);
                *self.run.borrow_mut() = Some(run);
            }
            Err(err) => {
                let text = self.plan.secrets.mask(&format!("{err:#}"));
                self.failed(&text);
                return;
            }
        }
        self.show();
    }

    /// Check that the run's encoder can change its rate, and start it at the current target.
    fn start_dynamic_bitrate(&self, run: &Broadcaster) {
        let mut adapt = self.adapt.borrow_mut();
        let Some(target) = adapt.as_ref().map(Adapt::target) else { return };
        if !run.can_change_bitrate() {
            log::line("Broadcast: the encoder can not change its rate while running; dynamic bitrate is off");
            *adapt = None;
            return;
        }
        if adapt.as_ref().is_some_and(|adapt| target < adapt.set()) && run.set_bitrate(target) {
            log::line(format!("Broadcast: the new run starts at the lowered rate, {target} kbit/s"));
        }
    }

    /// One second of a live link for dynamic bitrate.
    fn adapt_bitrate(&self, run: &Broadcaster, sender_dropped: u64) {
        let mut adapt = self.adapt.borrow_mut();
        let Some(adapt) = adapt.as_mut() else { return };
        let before = adapt.target();
        let Some((kbps, why)) = adapt.tick(run.backlog(), sender_dropped) else { return };
        run.set_bitrate(kbps);
        let reason = match why {
            Change::Backlog(seconds) => format!("{seconds:.1} s waiting for the network"),
            Change::SenderDropped(packets) => format!("{packets} packets dropped by the sender as too late"),
            Change::Recovered => format!("the network kept up for {CALM_FOR} s"),
        };
        log::line(format!("Broadcast: bitrate {before} → {kbps} kbit/s ({reason})"));
    }

    /// Drop the current run, keeping its counts.
    fn drop_run(&self) {
        if let Some(run) = self.run.borrow_mut().take() {
            self.frames_before.set(self.frames_before.get() + run.frames());
            self.dropped_before.set(self.dropped_before.get() + run.dropped());
            run.abandon();
        }
    }

    /// The run ended with `error`.
    fn failed(self: &Rc<Self>, error: &str) {
        if matches!(self.phase.get(), Phase::Stopping | Phase::Ended | Phase::Waiting) {
            return;
        }
        self.drop_run();
        if !self.ever_live.get() {
            log::line(format!("Broadcast: could not connect: {error}"));
            self.fail(
                "Could Not Connect",
                &format!(
                    "{}\n\n{error}\n\n{}",
                    self.plan.server,
                    tr("Check the URL, the stream key or passphrase, and that the server accepts the stream.")
                ),
            );
            return;
        }
        let attempt = self.attempt.get() + 1;
        if attempt > MAX_RETRIES {
            self.fail(
                "Broadcast Stopped",
                &format!(
                    "{}\n\n{error}",
                    tr("The connection to {} was lost and {} attempts to reconnect failed.")
                        .replacen("{}", &self.plan.server, 1)
                        .replacen("{}", &MAX_RETRIES.to_string(), 1)
                ),
            );
            return;
        }
        self.attempt.set(attempt);
        let delay = retry_delay(attempt);
        log::line(format!(
            "Broadcast: link lost ({error}); reconnecting in {:.1} s, attempt {attempt} of {MAX_RETRIES}",
            delay.as_secs_f64()
        ));
        if attempt == 1 {
            self.show.note(&tr("Connection lost, reconnecting…"));
        }
        self.phase.set(Phase::Waiting);
        self.retry_in.set(delay.as_secs_f64().ceil() as u64);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(delay, move || {
            if let Some(this) = weak.upgrade()
                && this.phase.get() == Phase::Waiting
                && this.attempt.get() == attempt
            {
                log::line(format!("Broadcast: reconnect attempt {attempt}"));
                this.connect();
            }
        });
        self.show();
    }

    fn tick(self: &Rc<Self>) {
        if self.ever_live.get() && !matches!(self.phase.get(), Phase::Stopping | Phase::Ended) {
            self.seconds.set(self.seconds.get() + 1);
        }
        match self.phase.get() {
            Phase::Connecting | Phase::Live => {
                let Some(run) = self.run.borrow().clone() else { return };
                let stats = run.stats();
                let frames = run.frames();
                let arrived = frames > self.frames_seen.replace(frames);
                let state = self.link.borrow_mut().tick(stats.bytes, arrived);
                let dropped_total = stats.packets_dropped.unwrap_or(0);
                let sender_dropped = dropped_total.saturating_sub(self.sender_dropped.replace(dropped_total));
                if let Some(bytes) = stats.bytes {
                    self.bitrate.set(self.rate.borrow_mut().push(self.clock.elapsed().as_secs_f64(), bytes));
                }
                match state {
                    LinkState::Connecting => {}
                    LinkState::Live => {
                        if self.phase.get() == Phase::Live {
                            self.adapt_bitrate(&run, sender_dropped);
                        }
                        if self.phase.get() == Phase::Connecting {
                            self.phase.set(Phase::Live);
                            run.request_keyframe();
                            log::line(format!("Broadcast: live to {}", self.plan.server));
                            if self.ever_live.replace(true) {
                                self.show.note(&tr("Reconnected"));
                            }
                        }
                        self.healthy.set(self.healthy.get() + 1);
                        if self.attempt.get() > 0 && self.healthy.get() >= HEALTHY_AFTER.as_secs() {
                            log::line("Broadcast: healthy again; reconnect attempts start from zero");
                            self.attempt.set(0);
                        }
                    }
                    LinkState::Stalled => {
                        drop(run);
                        let reason = tr("No data reached the server for {} s").replace("{}", &STALL_AFTER.to_string());
                        self.failed(&reason);
                        return;
                    }
                }
            }
            Phase::Waiting => self.retry_in.set(self.retry_in.get().saturating_sub(1)),
            Phase::Stopping | Phase::Ended => return,
        }
        self.show();
    }

    fn show(&self) {
        let run = self.run.borrow();
        let frames_now = run.as_ref().map_or(0, Broadcaster::frames);
        let (state, hint) = match self.phase.get() {
            Phase::Connecting => {
                let hint = if run.is_some() && frames_now == 0 {
                    tr("Waiting for the screen to change: move the pointer to start")
                } else if self.plan.listener {
                    tr("Waiting for a caller to connect")
                } else {
                    tr("Connecting to the server…")
                };
                (if self.attempt.get() > 0 { LiveState::Reconnecting } else { LiveState::Connecting }, hint)
            }
            Phase::Live => (LiveState::Live, String::new()),
            Phase::Waiting => (
                LiveState::Reconnecting,
                tr("Connection lost. Trying again in {} s, attempt {} of {}")
                    .replacen("{}", &self.retry_in.get().to_string(), 1)
                    .replacen("{}", &self.attempt.get().to_string(), 1)
                    .replacen("{}", &MAX_RETRIES.to_string(), 1),
            ),
            Phase::Stopping | Phase::Ended => return,
        };
        let view = LiveView {
            state,
            time: controls::record_time(self.seconds.get() * 1000),
            hint,
            bitrate_kbps: if self.phase.get() == Phase::Live { self.bitrate.get() } else { None },
            lowered_kbps: self.adapt.borrow().as_ref().filter(|adapt| adapt.target() < adapt.set()).map(Adapt::target),
            recording: self.plan.recording.as_ref().map(|recorder| {
                let size = recorder.written_bytes();
                let time = controls::record_time(self.clock.elapsed().as_millis() as u64);
                format!("{time} · {}", glib::format_size(size))
            }),
            dropped: self.dropped_before.get() + run.as_ref().map_or(0, Broadcaster::dropped),
            frames: self.frames_before.get() + frames_now,
        };
        self.show.live(&self.plan.server, &view);
    }

    /// Stop Broadcasting: end the stream cleanly, or drop a pending reconnect.
    pub fn stop(self: &Rc<Self>) {
        match self.phase.get() {
            Phase::Stopping | Phase::Ended => {}
            Phase::Waiting => self.end(),
            Phase::Connecting | Phase::Live => {
                self.phase.set(Phase::Stopping);
                self.show.stopping();
                let run = self.run.borrow().clone();
                match run {
                    Some(run) => {
                        let weak = Rc::downgrade(self);
                        run.stop(move |_| {
                            if let Some(this) = weak.upgrade() {
                                this.end();
                            }
                        });
                    }
                    None => self.end(),
                }
            }
        }
    }

    /// End with a hard stop.
    fn fail(self: &Rc<Self>, heading: &str, body: &str) {
        self.show.failure(heading, body);
        self.end();
    }

    fn end(self: &Rc<Self>) {
        if self.phase.replace(Phase::Ended) == Phase::Ended {
            return;
        }
        if let Some(ticker) = self.ticker.borrow_mut().take() {
            ticker.remove();
        }
        self.drop_run();
        log::line(format!(
            "Broadcast ended after {}: {} frames, {} dropped before the encoder",
            controls::record_time(self.seconds.get() * 1000),
            self.frames_before.get(),
            self.dropped_before.get()
        ));
        let on_end = self.on_end.borrow_mut().take();
        if let Some(on_end) = on_end {
            on_end();
        }
    }
}
