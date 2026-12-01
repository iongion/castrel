//! The Screencast page: the settings body while idle, a status page while
//! the system dialog, the window pick or the start waits, the recording page while recording or
//! paused, a saving page while the file closes; under it the bottom bar with Start Recording, or
//! Stop Recording and Pause.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;

use super::screen::ScreenSettings;
use crate::i18n::tr;
use crate::widgets;

/// Whether the encoder test allows recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoders {
    Testing,
    Ready,
    None,
}

pub struct ScreencastPage {
    pub root: adw::ToolbarView,
    pub screen: Rc<ScreenSettings>,
    pub start: gtk::Button,
    pub stop: gtk::Button,
    pub pause: gtk::ToggleButton,
    /// "No working video encoder", with Details (the Formats and Encoders dialog).
    pub encoder_banner: adw::Banner,
    /// While a broadcast runs: why Start Recording is off.
    busy_banner: adw::Banner,
    blocked: Cell<bool>,
    encoders: Cell<Encoders>,
    stages: widgets::Stages,
    /// Recording and paused: a dot, the word, the time, then size and free space.
    live: widgets::LiveStatus,
}

impl ScreencastPage {
    pub fn build() -> Self {
        let screen = ScreenSettings::new();
        let live = widgets::LiveStatus::new(&tr("Recording"));

        let controls = gtk::Box::builder().spacing(12).build();
        let stop = widgets::pill(&tr("Stop Recording"), Some("destructive-action"));
        let pause = gtk::ToggleButton::builder()
            .icon_name("media-playback-pause-symbolic")
            .tooltip_text(tr("Pause Recording"))
            .valign(gtk::Align::Center)
            .build();
        pause.add_css_class("circular");
        pause.add_css_class("castrel-pause");
        controls.append(&stop);
        controls.append(&pause);
        let stages =
            widgets::Stages::new(&screen.root, &live.root, &tr("Saving Recording…"), &tr("Start Recording"), &controls);

        let encoder_banner =
            adw::Banner::builder().title(tr("No working video encoder")).button_label(tr("Details")).build();
        let busy_banner = adw::Banner::new(&tr("Castrel is broadcasting. Stop the broadcast to record."));
        let root = adw::ToolbarView::new();
        root.add_top_bar(&busy_banner);
        root.add_top_bar(&encoder_banner);
        root.set_content(Some(stages.content()));
        root.add_bottom_bar(&stages.bar);
        let page = Self {
            root,
            screen,
            start: stages.start.clone(),
            stop,
            pause,
            encoder_banner,
            busy_banner,
            blocked: Cell::new(false),
            encoders: Cell::new(Encoders::Testing),
            stages,
            live,
        };
        page.show_idle(Encoders::Testing);
        page
    }

    /// The settings, with Start Recording (or the encoder test still running).
    pub fn show_idle(&self, encoders: Encoders) {
        self.encoders.set(encoders);
        self.stages.show_idle(encoders == Encoders::Testing);
        self.start.set_sensitive(encoders == Encoders::Ready && !self.blocked.get());
        self.start.set_tooltip_text((encoders == Encoders::None).then(|| tr("No working video encoder")).as_deref());
        self.encoder_banner.set_revealed(encoders == Encoders::None);
    }

    /// While a broadcast runs (one at a time): Start Recording off, and a banner says why.
    pub fn set_blocked(&self, blocked: bool) {
        self.blocked.set(blocked);
        self.busy_banner.set_revealed(blocked);
        self.start.set_sensitive(self.encoders.get() == Encoders::Ready && !blocked);
    }

    /// A spinner page with `title` and `description` while something outside the window decides.
    pub fn show_waiting(&self, title: &str, description: &str) {
        self.stages.show_waiting(title, description);
    }

    pub fn show_recording(&self, paused: bool) {
        self.stages.show_running();
        self.live.show(&tr(if paused { "Paused" } else { "Recording" }), !paused);
        self.pause.set_active(paused);
        self.pause.set_icon_name(if paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        self.pause.set_tooltip_text(Some(&tr(if paused { "Resume Recording" } else { "Pause Recording" })));
    }

    pub fn show_saving(&self) {
        self.stages.show_closing();
    }

    /// The recording page's time and its line under it (size, free space).
    pub fn set_progress(&self, time: &str, detail: &str) {
        self.live.set_progress(time, detail);
    }
}
