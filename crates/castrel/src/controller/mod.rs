//! Drives recording and snapshots from the main window's buttons: `start` → mutter or the portal
//! → `pre_start` (minimize, countdown) → `start_gst` (extra delay, pipeline) → Pause / Resume →
//! `stop` (EOS) → finished.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use castrel_core::controls::{self, SNAPSHOT_WAIT};
use castrel_core::formats;
use castrel_core::pipeline::{self, Crop, Muxer, Recording};
use gtk::gdk_pixbuf::Pixbuf;
use gtk::{gdk, gio, glib};

use crate::area_window::AreaWindow;
use crate::broadcast::{HaloHook, OnPage, Plan, Session};
use crate::cursor::CursorTracker;
use crate::feed::Feed;
use crate::feedback::Feedback;
use crate::i18n::tr;
use crate::mutter::{MutterCast, MutterError};
use crate::pages::broadcast::BroadcastPage;
use crate::pages::camera::CameraPage;
use crate::pages::screen::has_element;
use crate::pages::screencast::{Encoders, ScreencastPage};
use crate::pages::snapshot::SnapshotPage;
use crate::pages::source::{SourceChoice, SourceKind, WindowPick};
use crate::pick_card::PickCard;
use crate::portal::{self, Cast as ScreenCast, PortalError, Source};
use crate::recorder::Recorder;
use crate::settings::{self, MAIN};
use crate::{log, probe, widgets};

mod broadcasting;
mod camera_frame;
mod capture;
mod recording;
mod region;
mod snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Starting,
    Recording,
    Paused,
    Stopping,
    Broadcasting,
}

/// What a capture is for: one at a time, recording or broadcasting (docs/broadcast.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Record,
    Broadcast,
    /// One frame of the Screenshot page's source.
    Snapshot,
}

pub struct Controller {
    window: gtk::ApplicationWindow,
    pub feedback: Feedback,
    /// `win.cancel` (Escape), on only while the countdown runs.
    cancel_action: RefCell<Option<gtk::gio::SimpleAction>>,
    /// Cancels the running countdown.
    countdown: RefCell<Option<Rc<dyn Fn()>>>,
    pub page: ScreencastPage,
    pub snapshot: SnapshotPage,
    camera: Rc<CameraPage>,
    camera_screen: Cell<Option<(i32, i32)>>,
    camera_window: Cell<Option<(i32, i32)>>,
    camera_area: Cell<Option<(i32, i32)>>,
    pub overlay: Rc<RefCell<Option<AreaWindow>>>,
    phase: Cell<Phase>,
    capture: RefCell<Option<Capture>>,
    /// The window pick card, from "Click a window" until the recording starts.
    card: RefCell<Option<PickCard>>,
    recorder: RefCell<Option<Recorder>>,
    /// The pointer source of the cursor halo, while a recording or a broadcast draws one.
    halo: RefCell<Option<CursorTracker>>,
    file: RefCell<Option<PathBuf>>,
    seconds: Cell<u64>,
    minimized: Cell<bool>,
    /// Counts Pick Again presses, so an old card countdown stops.
    pick_round: Cell<u32>,
    /// Counts starts and cancels: a dialog, a stream or a timer that answers for an older one is dropped.
    start_round: Cell<u32>,
    /// Called whenever the phase changes (systray).
    on_phase: RefCell<Vec<PhaseListener>>,
    pub broadcast: Rc<BroadcastPage>,
    purpose: Cell<Purpose>,
    session: RefCell<Option<Rc<Session>>>,
    /// Screenshot of a Region: the overlays while they show (empty while the frames are grabbed).
    regions: RefCell<Option<Vec<region::RegionShot>>>,
    /// The screenshot under way goes to the clipboard, not to a file.
    snapshot_copy: Cell<bool>,
}

type PhaseListener = Box<dyn Fn(Phase)>;

/// Where the recorded video comes from.
enum Capture {
    /// A ScreenCast portal stream (Fullscreen, Window from the list; Area without mutter).
    Portal(ScreenCast),
    /// A mutter stream: the focused window ("Click a window") or the monitor holding the area.
    Mutter(MutterCast),
}

impl Capture {
    /// The pipeline's video source.
    fn source(&self) -> String {
        match self {
            Capture::Portal(cast) => pipeline::pipewire_source(cast.raw_fd(), cast.node),
            Capture::Mutter(cast) => pipeline::pipewire_node_source(cast.node),
        }
    }

    async fn close(self) {
        match self {
            Capture::Portal(cast) => cast.close().await,
            Capture::Mutter(cast) => cast.close().await,
        }
    }
}

fn token_key(source: Source) -> &'static str {
    match source {
        Source::Monitor => "portalRestoreTokenMonitor",
        Source::Window => "portalRestoreTokenWindow",
    }
}

fn stamp(format: &str) -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|now| now.format(format).ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}

impl Controller {
    pub fn new(
        window: &gtk::ApplicationWindow,
        feedback: Feedback,
        page: ScreencastPage,
        snapshot: SnapshotPage,
        overlay: Rc<RefCell<Option<AreaWindow>>>,
        broadcast: Rc<BroadcastPage>,
        camera: Rc<CameraPage>,
    ) -> Rc<Self> {
        let this = Rc::new(Self {
            window: window.clone(),
            feedback,
            cancel_action: RefCell::default(),
            countdown: RefCell::default(),
            page,
            snapshot,
            camera,
            camera_screen: Cell::default(),
            camera_window: Cell::default(),
            camera_area: Cell::default(),
            overlay,
            phase: Cell::new(Phase::Idle),
            capture: RefCell::default(),
            card: RefCell::default(),
            recorder: RefCell::default(),
            halo: RefCell::default(),
            file: RefCell::default(),
            seconds: Cell::new(0),
            minimized: Cell::new(false),
            pick_round: Cell::new(0),
            start_round: Cell::new(0),
            on_phase: RefCell::default(),
            broadcast,
            purpose: Cell::new(Purpose::Record),
            session: RefCell::default(),
            regions: RefCell::default(),
            snapshot_copy: Cell::new(false),
        });
        this.wire();
        this.probe_encoders();
        this.tick();
        this
    }

    pub fn phase(&self) -> Phase {
        self.phase.get()
    }

    pub fn connect_phase(&self, callback: impl Fn(Phase) + 'static) {
        self.on_phase.borrow_mut().push(Box::new(callback));
    }

    fn set_phase(&self, phase: Phase) {
        self.phase.set(phase);
        // One at a time: while one runs, the other's Start is off and its page says why.
        let busy = phase != Phase::Idle;
        self.page.set_blocked(busy && self.purpose.get() == Purpose::Broadcast);
        self.broadcast.set_blocked(busy && self.purpose.get() == Purpose::Record);
        for callback in self.on_phase.borrow().iter() {
            callback(phase);
        }
    }

    fn wire(self: &Rc<Self>) {
        let p = &self.page;
        p.start.connect_clicked(widgets::while_alive(self, |this| this.start()));
        p.stop.connect_clicked(widgets::while_alive(self, |this| this.stop()));
        p.pause.connect_toggled(widgets::while_alive(self, |this| {
            if this.page.pause.is_active() { this.pause() } else { this.resume() }
        }));
        let formats = |this: &Rc<Self>| {
            crate::pages::formats::present(&this.page.screen.formats_row, &this.page.screen.probes.borrow())
        };
        p.screen.formats_row.connect_activated(widgets::while_alive(self, formats));
        p.screen.choice.sources.connect_active_name_notify(widgets::while_alive(self, |this| this.show_camera_frame()));
        // One Window pick mode for the Screencast and Screenshot pages.
        p.screen
            .choice
            .window_pick
            .bind_property("selected", &self.snapshot.choice.window_pick, "selected")
            .bidirectional()
            .sync_create()
            .build();
        // One remembered monitor for both pages; Choose Another Monitor forgets it.
        for choice in [&p.screen.choice, &self.snapshot.choice] {
            choice.monitor_forget.connect_clicked(widgets::while_alive(self, |this| this.forget_monitor()));
        }
        self.show_monitor_token();
        p.encoder_banner.connect_button_clicked(widgets::while_alive(self, formats));
        self.broadcast.start.connect_clicked(widgets::while_alive(self, |this| this.start_broadcast()));
        self.broadcast.stop.connect_clicked(widgets::while_alive(self, |this| this.stop()));
    }

    /// Choose Another Monitor: the Screen source's next start shows the system dialog again.
    fn forget_monitor(&self) {
        self.camera_screen.set(None);
        self.show_camera_frame();
        settings::remove(MAIN, token_key(Source::Monitor));
        settings::save();
        log::line("Monitor forgotten: the next start asks which one to share");
        self.show_monitor_token();
    }

    /// Both pages' Monitor rows say whether a monitor is remembered (its portal restore token).
    pub(super) fn show_monitor_token(&self) {
        let remembered = settings::string(MAIN, token_key(Source::Monitor)).is_some_and(|token| !token.is_empty());
        for choice in [&self.page.screen.choice, &self.snapshot.choice] {
            choice.show_monitor(remembered);
        }
    }

    /// What the encoder test allows.
    fn encoders(&self) -> Encoders {
        let screen = &self.page.screen;
        if screen.probes.borrow().is_empty() {
            Encoders::Testing
        } else if screen.chosen_encoder().is_some() {
            Encoders::Ready
        } else {
            Encoders::None
        }
    }

    /// The recording page's time, file size and free space.
    fn show_progress(&self) {
        let time = controls::record_time(self.seconds.get() * 1000);
        if let Some(overlay) = self.overlay.borrow().as_ref() {
            overlay.selector.set_record_time(&time);
        }
        let size = self.recorder.borrow().as_ref().map_or(0, |recorder| recorder.written_bytes());
        let waiting = self.recorder.borrow().as_ref().is_some_and(|recorder| recorder.source_frames() == 0);
        let detail = if waiting {
            // mutter sends the first picture only once something on the screen changes.
            tr("Waiting for the screen to change: move the pointer to start")
        } else {
            let mut detail = glib::format_size(size).to_string();
            if let Some(free) = self.page.screen.free_space() {
                detail.push_str(&format!(" · {}", tr("{} free").replace("{}", &free)));
            }
            detail
        };
        self.page.set_progress(&time, &detail);
    }

    /// Test the video encoders in a worker thread, then enable Start.
    fn probe_encoders(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let probes = gio::spawn_blocking(probe::probe_all).await.unwrap_or_default();
            let Some(this) = this.upgrade() else { return };
            log::line("--- Screencast: Video encoders (test encode) ---");
            for probe in &probes {
                match &probe.result {
                    Ok(_) => log::line(format!("+ {}", probe.encoder.label())),
                    Err(reason) if reason != "not installed" => {
                        log::line(format!("- {}: {reason}", probe.encoder.label()))
                    }
                    Err(_) => {}
                }
            }
            this.broadcast.set_probes(probes.clone());
            this.page.screen.set_probes(probes);
            crate::bindings::load_encoder(&this);
            if this.phase.get() == Phase::Idle {
                this.page.show_idle(this.encoders());
            }
        });
    }

    /// Run `tick` every second while the controller lives, until it breaks.
    fn every_second(self: &Rc<Self>, tick: impl Fn(Rc<Self>) -> glib::ControlFlow + 'static) {
        let this = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_secs(1), move || this.upgrade().map_or(glib::ControlFlow::Break, &tick));
    }

    /// Record time and video size, every second.
    fn tick(self: &Rc<Self>) {
        self.every_second(|this| {
            this.update_camera_frame();
            if this.phase.get() == Phase::Recording {
                this.seconds.set(this.seconds.get() + 1);
            }
            if matches!(this.phase.get(), Phase::Recording | Phase::Paused) {
                this.show_progress();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Lock or unlock the controls a recording must not change (`set_Connects`).
    fn set_busy(&self, busy: bool) {
        self.page.screen.root.set_sensitive(!busy);
        self.broadcast.set_busy(busy && self.purpose.get() == Purpose::Broadcast);
        if busy {
            self.camera.begin_capture();
        } else {
            self.camera.end_capture();
            self.page.show_idle(self.encoders());
            self.broadcast.show_idle(self.broadcast.encoders());
        }
    }

    /// A spinner page on the page of what is starting.
    fn show_waiting(&self, title: &str, description: &str) {
        match self.purpose.get() {
            Purpose::Record => self.page.show_waiting(title, description),
            Purpose::Broadcast => self.broadcast.show_waiting(title, description),
            // The pick card or the system dialog says what to do; the page stays as it is.
            Purpose::Snapshot => {}
        }
    }

    fn alert(&self, heading: &str, body: &str) {
        self.feedback.alert(heading, body);
    }

    /// `win.cancel` (Escape), on while a countdown runs or the pick card shows.
    pub fn set_cancel_action(&self, action: &gtk::gio::SimpleAction) {
        *self.cancel_action.borrow_mut() = Some(action.clone());
        self.sync_cancel();
    }

    /// `win.cancel` on while Escape has something to cancel.
    fn sync_cancel(&self) {
        if let Some(action) = self.cancel_action.borrow().as_ref() {
            action.set_enabled(self.countdown.borrow().is_some() || self.card.borrow().is_some());
        }
    }

    /// Escape: cancel the countdown, else the window pick.
    pub fn cancel(&self) {
        let cancel = self.countdown.borrow().clone();
        if let Some(cancel) = cancel {
            cancel();
        } else if self.card.borrow().is_some() {
            log::line("Window pick cancelled");
            self.aborted();
        }
    }

    /// Close the pick card, if it shows.
    fn close_card(&self) {
        let card = self.card.borrow_mut().take();
        if let Some(card) = card {
            card.close();
        }
        self.sync_cancel();
    }

    /// Pause or resume (Ctrl+K, the tray).
    pub fn toggle_pause(&self) {
        match self.phase.get() {
            Phase::Recording => self.pause(),
            Phase::Paused => self.resume(),
            _ => {}
        }
    }

    // ---- Start -------------------------------------------------------------------------------

    pub fn start(self: &Rc<Self>) {
        self.begin(Purpose::Record);
    }

    /// Start Broadcasting: the Screencast page's source and sound devices, through the same
    /// capture paths as a recording, then the broadcast line instead of the recording one.
    pub fn start_broadcast(self: &Rc<Self>) {
        self.begin(Purpose::Broadcast);
    }

    fn begin(self: &Rc<Self>, purpose: Purpose) {
        if self.phase.get() != Phase::Idle {
            return;
        }
        // Every start (the buttons, Ctrl+R, the status icon, the global shortcuts, the area's Record) waits for
        // the encoder test, before any dialog opens.
        let encoders = match purpose {
            Purpose::Broadcast => self.broadcast.encoders(),
            Purpose::Record => self.encoders(),
            Purpose::Snapshot => Encoders::Ready,
        };
        match encoders {
            Encoders::Testing => {
                self.feedback.toast(&tr("Testing encoders… Start again in a moment"), None);
                return;
            }
            Encoders::None => {
                let body = if purpose == Purpose::Broadcast {
                    tr("No H.264 encoder can broadcast here")
                } else {
                    tr("Install x264 or openh264 for GStreamer.")
                };
                self.alert("No Working Video Encoder", &body);
                return;
            }
            Encoders::Ready => {}
        }
        self.purpose.set(purpose);
        self.start_round.set(self.start_round.get().wrapping_add(1));
        let mirror_visible = self.camera.preview_visible();
        self.set_busy(true);
        self.set_phase(Phase::Starting);
        if mirror_visible {
            let round = self.start_round.get();
            let this = self.clone();
            glib::timeout_add_local_once(snapshot::SETTLE, move || {
                if this.still_starting(round) {
                    this.open_source();
                }
            });
        } else {
            self.open_source();
        }
    }

    fn open_source(self: &Rc<Self>) {
        let choice = self.choice();
        let kind = choice.source();
        let source = if kind == SourceKind::Window { Source::Window } else { Source::Monitor };
        let hide_cursor = !self.shows_pointer();
        let area = kind == SourceKind::Area;
        log::line(format!(
            "Start portal {}; mouse cursor is {}recording",
            if area {
                "area"
            } else if source == Source::Window {
                "window"
            } else {
                "fullscreen"
            },
            if hide_cursor { "not " } else { "" }
        ));
        let pick = (source == Source::Window).then(|| choice.window_pick());
        if pick == Some(WindowPick::Click) {
            self.show_waiting(
                &tr("Click the Window to Record"),
                &tr("Then press Record on the card at the top of the screen"),
            );
            self.start_click_pick(hide_cursor);
        } else if area {
            self.show_waiting(&self.starting_text(), "");
            self.start_area(hide_cursor);
        } else {
            self.show_waiting(&tr("Waiting for the System Dialog…"), &tr("Choose what to share, then press Share"));
            self.start_portal(source, hide_cursor, area, pick);
        }
    }

    /// The source choice of the page the capture is for.
    fn choice(&self) -> &SourceChoice {
        match self.purpose.get() {
            Purpose::Snapshot => &self.snapshot.choice,
            Purpose::Record | Purpose::Broadcast => &self.page.screen.choice,
        }
    }

    /// Whether the capture shows the pointer.
    fn shows_pointer(&self) -> bool {
        match self.purpose.get() {
            Purpose::Snapshot => self.snapshot.show_pointer.is_active(),
            Purpose::Record | Purpose::Broadcast => self.page.screen.show_pointer.is_active(),
        }
    }

    fn starting_text(&self) -> String {
        tr(match self.purpose.get() {
            Purpose::Record => "Starting the Recording…",
            Purpose::Broadcast => "Starting the Broadcast…",
            Purpose::Snapshot => "Taking the Screenshot…",
        })
    }

    /// Close the stream the session holds, if any.
    fn close_capture(&self) {
        let capture = self.capture.borrow_mut().take();
        if let Some(capture) = capture {
            glib::spawn_future_local(capture.close());
        }
    }

    /// Whether the start numbered `round` still waits: no cancel and no newer start since.
    fn still_starting(&self, round: u32) -> bool {
        self.start_round.get() == round && self.phase.get() == Phase::Starting
    }

    /// Keep a stream that arrived for the start numbered `round`, or close it when that start is over.
    fn captured(&self, round: u32, capture: Capture) -> bool {
        if !self.still_starting(round) {
            log::line("A stream arrived after its start was cancelled; closing it");
            glib::spawn_future_local(capture.close());
            return false;
        }
        *self.capture.borrow_mut() = Some(capture);
        true
    }

    /// Closing the window while a capture starts: the start is cancelled.
    pub fn cancel_start(&self) {
        if self.phase.get() == Phase::Starting {
            log::line("Start cancelled: the window closed");
            self.aborted();
        }
    }

    fn aborted(&self) {
        self.start_round.set(self.start_round.get().wrapping_add(1));
        self.close_capture();
        let halo = self.halo.borrow_mut().take();
        if let Some(halo) = halo {
            glib::spawn_future_local(halo.stop());
        }
        self.close_card();
        // The area leaves its recording look (`area_crop`) on every way back: a screenshot, a
        // recording or broadcast that ended, one that never started.
        if let Some(overlay) = self.overlay.borrow().as_ref() {
            overlay.selector.set_record_mode(false);
        }
        if self.minimized.replace(false) {
            self.window.present();
        }
        self.set_busy(false);
        self.set_phase(Phase::Idle);
        self.purpose.set(Purpose::Record);
        // A countdown still on screen goes too; its callback then sees Idle and does nothing more.
        let countdown = self.countdown.borrow_mut().take();
        if let Some(cancel) = countdown {
            cancel();
        }
        self.sync_cancel();
    }

    /// A broadcast goes live at once: no countdown, no extra wait, the window stays. A recording or a
    /// broadcast starts the halo's pointer source first (when asked for); a plain recording then minimizes
    /// and counts down.
    fn pre_start(self: &Rc<Self>) {
        self.show_waiting(&self.starting_text(), "");
        let broadcast = self.purpose.get() == Purpose::Broadcast;
        if broadcast {
            self.close_card();
        }
        let Some(connector) = self.halo_connector() else {
            self.after_pre_start();
            return;
        };
        let fps = u32::try_from(widgets::spin_value(&self.page.screen.frames)).unwrap_or(30);
        let (this, round) = (self.clone(), self.start_round.get());
        glib::spawn_future_local(async move {
            let started = CursorTracker::start(&connector, fps).await;
            if !this.still_starting(round) {
                if let Ok(tracker) = started {
                    tracker.stop().await;
                }
                return;
            }
            match started {
                Ok(tracker) => *this.halo.borrow_mut() = Some(tracker),
                Err(err) => log::line(format!("Halo: not available for this recording: {err}")),
            }
            this.after_pre_start();
        });
    }

    fn after_pre_start(self: &Rc<Self>) {
        match self.purpose.get() {
            Purpose::Broadcast => self.launch(),
            Purpose::Record => self.minimize_and_count_down(),
            Purpose::Snapshot => self.grab_snapshot(),
        }
    }

    /// Minimize, then the countdown (`slot_pre_start`).
    fn minimize_and_count_down(self: &Rc<Self>) {
        // The countdown shows on the area's monitor, else on the main window's (before it hides).
        let connector = if self.page.screen.choice.source() == SourceKind::Area {
            self.overlay.borrow().as_ref().map(|overlay| overlay.selector.placement().0)
        } else {
            self.window_connector()
        };
        if self.page.screen.hide_window.is_active() {
            self.window.minimize();
            self.minimized.set(true);
        }
        let seconds = widgets::spin_value(&self.page.screen.countdown);
        if self.card.borrow().is_some() {
            if seconds > 0 {
                self.card_countdown(seconds);
            } else {
                self.close_card();
                self.start_gst();
            }
        } else if seconds > 0 {
            let this = self.clone();
            let cancel = crate::countdown::run(seconds, connector.as_deref(), move |ok| {
                this.countdown.borrow_mut().take();
                this.sync_cancel();
                if ok {
                    this.start_gst();
                } else if this.phase.get() == Phase::Starting {
                    this.aborted();
                }
            });
            *self.countdown.borrow_mut() = Some(cancel);
            self.sync_cancel();
        } else {
            self.start_gst();
        }
    }

    /// Wait the extra second(s), build the line and record.
    fn start_gst(self: &Rc<Self>) {
        let wait = widgets::spin_value(&self.page.screen.extra_delay).max(0) as u64;
        log::line(format!("SecondWaitBeforeRecording: {wait}"));
        let (this, round) = (self.clone(), self.start_round.get());
        glib::timeout_add_local_once(Duration::from_secs(wait), move || {
            if this.still_starting(round) {
                this.launch();
            }
        });
    }
}
