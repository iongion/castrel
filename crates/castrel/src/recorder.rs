//! Runs a recording line ([`crate::pipeline_run`]): start, pause, continue, and stop by end of
//! stream with a 5 s limit. A screenshot line runs here too ([`grab`]): the same window cut-out
//! and area fit, one frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use castrel_core::area::Rect;
use castrel_core::pipeline::{Crop, FILE_SINK, Launch, VIDEO_SOURCE, WINDOW_CROP, WINDOW_SIZE};
use futures_util::StreamExt;
use gst::prelude::*;
use gtk::glib;

use crate::pipeline_run::{Hooks, Kind, Run, count_buffers, error_text, parse};
use crate::{camera_tile::CameraOverlay, log};

static KIND: Kind = Kind { name: "Recording", deadline: Duration::from_secs(5), off_thread: false };

/// Buffers seen at the source and written to the file, for the log: an empty file then says where
/// the frames stopped.
#[derive(Clone, Default)]
struct Frames {
    source: Arc<AtomicU64>,
    written: Arc<AtomicU64>,
}

/// Count buffers on the source's output and the file sink's input; log the first source frame.
fn count_frames(pipeline: &gst::Element) -> Frames {
    let frames = Frames::default();
    let Some(bin) = pipeline.downcast_ref::<gst::Bin>() else { return frames };
    let started = Instant::now();
    // The video source and the file by name; a line without them (a test line) counts its first ones.
    let source = bin
        .by_name(VIDEO_SOURCE)
        .or_else(|| bin.iterate_sources().into_iter().flatten().next())
        .and_then(|element| element.static_pad("src"));
    if let Some(pad) = source {
        let first = move || format!("First frame from the source after {} ms", started.elapsed().as_millis());
        count_buffers(&pad, &frames.source, Some(Box::new(first)));
    }
    let sink = bin
        .by_name(FILE_SINK)
        .or_else(|| bin.iterate_sinks().into_iter().flatten().next())
        .and_then(|element| element.static_pad("sink"));
    if let Some(pad) = sink {
        count_buffers(&pad, &frames.written, None);
    }
    frames
}

/// Run a screenshot line (`pipeline::Snapshot`) until it ends after its one frame, at most `timeout`;
/// `area` (stream pixels) re-fits the crop as for a recording.
pub async fn grab(launch: &Launch, area: Option<Rect>, timeout: Duration) -> Result<()> {
    let pipeline = parse(launch, "screenshot")?;
    if let Some(area) = area {
        fit_crop(&pipeline, area);
    }
    follow_window_crop(&pipeline);
    let bus = pipeline.bus().context("the screenshot line has no bus")?;
    let mut ended = bus.stream_filtered(&[gst::MessageType::Eos, gst::MessageType::Error]);
    pipeline.set_state(gst::State::Playing).context("the screenshot line does not start")?;
    let message = glib::future_with_timeout(timeout, ended.next()).await;
    let _ = pipeline.set_state(gst::State::Null);
    match message {
        Ok(Some(message)) => match message.view() {
            gst::MessageView::Error(err) => bail!("{}", error_text(err)),
            _ => Ok(()),
        },
        Ok(None) => bail!("the screenshot line ended without a frame"),
        Err(_) => bail!("no picture came within {} s", timeout.as_secs()),
    }
}

/// A running recording.
#[derive(Clone)]
pub struct Recorder {
    run: Run,
    frames: Frames,
}

impl Recorder {
    /// Launch `launch`. `area` (stream pixels) re-fits the crop to the stream size GStreamer
    /// negotiates. `on_error` gets errors; the recording then ends as if stopped.
    pub fn start(
        launch: &Launch,
        area: Option<Rect>,
        camera: Option<&CameraOverlay>,
        on_error: impl Fn(String) + 'static,
    ) -> Result<Self> {
        let pipeline = parse(launch, "recording")?;
        if let Some(area) = area {
            fit_crop(&pipeline, area);
        }
        follow_window_crop(&pipeline);
        if let Some(camera) = camera {
            camera.attach(&pipeline, area)?;
        }
        let frames = count_frames(&pipeline);
        let counted = frames.clone();
        let hooks = Hooks {
            mask: Box::new(str::to_owned),
            on_error: Box::new(move |error, debug| on_error(format!("{error} ({debug})"))),
            ended: Some(Box::new(move || {
                log::line(format!(
                    "Frames from the source: {}, buffers written to the file: {}",
                    counted.source.load(Ordering::Relaxed),
                    counted.written.load(Ordering::Relaxed)
                ));
            })),
        };
        Ok(Self { run: Run::start(pipeline, &KIND, hooks)?, frames })
    }

    /// Bytes the file sink has written so far: its position, with no file system call. Asked on its
    /// sink pad: the element itself would ask upstream, which answers in raw frame bytes.
    pub fn written_bytes(&self) -> u64 {
        self.run
            .element(FILE_SINK)
            .and_then(|file| file.static_pad("sink"))
            .and_then(|pad| pad.query_position::<gst::format::Bytes>())
            .map_or(0, |bytes| *bytes)
    }

    /// Frames the source has sent so far (0 until the screen first changes).
    pub fn source_frames(&self) -> u64 {
        self.frames.source.load(Ordering::Relaxed)
    }

    pub fn has_output(&self) -> bool {
        self.frames.written.load(Ordering::Relaxed) > 0
    }

    pub fn pause(&self) {
        self.run.set_state(gst::State::Paused);
        log::line("Pause was clicked");
    }

    pub fn resume(&self) {
        self.run.set_state(gst::State::Playing);
        log::line("Continue was clicked");
    }

    /// The running pipeline (tests reach into it).
    pub fn pipeline(&self) -> gst::Element {
        self.run.pipeline()
    }

    /// Send end-of-stream and call `done` once the file is closed (or after 5 s, or on error).
    pub fn stop(&self, done: impl FnOnce(Option<String>) + 'static) {
        self.run.stop(done);
    }
}

/// Set the crop's right and bottom from the stream size that arrives, so the area stays exact even
/// when the stream is not the size the monitor suggested.
/// The window's rectangle in a mutter window frame: the buffer's crop meta, else the whole frame.
fn window_rect(pad: &gst::Pad, buffer: &gst::BufferRef) -> Option<(i32, i32, i32, i32, i32, i32)> {
    let caps = pad.current_caps()?;
    let s = caps.structure(0)?;
    let (width, height) = (s.get::<i32>("width").ok()?, s.get::<i32>("height").ok()?);
    let (x, y, w, h) = match buffer.meta::<gst_video::VideoCropMeta>() {
        Some(meta) => {
            let (x, y, w, h) = meta.rect();
            (x as i32, y as i32, w as i32, h as i32)
        }
        None => (0, 0, width, height),
    };
    Some((x, y, w.min(width - x), h.min(height - y), width, height))
}

/// Keep `videocrop name=windowcrop` on the window inside each frame: mutter sends monitor-sized
/// frames with the window at the top-left and its size in the crop meta, which changes when the
/// window is resized (`meta-screen-cast-window-stream.c`, stream size = monitor size). The first
/// frame's window size goes into `capsfilter name=windowsize` before any frame is encoded (encoders
/// and muxers set their output caps with the first encoded frame), so the file has the window's
/// own size and later resizes are scaled into it.
pub(crate) fn follow_window_crop(pipeline: &gst::Element) {
    let Some(bin) = pipeline.downcast_ref::<gst::Bin>() else { return };
    let (Some(crop), Some(size)) = (bin.by_name(WINDOW_CROP), bin.by_name(WINDOW_SIZE)) else { return };
    let Some(pad) = crop.static_pad("sink") else { return };
    let sized = std::sync::atomic::AtomicBool::new(false);
    pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
        let Some(buffer) = info.buffer() else { return gst::PadProbeReturn::Ok };
        let Some((x, y, w, h, width, height)) = window_rect(pad, buffer) else { return gst::PadProbeReturn::Ok };
        if !sized.swap(true, std::sync::atomic::Ordering::Relaxed) {
            // Square pixels: else videoscale meets a resize by changing the pixel aspect ratio, a
            // caps change mp4mux refuses ("not-negotiated"), instead of adding borders.
            let caps = gst::Caps::builder("video/x-raw")
                .field("width", w & !1)
                .field("height", h & !1)
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .build();
            log::line(format!("Window recording size: {}x{}", w & !1, h & !1));
            size.set_property("caps", &caps);
        }
        let edges = [("left", x), ("top", y), ("right", width - x - w), ("bottom", height - y - h)];
        if edges.iter().any(|(name, value)| crop.property::<i32>(name) != *value) {
            log::line(format!("Window is {w}x{h} at {x},{y} in a {width}x{height} frame"));
            for (name, value) in edges {
                crop.set_property(name, value);
            }
        }
        gst::PadProbeReturn::Ok
    });
}

pub(crate) fn fit_crop(pipeline: &gst::Element, area: Rect) {
    let Some(bin) = pipeline.downcast_ref::<gst::Bin>() else { return };
    let crop = bin.iterate_recurse().into_iter().flatten().find(|element| {
        element.name() != WINDOW_CROP && element.factory().is_some_and(|factory| factory.name() == "videocrop")
    });
    let Some(crop) = crop else { return };
    let Some(pad) = crop.static_pad("sink") else { return };
    let element = crop.clone();
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
        if let Some(gst::PadProbeData::Event(event)) = &info.data
            && let gst::EventView::Caps(caps) = event.view()
            && let Some(s) = caps.caps().structure(0)
            && let (Ok(width), Ok(height)) = (s.get::<i32>("width"), s.get::<i32>("height"))
        {
            let fit = Crop::of_area(area, width, height);
            let right = element.property::<i32>("right");
            let bottom = element.property::<i32>("bottom");
            if right != fit.right || bottom != fit.bottom {
                log::line(format!(
                    "Stream is {width}x{height}; crop right {right}→{}, bottom {bottom}→{}",
                    fit.right, fit.bottom
                ));
                element.set_property("right", fit.right);
                element.set_property("bottom", fit.bottom);
            }
        }
        gst::PadProbeReturn::Ok
    });
}
