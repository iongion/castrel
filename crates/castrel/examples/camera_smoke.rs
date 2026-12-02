//! Prove the video path without a camera: `videotestsrc` through `gtk4paintablesink` into a GTK
//! window, 90 frames at 30 fps. Exits 0 when GTK received frames and the stream ended cleanly.
//! `cargo run --example camera_smoke`

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use castrel::camera::{VideoEvent, VideoWindow};
use gtk::glib;
use gtk::prelude::*;

fn main() -> anyhow::Result<std::process::ExitCode> {
    gst::init()?;
    gtk::init()?;
    let source =
        gst::ElementFactory::make("videotestsrc").property("num-buffers", 90i32).property("is-live", true).build()?;
    let main_loop = glib::MainLoop::new(None, false);
    let outcome: Rc<RefCell<Option<VideoEvent>>> = Rc::default();
    let video = VideoWindow::open("camera smoke", source, None, {
        let outcome = outcome.clone();
        let main_loop = main_loop.clone();
        move |event| {
            *outcome.borrow_mut() = Some(event);
            main_loop.quit();
        }
    })?;
    video.window.present();
    let frames = Rc::new(Cell::new(0u32));
    video.paintable.connect_invalidate_contents({
        let frames = frames.clone();
        move |_| frames.set(frames.get() + 1)
    });
    glib::timeout_add_local_once(Duration::from_secs(15), {
        let main_loop = main_loop.clone();
        move || main_loop.quit()
    });
    main_loop.run();
    video.close();
    let painted = frames.get();
    let ok = matches!(*outcome.borrow(), Some(VideoEvent::Eos)) && painted > 0;
    println!("outcome={:?} frames_painted={painted} result={}", outcome.borrow(), if ok { "PASS" } else { "FAIL" });
    Ok(if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE })
}
