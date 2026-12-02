//! Runs one broadcast line ([`crate::pipeline_run`]): start, statistics, keyframe on demand, stop.
//! A lost link ends the run; [`crate::broadcast::Session`] reconnects with a new one. The pipeline
//! goes down off the UI thread, so a sink stuck on a dead connection never freezes the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use castrel_core::area::Rect;
use castrel_core::broadcast::{self, ENCODER, OUT_QUEUE, PARSER, RAW_QUEUE, SINK};
use castrel_core::encoders::LiveBitrate;
use castrel_core::pipeline::Launch;
use gst::prelude::*;
use gtk::glib;

use crate::camera_tile::CameraOverlay;
use crate::feed::Feed;
use crate::log;
use crate::pipeline_run::{Hooks, Kind, Run, count_buffers, parse};

static KIND: Kind = Kind { name: "Broadcast", deadline: Duration::from_secs(3), off_thread: true };

/// What never enters the launch line: set on the sink after parsing, masked wherever logged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Secrets {
    pub stream_key: String,
    pub passphrase: String,
    pub stream_id: String,
}

impl Secrets {
    /// `text` with these secrets and every URL credential masked.
    pub fn mask(&self, text: &str) -> String {
        broadcast::mask(text, &[&self.stream_key, &self.passphrase, &self.stream_id])
    }
}

/// The sink's view of the link.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Bytes sent so far (`out-bytes-total`, `bytes-sent-total`); `None` before the sink has any.
    pub bytes: Option<u64>,
    /// SRT round trip, when known.
    pub rtt_ms: Option<f64>,
    /// SRT packets dropped by the sender, too late to be worth sending.
    pub packets_dropped: Option<u64>,
}

/// A running broadcast line.
#[derive(Clone)]
pub struct Broadcaster {
    run: Run,
    sink: gst::Element,
    /// Frames into the raw queue: the source's pace (0 until the screen first changes).
    frames: Arc<AtomicU64>,
    /// Frames the raw queue dropped because the encoder or the link fell behind.
    dropped: Arc<AtomicU64>,
}

/// An integer field of any width (the counters mix them).
fn counter(s: &gst::StructureRef, name: &str) -> Option<u64> {
    s.get::<u64>(name)
        .ok()
        .or_else(|| s.get::<i64>(name).ok().and_then(|v| u64::try_from(v).ok()))
        .or_else(|| s.get::<u32>(name).ok().map(u64::from))
        .or_else(|| s.get::<i32>(name).ok().and_then(|v| u64::try_from(v).ok()))
}

impl Broadcaster {
    /// Launch `launch` (its destination set on the sink) with `secrets` set after it. `area` (stream pixels) re-fits the crop as for
    /// a recording. With `feed`, the frames come from a recording (the line starts at its
    /// `appsrc`). `on_error` gets each error, already masked; the run then ends.
    pub fn start(
        launch: &Launch,
        secrets: &Secrets,
        area: Option<Rect>,
        feed: Option<&Feed>,
        camera: Option<&CameraOverlay>,
        on_error: impl Fn(String) + 'static,
    ) -> Result<Self> {
        let pipeline = parse(launch, "broadcast")?;
        let bin = pipeline.downcast_ref::<gst::Bin>().context("the broadcast line is not a pipeline")?;
        let sink = bin.by_name(SINK).context("the broadcast line has no sink")?;
        // After the URI, so its parsing cannot reset them.
        let factory = sink.factory().map(|factory| factory.name().to_string()).unwrap_or_default();
        if factory == "rtmp2sink" && !secrets.stream_key.is_empty() {
            sink.set_property("stream", secrets.stream_key.trim());
        }
        if factory == "srtsink" {
            if !secrets.passphrase.is_empty() {
                sink.set_property("passphrase", secrets.passphrase.as_str());
            }
            if !secrets.stream_id.is_empty() {
                sink.set_property("streamid", secrets.stream_id.trim());
            }
        }
        if let Some(area) = area {
            crate::recorder::fit_crop(&pipeline, area);
        }
        crate::recorder::follow_window_crop(&pipeline);
        if let Some(camera) = camera {
            camera.attach(&pipeline, area)?;
        }
        if let Some(feed) = feed {
            feed.attach_broadcast(&pipeline)?;
        }

        let frames = Arc::new(AtomicU64::new(0));
        let dropped = Arc::new(AtomicU64::new(0));
        if let Some(queue) = bin.by_name(RAW_QUEUE) {
            if let Some(pad) = queue.static_pad("sink") {
                let first = || "Broadcast: first frame from the source".to_owned();
                count_buffers(&pad, &frames, Some(Box::new(first)));
            }
            // A leaky queue signals overrun as it drops its oldest frame.
            let dropped = dropped.clone();
            queue.connect("overrun", false, move |_| {
                dropped.fetch_add(1, Ordering::Relaxed);
                None
            });
        }

        let (counted, lost, feed) = (frames.clone(), dropped.clone(), feed.cloned());
        let masker = secrets.clone();
        let secrets = secrets.clone();
        let hooks = Hooks {
            mask: Box::new(move |text| masker.mask(text)),
            on_error: Box::new(move |error, _| on_error(secrets.mask(&error.to_string()))),
            // Record While Broadcasting: no frame goes to a run that is over.
            ended: Some(Box::new(move || {
                if let Some(feed) = &feed {
                    feed.detach_broadcast();
                }
                log::line(format!(
                    "Broadcast run ended: {} frames from the source, {} dropped before the encoder",
                    counted.load(Ordering::Relaxed),
                    lost.load(Ordering::Relaxed)
                ));
            })),
        };
        Ok(Self { run: Run::start(pipeline, &KIND, hooks)?, sink, frames, dropped })
    }

    pub fn pipeline(&self) -> gst::Element {
        self.run.pipeline()
    }

    /// Frames from the source so far.
    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// Frames dropped before the encoder so far.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// The sink's statistics; the structure is checked by name.
    pub fn stats(&self) -> Stats {
        if self.run.finished() {
            return Stats::default();
        }
        let Some(stats) = self.sink.property::<Option<gst::Structure>>("stats") else { return Stats::default() };
        match stats.name().as_str() {
            "application/x-srt-statistics" => {
                // A listener lists its callers; a caller has one socket at the top.
                let callers: Vec<gst::Structure> = stats
                    .get::<glib::ValueArray>("callers")
                    .map(|array| array.iter().filter_map(|value| value.get::<gst::Structure>().ok()).collect())
                    .unwrap_or_default();
                let sockets: Vec<&gst::StructureRef> = if callers.is_empty() {
                    vec![stats.as_ref()]
                } else {
                    callers.iter().map(|s| s.as_ref()).collect()
                };
                let bytes = counter(&stats, "bytes-sent-total").or_else(|| {
                    let sum: u64 = sockets.iter().filter_map(|s| counter(s, "bytes-sent")).sum();
                    (sum > 0).then_some(sum)
                });
                let rtt_ms = sockets.iter().filter_map(|s| s.get::<f64>("rtt-ms").ok()).reduce(f64::max);
                let dropped: Vec<u64> = sockets.iter().filter_map(|s| counter(s, "packets-sent-dropped")).collect();
                Stats { bytes, rtt_ms, packets_dropped: (!dropped.is_empty()).then(|| dropped.iter().sum()) }
            }
            _ => Stats { bytes: counter(&stats, "out-bytes-total"), rtt_ms: None, packets_dropped: None },
        }
    }

    /// Ask the encoder for a keyframe now: once the link is up, so a receiver starts at once
    /// instead of at the next scheduled one.
    pub fn request_keyframe(&self) {
        if let Some(pad) = self.run.element(PARSER).and_then(|parser| parser.static_pad("src")) {
            let event = gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build();
            pad.send_event(event);
        }
    }

    /// The sink's backlog: what waits in the queue before it. RTMP only; SRT paces itself and
    /// drops what comes too late instead (see [`Stats::packets_dropped`]).
    pub fn backlog(&self) -> Duration {
        self.run
            .element(OUT_QUEUE)
            .map_or(Duration::ZERO, |queue| Duration::from_nanos(queue.property::<u64>("current-level-time")))
    }

    /// The encoder and how to change its rate, when it can while running.
    fn live_bitrate(&self) -> Option<(gst::Element, LiveBitrate)> {
        let encoder = self.run.element(ENCODER)?;
        let factory = encoder.factory()?.name();
        let live = castrel_core::encoders::find(&factory)?.live_bitrate()?;
        mutable_playing(&encoder, live.property).then_some((encoder, live))
    }

    /// Whether the encoder can change its rate while running.
    pub fn can_change_bitrate(&self) -> bool {
        self.live_bitrate().is_some()
    }

    /// Run the encoder at `kbps` from now on; false when it can not change its rate.
    pub fn set_bitrate(&self, kbps: u32) -> bool {
        let Some((encoder, live)) = self.live_bitrate() else { return false };
        for (name, value) in live.properties(kbps) {
            if mutable_playing(&encoder, name) {
                encoder.set_property_from_str(name, &value);
            }
        }
        true
    }

    /// End the stream and call `done` once the sink has sent it (or after 3 s, or on error).
    pub fn stop(&self, done: impl FnOnce(Option<String>) + 'static) {
        self.run.stop(done);
    }

    /// Drop the run now, without ending the stream (a lost link).
    pub fn abandon(&self) {
        self.run.abandon();
    }
}

/// Whether `element` has the property `name` and takes a new value while playing.
fn mutable_playing(element: &gst::Element, name: &str) -> bool {
    element.find_property(name).is_some_and(|spec| spec.flags().contains(gst::PARAM_FLAG_MUTABLE_PLAYING))
}
