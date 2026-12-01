//! Settings in an INI file with stable key names: controls under group `castrel`, keyed by the
//! names `bindings.rs` lists, the area under
//! `AreaScreencast_wl`. File: `<config>/castrel/castrel.ini`. Audio devices are keyed by PipeWire
//! `node.name`, which stays the same between starts.

use std::cell::RefCell;
use std::path::PathBuf;

use gtk::glib;

/// Group of the control values.
pub const MAIN: &str = "castrel";
/// Group of the record area.
pub const AREA: &str = "AreaScreencast_wl";

pub struct Settings {
    file: glib::KeyFile,
    path: PathBuf,
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

fn path() -> PathBuf {
    glib::user_config_dir().join("castrel").join("castrel.ini")
}

/// Load the file; when the last run ticked "Reset all settings at the next start", start empty.
pub fn load() {
    let path = path();
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(&path, glib::KeyFileFlags::KEEP_COMMENTS);
    if file.boolean(MAIN, "checkBoxResetAtNextStart").unwrap_or(false) {
        crate::log::line("Settings reset as requested at the last start");
        let empty = glib::KeyFile::new();
        SETTINGS.with_borrow_mut(|slot| *slot = Some(Settings { file: empty, path }));
        return;
    }
    SETTINGS.with_borrow_mut(|slot| *slot = Some(Settings { file, path }));
}

fn with<T>(f: impl FnOnce(&Settings) -> T) -> Option<T> {
    SETTINGS.with_borrow(|slot| slot.as_ref().map(f))
}

pub fn bool(group: &str, key: &str) -> Option<bool> {
    with(|s| s.file.boolean(group, key).ok()).flatten()
}

pub fn int(group: &str, key: &str) -> Option<i32> {
    with(|s| s.file.integer(group, key).ok()).flatten()
}

pub fn string(group: &str, key: &str) -> Option<String> {
    with(|s| s.file.string(group, key).ok().map(|value| value.to_string())).flatten()
}

pub fn set_bool(group: &str, key: &str, value: bool) {
    with(|s| s.file.set_boolean(group, key, value));
}

pub fn set_int(group: &str, key: &str, value: i32) {
    with(|s| s.file.set_integer(group, key, value));
}

pub fn set_string(group: &str, key: &str, value: &str) {
    with(|s| s.file.set_string(group, key, value));
}

pub fn remove(group: &str, key: &str) {
    with(|s| s.file.remove_key(group, key).ok());
}

/// Write the file now.
pub fn save() {
    with(|s| {
        s.file.set_string(MAIN, "Version", env!("CARGO_PKG_VERSION"));
        if let Some(folder) = s.path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Err(err) = s.file.save_to_file(&s.path) {
            crate::log::line(format!("Can not save settings to {}: {err}", s.path.display()));
        }
    });
}

/// Every key of `group`.
pub fn keys(group: &str) -> Vec<String> {
    with(|s| s.file.keys(group).map(|keys| keys.iter().map(ToString::to_string).collect()).unwrap_or_default())
        .unwrap_or_default()
}
