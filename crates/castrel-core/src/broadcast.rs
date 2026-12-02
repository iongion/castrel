//! The broadcast pipeline as a `gst-launch` line, and the pure parts of running it.
//!
//! The capture and crop are the recording line's (`pipeline.rs`); the rest is tuned for live
//! delivery over RTMP (`flvmux ! rtmp2sink`) or SRT (`mpegtsmux ! srtsink`): frames drop before
//! the encoder, never after it; encoded data waits in time-bounded queues; the sinks never clock
//! (`sync=false`). Secrets never enter the line: the app sets the RTMP stream key, the SRT
//! passphrase and the SRT stream id as properties after parsing it, and [`mask`] cleans anything
//! logged. Why each value is what it is: docs/broadcast.md.

use std::collections::VecDeque;
use std::time::Duration;

use crate::controls::SliderRange;
use crate::encoders::{Property, VideoEncoder};
use crate::pipeline::{Crop, Launch, capture_parts, rate_parts};

/// Name of the network sink (`rtmp2sink` or `srtsink`).
pub const SINK: &str = "broadcastsink";
/// Name of the queue of raw frames before the encoder; its overruns are the dropped frames.
pub const RAW_QUEUE: &str = "broadcastraw";
/// Name of the H.264 parser, where the app asks for a keyframe once the link is up.
pub const PARSER: &str = "broadcastparse";
/// Name of the video encoder, whose rate the app lowers on a slow link.
pub const ENCODER: &str = "broadcastenc";
/// Name of the queue before the RTMP sink: its level is the sink's backlog.
pub const OUT_QUEUE: &str = "broadcastout";
/// Name of the `appsrc` a broadcast takes the recording's frames from (Record While Broadcasting).
pub const FEED_SOURCE: &str = "feedsrc";

/// The video source of a broadcast fed by a recording ([`crate::pipeline::Recording::feed`]): frames
/// arrive with their timestamps cleared and get this pipeline's running time on arrival; a few wait
/// at most, the oldest dropped.
pub fn feed_source() -> String {
    format!("appsrc name={FEED_SOURCE} is-live=true format=time do-timestamp=true max-buffers=3 leaky-type=downstream")
}

/// Raw frames wait half a second at most, the oldest dropped first: a slow encoder or a slow link
/// loses whole frames before encoding, never encoded data.
const RAW_VIDEO_QUEUE: &str =
    "queue name=broadcastraw leaky=downstream max-size-buffers=0 max-size-bytes=0 max-size-time=500000000";
/// Raw sound is bounded and leaks too, so a stuck branch never blocks a sound device.
const RAW_AUDIO_QUEUE: &str = "queue leaky=downstream max-size-buffers=0 max-size-bytes=0 max-size-time=500000000";
/// Encoded data waits up to a second and is never dropped; the muxers wait as long for
/// a late track.
const ENCODED_QUEUE: &str = "queue max-size-buffers=0 max-size-bytes=0 max-size-time=1000000000";
/// How long a muxer waits for a late track, in nanoseconds: the encoded queues' bound.
const MUX_LATENCY: u64 = 1_000_000_000;
/// The sound every broadcast carries, as services expect.
pub const AUDIO_CAPS: &str = "audio/x-raw, rate=48000, channels=2";

/// Video bitrate, kbit/s (OBS streams 6000 by default; Twitch takes at most 6000).
pub const VIDEO_KBPS: SliderRange = SliderRange { min: 500, max: 50_000, default: 6000 };
/// Seconds between keyframes (2 for most services; OBS's auto-config uses 2).
pub const KEYFRAME_SECONDS: SliderRange = SliderRange { min: 1, max: 10, default: 2 };
/// Frames per second; services take 30 or 60.
pub const FRAMES: SliderRange = SliderRange { min: 10, max: 60, default: 30 };
/// SRT receive buffer, ms: 500 suits an internet ingest (an 80 ms buffer loses a large share of a
/// stream at about 100 ms round trip); libsrt's own default is 120.
pub const SRT_LATENCY: SliderRange = SliderRange { min: 20, max: 8000, default: 500 };
/// AAC bitrates offered, kbit/s, and the default (OBS: 160).
pub const AUDIO_KBPS: [u32; 6] = [96, 128, 160, 192, 256, 320];
pub const AUDIO_KBPS_DEFAULT: u32 = 160;
/// Output sizes offered besides the source's own: 16:9, scaled with borders.
pub const SIZES: [(i32, i32); 5] = [(3840, 2160), (2560, 1440), (1920, 1080), (1280, 720), (854, 480)];
/// The output size until the user picks another: 1080p, what most services take at 6000 kbit/s.
pub const DEFAULT_SIZE: (i32, i32) = (1920, 1080);

/// How the stream leaves the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Rtmp,
    Srt,
}

/// A choice saved in the settings by its key.
pub trait Keyed: Copy + 'static {
    /// Every value, in the order offered.
    const ALL: &'static [Self];

    /// The settings value.
    fn key(self) -> &'static str;

    /// The value saved as `key`.
    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|value| value.key() == key)
    }
}

impl Protocol {
    pub const fn name(self) -> &'static str {
        match self {
            Protocol::Rtmp => "RTMP",
            Protocol::Srt => "SRT",
        }
    }
}

impl Keyed for Protocol {
    const ALL: &'static [Self] = &[Protocol::Rtmp, Protocol::Srt];

    fn key(self) -> &'static str {
        match self {
            Protocol::Rtmp => "rtmp",
            Protocol::Srt => "srt",
        }
    }
}

/// The SRT connection mode (`srtsink mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SrtMode {
    Caller,
    Listener,
    Rendezvous,
}

impl SrtMode {
    pub const fn name(self) -> &'static str {
        match self {
            SrtMode::Caller => "Caller",
            SrtMode::Listener => "Listener",
            SrtMode::Rendezvous => "Rendezvous",
        }
    }
}

/// The key is the `srtsink` nick.
impl Keyed for SrtMode {
    const ALL: &'static [Self] = &[SrtMode::Caller, SrtMode::Listener, SrtMode::Rendezvous];

    fn key(self) -> &'static str {
        match self {
            SrtMode::Caller => "caller",
            SrtMode::Listener => "listener",
            SrtMode::Rendezvous => "rendezvous",
        }
    }
}

/// Where the stream goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// `url` is the server URL (`rtmp://host/app`). With `has_key`, the stream key goes into the
    /// sink's `stream` property; without it, the URL's last part is the stream.
    Rtmp { url: String, has_key: bool },
    /// `url` is `srt://host:port[?options]`.
    Srt { url: String, mode: SrtMode, latency_ms: u32 },
}

impl Destination {
    pub fn protocol(&self) -> Protocol {
        match self {
            Destination::Rtmp { .. } => Protocol::Rtmp,
            Destination::Srt { .. } => Protocol::Srt,
        }
    }
}

/// The capture source for a broadcast: mutter sends a frame only when the screen changes, and the
/// recording resends the last one each second; live, it is resent every frame period instead, so
/// `videorate` never holds a frame back and the stream keeps a steady rate.
pub fn live_source(source: &str, fps: i32) -> String {
    let period = (1000 / fps.max(1)).max(1);
    source.replace("keepalive-time=1000", &format!("keepalive-time={period}"))
}

/// Whether `url` names a destination for `protocol`: the scheme and a host (an SRT listener may
/// leave the host out: `srt://:9000`).
pub fn url_is_valid(protocol: Protocol, url: &str) -> bool {
    let url = url.trim();
    let rest = match protocol {
        Protocol::Rtmp => url.strip_prefix("rtmp://").or_else(|| url.strip_prefix("rtmps://")),
        Protocol::Srt => url.strip_prefix("srt://"),
    };
    let Some(rest) = rest else { return false };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    match protocol {
        Protocol::Rtmp => !authority.is_empty() && !authority.starts_with(':') && rest.contains('/'),
        Protocol::Srt => !authority.is_empty(),
    }
}

/// The `rtmp2sink location`: the server URL with a closing `/` when the key comes separately (its
/// last part is then empty, and the `stream` property fills it), else the URL as typed.
pub fn rtmp_location(url: &str, has_key: bool) -> String {
    let url = url.trim();
    if has_key { format!("{}/", url.trim_end_matches('/')) } else { url.to_owned() }
}

/// The query keys of `url`, lower case.
fn query_keys(url: &str) -> Vec<String> {
    let Some((_, query)) = url.split_once('?') else { return Vec::new() };
    query.split('&').filter_map(|pair| pair.split('=').next()).map(str::to_lowercase).collect()
}

/// Whether `url` sets the query option `key`.
pub fn url_has_option(url: &str, key: &str) -> bool {
    query_keys(url).iter().any(|known| known == key)
}

/// The `srtsink uri`: the URL as typed, plus `maxbw=0&inputbw=<bytes/s>` unless it sets either.
/// libsrt then paces at the stream's own rate plus its overhead, instead of sending a backlog at
/// link speed or estimating the rate from the audio before the first keyframe.
pub fn srt_uri(url: &str, video_kbps: u32, audio_kbps: u32) -> String {
    let url = url.trim();
    if url_has_option(url, "maxbw") || url_has_option(url, "inputbw") {
        return url.to_owned();
    }
    let input = (u64::from(video_kbps) + u64::from(audio_kbps)) * 1000 / 8;
    let joiner = match url.split_once('?') {
        Some((_, "")) => "",
        Some(_) => "&",
        None => "?",
    };
    format!("{url}{joiner}maxbw=0&inputbw={input}")
}

/// Everything a broadcast line is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broadcast {
    /// The video source, as for a recording (`pipeline::pipewire_source` and friends).
    pub source: String,
    pub crop: Option<Crop>,
    /// A window stream: cut out and held at its first size, as for a recording.
    pub window: bool,
    pub camera: bool,
    /// Draw the cursor halo (`overlaycomposition name=halo`), as a recording does; never on a window stream
    /// or on frames a recording hands over (it drew the halo already).
    pub halo: bool,
    pub fps: i32,
    /// The output size, scaled with borders; `None` keeps the source's.
    pub size: Option<(i32, i32)>,
    pub encoder: &'static VideoEncoder,
    /// The encoder's properties, from [`VideoEncoder::streaming_properties`] (filtered by the app).
    pub encoder_properties: Vec<Property>,
    pub video_kbps: u32,
    /// PipeWire `object.serial` of each sound device; none gives a silent track.
    pub audio_devices: Vec<String>,
    /// The AAC encoder element.
    pub audio_encoder: String,
    pub audio_kbps: u32,
    pub destination: Destination,
}

impl Broadcast {
    fn video(&self) -> Vec<String> {
        let mut parts = capture_parts(&self.source, self.window, self.halo, self.camera.then_some(self.fps));
        parts.extend(rate_parts(RAW_VIDEO_QUEUE, self.crop.as_ref()));
        if let Some((width, height)) = self.size {
            parts.push("videoscale add-borders=true".into());
            parts.push(format!("video/x-raw, width={width}, height={height}, pixel-aspect-ratio=1/1"));
        }
        parts.push(format!("video/x-raw, framerate={}/1", self.fps));
        parts.extend(self.encoder.before().iter().map(|part| (*part).to_owned()));
        parts.push(format!("{} name={ENCODER}", self.encoder.element_part(&self.encoder_properties)));
        // SPS and PPS before every keyframe, so a receiver that joins late can start.
        parts.push(format!("{} name={PARSER} config-interval=-1", self.encoder.codec.parser()));
        parts.extend([ENCODED_QUEUE.into(), "mux.".into()]);
        parts
    }

    fn audio(&self) -> Vec<String> {
        let source = |id: &str| format!("pipewiresrc target-object={id}");
        let mut parts: Vec<String> = Vec::new();
        match self.audio_devices.as_slice() {
            [] => parts.push("audiotestsrc wave=silence is-live=true".into()),
            [one] => parts.extend([source(one), "audioconvert".into(), "audioresample".into()]),
            many => {
                for id in many {
                    parts.extend([source(id), "audioconvert".into(), "audioresample".into()]);
                    parts.extend([RAW_AUDIO_QUEUE.into(), "mix.".into()]);
                }
                parts.extend(["audiomixer name=mix".into(), "audioconvert".into(), "audioresample".into()]);
            }
        }
        parts.extend([AUDIO_CAPS.into(), RAW_AUDIO_QUEUE.into()]);
        parts.push(format!("{} bitrate={}", self.audio_encoder, u64::from(self.audio_kbps) * 1000));
        // flvmux takes AAC only as raw, the TS muxer either; aacparse converts.
        parts.extend(["aacparse".into(), ENCODED_QUEUE.into(), "mux.".into()]);
        parts
    }

    fn output(&self) -> Vec<String> {
        match &self.destination {
            Destination::Rtmp { .. } => vec![
                format!("flvmux name=mux streamable=true latency={MUX_LATENCY}"),
                // The sink's own backlog shows in this queue, not in the muxer's inputs.
                ENCODED_QUEUE.replacen("queue", &format!("queue name={OUT_QUEUE}"), 1),
                // sync=false: live sources pace the stream; a clocked sink turns the muxer's wait
                // into a permanent backlog. Chunks of 4096 bytes as OBS sends.
                format!("rtmp2sink name={SINK} sync=false async=false timeout=15 chunk-size=4096"),
            ],
            // 7 TS packets per SRT message: 1316 bytes, inside the default payload. Errors reach the app, which
            // reconnects with its own backoff and says so. The URI, mode and latency are set after parsing.
            Destination::Srt { .. } => vec![
                format!("mpegtsmux name=mux alignment=7 latency={MUX_LATENCY}"),
                format!("srtsink name={SINK} auto-reconnect=false sync=false async=false"),
            ],
        }
    }

    /// The line and the destination to set on its sink after parsing (before the secrets: an SRT URI's options
    /// would reset them).
    pub fn launch(&self) -> Launch {
        let properties = match &self.destination {
            Destination::Rtmp { url, has_key } => vec![(SINK, "location", rtmp_location(url, *has_key))],
            Destination::Srt { url, mode, latency_ms } => {
                let mut properties = vec![(SINK, "uri", srt_uri(url, self.video_kbps, self.audio_kbps))];
                // Options the URL sets win over the page's; set after the URI, whose parsing resets them.
                if !url_has_option(url, "mode") {
                    properties.push((SINK, "mode", mode.key().to_owned()));
                }
                if !url_has_option(url, "latency") {
                    properties.push((SINK, "latency", latency_ms.to_string()));
                }
                properties
            }
        };
        Launch { line: self.launch_line(), properties }
    }

    /// The `gst-launch` line (the destination is set after parsing, [`Broadcast::launch`]).
    pub fn launch_line(&self) -> String {
        let mut parts = self.video();
        parts.extend(self.audio());
        parts.extend(self.output());
        parts.join(" ! ").replace("mix. !", "mix.").replace("mux. !", "mux.")
    }
}

// ---- Masking ---------------------------------------------------------------------------------

/// What replaces a secret in logged text.
pub const MASK: &str = "•••";

/// Query options whose values are credentials, or may carry one.
fn secret_option(key: &str) -> bool {
    let key = key.to_lowercase();
    key == "streamid"
        || key == "s"
        || ["pass", "key", "token", "secret", "auth", "sig"].iter().any(|word| key.contains(word))
}

/// `url` with its credentials masked: user info; for RTMP every path part after the application
/// (the stream key) and every query value; for SRT the passphrase, the stream id and any other
/// credential-like option (its stream id may hold a token).
pub fn mask_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let rtmp = scheme.starts_with("rtmp");
    let (before_query, query) = match rest.split_once('?') {
        Some((head, query)) => (head, Some(query)),
        None => (rest, None),
    };
    let (authority, path) = match before_query.split_once('/') {
        Some((authority, path)) => (authority, Some(path)),
        None => (before_query, None),
    };
    let authority = match authority.rsplit_once('@') {
        Some((_, host)) => format!("{MASK}@{host}"),
        None => authority.to_owned(),
    };
    let mut out = format!("{scheme}://{authority}");
    if let Some(path) = path {
        let mut segments = path.split('/');
        let app = segments.next().unwrap_or_default();
        out.push('/');
        out.push_str(app);
        for segment in segments {
            out.push('/');
            if rtmp && !segment.is_empty() {
                out.push_str(MASK);
            } else {
                out.push_str(segment);
            }
        }
    }
    if let Some(query) = query {
        out.push('?');
        let pairs: Vec<String> = query
            .split('&')
            .map(|pair| match pair.split_once('=') {
                Some((key, value)) if !value.is_empty() && (rtmp || secret_option(key)) => format!("{key}={MASK}"),
                _ => pair.to_owned(),
            })
            .collect();
        out.push_str(&pairs.join("&"));
    }
    out
}

/// `text` with every secret value of four characters or more, and the credentials in every RTMP
/// and SRT URL, masked. For any line or message that reaches the log or the screen.
pub fn mask(text: &str, secrets: &[&str]) -> String {
    let mut text = text.to_owned();
    for secret in secrets.iter().map(|secret| secret.trim()).filter(|secret| secret.chars().count() >= 4) {
        text = text.replace(secret, MASK);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    loop {
        let next = ["rtmp://", "rtmps://", "srt://"].iter().filter_map(|scheme| rest.find(scheme)).min();
        let Some(start) = next else { break };
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail.find(|c: char| c.is_whitespace() || c == '"' || c == '\'').unwrap_or(tail.len());
        out.push_str(&mask_url(&tail[..end]));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

// ---- Running it ------------------------------------------------------------------------------

/// Attempts after a lost connection before the broadcast stops (libobs' default).
pub const MAX_RETRIES: u32 = 20;
/// The wait before the first attempt (OBS: 2 s).
pub const RETRY_DELAY: Duration = Duration::from_secs(2);
/// The longest wait between attempts (OBS: 15 min).
pub const RETRY_CAP: Duration = Duration::from_secs(15 * 60);
/// Live this long and the attempts count from zero again (a much shorter figure lets a flapping
/// link reconnect without end).
pub const HEALTHY_AFTER: Duration = Duration::from_secs(30);

/// The wait before reconnect attempt `attempt` (1 is the first): 2 s, then ×1.5 each time, at most
/// 15 minutes (OBS `obs-output.c`, without its per-output random jitter).
pub fn retry_delay(attempt: u32) -> Duration {
    let factor = 1.5f64.powi(attempt.saturating_sub(1).min(64) as i32);
    let seconds = RETRY_DELAY.as_secs_f64() * factor;
    Duration::from_secs_f64(seconds.min(RETRY_CAP.as_secs_f64()))
}

/// One-second windows of moving bytes before a link counts as up: an RTMP handshake moves bytes
/// before the server refuses a key.
pub const CONNECTED_AFTER: u32 = 3;
/// One-second windows without a byte leaving, while frames still arrive, before a live link counts
/// as lost. Longer than libsrt's 5 s peer idle timeout, so SRT reports its own loss first.
pub const STALL_AFTER: u32 = 10;

/// What the link looks like after a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// Not up yet (or no statistics yet).
    Connecting,
    Live,
    /// Live once, and no byte left for [`STALL_AFTER`] windows while frames kept coming.
    Stalled,
}

/// Judges the link from the sink's cumulative byte counter, once a second. Any change counts as
/// movement, since a new socket starts again from zero.
#[derive(Debug, Default)]
pub struct Link {
    last: Option<u64>,
    flowing: u32,
    still: u32,
    up: bool,
}

impl Link {
    /// One window: the sink's byte counter (`None` while it has no statistics) and whether the
    /// source sent frames during it.
    pub fn tick(&mut self, bytes: Option<u64>, frames_arrived: bool) -> LinkState {
        if let Some(bytes) = bytes {
            let moved = self.last.map_or(bytes > 0, |last| last != bytes);
            self.last = Some(bytes);
            if moved {
                self.flowing += 1;
                self.still = 0;
                if self.flowing >= CONNECTED_AFTER {
                    self.up = true;
                }
            } else {
                self.flowing = 0;
                if self.up && frames_arrived {
                    self.still += 1;
                }
            }
        }
        match (self.up, self.still >= STALL_AFTER) {
            (true, true) => LinkState::Stalled,
            (true, false) => LinkState::Live,
            (false, _) => LinkState::Connecting,
        }
    }

    pub fn is_up(&self) -> bool {
        self.up
    }
}

/// The sent bitrate from a cumulative byte counter, over the last two seconds (OBS's status bar
/// window). No answer until two samples exist: an estimate without a window is not a measurement
///. A counter that goes back (a new socket) starts the window again.
#[derive(Debug, Default)]
pub struct Rate {
    samples: VecDeque<(f64, u64)>,
}

impl Rate {
    /// Add the counter `bytes` read at `seconds`; the rate in kbit/s once known.
    pub fn push(&mut self, seconds: f64, bytes: u64) -> Option<u32> {
        if self.samples.back().is_some_and(|&(_, last)| bytes < last) {
            self.samples.clear();
        }
        self.samples.push_back((seconds, bytes));
        while self.samples.len() > 3 {
            self.samples.pop_front();
        }
        let (&(t0, b0), &(t1, b1)) = (self.samples.front()?, self.samples.back()?);
        let span = t1 - t0;
        if self.samples.len() < 2 || span <= 0.0 {
            return None;
        }
        Some(((b1 - b0) as f64 * 8.0 / 1000.0 / span).round() as u32)
    }
}

// ---- Dynamic bitrate ---------------------------------------------------------------------------

/// A backlog this long before the sink means the link falls behind.
pub const BACKLOG_HIGH: Duration = Duration::from_millis(500);
/// Below this backlog the link keeps up.
pub const BACKLOG_LOW: Duration = Duration::from_millis(100);
/// Seconds the link must keep up before the rate steps up again.
pub const CALM_FOR: u32 = 10;
/// Seconds at least between two changes, so the encoder's new rate shows before the next verdict.
pub const CHANGE_GAP: u32 = 2;
/// Each step down: the rate × 0.8; each step up: × 1.1, never above the set rate.
const STEP_DOWN: f64 = 0.8;
const STEP_UP: f64 = 1.1;
/// The lowest rate, as a share of the set one.
const FLOOR: f64 = 0.25;

/// Why the rate changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// The sink's backlog, in seconds.
    Backlog(f64),
    /// Packets the sender dropped as too late (SRT) during the last second.
    SenderDropped(u64),
    /// The link kept up for [`CALM_FOR`] seconds.
    Recovered,
}

/// Dynamic bitrate: lowers the encoder's rate while the link falls behind and raises it back once
/// it keeps up, judged once a second of a live link. RTMP shows a slow link as backlog in the queue
/// before its sink (TCP pushes back); SRT paces itself and drops packets that arrive too late for
/// the receiver's latency instead, so its sender drops count too.
#[derive(Debug)]
pub struct Adapt {
    set: u32,
    target: u32,
    calm: u32,
    since_change: u32,
}

impl Adapt {
    pub fn new(set_kbps: u32) -> Self {
        Self { set: set_kbps, target: set_kbps, calm: 0, since_change: CHANGE_GAP }
    }

    /// The rate the encoder should run at now, kbit/s.
    pub fn target(&self) -> u32 {
        self.target
    }

    /// The rate the user set.
    pub fn set(&self) -> u32 {
        self.set
    }

    /// One second: the sink's backlog and the packets the sender dropped in it. The new rate and
    /// why, when it changes.
    pub fn tick(&mut self, backlog: Duration, sender_dropped: u64) -> Option<(u32, Change)> {
        self.since_change = self.since_change.saturating_add(1);
        let behind = if sender_dropped > 0 {
            Some(Change::SenderDropped(sender_dropped))
        } else {
            (backlog > BACKLOG_HIGH).then_some(Change::Backlog(backlog.as_secs_f64()))
        };
        let keeping_up = behind.is_none() && backlog < BACKLOG_LOW;
        self.calm = if keeping_up { self.calm.saturating_add(1) } else { 0 };
        if self.since_change < CHANGE_GAP {
            return None;
        }
        let floor = ((f64::from(self.set) * FLOOR).ceil() as u32).max(1);
        let (next, why) = match behind {
            Some(why) => (((f64::from(self.target) * STEP_DOWN).round() as u32).max(floor), why),
            None if self.calm >= CALM_FOR => {
                (((f64::from(self.target) * STEP_UP).round() as u32).min(self.set), Change::Recovered)
            }
            None => return None,
        };
        if next == self.target {
            return None;
        }
        self.target = next;
        self.since_change = 0;
        self.calm = 0;
        Some((next, why))
    }
}

#[cfg(test)]
mod tests;
