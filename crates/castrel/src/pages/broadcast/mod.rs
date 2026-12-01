//! The Broadcast page: live streaming over RTMP or SRT of what the Screencast page records (its
//! source and sound devices). Settings as libadwaita rows while idle (Source, Destination, Video,
//! Audio); a status page while the system dialog or the window pick waits; the live view while
//! broadcasting (state, time, server, bitrate and how far it was lowered, dropped frames, the
//! recording when it records too); under it the bottom bar with Start
//! Broadcasting, or Stop Broadcasting. Secrets (stream key, passphrase, stream ID) go to the
//! keyring (`keyring.rs`), the rest to `castrel.ini` under Castrel's own keys.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use castrel_core::broadcast::{
    self, AUDIO_KBPS, AUDIO_KBPS_DEFAULT, DEFAULT_SIZE, Destination, FRAMES, KEYFRAME_SECONDS, Keyed, Protocol, SIZES,
    SRT_LATENCY, SrtMode, VIDEO_KBPS,
};
use castrel_core::encoders::VideoEncoder;
use gtk::glib;

use super::encoder_row;
use super::screen::AUTOMATIC;
use super::screencast::Encoders;
use crate::broadcaster::Secrets;
use crate::i18n::tr;
use crate::keyring::{self, Kind};
use crate::probe::{self, Probe};
use crate::settings::{self, MAIN};
use crate::widgets::{self, Unit};

mod saved;

const PROTOCOL_KEY: &str = "comboBoxBroadcastProtocol";
const RTMP_URL_KEY: &str = "lineEditBroadcastRtmpUrl";
const SRT_URL_KEY: &str = "lineEditBroadcastSrtUrl";
const SRT_MODE_KEY: &str = "comboBoxBroadcastSrtMode";
const SRT_LATENCY_KEY: &str = "spinBoxBroadcastSrtLatency";
/// Where versions before the keyring kept the stream ID; read once to move it.
const STREAM_ID_KEY: &str = "lineEditBroadcastSrtStreamId";
const ENCODER_KEY: &str = "comboBoxBroadcastEncoder";
const VIDEO_KBPS_KEY: &str = "spinBoxBroadcastVideoBitrate";
const DYNAMIC_BITRATE_KEY: &str = "checkBoxBroadcastDynamicBitrate";
const RECORD_KEY: &str = "checkBoxBroadcastRecord";
const KEYFRAMES_KEY: &str = "spinBoxBroadcastKeyframeInterval";
const FRAMES_KEY: &str = "spinBoxBroadcastFrames";
const SIZE_KEY: &str = "comboBoxBroadcastResolution";
const AUDIO_KBPS_KEY: &str = "comboBoxBroadcastAudioBitrate";

/// The output size entry that keeps the source's size.
const SAME_SIZE: &str = "Same as Source";
/// The settings value for [`SAME_SIZE`].
const SAME_SIZE_KEY: &str = "source";

/// Where the live view stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    Connecting,
    Live,
    Reconnecting,
}

/// What the live view shows.
pub struct LiveView {
    pub state: LiveState,
    pub time: String,
    /// The line under the time: why it waits, when it reconnects; empty when live.
    pub hint: String,
    pub bitrate_kbps: Option<u32>,
    /// The encoder's rate, while dynamic bitrate holds it below the set one.
    pub lowered_kbps: Option<u32>,
    /// Record While Broadcasting: the recording's time and size.
    pub recording: Option<String>,
    pub dropped: u64,
    pub frames: u64,
}

pub struct BroadcastPage {
    pub root: adw::ToolbarView,
    pub start: gtk::Button,
    pub stop: gtk::Button,
    /// Activating it shows the Screencast page.
    pub source_row: adw::ActionRow,
    banner: adw::Banner,
    stages: widgets::Stages,
    protocols: adw::ToggleGroup,
    rtmp_url: adw::EntryRow,
    stream_key: adw::PasswordEntryRow,
    srt_url: adw::EntryRow,
    srt_mode: adw::ComboRow,
    srt_latency: adw::SpinRow,
    passphrase: adw::PasswordEntryRow,
    stream_id: adw::PasswordEntryRow,
    encoder: adw::ComboRow,
    video_kbps: adw::SpinRow,
    dynamic_bitrate: adw::SwitchRow,
    keyframes: adw::SpinRow,
    frames: adw::SpinRow,
    size: adw::ComboRow,
    audio_kbps: adw::ComboRow,
    record: adw::SwitchRow,
    probes: RefCell<Vec<Probe>>,
    encoders: Cell<Encoders>,
    blocked: Cell<bool>,
    /// The secrets as the keyring holds them, so only changes are written back.
    /// What the keyring holds, by kind.
    stored: RefCell<std::collections::HashMap<Kind, String>>,
    /// The live view's heading: state, time, and why it waits or when it reconnects.
    live: widgets::LiveStatus,
    server_row: adw::ActionRow,
    bitrate_row: adw::ActionRow,
    dropped_row: adw::ActionRow,
    recording_row: adw::ActionRow,
}

/// A stepped spin row: `step` per click, ten steps per page.
fn stepped(row: &adw::SpinRow, step: f64) {
    let adjustment = row.adjustment();
    adjustment.set_step_increment(step);
    adjustment.set_page_increment(step * 10.0);
}

fn url_row(title: &str) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(title).input_purpose(gtk::InputPurpose::Url).build();
    row.add_css_class("monospace");
    row
}

fn property_row(title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle("—").use_markup(false).build();
    row.add_css_class("property");
    row.add_css_class("numeric");
    row
}

fn size_label((width, height): (i32, i32)) -> String {
    format!("{width} × {height}")
}

fn kbps_label(kbps: u32) -> String {
    format!("{kbps}\u{202f}kbit/s")
}

impl BroadcastPage {
    pub fn build() -> Rc<Self> {
        // Source: what the Screencast page records.
        let source_row = adw::ActionRow::builder().title(tr("Source")).activatable(true).use_markup(false).build();
        widgets::suffix(&source_row, &gtk::Image::from_icon_name("go-next-symbolic"));
        let source = widgets::group(Some(&tr("Source")), &[source_row.upcast_ref()]);
        source.set_description(Some(&tr(
            "Broadcasts what the Screencast page records: its screen, window or area, and its sound devices",
        )));

        // Destination.
        let protocols = adw::ToggleGroup::builder().valign(gtk::Align::Center).build();
        for protocol in Protocol::ALL {
            protocols.add(adw::Toggle::builder().name(protocol.key()).label(protocol.name()).build());
        }
        protocols.set_active_name(Some(Protocol::Rtmp.key()));
        let protocol_row = adw::ActionRow::builder().title(tr("Protocol")).build();
        widgets::suffix(&protocol_row, &protocols);
        let rtmp_url = url_row(&tr("Server URL"));
        let stream_key = adw::PasswordEntryRow::builder().title(tr("Stream Key")).show_apply_button(true).build();
        let srt_url = url_row(&tr("URL"));
        let modes: Vec<String> = SrtMode::ALL.iter().map(|mode| tr(mode.name())).collect();
        let srt_mode = widgets::combo_row(&tr("Mode"), None, &modes.iter().map(String::as_str).collect::<Vec<_>>());
        let srt_latency = widgets::spin_row_with_reset(
            &tr("Latency"),
            Some(&tr("Longer survives a worse network; four times the round trip is a good start")),
            SRT_LATENCY,
            Unit::Milliseconds,
        );
        stepped(&srt_latency, 10.0);
        let passphrase = adw::PasswordEntryRow::builder().title(tr("Passphrase")).show_apply_button(true).build();
        let stream_id = adw::PasswordEntryRow::builder().title(tr("Stream ID")).show_apply_button(true).build();
        let destination = widgets::group(
            Some(&tr("Destination")),
            &[
                protocol_row.upcast_ref(),
                rtmp_url.upcast_ref(),
                stream_key.upcast_ref(),
                srt_url.upcast_ref(),
                srt_mode.upcast_ref(),
                srt_latency.upcast_ref(),
                passphrase.upcast_ref(),
                stream_id.upcast_ref(),
            ],
        );

        // Video.
        let encoder = widgets::combo_row(&tr("Encoder"), Some(&tr("Testing encoders…")), &[AUTOMATIC]);
        encoder.set_sensitive(false);
        let video_kbps = widgets::spin_row_with_reset(&tr("Bitrate"), None, VIDEO_KBPS, Unit::Kbps);
        stepped(&video_kbps, 100.0);
        let dynamic_bitrate = widgets::switch_row(
            &tr("Lower Bitrate on a Slow Connection"),
            Some(&tr("Steps down while the network falls behind, and back up once it keeps up")),
        );
        dynamic_bitrate.set_active(true);
        let keyframes = widgets::spin_row_with_reset(&tr("Keyframe Interval"), None, KEYFRAME_SECONDS, Unit::Seconds);
        let frames = widgets::spin_row_with_reset(&tr("Frame Rate"), None, FRAMES, Unit::Fps);
        let mut sizes = vec![tr(SAME_SIZE)];
        sizes.extend(SIZES.iter().map(|size| size_label(*size)));
        let size =
            widgets::combo_row(&tr("Output Resolution"), None, &sizes.iter().map(String::as_str).collect::<Vec<_>>());
        widgets::select_combo_text(&size, &size_label(DEFAULT_SIZE));
        widgets::reset_combo(&size, &size_label(DEFAULT_SIZE), &tr("Reset"));
        let video = widgets::group(
            Some(&tr("Video")),
            &[
                encoder.upcast_ref(),
                video_kbps.upcast_ref(),
                dynamic_bitrate.upcast_ref(),
                keyframes.upcast_ref(),
                frames.upcast_ref(),
                size.upcast_ref(),
            ],
        );
        video.set_description(Some(&tr("H.264 at a constant bitrate, without B-frames")));

        // Audio.
        let rates: Vec<String> = AUDIO_KBPS.iter().map(|kbps| kbps_label(*kbps)).collect();
        let audio_kbps =
            widgets::combo_row(&tr("Bitrate"), None, &rates.iter().map(String::as_str).collect::<Vec<_>>());
        widgets::select_combo_text(&audio_kbps, &kbps_label(AUDIO_KBPS_DEFAULT));
        widgets::reset_combo(&audio_kbps, &kbps_label(AUDIO_KBPS_DEFAULT), &tr("Reset"));
        let audio = widgets::group(Some(&tr("Audio")), &[audio_kbps.upcast_ref()]);
        audio.set_description(Some(&tr("AAC, 48 kHz stereo; silent when no sound device is on")));

        // Recording.
        let record = widgets::switch_row(
            &tr("Record While Broadcasting"),
            Some(&tr("Saved with the Screencast page's format in its Recordings Folder")),
        );
        let recording = widgets::group(Some(&tr("Recording")), &[record.upcast_ref()]);

        let settings_view = widgets::settings_column(&[
            source.upcast_ref(),
            destination.upcast_ref(),
            video.upcast_ref(),
            audio.upcast_ref(),
            recording.upcast_ref(),
        ]);

        // The live view: the heading, then the link's rows.
        let live = widgets::LiveStatus::new(&tr("Connecting"));
        let server_row = property_row(&tr("Server"));
        let bitrate_row = property_row(&tr("Bitrate"));
        let dropped_row = property_row(&tr("Dropped Frames"));
        let recording_row = property_row(&tr("Recording"));
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).margin_top(18).build();
        list.add_css_class("boxed-list");
        for row in [&server_row, &bitrate_row, &dropped_row, &recording_row] {
            list.append(row);
        }
        live.root.append(&adw::Clamp::builder().maximum_size(400).margin_start(12).margin_end(12).child(&list).build());
        let stop = widgets::pill(&tr("Stop Broadcasting"), Some("destructive-action"));
        let stages = widgets::Stages::new(
            &settings_view,
            &live.root,
            &tr("Stopping the Broadcast…"),
            &tr("Start Broadcasting"),
            &stop,
        );

        let banner = adw::Banner::new("");
        let root = adw::ToolbarView::new();
        root.add_top_bar(&banner);
        root.set_content(Some(stages.content()));
        root.add_bottom_bar(&stages.bar);

        let page = Rc::new(Self {
            root,
            start: stages.start.clone(),
            stop,
            source_row,
            banner,
            stages,
            protocols,
            rtmp_url,
            stream_key,
            srt_url,
            srt_mode,
            srt_latency,
            passphrase,
            stream_id,
            encoder,
            video_kbps,
            dynamic_bitrate,
            keyframes,
            frames,
            size,
            audio_kbps,
            record,
            probes: RefCell::default(),
            encoders: Cell::new(Encoders::Testing),
            blocked: Cell::new(false),
            stored: RefCell::default(),
            live,
            server_row,
            bitrate_row,
            dropped_row,
            recording_row,
        });
        page.wire();
        page.show_idle(Encoders::Testing);
        page
    }

    fn wire(self: &Rc<Self>) {
        self.protocols.connect_active_name_notify(widgets::while_alive(self, |this| {
            this.show_protocol_rows();
            this.update_start();
        }));
        self.show_protocol_rows();
        for row in [&self.rtmp_url, &self.srt_url] {
            row.connect_changed(widgets::while_alive(self, |this| this.update_start()));
        }
        for (row, kind) in [
            (&self.stream_key, Kind::StreamKey),
            (&self.passphrase, Kind::Passphrase),
            (&self.stream_id, Kind::StreamId),
        ] {
            row.connect_apply(widgets::while_alive(self, move |this| this.store_secret(kind)));
        }
        self.encoder.connect_selected_notify(widgets::while_alive(self, |this| this.update_encoder_subtitle()));
    }

    fn show_protocol_rows(&self) {
        let rtmp = self.protocol() == Protocol::Rtmp;
        for row in [self.rtmp_url.upcast_ref::<gtk::Widget>(), self.stream_key.upcast_ref()] {
            row.set_visible(rtmp);
        }
        for row in [
            self.srt_url.upcast_ref::<gtk::Widget>(),
            self.srt_mode.upcast_ref(),
            self.srt_latency.upcast_ref(),
            self.passphrase.upcast_ref(),
            self.stream_id.upcast_ref(),
        ] {
            row.set_visible(!rtmp);
        }
    }

    pub fn protocol(&self) -> Protocol {
        self.protocols.active_name().and_then(|name| Protocol::from_key(&name)).unwrap_or(Protocol::Rtmp)
    }

    fn srt_mode(&self) -> SrtMode {
        SrtMode::ALL.get(self.srt_mode.selected() as usize).copied().unwrap_or(SrtMode::Caller)
    }

    /// The destination, when its URL is one.
    pub fn destination(&self) -> Option<Destination> {
        let protocol = self.protocol();
        let url = match protocol {
            Protocol::Rtmp => self.rtmp_url.text(),
            Protocol::Srt => self.srt_url.text(),
        };
        let url = url.trim().to_owned();
        if !broadcast::url_is_valid(protocol, &url) {
            return None;
        }
        Some(match protocol {
            Protocol::Rtmp => Destination::Rtmp { url, has_key: !self.stream_key.text().trim().is_empty() },
            Protocol::Srt => Destination::Srt {
                url,
                mode: self.srt_mode(),
                latency_ms: widgets::spin_value(&self.srt_latency).max(0) as u32,
            },
        })
    }

    /// The secrets the destination uses now.
    pub fn secrets(&self) -> Secrets {
        match self.protocol() {
            Protocol::Rtmp => Secrets { stream_key: self.secret_text(Kind::StreamKey), ..Secrets::default() },
            Protocol::Srt => Secrets {
                passphrase: self.secret_text(Kind::Passphrase),
                stream_id: self.secret_text(Kind::StreamId),
                ..Secrets::default()
            },
        }
    }

    pub fn video_kbps(&self) -> u32 {
        widgets::spin_value(&self.video_kbps).max(1) as u32
    }

    /// Whether a recording runs beside the broadcast.
    pub fn record_while_broadcasting(&self) -> bool {
        self.record.is_active()
    }

    /// Whether the rate may step down on a slow link.
    pub fn dynamic_bitrate(&self) -> bool {
        self.dynamic_bitrate.is_active()
    }

    pub fn audio_kbps(&self) -> u32 {
        AUDIO_KBPS.get(self.audio_kbps.selected() as usize).copied().unwrap_or(AUDIO_KBPS_DEFAULT)
    }

    pub fn fps(&self) -> i32 {
        widgets::spin_value(&self.frames).max(1)
    }

    /// Frames between keyframes.
    pub fn gop(&self) -> u32 {
        (self.fps() * widgets::spin_value(&self.keyframes).max(1)) as u32
    }

    /// The output size, or `None` for the source's.
    pub fn size(&self) -> Option<(i32, i32)> {
        (self.size.selected() as usize).checked_sub(1).and_then(|index| SIZES.get(index).copied())
    }

    /// Take the encoder test results and offer the encoders that broadcast.
    pub fn set_probes(&self, probes: Vec<Probe>) {
        let done = !probes.is_empty();
        encoder_row::offer(&self.encoder, &probe::streaming(&probes), done);
        *self.probes.borrow_mut() = probes;
        self.update_encoder_subtitle();
        let encoders = match (done, self.chosen_encoder().is_some()) {
            (false, _) => Encoders::Testing,
            (true, true) => Encoders::Ready,
            (true, false) => Encoders::None,
        };
        self.encoders.set(encoders);
        if self.stages.is_idle() {
            self.show_idle(encoders);
        }
    }

    /// The encoder that will broadcast and its test result: the pinned one, else the best.
    pub fn chosen_encoder(&self) -> Option<(&'static VideoEncoder, Probe)> {
        let probes = self.probes.borrow();
        encoder_row::chosen(&self.encoder, &probe::streaming(&probes))
    }

    fn update_encoder_subtitle(&self) {
        let none = tr("No H.264 encoder can broadcast here");
        encoder_row::show_choice(&self.encoder, self.chosen_encoder(), &self.probes.borrow(), &none);
    }

    /// Start is on with a working encoder, a destination, and nothing else running.
    fn update_start(&self) {
        let ready = self.encoders.get() == Encoders::Ready && self.destination().is_some() && !self.blocked.get();
        self.start.set_sensitive(ready);
        let reason = if self.blocked.get() {
            None
        } else if self.encoders.get() == Encoders::None {
            Some(tr("No H.264 encoder can broadcast here"))
        } else if self.destination().is_none() {
            Some(match self.protocol() {
                Protocol::Rtmp => tr("Enter the server URL, rtmp://host/app"),
                Protocol::Srt => tr("Enter the URL, srt://host:port"),
            })
        } else {
            None
        };
        self.start.set_tooltip_text(reason.as_deref());
        for (row, protocol) in [(&self.rtmp_url, Protocol::Rtmp), (&self.srt_url, Protocol::Srt)] {
            let text = row.text();
            if text.trim().is_empty() || broadcast::url_is_valid(protocol, &text) {
                row.remove_css_class("error");
            } else {
                row.add_css_class("error");
            }
        }
    }

    fn update_banner(&self) {
        let (text, revealed) = if self.blocked.get() {
            (tr("Castrel is recording. Stop the recording to broadcast."), true)
        } else if self.encoders.get() == Encoders::None {
            (tr("No H.264 encoder can broadcast here"), true)
        } else {
            (String::new(), false)
        };
        if revealed {
            self.banner.set_title(&text);
        }
        self.banner.set_revealed(revealed);
    }

    /// While a recording runs: Start off, and the banner says why.
    pub fn set_blocked(&self, blocked: bool) {
        self.blocked.set(blocked);
        self.update_banner();
        self.update_start();
    }

    /// The settings with Start Broadcasting (or the encoder test still running).
    pub fn show_idle(&self, encoders: Encoders) {
        self.encoders.set(encoders);
        self.stages.show_idle(encoders == Encoders::Testing);
        self.update_banner();
        self.update_start();
    }

    pub fn encoders(&self) -> Encoders {
        self.encoders.get()
    }

    /// A spinner page while something outside the window decides.
    pub fn show_waiting(&self, title: &str, description: &str) {
        self.stages.show_waiting(title, description);
    }

    /// The live view; `server` is the destination as it may be shown (masked).
    pub fn show_live(&self, server: &str, view: &LiveView) {
        self.stages.show_running();
        let word = tr(match view.state {
            LiveState::Connecting => "Connecting",
            LiveState::Live => "Live",
            LiveState::Reconnecting => "Reconnecting",
        });
        self.live.show(&word, view.state == LiveState::Live);
        self.live.set_progress(&view.time, &view.hint);
        self.server_row.set_subtitle(server);
        let sent = view.bitrate_kbps.map_or_else(|| "—".to_owned(), kbps_label);
        let bitrate = match view.lowered_kbps {
            Some(kbps) => format!("{sent} · {}", tr("lowered to {}").replace("{}", &kbps_label(kbps))),
            None => sent,
        };
        self.bitrate_row.set_subtitle(&bitrate);
        let dropped = if view.dropped == 0 {
            "0".to_owned()
        } else {
            let share = view.dropped as f64 * 100.0 / (view.frames.max(1)) as f64;
            format!("{} ({share:.1}\u{202f}%)", view.dropped)
        };
        self.dropped_row.set_subtitle(&dropped);
        self.recording_row.set_visible(view.recording.is_some());
        self.recording_row.set_subtitle(view.recording.as_deref().unwrap_or_default());
    }

    pub fn show_stopping(&self) {
        self.stages.show_closing();
    }

    /// The Source row: what the Screencast page will hand over.
    pub fn set_source_summary(&self, text: &str) {
        self.source_row.set_subtitle(text);
    }

    /// Lock the settings while a broadcast runs.
    pub fn set_busy(&self, busy: bool) {
        self.stages.set_idle_sensitive(!busy);
    }
}
