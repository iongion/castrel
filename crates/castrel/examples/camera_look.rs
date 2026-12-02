//! The live Camera Layout with a test camera and every frame effect enabled.
//! `cargo run --example camera_look -- [rectangle | rounded | circle | ellipse]`

use anyhow::{Context, Result};
use castrel::CameraLayout;
use castrel::camera::{VideoWindow, themed_style};
use castrel_core::camera_layout::Placement;
use castrel_core::camera_style::Shape;
use gst::prelude::*;
use gtk::{glib, prelude::*};

fn main() -> Result<()> {
    let shape = Shape::from_key(&std::env::args().nth(1).unwrap_or_else(|| "rounded".into()))
        .context("Expected rectangle, rounded, circle or ellipse")?;
    adw::init()?;
    gst::init()?;
    castrel::app::load_css();
    let style = themed_style(shape, true, true, true);
    let main_loop = glib::MainLoop::new(None, false);
    let source = gst::parse::bin_from_description(
        "videotestsrc is-live=true pattern=smpte ! video/x-raw,width=640,height=360 ! identity",
        true,
    )?;
    let camera = VideoWindow::open("Camera", source.upcast(), None, {
        let main_loop = main_loop.clone();
        move |event| {
            eprintln!("{event:?}");
            main_loop.quit();
        }
    })?;
    camera.set_style(style, 16.0 / 9.0);
    let layout = CameraLayout::default();
    layout.set_source("Screen", Some((1920, 1080)));
    layout.set_tile_shape(shape, (16, 9));
    layout.set_placement(Placement { size: 50, ..Placement::default() });
    layout.set_live(Some(camera.tile.clone()));
    let window =
        gtk::Window::builder().title("Camera Look").default_width(850).default_height(530).child(&layout.root).build();
    window.connect_close_request({
        let main_loop = main_loop.clone();
        move |_| {
            main_loop.quit();
            glib::Propagation::Proceed
        }
    });
    window.present();
    main_loop.run();
    camera.close();
    Ok(())
}
