//! Video encoders, hardware first (docs/recording.md).
//!
//! Each codec lists its GStreamer encoders in preference order: NVIDIA NVENC, VA-API, Intel Quick
//! Sync, Vulkan Video, V4L2, then software. The app keeps an encoder only when its element exists
//! and a short test encode with these exact settings succeeds; [`pick`] then takes the first one.
//! The quality value is a quantizer (1 best .. 51 smallest), mapped per encoder.

/// A video codec Castrel records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
}

impl VideoCodec {
    pub const ALL: [VideoCodec; 3] = [VideoCodec::H264, VideoCodec::H265, VideoCodec::Av1];

    /// The name the UI shows.
    pub const fn name(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264",
            VideoCodec::H265 => "H.265",
            VideoCodec::Av1 => "AV1",
        }
    }

    /// The parser between encoder and muxer.
    pub const fn parser(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264parse",
            VideoCodec::H265 => "h265parse",
            VideoCodec::Av1 => "av1parse",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|codec| codec.name() == name)
    }
}

/// Which hardware (or none) an encoder uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    Nvenc,
    VaApi,
    QuickSync,
    Vulkan,
    V4l2,
    Software,
}

impl Api {
    pub const fn label(self) -> &'static str {
        match self {
            Api::Nvenc => "NVIDIA NVENC",
            Api::VaApi => "VA-API",
            Api::QuickSync => "Intel Quick Sync",
            Api::Vulkan => "Vulkan Video",
            Api::V4l2 => "V4L2",
            Api::Software => "software",
        }
    }

    pub const fn hardware(self) -> bool {
        !matches!(self, Api::Software)
    }
}

/// One encoder element.
#[derive(Debug, PartialEq, Eq)]
pub struct VideoEncoder {
    pub element: &'static str,
    pub codec: VideoCodec,
    pub api: Api,
}

const fn enc(element: &'static str, codec: VideoCodec, api: Api) -> VideoEncoder {
    VideoEncoder { element, codec, api }
}

use Api::{Nvenc, QuickSync, Software, V4l2, VaApi, Vulkan};
use VideoCodec::{Av1, H264, H265};

/// Every encoder, best first within each codec.
pub const VIDEO_ENCODERS: &[VideoEncoder] = &[
    enc("nvautogpuh264enc", H264, Nvenc),
    enc("nvcudah264enc", H264, Nvenc),
    enc("nvh264enc", H264, Nvenc),
    enc("vah264enc", H264, VaApi),
    enc("vah264lpenc", H264, VaApi),
    enc("qsvh264enc", H264, QuickSync),
    enc("vulkanh264enc", H264, Vulkan),
    enc("v4l2h264enc", H264, V4l2),
    enc("x264enc", H264, Software),
    enc("openh264enc", H264, Software),
    enc("nvautogpuh265enc", H265, Nvenc),
    enc("nvcudah265enc", H265, Nvenc),
    enc("nvh265enc", H265, Nvenc),
    enc("vah265enc", H265, VaApi),
    enc("vah265lpenc", H265, VaApi),
    enc("qsvh265enc", H265, QuickSync),
    enc("vulkanh265enc", H265, Vulkan),
    enc("v4l2h265enc", H265, V4l2),
    enc("x265enc", H265, Software),
    enc("nvautogpuav1enc", Av1, Nvenc),
    enc("nvcudaav1enc", Av1, Nvenc),
    enc("nvav1enc", Av1, Nvenc),
    enc("vaav1enc", Av1, VaApi),
    enc("vaav1lpenc", Av1, VaApi),
    enc("qsvav1enc", Av1, QuickSync),
    enc("svtav1enc", Av1, Software),
    enc("rav1enc", Av1, Software),
    enc("av1enc", Av1, Software),
];

/// The encoders of `codec`, best first.
pub fn candidates(codec: VideoCodec) -> impl Iterator<Item = &'static VideoEncoder> {
    VIDEO_ENCODERS.iter().filter(move |encoder| encoder.codec == codec)
}

/// The encoder named `element`.
pub fn find(element: &str) -> Option<&'static VideoEncoder> {
    VIDEO_ENCODERS.iter().find(|encoder| encoder.element == element)
}

/// The best encoder of `codec` that `usable` accepts.
pub fn pick(codec: VideoCodec, usable: impl Fn(&VideoEncoder) -> bool) -> Option<&'static VideoEncoder> {
    candidates(codec).find(|encoder| usable(encoder))
}

/// A property and its value as `gst-launch` text.
pub type Property = (&'static str, String);

/// The properties that set an encoder's rate while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveBitrate {
    pub property: &'static str,
    /// The property's unit, in bits per kbit: 1 for kbit/s, 1000 for bit/s.
    pub bits_per_kbit: u64,
    /// A rate buffer in kbit, kept at one second of the rate so a lowered rate does not allow
    /// longer bursts.
    pub buffer: Option<&'static str>,
}

impl LiveBitrate {
    /// The property values for `kbps`.
    pub fn properties(&self, kbps: u32) -> Vec<Property> {
        let mut values = vec![(self.property, (u64::from(kbps) * self.bits_per_kbit).to_string())];
        if let Some(buffer) = self.buffer {
            values.push((buffer, kbps.to_string()));
        }
        values
    }
}

impl VideoEncoder {
    /// Settings for `quality` (quantizer 1..51) at `fps`. Names that differ between plugin
    /// versions are all listed; the app drops the ones the installed element does not have.
    pub fn properties(&self, quality: i32, fps: i32) -> Vec<Property> {
        let q = quality.clamp(1, 51);
        let gop = (fps.max(1) * 2).to_string();
        let qs = q.to_string();
        let p = |name: &'static str, value: &str| (name, value.to_owned());
        let e = self.element;
        if e == "openh264enc" {
            // Fixed quantizer, low complexity, one thread.
            return vec![
                p("qp-min", &qs),
                p("qp-max", &qs),
                p("usage-type", "camera"),
                p("complexity", "low"),
                p("multi-thread", "0"),
                p("slice-mode", "auto"),
            ];
        }
        let qps = || vec![p("qp-i", &qs), p("qp-p", &qs), p("qp-b", &qs)];
        let cqp = || [vec![p("rate-control", "cqp")], qps(), vec![p("gop-size", &gop)]].concat();
        match self.api {
            Nvenc => [vec![p("rc-mode", "constqp"), p("qp-const", &qs)], cqp()].concat(),
            VaApi => {
                vec![p("rate-control", "cqp"), p("qpi", &qs), p("qpp", &qs), p("qpb", &qs), p("key-int-max", &gop)]
            }
            QuickSync => cqp(),
            Vulkan => qps(),
            V4l2 => Vec::new(),
            Software => match e {
                "x264enc" => {
                    vec![p("pass", "qual"), p("quantizer", &qs), p("speed-preset", "veryfast"), p("key-int-max", &gop)]
                }
                "x265enc" => vec![p("qp", &qs), p("speed-preset", "veryfast"), p("key-int-max", &gop)],
                "svtav1enc" => vec![p("preset", "10"), p("crf", &(q * 63 / 51).to_string())],
                "rav1enc" => vec![p("speed-preset", "10"), p("quantizer", &(q * 5).to_string())],
                "av1enc" => vec![p("end-usage", "q"), p("cq-level", &(q * 63 / 51).to_string()), p("cpu-used", "8")],
                _ => Vec::new(),
            },
        }
    }

    /// Settings for live streaming at `kbps` with a keyframe every `gop` frames: constant bitrate
    /// with a one-second buffer, no B-frames, low-latency tuning and a fixed keyframe grid, as OBS
    /// streams (docs/broadcast.md). Names that differ between plugin versions
    /// are all listed; the app drops the ones the installed element does not have. Empty for
    /// codecs other than H.264, which Castrel does not broadcast.
    pub fn streaming_properties(&self, kbps: u32, gop: u32) -> Vec<Property> {
        if self.codec != H264 {
            return Vec::new();
        }
        let (k, g) = (kbps.to_string(), gop.max(1).to_string());
        let p = |name: &'static str, value: &str| (name, value.to_owned());
        match (self.api, self.element) {
            (Software, "x264enc") => vec![
                p("pass", "cbr"),
                p("bitrate", &k),
                p("vbv-buf-capacity", "1000"),
                // Filler data, so the stream holds its rate on a still screen, as OBS's x264 CBR does.
                p("nal-hrd", "cbr"),
                p("tune", "zerolatency"),
                p("speed-preset", "veryfast"),
                p("key-int-max", &g),
                p("bframes", "0"),
                p("option-string", "scenecut=0"),
            ],
            (Software, _) => vec![
                p("rate-control", "bitrate"),
                p("bitrate", &(u64::from(kbps) * 1000).to_string()),
                p("gop-size", &g),
                p("usage-type", "screen"),
                p("complexity", "low"),
            ],
            (Nvenc, _) => vec![
                p("preset", "p4"),
                p("tune", "low-latency"),
                p("rc-mode", "cbr"),
                p("rate-control", "cbr"),
                p("bitrate", &k),
                p("vbv-buffer-size", &k),
                p("gop-size", &g),
                p("bframes", "0"),
                p("b-frames", "0"),
                p("zerolatency", "true"),
                p("zero-latency", "true"),
                p("repeat-sequence-header", "true"),
            ],
            (VaApi, _) => vec![
                p("rate-control", "cbr"),
                p("bitrate", &k),
                p("cpb-size", &k),
                p("key-int-max", &gop.clamp(1, 1024).to_string()),
                p("b-frames", "0"),
            ],
            (QuickSync, _) => vec![
                p("rate-control", "cbr"),
                p("bitrate", &k),
                p("gop-size", &g),
                p("b-frames", "0"),
                p("bframes", "0"),
            ],
            (Vulkan, _) => vec![p("rate-control", "cbr"), p("bitrate", &k), p("idr-period", &g), p("b-frames", "0")],
            (V4l2, _) => vec![p(
                "extra-controls",
                &format!(
                    "\"controls,video_bitrate={},video_bitrate_mode=1,h264_i_frame_period={g}\"",
                    u64::from(kbps) * 1000
                ),
            )],
        }
    }

    /// How a broadcast changes this encoder's rate while it runs (dynamic bitrate); `None` for
    /// codecs that never broadcast, and V4L2, whose rate sits in a control string set once.
    pub fn live_bitrate(&self) -> Option<LiveBitrate> {
        if self.codec != H264 {
            return None;
        }
        let kbps = |buffer| Some(LiveBitrate { property: "bitrate", bits_per_kbit: 1, buffer });
        match (self.api, self.element) {
            // Its VBV is in milliseconds, so it follows the rate by itself.
            (Software, "x264enc") => kbps(None),
            (Software, _) => Some(LiveBitrate { property: "bitrate", bits_per_kbit: 1000, buffer: None }),
            (Nvenc, _) => kbps(Some("vbv-buffer-size")),
            (VaApi, _) => kbps(Some("cpb-size")),
            (QuickSync, _) | (Vulkan, _) => kbps(None),
            (V4l2, _) => None,
        }
    }

    /// `element k=v …`, the encoder alone.
    pub fn element_part(&self, properties: &[Property]) -> String {
        let mut encoder = self.element.to_owned();
        for (name, value) in properties {
            encoder.push_str(&format!(" {name}={value}"));
        }
        encoder
    }

    /// Elements between the frame-rate caps and the encoder: hardware takes NV12 (Vulkan from its
    /// own memory), software I420, openh264 nothing (it converts itself).
    pub fn before(&self) -> &'static [&'static str] {
        match (self.api, self.element) {
            (Software, "openh264enc") => &[],
            (Software, _) => &["videoconvert", "video/x-raw, format=I420"],
            (Vulkan, _) => &["videoconvert", "video/x-raw, format=NV12", "vulkanupload"],
            _ => &["videoconvert", "video/x-raw, format=NV12"],
        }
    }

    /// The pipeline parts for this encoder with `properties`: `before`, then
    /// `element k=v … ! parser` as one part.
    pub fn parts(&self, properties: &[Property]) -> Vec<String> {
        let mut parts: Vec<String> = self.before().iter().map(|part| (*part).to_owned()).collect();
        let mut encoder = self.element_part(properties);
        encoder.push_str(" ! ");
        encoder.push_str(self.codec.parser());
        parts.push(encoder);
        parts
    }

    /// `x264enc (software)`, `nvh264enc (NVIDIA NVENC)`.
    pub fn label(&self) -> String {
        format!("{} ({})", self.element, self.api.label())
    }
}

#[cfg(test)]
mod tests;
