//! The latest camera tile, shared with the recording and broadcast draw callbacks.

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use castrel_core::area::Rect;
use castrel_core::camera_layout::Placement;
use castrel_core::camera_style::{FrameMask, FrameStyle, TILE_LIMIT};
use castrel_core::pipeline::{CAMERA, Crop};
use gst::prelude::*;
use gst_video::VideoFrameExt;
use gtk::{gdk, glib};

use crate::cursor::OVERLAY_FORMAT;
use crate::matte::{Background, Matte};

pub(crate) const TILE_STATUS: &str = "castrel-camera-tile-status";

#[derive(Clone, Default)]
pub struct CameraTile(Arc<Mutex<Frames>>);

#[derive(Default)]
struct Frames {
    style: FrameStyle,
    background: Background,
    mask: Option<Arc<FrameMask>>,
    frame: Option<Arc<Frame>>,
    error: String,
    ended: bool,
}

pub(crate) struct Frame {
    buffer: gst::Buffer,
    size: (u32, u32),
    padding: u32,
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
        let matte = Mutex::new(Matte::default());
        sink.connect_closure(
            "new-sample",
            false,
            glib::closure!(move |sink: gst::Element| -> gst::FlowReturn {
                let Some(sample) = sink.emit_by_name::<Option<gst::Sample>>("pull-sample", &[]) else {
                    return gst::FlowReturn::Eos;
                };
                if let Ok(mut matte) = matte.lock()
                    && let Some(error) = tile.receive(&sample, &mut matte)
                {
                    let status = gst::Structure::builder(TILE_STATUS).field("error", error).build();
                    let _ = sink.post_message(gst::message::Application::builder(status).build());
                }
                gst::FlowReturn::Ok
            }),
        );
        Ok(bin)
    }

    fn receive(&self, sample: &gst::Sample, matte: &mut Matte) -> Option<String> {
        let state = self.0.lock().ok()?;
        if state.ended {
            return None;
        }
        let style = state.style;
        let background = state.background.clone();
        let mut mask = state.mask.clone();
        drop(state);
        if background == Background::Off {
            matte.reset();
        }
        let rendered = if matches!(background, Background::Image(None)) {
            Ok(None)
        } else {
            Frame::from_sample(sample, style, &background, &mut mask, matte).map(Some)
        };
        let mut state = self.0.lock().ok()?;
        if state.ended || state.style != style || state.background != background {
            return None;
        }
        state.mask = mask;
        let (frame, error) = match rendered {
            Ok(frame) => (frame.map(Arc::new), String::new()),
            Err(error) => (None, format!("{error:#}")),
        };
        state.frame = frame;
        if state.error == error {
            return None;
        }
        state.error.clone_from(&error);
        Some(error)
    }

    pub fn set_style(&self, style: FrameStyle) {
        if let Ok(mut state) = self.0.lock()
            && state.style != style
        {
            state.frame = None;
            state.mask = None;
            state.style = style;
        }
    }

    pub fn set_background(&self, background: Background) -> bool {
        if let Ok(mut state) = self.0.lock()
            && state.background != background
        {
            state.frame = None;
            state.background = background;
            return true;
        }
        false
    }

    pub fn end(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.ended = true;
            state.frame = None;
            state.mask = None;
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
    pub(crate) fn same(previous: Option<&Arc<Self>>, next: Option<&Arc<Self>>) -> bool {
        match (previous, next) {
            (Some(previous), Some(next)) => Arc::ptr_eq(previous, next),
            (None, None) => true,
            _ => false,
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    pub(crate) fn render_rect(&self, rect: Rect) -> Rect {
        let scale = |length, source| {
            ((i64::from(length) * i64::from(self.padding) + i64::from(source) / 2) / i64::from(source)) as i32
        };
        let x = scale(rect.width, self.size.0);
        let y = scale(rect.height, self.size.1);
        Rect::new(rect.x - x, rect.y - y, rect.width + 2 * x, rect.height + 2 * y)
    }

    pub(crate) fn texture(&self) -> Option<gdk::MemoryTexture> {
        let meta = self.buffer.meta::<gst_video::VideoMeta>()?;
        let (width, height) = (meta.width(), meta.height());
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

    fn from_sample(
        sample: &gst::Sample,
        style: FrameStyle,
        background: &Background,
        mask: &mut Option<Arc<FrameMask>>,
        matte: &mut Matte,
    ) -> Result<Self> {
        let info = gst_video::VideoInfo::from_caps(sample.caps().context("Camera frame has no caps")?)?;
        let mut buffer = sample.buffer_owned().context("Camera sample has no video")?;
        let source = (info.width(), info.height());
        let styled = style != FrameStyle::default();
        let filtered = *background != Background::Off;
        let (mut size, mut padding) = (source, 0);
        if styled || filtered {
            let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(&buffer, &info)?;
            let stride = usize::try_from(frame.plane_stride()[0])?;
            let raw = frame.plane_data(0)?;
            let source_size = (source.0 as usize, source.1 as usize);
            let filtered = filtered.then(|| matte.render(raw, stride, source_size, background)).transpose()?;
            let pixels = if styled {
                let (data, stride) = filtered.as_deref().map_or((raw, stride), |data| (data, source_size.0 * 4));
                let mask = Self::mask(mask, style, source)?;
                (size, padding) = (mask.size, mask.padding);
                mask.render(data, stride).context("Can not apply the camera frame style")?
            } else {
                filtered.context("Missing filtered camera pixels")?
            };
            drop(frame);
            buffer = gst::Buffer::from_mut_slice(pixels);
        }
        if buffer.meta::<gst_video::VideoMeta>().is_none() {
            gst_video::VideoMeta::add(
                buffer.make_mut(),
                gst_video::VideoFrameFlags::empty(),
                OVERLAY_FORMAT,
                size.0 + 2 * padding,
                size.1 + 2 * padding,
            )?;
        }
        Ok(Self { buffer, size, padding })
    }

    fn mask(mask: &mut Option<Arc<FrameMask>>, style: FrameStyle, size: (u32, u32)) -> Result<&FrameMask> {
        if mask.as_ref().is_none_or(|mask| mask.source != size) {
            *mask = FrameMask::new(style, size).map(Arc::new);
        }
        mask.as_deref().context("Invalid camera frame dimensions")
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
        let rect = frame.render_rect(self.placement.rect(region, frame.size)?);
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
