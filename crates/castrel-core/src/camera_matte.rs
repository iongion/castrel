//! Resampling and compositing for the camera's foreground matte.

pub type Rgb = [u8; 3];

#[derive(Debug, PartialEq, Eq)]
pub struct Image {
    size: (usize, usize),
    pixels: Vec<Rgb>,
}

impl Image {
    pub fn new(size: (usize, usize), pixels: Vec<Rgb>) -> Option<Self> {
        (size.0 > 0 && size.1 > 0 && size.0.checked_mul(size.1) == Some(pixels.len())).then_some(Self { size, pixels })
    }

    pub fn pixels(&self) -> &[Rgb] {
        &self.pixels
    }

    /// Scale to fill the output, keeping the image centered and its aspect ratio intact.
    pub fn cover(&self, size: (usize, usize)) -> Self {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let factor = (w / size.0 as f32).min(h / size.1 as f32);
        let crop = (factor * size.0 as f32, factor * size.1 as f32);
        resample(self.size.0, Axes::new(self.size, size, crop), |index| self.pixels[index])
    }

    /// Two separable box passes at the inference resolution.
    pub fn blurred(&self, radius: usize) -> Self {
        let (w, h) = self.size;
        let mut rows = vec![[0; 3]; self.pixels.len()];
        for (src, dst) in self.pixels.chunks_exact(w).zip(rows.chunks_exact_mut(w)) {
            blur_line(w, radius, |i| src[i], |i, value| dst[i] = value);
        }
        let mut pixels = vec![[0; 3]; rows.len()];
        for x in 0..w {
            blur_line(h, radius, |y| rows[y * w + x], |y, value| pixels[y * w + x] = value);
        }
        Self { size: self.size, pixels }
    }
}

fn blur_line(length: usize, radius: usize, read: impl Fn(usize) -> Rgb, mut write: impl FnMut(usize, Rgb)) {
    let radius = radius.min(length - 1);
    let count = (2 * radius + 1) as u32;
    let mut sum = read(0).map(|value| u32::from(value) * radius as u32);
    for i in 0..=radius {
        for (total, value) in sum.iter_mut().zip(read(i)) {
            *total += u32::from(value);
        }
    }
    for i in 0..length {
        write(i, sum.map(|value| (value / count) as u8));
        let before = read(i.saturating_sub(radius));
        let after = read((i + radius + 1).min(length - 1));
        for channel in 0..3 {
            sum[channel] = sum[channel] + u32::from(after[channel]) - u32::from(before[channel]);
        }
    }
}

pub struct CameraPixels<'a> {
    data: &'a [u8],
    stride: usize,
    size: (usize, usize),
}

impl<'a> CameraPixels<'a> {
    pub fn new(data: &'a [u8], stride: usize, size: (usize, usize)) -> Option<Self> {
        let row = size.0.checked_mul(4)?;
        let end = size.1.checked_sub(1)?.checked_mul(stride)?.checked_add(row)?;
        (row > 0 && row <= stride && end <= data.len()).then_some(Self { data, stride, size })
    }

    fn rgb(&self, x: usize, y: usize) -> Rgb {
        let start = y * self.stride + x * 4;
        let [_, r, g, b] = u32::from_ne_bytes(self.data[start..start + 4].try_into().unwrap()).to_be_bytes();
        [r, g, b]
    }

    pub fn downsample(&self, size: (usize, usize)) -> Image {
        let width = self.size.0;
        resample(width, Axes::stretch(self.size, size), |index| self.rgb(index % width, index / width))
    }

    /// Upscale the confidence map with camera luma guidance. Output is tightly packed premultiplied native ARGB.
    pub fn composite(&self, guide: &Image, mask: &[f32], fill: Fill<'_>) -> Option<Vec<u8>> {
        if mask.len() != guide.pixels.len() {
            return None;
        }
        let axes = Axes::stretch(guide.size, self.size);
        let guide_luma: Vec<f32> = guide.pixels.iter().copied().map(luma).collect();
        let background = match fill {
            Fill::Image(image) => Some(Axes::stretch(image.size, self.size)),
            _ => None,
        };
        let mut result = Vec::with_capacity(self.size.0 * self.size.1 * 4);
        for (y, &map_y) in axes.y.iter().enumerate() {
            for (x, &map_x) in axes.x.iter().enumerate() {
                let source = self.rgb(x, y);
                let points = quad(map_x, map_y, guide.size.0);
                let alpha = guided_alpha(points, &guide_luma, mask, luma(source));
                let (opacity, rgb) = match fill {
                    Fill::Transparent => (alpha, source.map(|channel| (f32::from(channel) * alpha).round() as u8)),
                    _ if alpha >= 1.0 => (1.0, source),
                    Fill::Color(color) => (1.0, mix(source, color, alpha)),
                    Fill::Image(image) => {
                        let axes = background.as_ref()?;
                        let color = blend_rgb(quad(axes.x[x], axes.y[y], image.size.0), |index| image.pixels[index]);
                        (1.0, mix(source, color, alpha))
                    }
                };
                let rgba = [(opacity * 255.0).round() as u8, rgb[0], rgb[1], rgb[2]];
                result.extend_from_slice(&u32::from_be_bytes(rgba).to_ne_bytes());
            }
        }
        Some(result)
    }
}

#[derive(Clone, Copy)]
pub enum Fill<'a> {
    Transparent,
    Color(Rgb),
    Image(&'a Image),
}

/// Smooth the confidence over time, keeping more weight on the newest frame.
pub fn smooth_mask(current: &[f32], previous: &mut Vec<f32>) {
    if previous.len() != current.len() {
        previous.clear();
        previous.extend_from_slice(current);
    } else {
        for (previous, &current) in previous.iter_mut().zip(current) {
            *previous = *previous * 0.26 + current * 0.74;
        }
    }
}

fn guided_alpha(points: [(usize, f32); 4], guide: &[f32], mask: &[f32], luma: f32) -> f32 {
    let (mut value, mut total) = (0.0, 0.0);
    for (index, space) in points {
        let difference = (luma - guide[index]) * 0.055;
        let weight = space / (1.0 + difference * difference);
        total += weight;
        value += weight * mask[index];
    }
    let alpha = ((value / total - 0.32) / 0.44).clamp(0.0, 1.0);
    alpha * alpha * (3.0 - 2.0 * alpha)
}

fn luma([r, g, b]: Rgb) -> f32 {
    f32::from(r) * 0.2126 + f32::from(g) * 0.7152 + f32::from(b) * 0.0722
}

fn mix(source: Rgb, background: Rgb, weight: f32) -> Rgb {
    std::array::from_fn(|c| (f32::from(source[c]) * weight + f32::from(background[c]) * (1.0 - weight)).round() as u8)
}

#[derive(Clone, Copy)]
struct Axis {
    low: usize,
    high: usize,
    t: f32,
}

struct Axes {
    x: Vec<Axis>,
    y: Vec<Axis>,
}

impl Axes {
    fn stretch(source: (usize, usize), size: (usize, usize)) -> Self {
        Self::new(source, size, (source.0 as f32, source.1 as f32))
    }

    fn new((w, h): (usize, usize), (out_w, out_h): (usize, usize), (crop_w, crop_h): (f32, f32)) -> Self {
        let samples = |source: usize, size: usize, crop: f32| {
            let start = (source as f32 - crop) * 0.5;
            (0..size)
                .map(|i| {
                    let pos = (start + (i as f32 + 0.5) * crop / size as f32 - 0.5).clamp(0.0, (source - 1) as f32);
                    let low = pos as usize;
                    Axis { low, high: (low + 1).min(source - 1), t: pos - low as f32 }
                })
                .collect()
        };
        Self { x: samples(w, out_w, crop_w), y: samples(h, out_h, crop_h) }
    }
}

fn quad(x: Axis, y: Axis, width: usize) -> [(usize, f32); 4] {
    [
        (y.low * width + x.low, (1.0 - x.t) * (1.0 - y.t)),
        (y.low * width + x.high, x.t * (1.0 - y.t)),
        (y.high * width + x.low, (1.0 - x.t) * y.t),
        (y.high * width + x.high, x.t * y.t),
    ]
}

fn blend_rgb(points: [(usize, f32); 4], color: impl Fn(usize) -> Rgb) -> Rgb {
    let mut rgb = [0.0; 3];
    for (index, weight) in points {
        for (result, channel) in rgb.iter_mut().zip(color(index)) {
            *result += weight * f32::from(channel);
        }
    }
    rgb.map(|channel| channel.round() as u8)
}

fn resample(width: usize, axes: Axes, color: impl Fn(usize) -> Rgb) -> Image {
    let size = (axes.x.len(), axes.y.len());
    let mut pixels = Vec::with_capacity(size.0 * size.1);
    for y in axes.y {
        for &x in &axes.x {
            pixels.push(blend_rgb(quad(x, y, width), &color));
        }
    }
    Image { size, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutout_preserves_foreground_and_premultiplies_alpha() {
        let source = [255, 100, 50, 20];
        let bytes = u32::from_be_bytes(source).to_ne_bytes().repeat(3);
        let camera = CameraPixels::new(&bytes, 12, (3, 1)).unwrap();
        let input = camera.downsample((3, 1));
        let raw = camera.composite(&input, &[0.0, 0.54, 1.0], Fill::Transparent).unwrap();
        let pixels: Vec<_> = raw.as_chunks::<4>().0.iter().map(|p| u32::from_ne_bytes(*p).to_be_bytes()).collect();
        assert_eq!(pixels, [[0; 4], [128, 50, 25, 10], source]);
    }

    #[test]
    fn guidance_preserves_a_contrasting_edge() {
        let points = [(0, 0.5), (1, 0.5), (0, 0.0), (1, 0.0)];
        assert!(guided_alpha(points, &[0.0, 220.0], &[1.0, 0.0], 0.0) > 0.99);
        assert!(guided_alpha(points, &[0.0, 220.0], &[1.0, 0.0], 220.0) < 0.01);
    }

    #[test]
    fn image_cover_crops_the_center_and_blur_softens_a_line() {
        let image = Image::new((4, 1), vec![[0; 3], [60; 3], [180; 3], [255; 3]]).unwrap();
        assert_eq!(image.cover((2, 1)).pixels(), &[[60; 3], [180; 3]]);
        assert_eq!(image.blurred(1).pixels(), &[[20; 3], [80; 3], [165; 3], [230; 3]]);
    }
}
