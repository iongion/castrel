//! A camera's pixel formats and resolutions, as its two combo boxes list them.
//!
//! Both lists keep the device's order and list each entry once.

/// One mode a camera offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    /// Pixel format name, upper case (`YUY2`, `JPEG`).
    pub format: String,
    pub width: i32,
    pub height: i32,
}

/// Each pixel format once, in the device's order.
pub fn formats(modes: &[Mode]) -> Vec<&str> {
    let mut formats: Vec<&str> = Vec::new();
    for mode in modes {
        if !formats.contains(&mode.format.as_str()) {
            formats.push(&mode.format);
        }
    }
    formats
}

/// Each resolution of `format` once, in the device's order.
pub fn resolutions(modes: &[Mode], format: &str) -> Vec<(i32, i32)> {
    let mut sizes = Vec::new();
    for mode in modes.iter().filter(|mode| mode.format == format) {
        if !sizes.contains(&(mode.width, mode.height)) {
            sizes.push((mode.width, mode.height));
        }
    }
    sizes
}

/// The resolution combo's text: `1920 x 1080 YUY2`.
pub fn resolution_text(width: i32, height: i32, format: &str) -> String {
    format!("{width} x {height} {format}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(format: &str, width: i32, height: i32) -> Mode {
        Mode { format: format.to_owned(), width, height }
    }

    #[test]
    fn formats_and_resolutions_keep_device_order_without_repeats() {
        let modes = [
            mode("JPEG", 1920, 1080),
            mode("YUY2", 640, 480),
            mode("JPEG", 1280, 720),
            mode("JPEG", 1920, 1080),
            mode("YUY2", 1920, 1080),
        ];
        assert_eq!(formats(&modes), ["JPEG", "YUY2"]);
        assert_eq!(resolutions(&modes, "JPEG"), [(1920, 1080), (1280, 720)]);
        assert_eq!(resolutions(&modes, "YUY2"), [(640, 480), (1920, 1080)]);
        assert!(resolutions(&modes, "NV12").is_empty());
    }

    #[test]
    fn resolution_text_matches_the_qt_combo() {
        assert_eq!(resolution_text(1280, 720, "JPEG"), "1280 x 720 JPEG");
    }
}
