//! Application setup: id, style sheet, startup log and the main window.

use gtk::gdk;
use gtk::prelude::*;

use crate::area_window::{AreaSelector, Mode};
use crate::log;
use crate::pages::screen::has_element;

/// The application id.
pub const APP_ID: &str = "io.github.iongion.Castrel";

/// Set by Restart on the language banner: `main` starts Castrel again once this run has ended.
pub static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set by a real quit (Quit, the status icon's Quit, Restart): closing the window then ends Castrel
/// even when it closes to the status icon. Cleared when the quit is cancelled.
pub static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Close `window` and end Castrel (a recording asks first, as closing does).
pub fn quit(window: &impl IsA<gtk::Window>) {
    QUITTING.store(true, std::sync::atomic::Ordering::Relaxed);
    window.close();
}

/// A quit the user took back: the next close hides to the status icon again, and no restart.
pub fn quit_cancelled() {
    QUITTING.store(false, std::sync::atomic::Ordering::Relaxed);
    RESTART.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// The app's CSS on `display` (each display has its own style providers).
pub fn load_css_for(display: &gdk::Display) {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

pub fn load_css() {
    if let Some(display) = gdk::Display::default() {
        load_css_for(&display);
    }
}

/// What a status line says about the area: its monitor, its rectangle in that monitor's stream
/// pixels, and whether the overlay stays on top.
pub fn area_text(selector: &AreaSelector, mode: Mode) -> String {
    let (connector, p) = selector.placement();
    let connector = if connector.is_empty() { "?".to_owned() } else { connector };
    let how = match mode {
        Mode::XWayland => "on top, all monitors",
        Mode::Wayland => "this monitor only, windows can cover it",
    };
    format!("{connector}: x {} y {}, {} x {} px ({how})", p.x, p.y, p.width, p.height)
}

/// The log's startup lines: versions, session, folders and which elements are installed.
fn log_system_info() {
    let env = |key: &str| std::env::var(key).unwrap_or_default();
    log::line(format!("Version: {}", env!("CARGO_PKG_VERSION")));
    log::line(format!("Locale: {}", gtk::glib::language_names().first().map(ToString::to_string).unwrap_or_default()));
    log::line(format!("Language: {}", crate::i18n::current()));
    log::line(format!("GTK: {}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()));
    log::line(gst::version_string());
    log::line(format!("Running on: {}", env("XDG_SESSION_TYPE")));
    log::line(format!("Desktop: {}", env("XDG_CURRENT_DESKTOP")));
    if env("XDG_CURRENT_DESKTOP") == "KDE" {
        log::line(format!("KDE Version: {}", env("KDE_SESSION_VERSION")));
    }
    log::line(format!("LogPath: {}", log::path().display()));
    log::line(format!("Default Videopath: {}", crate::pages::screen::default_video_folder().display()));
    log::line(format!("Default Picturepath: {}", crate::pages::snapshot::default_picture_folder().display()));
    let mark = |element: &str| if has_element(element) { "+" } else { "-" };
    log::line("--- Screencast: Video formats ---");
    for format in castrel_core::formats::FORMATS {
        log::line(format!("{} {} ({})", mark(format.muxer), format.muxer, format.suffix));
    }
    log::line("--- Screencast: Audio encoder ---");
    for encoder in castrel_core::formats::audio_encoders() {
        log::line(format!("{} {encoder}", mark(encoder)));
    }
}

pub fn build_ui(app: &adw::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    // Before anything can make a portal call (docs/desktop.md).
    crate::portal::register();
    load_css();
    crate::settings::load();
    let system = gtk::glib::language_names();
    let system: Vec<&str> = system.iter().map(|name| name.as_str()).collect();
    let chosen = crate::settings::string(crate::settings::MAIN, crate::i18n::SETTING);
    crate::i18n::init(crate::i18n::pick(chosen.as_deref(), &system));
    crate::notify::install_actions(app.upcast_ref());
    log_system_info();
    crate::window::build(app).present();
}
