//! Records two seconds from `videotestsrc` through every working encoder, with the same line
//! builder the app uses (only the source differs), into `<dir>/smoke-<encoder>.<suffix>`.
//!
//! `cargo run --example record_smoke -- <dir>`; check the files with `gst-discoverer-1.0`.

mod common;

use castrel_core::controls::FRAMES;
use castrel_core::pipeline::FILE_SINK;
use gst::prelude::*;

fn main() -> anyhow::Result<()> {
    let dir = common::output_dir()?;
    for (encoder, probe) in common::tested(castrel_core::encoders::VIDEO_ENCODERS) {
        for (suffix, muxer) in common::containers() {
            let location = format!("{dir}/smoke-{}.{suffix}", encoder.element);
            let source = format!("videotestsrc num-buffers={} pattern=ball", FRAMES.default * 2);
            let launch = common::test_launch(source, false, encoder, &probe, muxer, &location);
            let pipeline = gst::parse::launch(&launch.line)?;
            if let Some(file) = pipeline.downcast_ref::<gst::Bin>().and_then(|bin| bin.by_name(FILE_SINK)) {
                file.set_property("location", location.as_str());
            }
            let bus = pipeline.bus().expect("pipeline bus");
            pipeline.set_state(gst::State::Playing)?;
            let message = bus.timed_pop_filtered(
                gst::ClockTime::from_seconds(30),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            );
            pipeline.set_state(gst::State::Null)?;
            let size = std::fs::metadata(&location).map(|m| m.len()).unwrap_or(0);
            match message.as_ref().map(|m| m.view()) {
                Some(gst::MessageView::Eos(_)) => println!("ok   {} -> {location} ({size} bytes)", encoder.label()),
                Some(gst::MessageView::Error(err)) => println!("FAIL {} {suffix}: {}", encoder.label(), err.error()),
                _ => println!("FAIL {} {suffix}: timeout", encoder.label()),
            }
        }
    }
    Ok(())
}
