//! Camera devices and the live preview window.
//!
//! GStreamer does both listing (DeviceMonitor) and preview (`gtk4paintablesink`, packaged as `gstreamer1.0-gtk4`).

use std::cell::{Cell, RefCell};

use anyhow::{Context, Result};
use castrel_core::camera_modes::Mode;
use castrel_core::camera_style::FrameStyle;
pub use castrel_core::camera_style::Shape;
use gst::prelude::*;
use gtk::prelude::{GtkWindowExt, IsA, WidgetExt, WidgetExtManual};
use gtk::{gdk, glib};

use crate::camera_tile::{CameraTile, Frame, TILE_STATUS};
use crate::matte::Background;

/// A video source GStreamer can open.
pub struct CameraDevice {
    pub name: String,
    /// The source element it opens through, e.g. `v4l2src` or `pipewiresrc`.
    pub source: String,
    /// Device path or node, for the tooltip.
    pub id: String,
    device: gst::Device,
}

impl CameraDevice {
    /// The name and the way it opens ("Brio 500 · PipeWire"): one camera shows up once per way.
    pub fn label(&self) -> String {
        let way = match self.source.as_str() {
            "pipewiresrc" => "PipeWire",
            "v4l2src" => "V4L2",
            "libcamerasrc" => "libcamera",
            other => other,
        };
        if way.is_empty() { self.name.clone() } else { format!("{} · {way}", self.name) }
    }

    /// The fixed-size modes the device's caps list, in its order. GPU buffer modes (PipeWire's
    /// `memory:DMABuf`, format `DMA_DRM`) are left out: the preview converts in system memory.
    pub fn modes(&self) -> Vec<Mode> {
        let Some(caps) = self.device.caps() else { return Vec::new() };
        caps.iter_with_features()
            .filter(|(_, features)| !features.contains("memory:DMABuf"))
            .filter_map(|(structure, _)| {
                let format = match structure.name().as_str() {
                    "image/jpeg" => "JPEG".to_owned(),
                    "video/x-raw" => structure.get::<&str>("format").ok()?.to_uppercase(),
                    _ => return None,
                };
                let width = structure.get::<i32>("width").ok()?;
                let height = structure.get::<i32>("height").ok()?;
                Some(Mode { format, width, height })
            })
            .collect()
    }
}

fn property(device: &gst::Device, keys: &[&str]) -> Option<String> {
    let properties = device.properties()?;
    keys.iter().find_map(|key| properties.get::<String>(*key).ok())
}

/// Every video source the device monitor reports, without opening any of them.
pub fn list_cameras() -> Vec<CameraDevice> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let devices = monitor.devices();
    monitor.stop();
    devices
        .into_iter()
        .map(|device| {
            let source = device
                .create_element(None)
                .ok()
                .and_then(|element| element.factory())
                .map(|factory| factory.name().to_string())
                .unwrap_or_default();
            let name = device.display_name().to_string();
            let id =
                property(&device, &["api.v4l2.path", "device.path", "object.path"]).unwrap_or_else(|| name.clone());
            CameraDevice { name, source, id, device }
        })
        .collect()
}

/// The frameless presenter mirror and its shared camera tile.
pub struct VideoWindow {
    pub window: gtk::Window,
    pub paintable: gdk::Paintable,
    pub tile: CameraTile,
    picture: gtk::Picture,
    filtered: gtk::Picture,
    preview: gtk::Stack,
    preview_tick: Cell<Option<gtk::TickCallbackId>>,
    frame: gtk::AspectFrame,
    flip: Option<gst::Element>,
    zoom: Option<gst::Element>,
    pipeline: gst::Pipeline,
    _bus_watch: gst::bus::BusWatchGuard,
}

impl VideoWindow {
    /// Open one camera for both the presenter mirror and the composited tile.
    /// The caller decides when the window is visible.
    pub fn open(
        title: &str,
        source: gst::Element,
        mode: Option<&Mode>,
        on_message: impl Fn(VideoEvent) + 'static,
    ) -> Result<Self> {
        let mut chain = vec![source];
        if let Some(mode) = mode {
            let caps = if mode.format == "JPEG" {
                gst::Caps::builder("image/jpeg").field("width", mode.width).field("height", mode.height).build()
            } else {
                gst::Caps::builder("video/x-raw")
                    .field("format", mode.format.as_str())
                    .field("width", mode.width)
                    .field("height", mode.height)
                    .build()
            };
            chain.push(gst::ElementFactory::make("capsfilter").property("caps", caps).build()?);
            if mode.format == "JPEG" {
                chain.push(gst::ElementFactory::make("jpegdec").build().context("jpegdec")?);
            }
        }
        chain.push(gst::ElementFactory::make("videoconvert").build().context("videoconvert")?);
        let zoom = gst::ElementFactory::make("videocrop").build().ok();
        if let Some(zoom) = &zoom {
            chain.push(zoom.clone());
        }
        let flip = gst::ElementFactory::make("videoflip").build().ok();
        if let Some(flip) = &flip {
            chain.push(flip.clone());
        }
        let tee = gst::ElementFactory::make("tee").build()?;
        chain.push(tee.clone());
        let sink = gst::ElementFactory::make("gtk4paintablesink")
            .property("async", false)
            .build()
            .context("gtk4paintablesink missing: install gstreamer1.0-gtk4")?;
        let preview = gst::ElementFactory::make("queue").property_from_str("leaky", "downstream").build()?;
        preview.set_property("max-size-buffers", 1u32);
        let tile = CameraTile::default();
        let tile_sink = tile.sink()?;
        let paintable = sink.property::<gdk::Paintable>("paintable");
        let pipeline = gst::Pipeline::new();
        pipeline.add_many(&chain)?;
        gst::Element::link_many(&chain)?;
        pipeline.add_many([&preview, &sink, tile_sink.upcast_ref()])?;
        gst::Element::link_many([&tee, &preview, &sink])?;
        tee.link(&tile_sink)?;

        let picture = gtk::Picture::for_paintable(&paintable);
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_overflow(gtk::Overflow::Hidden);
        let filtered = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        let preview = gtk::Stack::new();
        preview.add_child(&picture);
        preview.add_child(&filtered);
        preview.set_visible_child(&picture);
        let ratio = mode.map_or(16.0 / 9.0, |mode| mode.width as f32 / mode.height.max(1) as f32);
        let frame = gtk::AspectFrame::new(0.5, 0.5, ratio, false);
        frame.set_child(Some(&crate::camera_resize::contents(&preview, &frame)));
        let width = mode.map_or(640, |mode| mode.width.min(640));
        let window = gtk::Window::builder()
            .title(title)
            .default_width(width)
            .default_height((width as f32 / ratio) as i32)
            .decorated(false)
            .child(&frame)
            .build();
        crate::widgets::on_escape(
            &window,
            glib::clone!(
                #[weak]
                window,
                move || window.close()
            ),
        );
        window.add_css_class("castrel-camera");

        let bus = pipeline.bus().context("pipeline has no bus")?;
        let ended = tile.clone();
        let bus_watch = bus.add_watch_local(move |_, message| {
            let event = match message.view() {
                gst::MessageView::Error(err) => VideoEvent::Error(crate::pipeline_run::error_text(err)),
                gst::MessageView::Eos(_) => VideoEvent::Eos,
                gst::MessageView::Application(_) => {
                    if let Some(status) = message.structure().filter(|status| status.has_name(TILE_STATUS))
                        && let Ok(error) = status.get::<String>("error")
                    {
                        on_message(VideoEvent::TileStatus(error));
                    }
                    return glib::ControlFlow::Continue;
                }
                _ => return glib::ControlFlow::Continue,
            };
            ended.end();
            on_message(event);
            glib::ControlFlow::Continue
        })?;

        let video = Self {
            window,
            paintable,
            tile,
            picture,
            filtered,
            preview,
            preview_tick: Cell::default(),
            frame,
            flip,
            zoom,
            pipeline,
            _bus_watch: bus_watch,
        };
        video.pipeline.set_state(gst::State::Playing).context("start camera pipeline")?;
        Ok(video)
    }

    /// Preview `camera` in its own window, in `mode` when given.
    pub fn camera(
        camera: &CameraDevice,
        mode: Option<&Mode>,
        on_message: impl Fn(VideoEvent) + 'static,
    ) -> Result<Self> {
        let source = camera.device.create_element(None).context("open camera source")?;
        Self::open(&camera.name, source, mode, on_message)
    }

    /// Mirror the picture (`toolButtonCameraMirrorHorizontal` / `...Vertical`).
    pub fn set_mirror(&self, horizontal: bool, vertical: bool) {
        let direction = match (horizontal, vertical) {
            (false, false) => "identity",
            (true, false) => "horiz",
            (false, true) => "vert",
            (true, true) => "180",
        };
        if let Some(flip) = &self.flip {
            flip.set_property_from_str("video-direction", direction);
        }
    }

    pub fn set_style(&self, style: FrameStyle, ratio: f32) {
        self.tile.set_style(style);
        let shape = style.shape;
        let aspect = if shape == Shape::Circle { 1.0 } else { ratio };
        crate::camera_resize::set_aspect(&self.window, &self.frame, aspect);
        shape_classes(&self.picture, shape);
    }

    pub fn set_background(&self, background: Background) {
        let filtered = background != Background::Off;
        if !self.tile.set_background(background) {
            return;
        }
        if let Some(tick) = self.preview_tick.take() {
            tick.remove();
        }
        if !filtered {
            self.preview.set_visible_child(&self.picture);
            self.filtered.set_paintable(None::<&gdk::Paintable>);
            return;
        }
        // A transparent texture gives the frameless window a frame to commit while the effect is preparing.
        let empty = gdk::MemoryTexture::new(
            1,
            1,
            gdk::MemoryFormat::R8g8b8a8Premultiplied,
            &glib::Bytes::from_static(&[0; 4]),
            4,
        );
        self.filtered.set_paintable(Some(&empty));
        self.preview.set_visible_child(&self.filtered);
        let tile = self.tile.clone();
        let shown = RefCell::new(None);
        let tick = self.filtered.add_tick_callback(move |picture, _| {
            let next = tile.latest();
            let mut shown = shown.borrow_mut();
            if !Frame::same(shown.as_ref(), next.as_ref()) {
                let texture = next.as_ref().and_then(|frame| frame.texture());
                picture.set_paintable(Some(texture.as_ref().unwrap_or(&empty)));
                *shown = next;
            }
            glib::ControlFlow::Continue
        });
        self.preview_tick.set(Some(tick));
    }

    /// Zoom in by cutting `pixels` from the left and right (and as much of the height); `width` x `height` is the camera mode.
    pub fn set_zoom(&self, pixels: i32, width: i32, height: i32) {
        let Some(zoom) = &self.zoom else { return };
        let side = pixels.clamp(0, (width / 2 - 1).max(0));
        let top = side * height / width.max(1);
        zoom.set_property("left", side);
        zoom.set_property("right", side);
        zoom.set_property("top", top);
        zoom.set_property("bottom", top);
    }

    pub fn close(self) {
        self.window.destroy();
    }
}

pub(crate) fn shape_classes(widget: &impl IsA<gtk::Widget>, shape: Shape) {
    for (class, enabled) in [
        ("castrel-rounded", shape == Shape::Rounded),
        ("castrel-round", matches!(shape, Shape::Circle | Shape::Ellipse)),
    ] {
        if enabled {
            widget.add_css_class(class);
        } else {
            widget.remove_css_class(class);
        }
    }
}

pub fn themed_style(shape: Shape, border: bool, shadow: bool, ring: bool) -> FrameStyle {
    let theme = adw::StyleManager::default();
    FrameStyle {
        shape,
        border: border.then(|| [if theme.is_dark() { 0xf6 } else { 0x24 }; 3]),
        shadow,
        ring: ring.then(|| {
            let accent = theme.accent_color_rgba();
            [accent.red(), accent.green(), accent.blue()].map(|channel| (channel * 255.0).round() as u8)
        }),
    }
}

impl Drop for VideoWindow {
    fn drop(&mut self) {
        if let Some(tick) = self.preview_tick.take() {
            tick.remove();
        }
        self.tile.stop(&self.pipeline);
    }
}

/// What the preview pipeline reports back.
#[derive(Debug)]
pub enum VideoEvent {
    Error(String),
    Eos,
    TileStatus(String),
}
