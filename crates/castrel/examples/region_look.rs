//! The region screenshot overlay with marks, over the Screencast page's own picture, in an ordinary
//! 1200×720 window: the website's `region-{light,dark}.png`, made by `make screenshots` after the
//! page pictures.
//!
//! `cargo run --example region_look -- [<png> [light | dark]]`

use castrel::region_marks::COLORS;
use castrel::region_window::{RegionActions, RegionCanvas};
use castrel_core::annotate::{Mark, Shape, Tool};
use castrel_core::area::Rect;
use gtk::gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene};

const WIDTH: i32 = 1200;
const HEIGHT: i32 = 720;

fn color(name: &str) -> [f32; 4] {
    COLORS.iter().find(|(each, _)| *each == name).map_or([1.0; 4], |(_, rgba)| *rgba)
}

fn mark(shape: Shape, name: &str, width: f64) -> Mark {
    Mark { shape, color: color(name), width }
}

/// The overlay over `frame`, a region around the page's sources and sound, a few marks, Arrow on;
/// the note in `ink`, readable on that style's page.
fn canvas(frame: Pixbuf, ink: &str) -> RegionCanvas {
    let none = || -> Box<dyn Fn()> { Box::new(|| {}) };
    let actions = RegionActions { copy: none(), save: none(), cancel: none(), begin: none() };
    let canvas = RegionCanvas::new(frame, 1.0, actions);
    canvas.set_region(Rect::new(432, 62, 616, 440));
    for mark in [
        mark(Shape::Rectangle((446.0, 128.0), (1033.0, 192.0)), "red", 4.0),
        mark(Shape::Pixelate((462.0, 162.0), (618.0, 181.0)), "red", 4.0),
        mark(Shape::Counter((448.0, 92.0), 1), "red", 4.0),
        mark(Shape::Counter((448.0, 278.0), 2), "red", 4.0),
        mark(
            Shape::Pen(vec![(494.0, 294.0), (510.0, 297.0), (526.0, 293.0), (542.0, 297.0), (556.0, 294.0)]),
            "yellow",
            4.0,
        ),
        mark(Shape::Arrow((760.0, 470.0), (955.0, 345.0)), "yellow", 4.0),
        mark(Shape::Text((610.0, 440.0), "Turn the microphone on".into()), ink, 2.0),
    ] {
        canvas.add_mark(mark);
    }
    canvas.set_tool(Some(Tool::Arrow));
    canvas
}

/// Save `widget` as drawn to `png`.
fn save(widget: &gtk::Widget, png: &str) -> Result<(), String> {
    let paintable = gtk::WidgetPaintable::new(Some(widget));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, f64::from(WIDTH), f64::from(HEIGHT));
    let node = snapshot.to_node().ok_or("nothing drawn")?;
    let renderer = widget.native().and_then(|native| native.renderer()).ok_or("no renderer")?;
    let bounds = graphene::Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32);
    let texture: gdk::Texture = renderer.render_texture(node, Some(&bounds));
    texture.save_to_png(png).map_err(|err| err.to_string())
}

fn main() -> glib::ExitCode {
    let mut args = std::env::args().skip(1);
    let png = args.next();
    let style = args.next().unwrap_or_else(|| "dark".to_owned());
    let picture = format!("{}/../../website/src/static/img/screencast-{style}.png", env!("CARGO_MANIFEST_DIR"));
    let frame = match Pixbuf::from_file(&picture) {
        Ok(frame) => frame,
        Err(err) => {
            eprintln!("{picture}: {err}");
            return glib::ExitCode::FAILURE;
        }
    };
    let app = adw::Application::builder()
        .application_id("io.github.iongion.CastrelRegionLook")
        // Castrel's own icons are found under the app's resource path.
        .resource_base_path("/io/github/iongion/Castrel")
        .build();
    let style_of_page = style.clone();
    app.connect_activate(move |app| {
        let style = &style_of_page;
        castrel::icons::register();
        castrel::app::load_css();
        let canvas = canvas(frame.clone(), if style == "light" { "black" } else { "white" });
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .default_width(WIDTH)
            .default_height(HEIGHT)
            .resizable(false)
            .decorated(false)
            .child(&canvas)
            .build();
        window.present();
        let Some(png) = png.clone() else { return };
        // Once a frame has been drawn at the window's size.
        let window = window.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            let Some(window) = window.upgrade() else { return };
            if let Some(child) = window.child() {
                match save(&child, &png) {
                    Ok(()) => println!("saved {png}"),
                    Err(err) => eprintln!("{png}: {err}"),
                }
            }
            window.close();
        });
    });
    app.run_with_args::<&str>(&[])
}
