//! The recording pipeline as a `gst-launch` line.
//!
//! The recording line: its parts joined with ` ! `, then `mix. !` → `mix.` and `mux. !` → `mux.`;
//! each encoder brings its own parts ([`crate::encoders`]).

use crate::area::Rect;

/// A launch line and what is set on its named elements once it is parsed: values such as a file path or a URL,
/// which are never quoted into the line (a `"` or `\` in them would break the parse).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub line: String,
    /// (element name, property, value), applied in order.
    pub properties: Vec<(&'static str, &'static str, String)>,
}

impl Launch {
    /// The line, then each property, for the log.
    pub fn describe(&self) -> String {
        let mut text = self.line.clone();
        for (element, property, value) in &self.properties {
            text.push_str(&format!(" [{element}.{property}={value}]"));
        }
        text
    }
}

impl From<&str> for Launch {
    fn from(line: &str) -> Self {
        Self { line: line.to_owned(), properties: Vec::new() }
    }
}

/// The queue between stages.
pub const QUEUE: &str = "queue max-size-buffers=0 max-size-time=0 max-size-bytes=104857600";

/// Pixels cut from each side of the stream (`videocrop`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Crop {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

impl Crop {
    /// `area` in stream pixels inside a `width` x `height` stream. Width and height of what remains
    /// are made even (encoders with 4:2:0 input need it) by cutting one more pixel on the right or
    /// bottom.
    pub fn of_area(area: Rect, width: i32, height: i32) -> Self {
        let left = area.x.clamp(0, width);
        let top = area.y.clamp(0, height);
        let mut right = (width - (area.x + area.width)).clamp(0, width);
        let mut bottom = (height - (area.y + area.height)).clamp(0, height);
        if (width - left - right) % 2 != 0 {
            right += 1;
        }
        if (height - top - bottom) % 2 != 0 {
            bottom += 1;
        }
        Self { top, right, bottom, left }
    }

    /// The `videocrop` element text.
    pub fn element(&self) -> String {
        format!("videocrop top={} right={} bottom={} left={}", self.top, self.right, self.bottom, self.left)
    }
}

/// The container writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Muxer {
    /// mkv.
    Matroska {
        writing_app: String,
    },
    Mp4,
}

impl Muxer {
    fn element(&self) -> String {
        match self {
            Muxer::Matroska { writing_app } => format!("matroskamux name=mux writing-app={writing_app}"),
            Muxer::Mp4 => "mp4mux name=mux fragment-duration=2000".to_owned(),
        }
    }
}

/// Everything a recording line is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    /// The video source, e.g. `pipewiresrc fd=5 path=42 do-timestamp=true …`.
    pub source: String,
    pub crop: Option<Crop>,
    /// A window stream (mutter, directly or through the portal): frames are monitor-sized with the
    /// window at the top-left and its area in each buffer's crop meta. `videocrop name=windowcrop`
    /// cuts it out (the app sets its edges from the meta, frame by frame), and
    /// `capsfilter name=windowsize` holds the size of the first frame's window, so a resize
    /// scales (with borders) instead of changing the encoder's size.
    pub window: bool,
    pub camera: bool,
    /// Draw the cursor halo (`overlaycomposition name=halo`, the app moves it to the pointer):
    /// right after the first conversion, before any crop, where positions are monitor pixels.
    pub halo: bool,
    /// Record While Broadcasting: the frames also go, as captured (window cut out, halo drawn,
    /// before the area crop and the frame rate), to `appsink name=feedsink`, which hands them to
    /// the broadcast's own pipeline. A slow or broken broadcast never holds the recording back.
    pub feed: bool,
    pub fps: i32,
    /// The encoder's parts, from [`crate::encoders::VideoEncoder::parts`].
    pub encoder: Vec<String>,
    /// PipeWire `object.serial` of each selected audio device.
    pub audio_devices: Vec<String>,
    /// The audio encoder element; no audio without one.
    pub audio_encoder: Option<String>,
    pub separated_tracks: bool,
    pub muxer: Muxer,
    /// The file, set on `filesink name=file` after parsing ([`Launch`]).
    pub location: String,
}

/// The portal stream source.
pub fn pipewire_source(fd: i32, node: u32) -> String {
    format!("pipewiresrc name={VIDEO_SOURCE} fd={fd} path={node} {PIPEWIRE_OPTIONS}")
}

/// Name of the video `pipewiresrc` (the frame counter watches it; audio sources are `pipewiresrc` too).
pub const VIDEO_SOURCE: &str = "videosrc";
/// Name of the recording's `filesink`.
pub const FILE_SINK: &str = "file";

/// mutter sends a frame only when the screen changes. Like GNOME Shell's recorder, resend the last
/// frame every second while nothing changes, and once more at the end, so still stretches keep
/// their length. (No frame at all until the first change: the recorder counts that.)
pub const PIPEWIRE_OPTIONS: &str = "do-timestamp=true keepalive-time=1000 resend-last=true";

/// Name of the `videocrop` that follows a window stream's crop meta.
pub const WINDOW_CROP: &str = "windowcrop";
/// Name of the `overlaycomposition` that draws the cursor halo.
pub const HALO: &str = "halo";
/// The composited presenter tile and the element that refreshes it on still captures.
pub const CAMERA: &str = "camera";
pub const CAMERA_PACER: &str = "camera-pace";
/// Name of the `capsfilter` that fixes a window recording's size.
pub const WINDOW_SIZE: &str = "windowsize";
/// Name of the `tee` that splits the frames for a broadcast (Record While Broadcasting).
pub const FEED_TEE: &str = "feed";
/// Name of the `appsink` the broadcast takes its frames from.
pub const FEED_SINK: &str = "feedsink";
/// The broadcast's branch: a few frames at most, the oldest dropped, never a wait on the recording.
const FEED_BRANCH: &str = "queue leaky=downstream max-size-buffers=3 max-size-bytes=0 max-size-time=0 \
     ! appsink name=feedsink emit-signals=true sync=false async=false drop=true max-buffers=3";

/// A stream mutter publishes on the session's PipeWire daemon (no portal fd), by node id.
pub fn pipewire_node_source(node: u32) -> String {
    format!("pipewiresrc name={VIDEO_SOURCE} path={node} {PIPEWIRE_OPTIONS}")
}

/// A window stream's frames cut to the window (`videocrop name=windowcrop`, edges set from the crop meta by the
/// app) and held at the first frame's size (`capsfilter name=windowsize`), a resize scaled with borders.
pub(crate) fn window_parts() -> [String; 4] {
    [
        format!("videocrop name={WINDOW_CROP}"),
        "videoconvert".into(),
        "videoscale add-borders=true".into(),
        format!("capsfilter name={WINDOW_SIZE} caps=video/x-raw"),
    ]
}

/// The captured frames, recording or broadcast alike: the source, then a window stream cut out and
/// held at its size, or the first conversion with the halo after it (positions in monitor pixels).
pub(crate) fn capture_parts(source: &str, window: bool, halo: bool, camera_fps: Option<i32>) -> Vec<String> {
    let mut parts = vec![source.to_owned()];
    if window {
        parts.extend(window_parts());
    } else {
        parts.push("videoconvert".into());
    }
    if let Some(fps) = camera_fps {
        parts.push(format!("imagefreeze name={CAMERA_PACER} is-live=true allow-replace=true"));
        parts.push(format!("video/x-raw,framerate={fps}/1"));
        parts.push(format!("overlaycomposition name={CAMERA}"));
    }
    if halo && !window {
        parts.push(format!("overlaycomposition name={HALO}"));
    }
    parts
}

/// `videorate`, the raw-frame `queue`, then the area crop if any.
pub(crate) fn rate_parts(queue: &str, crop: Option<&Crop>) -> Vec<String> {
    let mut parts = vec!["videorate".to_owned(), queue.to_owned()];
    parts.extend(crop.map(Crop::element));
    parts
}

/// A screenshot: one frame of a capture, cut to the window or the area, as PNG.
pub struct Snapshot {
    /// The video source, as for a recording.
    pub source: String,
    /// The area crop (Area source).
    pub crop: Option<Crop>,
    /// A window stream: cut to the window.
    pub window: bool,
    /// The PNG file.
    pub location: String,
}

impl Snapshot {
    /// The line and its file: the capture, the area crop, then `pngenc snapshot=true`, which ends the
    /// line after one frame.
    pub fn launch(&self) -> Launch {
        let mut parts = capture_parts(&self.source, self.window, false, None);
        parts.extend(self.crop.as_ref().map(Crop::element));
        parts.extend(["pngenc snapshot=true".to_owned(), format!("filesink name={FILE_SINK}")]);
        Launch { line: parts.join(" ! "), properties: vec![(FILE_SINK, "location", self.location.clone())] }
    }
}

/// `Castrel-yyyy-MM-dd_hh-mm-ss.<suffix>`; `stamp` is the date part.
pub fn file_name(stamp: &str, suffix: &str) -> String {
    format!("Castrel-{stamp}.{suffix}")
}

impl Recording {
    /// The line and the file to set on its sink.
    pub fn launch(&self) -> Launch {
        Launch { line: self.launch_line(), properties: vec![(FILE_SINK, "location", self.location.clone())] }
    }

    /// The `gst-launch` line (the file is set after parsing, [`Recording::launch`]).
    pub fn launch_line(&self) -> String {
        let mut parts = capture_parts(&self.source, self.window, self.halo, self.camera.then_some(self.fps));
        if self.feed {
            parts.push(format!("tee name={FEED_TEE}"));
        }
        parts.extend(rate_parts(QUEUE, self.crop.as_ref()));
        parts.push(format!("video/x-raw, framerate={}/1", self.fps));
        parts.extend(self.encoder.iter().cloned());

        if let Some(encoder) = self.audio_encoder.as_deref().filter(|_| !self.audio_devices.is_empty()) {
            parts.push(QUEUE.into());
            parts.push("mux.".into());
            let source = |id: &str| format!("pipewiresrc target-object={id}");
            match self.audio_devices.as_slice() {
                [one] => {
                    parts.extend([source(one), "audioconvert".into(), "audiorate".into()]);
                    parts.extend(["audio/x-raw, channels=2".into(), QUEUE.into(), encoder.into(), QUEUE.into()]);
                    parts.push("mux.".into());
                }
                many if !self.separated_tracks => {
                    for id in many {
                        parts.extend([source(id), "audioconvert".into(), "audioresample".into(), QUEUE.into()]);
                        parts.push("mix.".into());
                    }
                    parts.extend(["audiomixer name=mix".into(), "audioconvert".into(), "audiorate".into()]);
                    parts.extend([QUEUE.into(), encoder.into(), QUEUE.into(), "mux.".into()]);
                }
                many => {
                    for id in many {
                        parts.extend([source(id), "audio/x-raw,channels=2".into(), "audioconvert".into()]);
                        parts.extend(["audioresample".into(), QUEUE.into(), encoder.into(), "mux.".into()]);
                    }
                }
            }
        }
        parts.push(self.muxer.element());
        parts.push(format!("filesink name={FILE_SINK}"));
        parts.retain(|part| !part.is_empty());
        let line = parts.join(" ! ").replace("mix. !", "mix.").replace("mux. !", "mux.");
        if self.feed { format!("{line} {FEED_TEE}. ! {FEED_BRANCH}") } else { line }
    }
}

#[cfg(test)]
mod tests;
