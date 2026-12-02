//! CPU inference for the bundled MediaPipe landscape model.

use std::io::Cursor;
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, ensure};
use castrel_core::camera_matte::{CameraPixels, Fill, Image, Rgb, smooth_mask};
use gtk::{gdk_pixbuf::Pixbuf, gio, glib, prelude::FileExt};
use tract_onnx::prelude::*;

const MODEL: &[u8] = include_bytes!("../../../data/models/selfie-segmentation-landscape.onnx");
const WIDTH: usize = 256;
const HEIGHT: usize = 144;
const AREA: usize = WIDTH * HEIGHT;
const SIZE: (usize, usize) = (WIDTH, HEIGHT);
const IMAGE_LIMIT: i32 = 1280;
static PLAN: OnceLock<Result<Arc<TypedRunnableModel>, String>> = OnceLock::new();

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Background {
    #[default]
    Off,
    Blur,
    Color(Rgb),
    Image(Option<Arc<Image>>),
    Cutout,
}

#[derive(Default)]
pub(crate) struct Matte {
    input: Vec<f32>,
    mask: Vec<f32>,
    size: (usize, usize),
    still: Option<(Arc<Image>, Image)>,
}

impl Matte {
    pub(crate) fn render(
        &mut self,
        data: &[u8],
        stride: usize,
        size: (usize, usize),
        background: &Background,
    ) -> Result<Vec<u8>> {
        let camera = CameraPixels::new(data, stride, size).context("Invalid camera pixels")?;
        if self.size != size {
            self.mask.clear();
            self.still = None;
            self.size = size;
        }
        let guide = camera.downsample(SIZE);
        self.input.resize(AREA * 3, 0.0);
        for (index, &[r, g, b]) in guide.pixels().iter().enumerate() {
            self.input[index] = f32::from(r) / 255.0;
            self.input[index + AREA] = f32::from(g) / 255.0;
            self.input[index + 2 * AREA] = f32::from(b) / 255.0;
        }
        let output = model()?.run(tvec!(Tensor::from_shape(&[1, 3, HEIGHT, WIDTH], &self.input)?.into()))?;
        let output = output.first().context("Missing segmentation mask")?.to_plain_array_view::<f32>()?;
        ensure!(output.shape() == [1, 1, HEIGHT, WIDTH], "Unexpected segmentation mask dimensions");
        smooth_mask(output.as_slice().context("Segmentation mask is not contiguous")?, &mut self.mask);

        let blurred;
        let fill = match background {
            Background::Off | Background::Image(None) => anyhow::bail!("Background is unavailable"),
            Background::Blur => {
                blurred = guide.blurred(12);
                Fill::Image(&blurred)
            }
            Background::Color(rgb) => Fill::Color(*rgb),
            Background::Image(Some(image)) => {
                if self.still.as_ref().is_none_or(|(last, _)| !Arc::ptr_eq(last, image)) {
                    self.still = Some((image.clone(), image.cover(size)));
                }
                Fill::Image(&self.still.as_ref().context("Missing background image")?.1)
            }
            Background::Cutout => Fill::Transparent,
        };
        camera.composite(&guide, &self.mask, fill).context("Can not composite the background")
    }

    pub(crate) fn reset(&mut self) {
        self.mask.clear();
        self.still = None;
    }
}

fn model() -> Result<&'static Arc<TypedRunnableModel>> {
    let plan = PLAN.get_or_init(|| build_model().map_err(|error| format!("{error:#}")));
    plan.as_ref().map_err(|error| anyhow::anyhow!("{error}"))
}

fn build_model() -> Result<Arc<TypedRunnableModel>> {
    let graph = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .with_ignore_value_info(true)
        .model_for_read(&mut Cursor::new(MODEL))
        .context("Load MediaPipe Selfie Segmentation")?
        .with_input_fact(0, InferenceFact::dt_shape(f32::datum_type(), tvec!(1, 3, HEIGHT, WIDTH)))?
        .into_optimized()?;
    graph.into_runnable_with_options(&RunOptions::default()).context("Prepare MediaPipe Selfie Segmentation")
}

pub async fn read_image(file: &gio::File) -> Result<Arc<Image>> {
    let stream = file.read_future(glib::Priority::DEFAULT).await?;
    let pixbuf = Pixbuf::from_stream_at_scale_future(&stream, IMAGE_LIMIT, IMAGE_LIMIT, true).await?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (width, height) = (usize::try_from(pixbuf.width())?, usize::try_from(pixbuf.height())?);
    let stride = usize::try_from(pixbuf.rowstride())?;
    let channels = usize::try_from(pixbuf.n_channels())?;
    ensure!(matches!(channels, 3 | 4), "Unsupported background image channels");
    let bytes = pixbuf.read_pixel_bytes();
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = bytes.get(y * stride..y * stride + width * channels).context("Truncated background image")?;
        pixels.extend(row.chunks_exact(channels).map(|p| {
            let weight = u16::from(p.get(3).copied().unwrap_or(255));
            [p[0], p[1], p[2]].map(|value| ((u16::from(value) * weight + 38 * (255 - weight) + 127) / 255) as u8)
        }));
    }
    Image::new((width, height), pixels).map(Arc::new).context("Invalid background image dimensions")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_model_runs_with_the_expected_pixel_and_mask_layout() {
        let black = u32::from_be_bytes([255, 0, 0, 0]).to_ne_bytes().repeat(32 * 24);
        let effect = Background::Color([210, 0, 130]);
        let frame = Matte::default().render(&black, 32 * 4, (32, 24), &effect).unwrap();
        let center = (12 * 32 + 16) * 4;
        assert_eq!(frame[center..center + 4], u32::from_be_bytes([255, 210, 0, 130]).to_ne_bytes());
    }
}
