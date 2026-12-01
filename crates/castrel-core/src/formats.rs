//! Formats with their video and audio codecs.
//!
//! mp4 first (the default), AAC instead of MP3, H.264 / H.265 / AV1 video through the ranked
//! encoders of [`crate::encoders`]. Whether an element exists is asked through `has`, so this stays free of
//! GStreamer.

use crate::encoders::VideoCodec;

/// An audio codec and the encoders that make it, preferred first.
#[derive(Debug, PartialEq, Eq)]
pub struct AudioCodec {
    pub name: &'static str,
    pub encoders: &'static [&'static str],
}

impl AudioCodec {
    /// The first installed encoder.
    pub fn encoder(&self, has: impl Fn(&str) -> bool) -> Option<&'static str> {
        self.encoders.iter().copied().find(|encoder| has(encoder))
    }
}

pub const AAC: AudioCodec = AudioCodec { name: "aac", encoders: &["fdkaacenc", "avenc_aac", "voaacenc", "faac"] };
pub const OPUS: AudioCodec = AudioCodec { name: "opus", encoders: &["opusenc"] };

/// A file format.
#[derive(Debug, PartialEq, Eq)]
pub struct Format {
    pub suffix: &'static str,
    /// The element that must exist for the format to be offered.
    pub muxer: &'static str,
    pub video: &'static [VideoCodec],
    pub audio: &'static [AudioCodec],
}

const VIDEO: &[VideoCodec] = &[VideoCodec::H264, VideoCodec::H265, VideoCodec::Av1];

/// Every format, the default first. No GIF: no sound, huge files, and screen
/// recordings play everywhere as mp4.
pub const FORMATS: &[Format] = &[
    Format { suffix: "mp4", muxer: "mp4mux", video: VIDEO, audio: &[AAC, OPUS] },
    Format { suffix: "mkv", muxer: "matroskamux", video: VIDEO, audio: &[AAC, OPUS] },
];

/// The format selected when nothing else is: mp4.
pub const DEFAULT_FORMAT: &str = "mp4";

/// The format with this suffix.
pub fn find(suffix: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|format| format.suffix == suffix)
}

/// Formats whose muxer exists: the Format combo box.
pub fn available_formats(has: impl Fn(&str) -> bool) -> Vec<&'static Format> {
    FORMATS.iter().filter(|format| has(format.muxer)).collect()
}

/// Audio codecs of `suffix` with an installed encoder: the Audiocodec combo box.
pub fn available_audio_codecs(suffix: &str, has: impl Fn(&str) -> bool) -> Vec<&'static AudioCodec> {
    find(suffix)
        .map(|format| format.audio.iter().filter(|codec| codec.encoder(&has).is_some()).collect())
        .unwrap_or_default()
}

/// Every audio encoder once, in order (the startup log).
pub fn audio_encoders() -> Vec<&'static str> {
    let mut encoders = Vec::new();
    for codec in [&AAC, &OPUS] {
        encoders
            .extend(codec.encoders.iter().copied().filter(|encoder| !encoders.contains(encoder)).collect::<Vec<_>>());
    }
    encoders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mp4_is_the_default_and_comes_first() {
        let suffixes: Vec<_> = FORMATS.iter().map(|format| format.suffix).collect();
        assert_eq!(suffixes, ["mp4", "mkv"]);
        assert_eq!(FORMATS[0].suffix, DEFAULT_FORMAT);
        assert_eq!(find("mkv").map(|format| format.muxer), Some("matroskamux"));
        assert_eq!(find("avi"), None);
        assert_eq!(find("gif"), None);
    }

    #[test]
    fn a_format_without_its_muxer_is_not_offered() {
        let offered: Vec<_> = available_formats(|element| element != "matroskamux").iter().map(|f| f.suffix).collect();
        assert_eq!(offered, ["mp4"]);
    }

    #[test]
    fn aac_comes_first_and_mp3_is_gone() {
        let names = |suffix, has: &dyn Fn(&str) -> bool| -> Vec<&str> {
            available_audio_codecs(suffix, has).iter().map(|codec| codec.name).collect()
        };
        assert_eq!(names("mp4", &|_| true), ["aac", "opus"]);
        assert_eq!(names("mkv", &|element| element != "opusenc"), ["aac"]);
        assert!(names("gif", &|_| true).is_empty());
        assert!(audio_encoders().iter().all(|encoder| !encoder.contains("mp3")));
    }

    #[test]
    fn aac_takes_the_first_installed_encoder() {
        assert_eq!(AAC.encoder(|element| element == "avenc_aac" || element == "faac"), Some("avenc_aac"));
        assert_eq!(AAC.encoder(|_| false), None);
        assert_eq!(audio_encoders(), ["fdkaacenc", "avenc_aac", "voaacenc", "faac", "opusenc"]);
    }
}
