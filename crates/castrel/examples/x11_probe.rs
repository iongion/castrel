//! Can this GTK process open the XWayland display next to its Wayland one? Prints both displays' monitors.
//! `cargo run --example x11_probe`

use gtk::gdk;
use gtk::prelude::*;

fn print_monitors(display: &gdk::Display) {
    let monitors = display.monitors();
    for i in 0..monitors.n_items() {
        let Some(m) = monitors.item(i).and_downcast::<gdk::Monitor>() else { continue };
        let g = m.geometry();
        println!(
            "  {} {}x{}+{}+{} scale {}",
            m.connector().unwrap_or_default(),
            g.width(),
            g.height(),
            g.x(),
            g.y(),
            m.scale()
        );
    }
}

fn main() -> anyhow::Result<()> {
    gtk::init()?;
    let default = gdk::Display::default().ok_or_else(|| anyhow::anyhow!("no default display"))?;
    println!("default: {} ({})", default.name(), default.type_().name());
    print_monitors(&default);
    let name = std::env::var("DISPLAY")?;
    match gdk::Display::open(Some(&name)) {
        Some(x11) => {
            println!("opened {name}: {} composited={} rgba={}", x11.type_().name(), x11.is_composited(), x11.is_rgba());
            print_monitors(&x11);
        }
        None => println!("could not open {name}"),
    }
    Ok(())
}
