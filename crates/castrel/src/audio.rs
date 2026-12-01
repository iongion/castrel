//! Audio devices for the Screencast page's Sound group.
//!
//! A GStreamer device monitor on
//! `Audio` with `audio/x-raw` caps, keeping PipeWire nodes of class `Audio/Source` and
//! `Audio/Sink`, reported as they come and go.

use gst::prelude::*;
use gtk::glib;

/// Microphone-like source or a playback device (recorded through its monitor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioKind {
    Source,
    Playback,
}

/// One audio device, with the PipeWire properties its row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    /// `object.serial`.
    pub id: String,
    /// `node.description`.
    pub description: String,
    pub kind: AudioKind,
    /// `node.name`.
    pub device: String,
}

/// What the watcher reports.
pub enum AudioChange {
    Added(AudioDevice),
    Removed(String),
}

fn text(properties: &gst::StructureRef, key: &str) -> String {
    properties.get::<String>(key).unwrap_or_default()
}

fn audio_device(device: &gst::Device) -> Option<AudioDevice> {
    let properties = device.properties()?;
    let class = text(&properties, "media.class");
    if class != "Audio/Source" && class != "Audio/Sink" {
        return None;
    }
    let capture = text(&properties, "api.alsa.pcm.stream") == "capture";
    let kind = if capture || class == "Audio/Source" { AudioKind::Source } else { AudioKind::Playback };
    Some(AudioDevice {
        id: text(&properties, "object.serial"),
        description: text(&properties, "node.description"),
        kind,
        device: text(&properties, "node.name"),
    })
}

/// Keeps the device monitor running; dropping it stops the reports.
pub struct AudioWatcher {
    monitor: gst::DeviceMonitor,
    _watch: gst::bus::BusWatchGuard,
}

impl Drop for AudioWatcher {
    fn drop(&mut self) {
        self.monitor.stop();
    }
}

/// Start watching; `on_change` gets every device present now and every later change.
pub fn watch(on_change: impl Fn(AudioChange) + 'static) -> Option<AudioWatcher> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio"), Some(&gst::Caps::new_empty_simple("audio/x-raw")));
    let watch = monitor
        .bus()
        .add_watch_local(move |_, message| {
            match message.view() {
                gst::MessageView::DeviceAdded(added) => {
                    if let Some(device) = audio_device(&added.device()) {
                        on_change(AudioChange::Added(device));
                    }
                }
                gst::MessageView::DeviceRemoved(removed) => {
                    if let Some(device) = audio_device(&removed.device()) {
                        on_change(AudioChange::Removed(device.id));
                    }
                }
                _ => {}
            }
            glib::ControlFlow::Continue
        })
        .ok()?;
    monitor.start().ok()?;
    // Devices found while starting are reported on the bus too; this posts the rest.
    for device in monitor.devices() {
        let _ = monitor.bus().post(gst::message::DeviceAdded::new(&device));
    }
    Some(AudioWatcher { monitor, _watch: watch })
}

/// A device's live level: `pipewiresrc ! audioconvert !
/// level ! fakesink`, RMS every 10 ms, the loudest channel as 0..1.
pub struct LevelMeter {
    pipeline: gst::Element,
    _watch: gst::bus::BusWatchGuard,
}

impl Drop for LevelMeter {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl LevelMeter {
    pub fn start(id: &str, on_level: impl Fn(f64) + 'static) -> Option<Self> {
        let line = format!(
            "pipewiresrc target-object={id} ! audioconvert ! audio/x-raw,channels=2 \
             ! level post-messages=true interval=10000000 ! fakesink sync=false"
        );
        let pipeline = gst::parse::launch(&line).ok()?;
        let watch = pipeline
            .bus()?
            .add_watch_local(move |_, message| {
                if let gst::MessageView::Element(element) = message.view()
                    && let Some(s) = element.structure().filter(|s| s.name() == "level")
                    && let Ok(rms) = s.get::<glib::ValueArray>("rms")
                {
                    let loudest = rms.iter().filter_map(|v| v.get::<f64>().ok()).fold(f64::NEG_INFINITY, f64::max);
                    on_level(10f64.powf(loudest / 20.0).clamp(0.0, 1.0));
                }
                glib::ControlFlow::Continue
            })
            .ok()?;
        pipeline.set_state(gst::State::Playing).ok()?;
        Some(Self { pipeline, _watch: watch })
    }
}
