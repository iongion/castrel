//! The window pick card: an osd card at the top centre, in an XWayland
//! override-redirect window above every window. Clicking it never moves the keyboard focus
//! (mutter does not focus override-redirect windows), so the user clicks the window to record,
//! then Record here, and mutter records the focused window. Once picked it shows the window's size
//! and the countdown, with Pick Again.
//!
//! Without XWayland there is no such window, and the caller uses the portal list instead.

use std::cell::RefCell;

use anyhow::Result;
use gtk::prelude::*;

use crate::i18n::tr;
use crate::xwayland::bubble_window;

const WIDTH: i32 = 460;
const HEIGHT: i32 = 150;
/// Below GNOME's top bar.
const TOP: i32 = 56;

pub struct PickCard {
    window: gtk::Window,
    title: gtk::Label,
    detail: gtk::Label,
    pub record: gtk::Button,
    pub cancel: gtk::Button,
    pub pick_again: gtk::Button,
    /// The picked window's size, for the countdown line.
    picked: RefCell<String>,
}

fn pill(label: &str, classes: &[&str]) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    for class in classes {
        button.add_css_class(class);
    }
    button
}

impl PickCard {
    /// Show the card at the top middle of the monitor named `connector`, else the first one.
    pub fn show(connector: Option<&str>, start: &str) -> Result<Self> {
        let title = gtk::Label::new(None);
        title.add_css_class("title-4");
        title.set_xalign(0.0);
        let detail = gtk::Label::new(None);
        detail.add_css_class("dimmed");
        detail.add_css_class("numeric");
        detail.set_wrap(true);
        detail.set_xalign(0.0);
        detail.set_vexpand(true);
        detail.set_valign(gtk::Align::Start);
        let pick_again = pill(&tr("Pick Again"), &["osd", "pill"]);
        pick_again.set_visible(false);
        let cancel = pill(&tr("Cancel"), &["osd", "pill"]);
        let record = pill(start, &["pill", "suggested-action"]);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&pick_again);
        buttons.append(&cancel);
        buttons.append(&record);
        let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
        card.add_css_class("osd");
        card.add_css_class("castrel-card");
        card.append(&title);
        card.append(&detail);
        card.append(&buttons);

        let window = bubble_window("Castrel", &card, connector, (WIDTH, HEIGHT), Some(TOP))?;
        let card = Self { window, title, detail, record, cancel, pick_again, picked: RefCell::default() };
        card.set_picking();
        card.window.present();
        Ok(card)
    }

    pub fn set_text(&self, title: &str, detail: &str) {
        self.title.set_text(title);
        self.detail.set_text(detail);
    }

    /// Waiting for the click on a window.
    pub fn set_picking(&self) {
        self.set_text(
            &tr("Click the Window to Record"),
            &tr("Then press Record. Castrel records the window that has the keyboard focus."),
        );
        self.record.set_visible(true);
        self.record.set_sensitive(true);
        self.pick_again.set_visible(false);
    }

    /// A window is picked; `size` is "1920 × 1080".
    pub fn set_picked(&self, size: &str) {
        *self.picked.borrow_mut() = size.to_owned();
        self.set_text(&tr("Window Picked"), size);
        self.record.set_visible(false);
        self.pick_again.set_visible(true);
    }

    /// "1920 × 1080 · Recording in 3 s".
    pub fn set_countdown(&self, seconds: i32) {
        let left = tr("Recording in {} s").replace("{}", &seconds.to_string());
        let picked = self.picked.borrow();
        let detail = if picked.is_empty() { left } else { format!("{picked} · {left}") };
        self.set_text(&tr("Window Picked"), &detail);
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
