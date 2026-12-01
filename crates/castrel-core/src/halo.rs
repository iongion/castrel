//! The cursor halo's look (`docs/pointer-halo.md`): a ring, a translucent
//! disc with a clear hole where the pointer's tip sits, drawn once per recording and moved to the
//! pointer frame by frame.

/// Diameter and hole in logical pixels, and opacity.
pub const DIAMETER: f64 = 70.0;
pub const HOLE: f64 = 20.0;
pub const OPACITY: f64 = 0.6;

/// The Halo Colour choices, in the row's order; the last is the desktop's accent colour.
pub const COLOURS: [&str; 4] = ["Yellow", "Red", "Blue", "Accent Colour"];
/// GNOME palette Yellow 2, Red 3, Blue 3.
pub const FIXED_RGB: [[u8; 3]; 3] = [[0xf6, 0xd3, 0x2d], [0xe0, 0x1b, 0x24], [0x35, 0x84, 0xe4]];

/// A square of premultiplied pixels in GStreamer's overlay format, ARGB in native order (BGRA bytes on
/// little-endian machines): the ring for a monitor at `scale`, in colour `rgb`. Returns the side length and the pixels.
pub fn ring(scale: f64, rgb: [u8; 3]) -> (u32, Vec<u8>) {
    let side = (DIAMETER * scale).round().max(2.0) as u32;
    let outer = f64::from(side) / 2.0;
    let inner = HOLE * scale / 2.0;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let dx = f64::from(x) + 0.5 - outer;
            let dy = f64::from(y) + 0.5 - outer;
            let distance = (dx * dx + dy * dy).sqrt();
            // One pixel of anti-aliasing on both edges.
            let coverage = (outer - distance + 0.5).clamp(0.0, 1.0) * (distance - inner + 0.5).clamp(0.0, 1.0);
            let alpha = OPACITY * coverage;
            let channel = |value: u8| (f64::from(value) * alpha).round() as u8;
            let argb = [(255.0 * alpha).round() as u8, channel(rgb[0]), channel(rgb[1]), channel(rgb[2])];
            pixels.extend(u32::from_be_bytes(argb).to_ne_bytes());
        }
    }
    (side, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixels: &[u8], side: u32, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * side + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn the_ring_is_clear_in_the_hole_and_outside_and_tinted_between() {
        let (side, pixels) = ring(1.0, FIXED_RGB[1]);
        assert_eq!(side, 70);
        assert_eq!(pixels.len(), 70 * 70 * 4);
        assert_eq!(pixel(&pixels, side, 35, 35), [0, 0, 0, 0], "the hole");
        assert_eq!(pixel(&pixels, side, 0, 0), [0, 0, 0, 0], "the corner");
        let [b, g, r, a] = pixel(&pixels, side, 35, 10);
        assert_eq!(a, 153, "60 % opacity on the ring");
        assert_eq!([b, g, r], [22, 16, 134], "premultiplied red");
    }

    #[test]
    fn the_ring_follows_the_monitor_scale() {
        assert_eq!(ring(2.0, FIXED_RGB[0]).0, 140);
        assert_eq!(ring(1.25, FIXED_RGB[0]).0, 88);
    }
}
