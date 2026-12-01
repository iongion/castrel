//! The halo as a recording draws it, off-screen: a test pattern of `width`×`height` with the ring
//! at a fixed pointer position (monitor scale and colour as given), saved as one PNG.
//!
//! `cargo run --example halo_look -- <png> [<scale> [<colour 0-2>]]`

mod common;

use castrel::cursor::{PointerReader, draw_halo};
use gst::prelude::*;

fn main() {
    let Some(mut args) = common::start() else { return };
    let Some(png) = args.next() else {
        eprintln!("usage: halo_look <png> [<scale> [<colour 0-2>]]");
        return;
    };
    let scale = common::next_as(&mut args).unwrap_or(2.0);
    let colour: usize = common::next_as(&mut args).unwrap_or(0);
    let rgb = castrel_core::halo::FIXED_RGB[colour.min(2)];
    let line = format!(
        "videotestsrc num-buffers=1 pattern=smpte ! video/x-raw,width=640,height=360 ! videoconvert \
         ! overlaycomposition name={} ! videoconvert ! pngenc ! filesink location=\"{png}\"",
        castrel_core::pipeline::HALO
    );
    let pipeline = match gst::parse::launch(&line).map(|element| element.downcast::<gst::Bin>()) {
        Ok(Ok(pipeline)) => pipeline,
        _ => {
            eprintln!("can not build: {line}");
            return;
        }
    };
    let Some(halo) = pipeline.by_name(castrel_core::pipeline::HALO) else { return };
    if let Err(err) = draw_halo(&halo, PointerReader::fixed(320, 180), scale, rgb) {
        eprintln!("halo: {err:#}");
        return;
    }
    let _ = pipeline.set_state(gst::State::Playing);
    let bus = pipeline.bus().expect("a pipeline has a bus");
    for message in bus.iter_timed(gst::ClockTime::from_seconds(5)) {
        match message.view() {
            gst::MessageView::Eos(_) => break,
            gst::MessageView::Error(err) => {
                eprintln!("error: {}", err.error());
                break;
            }
            _ => {}
        }
    }
    let _ = pipeline.set_state(gst::State::Null);
    println!("{png}");
}
