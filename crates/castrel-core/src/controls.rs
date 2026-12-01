//! Ranges, defaults and value texts of the main window's controls.

/// A slider's range and the value its reset button restores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliderRange {
    pub min: i32,
    pub max: i32,
    pub default: i32,
}

/// Screencast countdown, seconds.
pub const COUNTDOWN: SliderRange = SliderRange { min: 0, max: 30, default: 0 };
/// Frames per second.
pub const FRAMES: SliderRange = SliderRange { min: 10, max: 60, default: 25 };
/// H.264 (openh264) quantizer; 0 gives wrong colours.
pub const OPENH264_QUALITY: SliderRange = SliderRange { min: 1, max: 51, default: 23 };
/// Misc: second wait before recording.
pub const SECOND_WAIT_BEFORE_RECORDING: SliderRange = SliderRange { min: 0, max: 3, default: 1 };
/// Snapshot: wait before the shot, in tenths of a second.
pub const SNAPSHOT_WAIT: SliderRange = SliderRange { min: 0, max: 30, default: 4 };
/// Snapshot image format selected by default and by its reset button.
pub const SNAPSHOT_FORMAT: &str = "png";

/// Elapsed recording time as `hh:mm:ss`.
pub fn record_time(millis: u64) -> String {
    let seconds = millis / 1000;
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_sit_inside_their_ranges() {
        for range in [COUNTDOWN, FRAMES, OPENH264_QUALITY, SECOND_WAIT_BEFORE_RECORDING, SNAPSHOT_WAIT] {
            assert!(range.min <= range.default && range.default <= range.max, "{range:?}");
        }
    }

    #[test]
    fn record_time_is_hours_minutes_seconds() {
        assert_eq!(record_time(0), "00:00:00");
        assert_eq!(record_time(999), "00:00:00");
        assert_eq!(record_time(61_000), "00:01:01");
        assert_eq!(record_time(3_723_000), "01:02:03");
    }
}
