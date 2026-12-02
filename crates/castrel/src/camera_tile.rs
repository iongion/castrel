//! The latest camera tile, shared with the recording and broadcast draw callbacks.

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use castrel_core::area::Rect;
use castrel_core::camera_layout::Placement;
use castrel_core::pipeline::{CAMERA, Crop};
use gst::prelude::*;
use gst_video::VideoFrameExt;
use gtk::{gdk, glib};

use crate::camera::Shape;
use crate::cursor::OVERLAY_FORMAT;

const TILE_LIMIT: i32 = 640;

#[derive(Clone, Default)]
pub struct CameraTile(Arc<Mutex<Frames>>);

#[derive(Default)]
struct Frames {
    shape: Shape,
    frame: Option<Arc<Frame>>,
    ended: bool,
}

pub(crate) struct Frame {
    buffer: gst::Buffer,
    size: (u32, u32),
}

impl CameraTile {
    pub(crate) fn latest(&self) -> Option<Arc<Frame>> {
        self.0.lock().ok()?.frame.clone()
    }

    /// Scale to a bounded working size. The queue keeps tile processing off the camera's other branch.
    pub fn sink(&self) -> Result<gst::Bin> {
        let format = OVERLAY_FORMAT.to_str();
        let bin = gst::parse::bin_from_description(
            &format!(
                "queue leaky=downstream max-size-buffers=1 max-size-bytes=0 max-size-time=0 ! videoconvert ! videoscale \
                 ! video/x-raw,format={format},width=[1,{TILE_LIMIT}],height=[1,{TILE_LIMIT}],pixel-aspect-ratio=1/1 \
                 ! appsink name=tile emit-signals=true sync=false async=false drop=true max-buffers=1 wait-on-eos=false"
            ),
            true,
        )?;
        let sink = bin.by_name("tile").context("camera line has no tile sink")?;
        let tile = self.clone();
        sink.connect_closure(
            "new-sample",
            false,
            glib::closure!(move |sink: gst::Element| -> gst::FlowReturn {
                let Some(sample) = sink.emit_by_name::<Option<gst::Sample>>("pull-sample", &[]) else {
                    return gst::FlowReturn::Eos;
                };
                tile.receive(&sample);
                gst::FlowReturn::Ok
            }),
        );
        Ok(bin)
    }

    fn receive(&self, sample: &gst::Sample) {
        let Ok(state) = self.0.lock() else { return };
        if state.ended {
            return;
        }
        let shape = state.shape;
        drop(state);
        let frame = Frame::from_sample(sample, shape).map(Arc::new);
        if let Ok(mut state) = self.0.lock()
            && !state.ended
            && state.shape == shape
        {
            state.frame = frame;
        }
    }

    pub fn set_shape(&self, shape: Shape) {
        if let Ok(mut state) = self.0.lock()
            && state.shape != shape
        {
            state.frame = None;
            state.shape = shape;
        }
    }

    pub fn end(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.ended = true;
            state.frame = None;
        }
    }

    pub fn stop(&self, pipeline: &gst::Pipeline) {
        self.end();
        let _ = pipeline.set_state(gst::State::Null);
    }

    pub fn overlay(&self, placement: Placement) -> CameraOverlay {
        CameraOverlay { tile: self.clone(), placement }
    }
}

impl Frame {
    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    pub(crate) fn texture(&self) -> Option<gdk::MemoryTexture> {
        let meta = self.buffer.meta::<gst_video::VideoMeta>()?;
        let (width, height) = self.size;
        let stride = usize::try_from(meta.stride()[0]).ok()?;
        let offset = meta.offset()[0];
        let mapped = self.buffer.clone().into_mapped_buffer_readable().ok()?;
        let end = offset.checked_add(stride.checked_mul(height as usize)?)?;
        if end > mapped.len() {
            return None;
        }
        let bytes = glib::Bytes::from_owned(mapped);
        let bytes = glib::Bytes::from_bytes(&bytes, offset..end);
        let format = if cfg!(target_endian = "little") {
            gdk::MemoryFormat::B8g8r8a8Premultiplied
        } else {
            gdk::MemoryFormat::A8r8g8b8Premultiplied
        };
        Some(gdk::MemoryTexture::new(width as i32, height as i32, format, &bytes, stride))
    }

    fn from_sample(sample: &gst::Sample, shape: Shape) -> Option<Self> {
        let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
        let mut buffer = sample.buffer_owned()?;
        let (mut width, mut height) = (info.width(), info.height());
        if shape != Shape::Rectangle {
            let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(&buffer, &info).ok()?;
            let stride = usize::try_from(frame.plane_stride()[0]).ok()?;
            let data = frame.plane_data(0).ok()?;
            let (mut left, mut top) = (0, 0);
            if shape == Shape::Circle {
                let side = width.min(height);
                (left, top) = ((width - side) / 2, (height - side) / 2);
                (width, height) = (side, side);
            }
            let pixels = ellipse(data, stride, (left as usize, top as usize), (width as usize, height as usize))?;
            drop(frame);
            buffer = gst::Buffer::from_mut_slice(pixels);
        }
        if buffer.meta::<gst_video::VideoMeta>().is_none() {
            gst_video::VideoMeta::add(
                buffer.make_mut(),
                gst_video::VideoFrameFlags::empty(),
                OVERLAY_FORMAT,
                width,
                height,
            )
            .ok()?;
        }
        Some(Self { buffer, size: (width, height) })
    }
}

/// Keep the ellipse interior and apply coverage to the one-pixel edges in premultiplied ARGB.
fn ellipse(data: &[u8], stride: usize, (left, top): (usize, usize), (w, h): (usize, usize)) -> Option<Vec<u8>> {
    let mut pixels = vec![0; w * h * 4];
    for (y, row) in pixels.chunks_exact_mut(w * 4).enumerate() {
        let dy = (2 * y + 1) as f64 / h as f64 - 1.0;
        let edge = w as f64 * (1.0 - (1.0 - dy * dy).sqrt()) / 2.0;
        let x = edge as usize;
        let start = 4 * x;
        let end = 4 * (w - x);
        let offset = (top + y) * stride + 4 * left;
        row[start..end].copy_from_slice(data.get(offset + start..offset + end)?);
        let alpha = ((1.0 + x as f64 - edge) * 255.0).round() as u16;
        let last = (end - 4 > start).then_some(end - 4);
        for at in std::iter::once(start).chain(last) {
            for value in &mut row[at..at + 4] {
                *value = (u16::from(*value) * alpha / 255) as u8;
            }
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipse_preserves_center_and_masks_corners_with_stride_and_crop() {
        let mut source = vec![255; 48 * 9];
        let center = 48 * 4 + 4 * 6;
        source[center..center + 4].fill(200);
        let pixels = ellipse(&source, 48, (2, 1), (8, 6)).expect("ellipse is inside the source");
        assert_eq!(&pixels[..4], &[0; 4]);
        assert_eq!(&pixels[(3 * 8 + 4) * 4..(3 * 8 + 5) * 4], &[200; 4]);
        assert!(pixels[4] > 0 && pixels[4] < 255);
    }
}

#[derive(Clone)]
pub struct CameraOverlay {
    tile: CameraTile,
    placement: Placement,
}

type Drawn = (Arc<Frame>, Rect, gst_video::VideoOverlayComposition);

impl CameraOverlay {
    pub fn attach(&self, pipeline: &gst::Element, area: Option<Rect>) -> Result<()> {
        let element = pipeline
            .downcast_ref::<gst::Bin>()
            .and_then(|bin| bin.by_name(CAMERA))
            .context("capture line has no camera overlay")?;
        let overlay = self.clone();
        let last = Mutex::new(None);
        element.connect_closure(
            "draw",
            false,
            glib::closure!(move |_: gst::Element, sample: gst::Sample| -> Option<gst_video::VideoOverlayComposition> {
                let mut last = last.lock().ok()?;
                let composition = overlay.draw(&sample, area, &mut last);
                if composition.is_none() {
                    last.take();
                }
                composition
            }),
        );
        Ok(())
    }

    fn draw(
        &self,
        sample: &gst::Sample,
        area: Option<Rect>,
        last: &mut Option<Drawn>,
    ) -> Option<gst_video::VideoOverlayComposition> {
        let frame = self.tile.latest()?;
        let caps = sample.caps()?.structure(0)?;
        let (width, height) = (caps.get::<i32>("width").ok()?, caps.get::<i32>("height").ok()?);
        let crop = area.map_or_else(Crop::default, |rect| Crop::of_area(rect, width, height));
        let region = Rect::new(crop.left, crop.top, width - crop.left - crop.right, height - crop.top - crop.bottom);
        let rect = self.placement.rect(region, frame.size)?;
        if let Some((previous, placed, composition)) = last
            && Arc::ptr_eq(previous, &frame)
            && *placed == rect
        {
            return Some(composition.clone());
        }
        let rectangle = gst_video::VideoOverlayRectangle::new_raw(
            &frame.buffer,
            rect.x,
            rect.y,
            rect.width as u32,
            rect.height as u32,
            gst_video::VideoOverlayFormatFlags::PREMULTIPLIED_ALPHA,
        );
        let composition = gst_video::VideoOverlayComposition::new([&rectangle]).ok()?;
        *last = Some((frame, rect, composition.clone()));
        Some(composition)
    }
}
