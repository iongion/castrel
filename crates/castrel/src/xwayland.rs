//! Windows above every window on GNOME: mutter keeps XWayland override-redirect windows above every
//! managed window, Wayland ones included, and honours their input shape (docs/overlays.md). The
//! area overlay, the countdown bubble and the pick card live there.

use anyhow::{Context, Result, anyhow, bail};
use castrel_core::area::{Monitor, Rect};
use gtk::gdk;
use gtk::prelude::*;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _};

thread_local! {
    /// The XWayland display, opened once: GDK keeps every opened display (and its X connection) until it is
    /// closed, so a display per countdown or pick card would pile up connections XWayland ends up refusing.
    static XWAYLAND: std::cell::OnceCell<Option<gdk::Display>> = const { std::cell::OnceCell::new() };
}

/// The XWayland display (`DISPLAY`) with the app's styles, and its name: where Castrel puts the
/// windows that stay above every other (overlay, countdown, pick card). They need compositing to
/// be see-through.
pub fn xwayland_display() -> Result<(gdk::Display, String)> {
    let name = std::env::var("DISPLAY").context("DISPLAY is not set, no XWayland")?;
    let x11 = XWAYLAND
        .with(|cell| {
            cell.get_or_init(|| {
                let display = gdk::Display::open(Some(&name));
                // The app's styles once per display (each display has its own providers).
                if let Some(display) = &display {
                    crate::app::load_css_for(display);
                }
                display
            })
            .clone()
        })
        .with_context(|| format!("cannot open XWayland display {name}"))?;
    if !x11.is::<gdk_x11::X11Display>() {
        bail!("{name} is not an X11 display");
    }
    if !x11.is_composited() || !x11.is_rgba() {
        bail!("{name} has no compositing, the window could not be see-through");
    }
    Ok((x11, name))
}

/// The monitors of `display`.
pub fn monitors_of(display: &gdk::Display) -> Vec<gdk::Monitor> {
    let list = display.monitors();
    (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gdk::Monitor>()).collect()
}

/// The XWayland monitors in overlay coordinates. The stream scale comes from the Wayland monitor
/// with the same connector (its physical width over the overlay width), so it holds with or without
/// XWayland native scaling and with monitors at different scales.
pub fn overlay_monitors(x11: &gdk::Display, wayland: &gdk::Display) -> Vec<Monitor> {
    let wayland_monitors = monitors_of(wayland);
    monitors_of(x11)
        .into_iter()
        .map(|m| {
            let g = m.geometry();
            let connector = m.connector().map(|c| c.to_string()).unwrap_or_default();
            let stream_scale = wayland_monitors
                .iter()
                .find(|w| w.connector().as_deref() == Some(connector.as_str()))
                .map_or(m.scale(), |w| f64::from(w.geometry().width()) * w.scale() / f64::from(g.width()));
            Monitor { connector, bounds: Rect::new(g.x(), g.y(), g.width(), g.height()), stream_scale }
        })
        .collect()
}

/// A bubble of `size` above every other window (countdown, pick card): centred on the monitor named
/// `connector` (else the first one), `top` pixels below its top edge, or centred both ways.
pub fn bubble_window(
    title: &str,
    content: &impl IsA<gtk::Widget>,
    connector: Option<&str>,
    size: (i32, i32),
    top: Option<i32>,
) -> Result<gtk::Window> {
    let (x11, name) = xwayland_display()?;
    let monitors = monitors_of(&x11);
    let monitor = monitors
        .iter()
        .find(|m| connector.is_some_and(|c| m.connector().as_deref() == Some(c)))
        .or_else(|| monitors.first())
        .context("XWayland reports no monitor")?;
    let g = monitor.geometry();
    let (width, height) = size;
    let y = top.map_or(g.y() + (g.height() - height) / 2, |top| g.y() + top);
    let place = Rect::new(g.x() + (g.width() - width) / 2, y, width, height);
    let window = gtk::Window::builder().title(title).decorated(false).child(content).build();
    window.set_display(&x11);
    window.add_css_class("castrel-bubble");
    window.set_default_size(width, height);
    make_override_redirect(&window, &name, place)?;
    Ok(window)
}

/// Make the realized X window override-redirect and place it over `desktop` (overlay units).
pub fn make_override_redirect(window: &gtk::Window, display_name: &str, desktop: Rect) -> Result<()> {
    WidgetExt::realize(window);
    let surface = window.surface().context("overlay has no surface")?;
    let scale = surface.scale();
    let x11_surface = surface.downcast::<gdk_x11::X11Surface>().map_err(|_| anyhow!("overlay surface is not X11"))?;
    // The window manager never sees an override-redirect window, so it sends no frame-drawn
    // replies; GDK must not wait for them.
    x11_surface.set_frame_sync_enabled(false);
    // GTK clamps a toplevel to the monitor work area when it computes its size; the overlay must
    // cover every monitor, so set the size after GTK's own handler.
    let (width, height) = (desktop.width, desktop.height);
    let toplevel = x11_surface.dynamic_cast_ref::<gdk::Toplevel>().context("overlay surface is not a toplevel")?;
    gdk::prelude::ToplevelExtManual::connect_compute_size(toplevel, move |_, size| size.set_size(width, height));
    let xid = u32::try_from(x11_surface.xid()).context("X window id out of range")?;
    let (conn, _) = x11rb::connect(Some(display_name)).context("connect to XWayland")?;
    conn.change_window_attributes(xid, &ChangeWindowAttributesAux::new().override_redirect(1))?.check()?;
    let px = |v: i32| (f64::from(v) * scale).round() as i32;
    let aux = ConfigureWindowAux::new()
        .x(px(desktop.x))
        .y(px(desktop.y))
        .width(px(desktop.width).max(1).unsigned_abs())
        .height(px(desktop.height).max(1).unsigned_abs());
    conn.configure_window(xid, &aux)?.check()?;
    conn.flush()?;
    Ok(())
}
