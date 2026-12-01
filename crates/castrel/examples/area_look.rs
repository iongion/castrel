//! The area selector or the countdown bubble in an ordinary 1200×800 window over the
//! window background, to review their look off-screen, where the real overlay window cannot be
//! see-through. With a PNG path it saves what the window shows and quits: the website's
//! `area-{idle,record,countdown}-{light,dark}.png`.
//!
//! `cargo run --example area_look -- [idle | record | countdown] [<png> [light | dark]]`

use castrel::area_window::AreaSelector;
use castrel_core::area::{Monitor, Rect};
use gtk::prelude::*;
use gtk::{gdk, glib, graphene};

const WIDTH: i32 = 1200;
const HEIGHT: i32 = 800;

/// What the window shows, the way the overlay shows it.
fn content(mode: &str) -> gtk::Widget {
    if mode == "countdown" {
        let (bubble, _, _) = castrel::countdown::bubble(3);
        bubble.set_halign(gtk::Align::Center);
        return bubble.upcast();
    }
    let selector = AreaSelector::default();
    selector.set_monitors(vec![Monitor {
        connector: "look".into(),
        bounds: Rect::new(0, 0, WIDTH, HEIGHT),
        stream_scale: 1.0,
    }]);
    selector.set_area(Rect::new(280, 180, 640, 360));
    if mode == "record" {
        selector.set_record_mode(true);
        selector.set_record_time("00:12");
    }
    selector.upcast()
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
    let mode = args.next().unwrap_or_else(|| "idle".to_owned());
    let png = args.next();
    let scheme = match args.next().as_deref() {
        Some("light") => adw::ColorScheme::ForceLight,
        Some("dark") => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    };
    let app = adw::Application::builder().application_id("io.github.iongion.CastrelAreaLook").build();
    app.connect_activate(move |app| {
        castrel::app::load_css();
        adw::StyleManager::default().set_color_scheme(scheme);
        let backdrop = gtk::Overlay::new();
        let fill = gtk::Box::new(gtk::Orientation::Vertical, 0);
        fill.add_css_class("view");
        backdrop.set_child(Some(&fill));
        backdrop.add_overlay(&content(&mode));
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .default_width(WIDTH)
            .default_height(HEIGHT)
            .resizable(false)
            .decorated(false)
            .child(&backdrop)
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
