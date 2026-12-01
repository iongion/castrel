//! The countdown before recording: an osd disc with an accent ring
//! and the seconds left, a Cancel pill under it, in a window above every other (an XWayland
//! override-redirect window, like the area overlay), so it shows while Castrel is hidden. Without
//! XWayland a plain window, where Escape also cancels.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;

use crate::i18n::tr;
use crate::xwayland::bubble_window;

const WIDTH: i32 = 240;
const HEIGHT: i32 = 290;

type Done = Box<dyn FnOnce(bool)>;

/// The bubble: the disc with the seconds left, and Cancel under it.
pub fn bubble(seconds: i32) -> (gtk::Box, gtk::Label, gtk::Button) {
    let digits = gtk::Label::builder().label(seconds.to_string()).vexpand(true).valign(gtk::Align::Center).build();
    digits.add_css_class("castrel-disc-digits");
    digits.add_css_class("numeric");
    let disc = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(200)
        .height_request(200)
        .halign(gtk::Align::Center)
        .build();
    disc.add_css_class("osd");
    disc.add_css_class("castrel-disc");
    disc.append(&digits);
    let cancel = gtk::Button::builder().label(tr("Cancel")).halign(gtk::Align::Center).build();
    cancel.add_css_class("osd");
    cancel.add_css_class("pill");
    let content =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).valign(gtk::Align::Center).build();
    content.append(&disc);
    content.append(&cancel);
    (content, digits, cancel)
}

/// Count down `seconds` on the monitor `connector`; `done(true)` at zero, `done(false)` on Cancel.
/// The returned function cancels it (Escape in the main window).
pub fn run(seconds: i32, connector: Option<&str>, done: impl FnOnce(bool) + 'static) -> Rc<dyn Fn()> {
    let done: Rc<RefCell<Option<Done>>> = Rc::new(RefCell::new(Some(Box::new(done))));
    let started = Instant::now();
    let total = Duration::from_secs(seconds.max(1) as u64);

    let (content, digits, cancel) = bubble(seconds);

    let window = bubble_window(&tr("Countdown"), &content, connector, (WIDTH, HEIGHT), None).unwrap_or_else(|err| {
        crate::log::line(format!("Countdown above all windows: {err:#}; using a plain window"));
        let window = gtk::Window::builder()
            .title(tr("Countdown"))
            .decorated(false)
            .resizable(false)
            .default_width(WIDTH)
            .default_height(HEIGHT)
            .child(&content)
            .build();
        window.add_css_class("castrel-bubble");
        window
    });

    let finish = glib::clone!(
        #[strong]
        done,
        #[weak_allow_none]
        window,
        move |ok: bool| {
            if let Some(done) = done.borrow_mut().take() {
                if let Some(window) = window {
                    window.destroy();
                }
                done(ok);
            }
        }
    );
    cancel.connect_clicked({
        let finish = finish.clone();
        move |_| finish(false)
    });
    crate::widgets::on_escape(&window, {
        let finish = finish.clone();
        move || finish(false)
    });
    window.connect_close_request({
        let finish = finish.clone();
        move |_| {
            finish(false);
            glib::Propagation::Proceed
        }
    });

    let tick = finish.clone();
    glib::timeout_add_local(
        Duration::from_millis(100),
        glib::clone!(
            #[weak]
            digits,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move || {
                let elapsed = started.elapsed();
                if elapsed >= total {
                    tick(true);
                    return glib::ControlFlow::Break;
                }
                digits.set_text(&(seconds - elapsed.as_secs() as i32).to_string());
                glib::ControlFlow::Continue
            }
        ),
    );
    window.present();
    Rc::new(move || finish(false))
}
