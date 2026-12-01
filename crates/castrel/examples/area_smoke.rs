//! Open the area overlay for 1.5 s and report what the X server and the compositor were told:
//! override-redirect, geometry, stacking and the input shape (XWayland mode), or the Wayland
//! fallback. Run with `WAYLAND_DEBUG=client` to see a Wayland input region on the wire.
//! `cargo run --example area_smoke`

use std::time::Duration;

use castrel::area_window::{AreaWindow, Mode};
use gtk::prelude::*;
use gtk::{gdk, glib};
use x11rb::connection::Connection as _;
use x11rb::protocol::shape::{ConnectionExt as _, SK};
use x11rb::protocol::xproto::ConnectionExt as _;

fn main() -> anyhow::Result<()> {
    gtk::init()?;
    castrel::app::load_css();
    let display = gdk::Display::default().ok_or_else(|| anyhow::anyhow!("no display"))?;
    let monitor =
        display.monitors().item(0).and_downcast::<gdk::Monitor>().ok_or_else(|| anyhow::anyhow!("no monitor"))?;
    let overlay = AreaWindow::new();
    overlay.show(&monitor);
    let main_loop = glib::MainLoop::new(None, false);
    glib::timeout_add_local_once(Duration::from_millis(1500), {
        let main_loop = main_loop.clone();
        move || main_loop.quit()
    });
    main_loop.run();

    println!("mode={:?} status=\"{}\"", overlay.mode, castrel::app::area_text(&overlay.selector, overlay.mode));
    println!("widget={}x{} area={:?}", overlay.selector.width(), overlay.selector.height(), overlay.selector.area());
    if overlay.mode == Mode::XWayland {
        let xid = overlay.x11_window_id().ok_or_else(|| anyhow::anyhow!("no X window"))?;
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let attrs = conn.get_window_attributes(xid)?.reply()?;
        let geo = conn.get_geometry(xid)?.reply()?;
        let tree = conn.query_tree(root)?.reply()?;
        let position = tree.children.iter().position(|&w| w == xid);
        let shape = conn.shape_get_rectangles(xid, SK::INPUT)?.reply()?;
        println!(
            "x11: xid=0x{xid:x} override_redirect={} map_state={:?} geometry={}x{}+{}+{} stacking={:?}/{} (last = top) input_rects={}",
            attrs.override_redirect,
            attrs.map_state,
            geo.width,
            geo.height,
            geo.x,
            geo.y,
            position,
            tree.children.len(),
            shape.rectangles.len()
        );
    }
    overlay.window.destroy();
    Ok(())
}
