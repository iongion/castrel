//! Window recording without a window: `videotestsrc` frames of 1920x1080 carry a crop meta of
//! 1600x900 (then 1200x700 halfway, a resize), the way mutter sends window streams, through the
//! app's line builder and `Recorder`. The file must come out 1600x900.
//!
//! `cargo run --example window_crop_smoke -- <dir>`; check with `gst-discoverer-1.0`.

use std::sync::atomic::{AtomicU32, Ordering};

mod common;

use castrel::recorder::Recorder;
use gst::prelude::*;
use gtk::glib;

fn main() -> anyhow::Result<()> {
    let dir = common::output_dir()?;
    let encoders = ["x264enc", "nvh264enc"].into_iter().filter_map(castrel_core::encoders::find);
    for (encoder, probe) in common::tested(encoders) {
        let element = encoder.element;
        for (suffix, muxer) in common::containers() {
            let location = format!("{dir}/window-{element}.{suffix}");
            // identity holds each frame 0.1 s, so the meta probe is in place before the first.
            let source = "videotestsrc num-buffers=40 pattern=smpte ! video/x-raw, width=1920, height=1080 \
                          ! identity name=meta sleep-time=100000"
                .into();
            let launch = common::test_launch(source, true, encoder, &probe, muxer, &location);
            let main_loop = glib::MainLoop::new(None, false);
            let recorder = {
                let main_loop = main_loop.clone();
                Recorder::start(&launch, None, None, move |error| {
                    println!("FAIL {element} {suffix}: {error}");
                    main_loop.quit();
                })?
            };
            // Add the crop meta the way pipewiresrc does for mutter window streams.
            let pipeline = recorder.pipeline();
            let meta = pipeline.downcast_ref::<gst::Bin>().and_then(|bin| bin.by_name("meta")).expect("identity");
            let count = AtomicU32::new(0);
            meta.static_pad("src").expect("src pad").add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(gst::PadProbeData::Buffer(buffer)) = &mut info.data {
                    let n = count.fetch_add(1, Ordering::Relaxed);
                    let rect = if n < 20 { (0, 0, 1600, 900) } else { (0, 0, 1200, 700) };
                    gst_video::VideoCropMeta::add(buffer.make_mut(), rect);
                }
                gst::PadProbeReturn::Ok
            });
            {
                let main_loop = main_loop.clone();
                glib::timeout_add_local_once(std::time::Duration::from_secs(6), move || {
                    recorder.stop(move |error| {
                        if let Some(error) = error {
                            println!("FAIL stop: {error}");
                        }
                        main_loop.quit();
                    });
                });
            }
            main_loop.run();
            println!("done {element} {suffix} -> {location}");
        }
    }
    Ok(())
}
