//! The Log page: this run's log in a monospace view that follows the file while the
//! page is shown; Open Log Folder and Copy sit in the page header.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::tr;
use crate::log;
use crate::widgets;

pub struct LogPage {
    pub root: adw::ToastOverlay,
    /// Header buttons, shown while this page is.
    pub folder: gtk::Button,
    pub copy: gtk::Button,
    view: gtk::TextView,
    scroller: gtk::ScrolledWindow,
    /// Bytes of the log file the view shows.
    shown: Rc<Cell<usize>>,
    /// Whether the view sticks to the end: true until the reader scrolls up.
    follow: Rc<Cell<bool>>,
}

impl LogPage {
    pub fn build() -> Self {
        let view = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(12)
            .right_margin(12)
            .build();
        let scroller = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();
        let root = adw::ToastOverlay::new();
        root.set_child(Some(&scroller));

        let folder = widgets::icon_button("folder-open-symbolic", &tr("Open Log Folder"));
        folder.connect_clicked(|button| widgets::open_folder(button, &log::folder()));
        let copy = widgets::icon_button("edit-copy-symbolic", &tr("Copy Log"));
        copy.connect_clicked({
            let root = root.clone();
            move |button| {
                button.clipboard().set_text(&log::read());
                root.add_toast(adw::Toast::new(&tr("Log copied")));
            }
        });

        let page = Self { root, folder, copy, view, scroller, shown: Rc::default(), follow: Rc::new(Cell::new(true)) };
        // Stick to the end: scrolling up stops it, reaching the end again starts it. The text view's
        // own layout moves the adjustment too, so only the reader's wheel turns following off.
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll({
            let follow = page.follow.clone();
            move |_, _, dy| {
                if dy < 0.0 {
                    follow.set(false);
                }
                glib::Propagation::Proceed
            }
        });
        page.view.add_controller(wheel);
        let adjustment = page.scroller.vadjustment();
        adjustment.connect_value_changed({
            let follow = page.follow.clone();
            move |adjustment| {
                if adjustment.value() + adjustment.page_size() >= adjustment.upper() - 2.0 {
                    follow.set(true);
                }
            }
        });
        // The view measures its lines lazily and gets its size after the page shows, so scroll
        // again each time the range changes.
        adjustment.connect_changed({
            let (view, follow) = (page.view.downgrade(), page.follow.clone());
            move |_| {
                if let Some(view) = view.upgrade()
                    && follow.get()
                {
                    scroll_to_end(&view);
                }
            }
        });
        // Read the file every second while the page is on screen.
        let (view, shown, follow) = (page.view.downgrade(), page.shown.clone(), page.follow.clone());
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(view) = view.upgrade() else { return glib::ControlFlow::Break };
            if view.is_mapped() {
                show(&view, &shown, follow.get());
            }
            glib::ControlFlow::Continue
        });
        page
    }

    /// Reload the log file and go to its end, when the page is chosen.
    pub fn refresh(&self) {
        self.follow.set(true);
        self.shown.set(usize::MAX);
        show(&self.view, &self.shown, true);
    }
}

/// Show the log when it grew, then its end when `follow`. The text view scrolls to the mark once
/// its lines are measured, which a direct adjustment change cannot wait for.
fn show(view: &gtk::TextView, shown: &Cell<usize>, follow: bool) {
    let text = log::read();
    if text.len() == shown.get() {
        return;
    }
    let old = shown.replace(text.len());
    let buffer = view.buffer();
    // Append what is new, so a reader scrolled up keeps their place.
    match text.get(old..) {
        Some(new) if old > 0 => buffer.insert(&mut buffer.end_iter(), new),
        _ => buffer.set_text(&text),
    }
    if follow {
        scroll_to_end(view);
    }
}

/// Scroll to the end mark (right gravity, so it stays after appended text).
fn scroll_to_end(view: &gtk::TextView) {
    let buffer = view.buffer();
    let end = buffer.mark("end").unwrap_or_else(|| buffer.create_mark(Some("end"), &buffer.end_iter(), false));
    view.scroll_to_mark(&end, 0.0, true, 0.0, 1.0);
}
