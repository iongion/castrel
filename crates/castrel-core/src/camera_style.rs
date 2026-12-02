//! Cached masks and decoration pixels for a camera tile.

use std::ops::Range;

pub const TILE_LIMIT: u32 = 640;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Rectangle,
    Rounded,
    Circle,
    Ellipse,
}

impl Shape {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "rectangle" => Some(Self::Rectangle),
            "rounded" => Some(Self::Rounded),
            "circle" => Some(Self::Circle),
            "ellipse" => Some(Self::Ellipse),
            _ => None,
        }
    }

    fn distance(self, (half_w, half_h): (f32, f32), (x, y): (f32, f32)) -> f32 {
        match self {
            Self::Rectangle | Self::Rounded => {
                let radius = if self == Self::Rounded { half_w.min(half_h) * 0.28 } else { 0.0 };
                let dx = x.abs() - half_w + radius;
                let dy = y.abs() - half_h + radius;
                dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius
            }
            Self::Circle => x.hypot(y) - half_w,
            Self::Ellipse => {
                // Approximate the signed distance from the ellipse using its implicit gradient.
                let (x, y) = (x / half_w, y / half_h);
                let normal = (x / half_w).hypot(y / half_h);
                let radius = x.hypot(y);
                if normal == 0.0 { -half_w.min(half_h) } else { radius * (radius - 1.0) / normal }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStyle {
    pub shape: Shape,
    pub border: Option<[u8; 3]>,
    pub shadow: bool,
    pub ring: Option<[u8; 3]>,
}

pub struct FrameMask {
    pub source: (u32, u32),
    pub size: (u32, u32),
    pub padding: u32,
    background: Vec<u8>,
    spans: Vec<Range<usize>>,
    fringe: Vec<(usize, usize, u16)>,
}

impl FrameMask {
    /// Build the native-endian, premultiplied ARGB backing and the video coverage once per style and source size.
    pub fn new(style: FrameStyle, source: (u32, u32)) -> Option<Self> {
        let (w, h) = source;
        if !(1..=TILE_LIMIT).contains(&w) || !(1..=TILE_LIMIT).contains(&h) {
            return None;
        }
        let short = w.min(h);
        let size = if style.shape == Shape::Circle { (short, short) } else { source };
        let (width, height) = (size.0 as usize, size.1 as usize);
        let half = (size.0 as f32 * 0.5, size.1 as f32 * 0.5);
        let short = short as f32;
        let border = style.border.map_or(0.0, |_| (short * 0.009).max(1.0).min(short * 0.12));
        let ring = style.ring.map_or(0.0, |_| (short * 0.018).max(1.0).min(short * 0.12));
        let border_rgb = style.border.unwrap_or_default().map(f32::from);
        let ring_rgb = style.ring.unwrap_or_default().map(f32::from);
        let blur = (short * 0.06).max(2.0);
        let shadow_y = blur * 0.35;
        let padding = if style.shadow { (blur + shadow_y + 1.0).ceil() as u32 } else { 0 };
        let pad = padding as usize;
        let stride = 4 * (width + 2 * pad);
        let mut background = vec![0; stride * (height + 2 * pad)];
        let mut spans = vec![0..0; height];
        let mut fringe = Vec::new();

        for (y, row) in background.chunks_exact_mut(stride).enumerate() {
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let point = (x as f32 + 0.5 - pad as f32 - half.0, y as f32 + 0.5 - pad as f32 - half.1);
                let distance = style.shape.distance(half, point);
                let outer = coverage(distance);
                let inner_border = coverage(distance + border);
                let video = coverage(distance + border + ring);
                let shadow = if style.shadow && outer < 1.0 {
                    let distance = style.shape.distance(half, (point.0, point.1 - shadow_y));
                    let t = (1.0 - distance / blur).clamp(0.0, 1.0);
                    0.55 * t * t * (3.0 - 2.0 * t) * (1.0 - outer)
                } else {
                    0.0
                };
                let border_alpha = outer - inner_border;
                let ring_alpha = inner_border - video;
                let mut argb = [byte((border_alpha + ring_alpha + shadow) * 255.0); 4];
                for (i, channel) in argb[1..].iter_mut().enumerate() {
                    *channel = byte(border_rgb[i] * border_alpha + ring_rgb[i] * ring_alpha);
                }
                *pixel = u32::from_be_bytes(argb).to_ne_bytes();

                if video > 0.0
                    && let Some(span) = y.checked_sub(pad).and_then(|row| spans.get_mut(row))
                    && (pad..pad + width).contains(&x)
                {
                    let column = x - pad;
                    if video == 1.0 {
                        if span.start == span.end {
                            span.start = column;
                        }
                        span.end = column + 1;
                    } else {
                        fringe.push(((y - pad) * width + column, y * stride + 4 * x, u16::from(byte(video * 255.0))));
                    }
                }
            }
        }
        Some(Self { source, size, padding, background, spans, fringe })
    }

    /// Crop the source about its centre and copy its opaque spans and antialiased edges over the backing.
    pub fn render(&self, source: &[u8], stride: usize) -> Option<Vec<u8>> {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let pad = self.padding as usize;
        let out_stride = 4 * (width + 2 * pad);
        let left = (self.source.0 as usize - width) / 2 * 4;
        let top = (self.source.1 as usize - height) / 2;
        let mut pixels = self.background.clone();
        for (y, span) in self.spans.iter().enumerate() {
            let input = (top + y).checked_mul(stride)?.checked_add(left)?;
            let output = (y + pad) * out_stride + pad * 4;
            pixels[output + span.start * 4..output + span.end * 4]
                .copy_from_slice(source.get(input + span.start * 4..input + span.end * 4)?);
        }
        for &(src, dst, weight) in &self.fringe {
            let start = (top + src / width).checked_mul(stride)?.checked_add(left + src % width * 4)?;
            for (target, channel) in pixels[dst..dst + 4].iter_mut().zip(source.get(start..start + 4)?) {
                *target = target.saturating_add(((u16::from(*channel) * weight + 127) / 255) as u8);
            }
        }
        Some(pixels)
    }
}

fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn byte(channel: f32) -> u8 {
    channel.round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixels: &[u8], stride: usize, x: usize, y: usize) -> [u8; 4] {
        let start = y * stride + x * 4;
        u32::from_ne_bytes(pixels[start..start + 4].try_into().unwrap()).to_be_bytes()
    }

    #[test]
    fn shapes_preserve_video_and_crop_only_the_circle() {
        let (w, h, stride) = (96, 64, 400);
        let mut source = vec![255; stride * h as usize];
        source[(32 * stride + 48 * 4)..][..4].fill(200);
        for shape in [Shape::Rectangle, Shape::Rounded, Shape::Circle, Shape::Ellipse] {
            let mask = FrameMask::new(FrameStyle { shape, ..FrameStyle::default() }, (w, h)).unwrap();
            let width = if shape == Shape::Circle { h } else { w } as usize;
            assert_eq!(mask.size, (width as u32, h));
            let result = mask.render(&source, stride).unwrap();
            assert_eq!(pixel(&result, width * 4, width / 2, 32), [200; 4]);
            assert_eq!(pixel(&result, width * 4, 0, 0), if shape == Shape::Rectangle { [255; 4] } else { [0; 4] });
        }
    }

    #[test]
    fn border_ring_and_shadow_have_separate_coverage() {
        let style =
            FrameStyle { border: Some([255; 3]), shadow: true, ring: Some([0, 0, 255]), ..FrameStyle::default() };
        let mask = FrameMask::new(style, (200, 200)).unwrap();
        let pad = mask.padding as usize;
        let stride = 4 * (200 + 2 * pad);
        let source = u32::from_be_bytes([255, 0, 255, 0]).to_ne_bytes().repeat(200 * 200);
        let result = mask.render(&source, 800).unwrap();
        assert_eq!(pixel(&result, stride, 0, 0), [0; 4]);
        let [shadow, 0, 0, 0] = pixel(&result, stride, pad + 100, pad + 201) else { panic!("shadow is black") };
        assert!(shadow > 0 && shadow < 255);
        assert_eq!(pixel(&result, stride, pad + 100, pad), [255; 4]);
        assert_eq!(pixel(&result, stride, pad + 100, pad + 3), [255, 0, 0, 255]);
        assert_eq!(pixel(&result, stride, pad + 100, pad + 50), [255, 0, 255, 0]);
    }
}
