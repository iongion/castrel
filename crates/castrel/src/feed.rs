//! Record While Broadcasting: the recording's pipeline hands its frames (window cut out, halo
//! drawn) to the broadcast's own pipeline, from its `appsink` ([`castrel_core::pipeline::FEED_SINK`])
//! to the broadcast's `appsrc` ([`castrel_core::broadcast::FEED_SOURCE`]).
//!
//! Two pipelines, not one with a tee: a tee passes a branch's flow error back upstream, so a lost
//! connection would stop the recording. Here the broadcast run can fail, be dropped and be started
//! again (the session's reconnect) while the recording never notices; frames arriving while no run
//! takes them are dropped.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use castrel_core::broadcast::FEED_SOURCE;
use castrel_core::pipeline::FEED_SINK;
use gst::prelude::*;

/// The link between the recording and the broadcast run of the moment.
#[derive(Clone, Default)]
pub struct Feed {
    target: Arc<Mutex<Option<gst::Element>>>,
    handed: Arc<AtomicU64>,
}

impl Feed {
    /// Take the frames from the recording pipeline's feed sink.
    pub fn attach_recording(&self, pipeline: &gst::Element) -> Result<()> {
        let bin = pipeline.downcast_ref::<gst::Bin>().context("the recording is not a pipeline")?;
        let sink = bin.by_name(FEED_SINK).context("the recording line has no feed sink")?;
        let (target, handed) = (self.target.clone(), self.handed.clone());
        sink.connect("new-sample", false, move |values| {
            let sink = values.first()?.get::<gst::Element>().ok()?;
            let sample = sink.emit_by_name::<Option<gst::Sample>>("pull-sample", &[])?;
            let source = target.lock().ok()?.clone();
            if let Some(source) = source {
                hand_over(&source, &sample);
                handed.fetch_add(1, Ordering::Relaxed);
            }
            Some(gst::FlowReturn::Ok.to_value())
        });
        Ok(())
    }

    /// Send the frames to this broadcast run's feed source from now on.
    pub fn attach_broadcast(&self, pipeline: &gst::Element) -> Result<()> {
        let bin = pipeline.downcast_ref::<gst::Bin>().context("the broadcast is not a pipeline")?;
        let source = bin.by_name(FEED_SOURCE).context("the broadcast line has no feed source")?;
        if let Ok(mut target) = self.target.lock() {
            *target = Some(source);
        }
        Ok(())
    }

    /// The run is over: frames are dropped until the next one attaches.
    pub fn detach_broadcast(&self) {
        if let Ok(mut target) = self.target.lock() {
            *target = None;
        }
    }

    /// Frames handed to broadcast runs so far.
    pub fn handed(&self) -> u64 {
        self.handed.load(Ordering::Relaxed)
    }
}

/// One frame into the broadcast's `appsrc`: its caps when they change, the buffer without its
/// timestamps (the recording's clock means nothing to the broadcast, whose source stamps it on
/// arrival).
fn hand_over(source: &gst::Element, sample: &gst::Sample) {
    let (Some(buffer), Some(caps)) = (sample.buffer_owned(), sample.caps_owned()) else { return };
    if source.property::<Option<gst::Caps>>("caps").as_ref() != Some(&caps) {
        source.set_property("caps", &caps);
    }
    let mut buffer = buffer;
    {
        let buffer = buffer.make_mut();
        buffer.set_pts(gst::ClockTime::NONE);
        buffer.set_dts(gst::ClockTime::NONE);
        buffer.set_duration(gst::ClockTime::NONE);
    }
    let _ = source.emit_by_name::<gst::FlowReturn>("push-buffer", &[&buffer]);
}
