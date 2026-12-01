//! Save Page Images: shows each sidebar page in
//! turn, 600 ms apart, grabs the window and saves `Castrel-<n>.png` in the picture folder, then
//! opens that folder.
//!
//! Differences, on purpose: the images keep the monitor scale (sharp at 200 %), they walk the
//! sidebar pages instead of the Screencast tabs, the window's own header bars stand in for the
//! drawn title bar, and the sidebar goes back to the page it was on.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

use crate::log;
use crate::pages::snapshot::default_picture_folder;
use crate::widgets;

const STEP: Duration = Duration::from_millis(600);

/// The window's content as a texture, with rounded corners, at the window's scale.
fn grab(window: &gtk::Window) -> Option<gdk::Texture> {
    let content = window.child()?;
    let bounds = content.compute_bounds(window)?;
    let scale = window.surface().map_or(1.0, |surface| surface.scale()) as f32;

    let snapshot = gtk::Snapshot::new();
    snapshot.scale(scale, scale);
    let whole = graphene::Rect::new(0.0, 0.0, bounds.width(), bounds.height());
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(whole, 12.0));
    // The window paints its shadow, background and content; keep only the content's rectangle.
    snapshot.translate(&graphene::Point::new(-bounds.x(), -bounds.y()));
    snapshot.push_clip(&bounds);
    let paintable = gtk::WidgetPaintable::new(Some(window));
    paintable.snapshot(&snapshot, f64::from(paintable.intrinsic_width()), f64::from(paintable.intrinsic_height()));
    snapshot.pop();
    snapshot.pop();
    let node = snapshot.to_node()?;
    let renderer = window.native()?.renderer()?;
    Some(renderer.render_texture(&node, None))
}

fn save(window: &gtk::Window, path: &Path) -> bool {
    match grab(window).map(|texture| texture.save_to_png(path)) {
        Some(Ok(())) => true,
        Some(Err(err)) => {
            log::line(format!("Can not save {}: {err}", path.display()));
            false
        }
        None => {
            log::line("Can not grab the window");
            false
        }
    }
}

/// Run the tour over `sidebar`'s pages: `trigger` is off meanwhile, `saved` hears where the images
/// went after each one.
pub fn create(sidebar: &adw::Sidebar, trigger: &impl IsA<gtk::Widget>, saved: impl Fn(&Path) + 'static) {
    let Some(window) = trigger.root().and_downcast::<gtk::Window>() else { return };
    let trigger = trigger.clone().upcast::<gtk::Widget>();
    trigger.set_sensitive(false);
    let folder: PathBuf = default_picture_folder();
    let back_to = sidebar.selected();
    let pages = sidebar.items().n_items();
    let shown = Rc::new(Cell::new(false));
    let files = Rc::new(Cell::new(0));
    let sidebar = sidebar.clone();
    let mut next = 0;
    glib::timeout_add_local(STEP, move || {
        // Grab the page shown on the last tick, now that it is laid out and drawn.
        if shown.take() {
            let path = folder.join(format!("Castrel-{}.png", files.get()));
            if save(&window, &path) {
                files.set(files.get() + 1);
                saved(&folder);
            }
        }
        if next < pages {
            sidebar.set_selected(next);
            next += 1;
            shown.set(true);
            return glib::ControlFlow::Continue;
        }
        sidebar.set_selected(back_to);
        trigger.set_sensitive(true);
        log::line(format!("Page images: {} saved in {}", files.get(), folder.display()));
        widgets::open_folder(&trigger, &folder);
        glib::ControlFlow::Break
    });
}
