//! The app log: every line goes to standard output and to one file per run, which the Log page
//! shows (folder `<config>/castrel/log`).

use std::fs::{self, File};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use gtk::glib;

struct LogFile {
    path: PathBuf,
    file: Option<File>,
}

fn log_file() -> &'static Mutex<LogFile> {
    static LOG: OnceLock<Mutex<LogFile>> = OnceLock::new();
    LOG.get_or_init(|| {
        let stamp = glib::DateTime::now_local()
            .and_then(|now| now.format("%Y-%m-%d_%H-%M-%S"))
            .map(|text| text.to_string())
            .unwrap_or_default();
        let path = folder().join(format!("castrel-{stamp}.log"));
        let file = fs::create_dir_all(folder()).and_then(|()| File::create(&path)).ok();
        Mutex::new(LogFile { path, file })
    })
}

/// Where the log files are kept.
pub fn folder() -> PathBuf {
    glib::user_config_dir().join("castrel").join("log")
}

/// This run's log file.
pub fn path() -> PathBuf {
    log_file().lock().map(|log| log.path.clone()).unwrap_or_default()
}

/// Append one line, prefixed with the app name.
pub fn line(text: impl AsRef<str>) {
    let text = format!("[castrel] {}", text.as_ref());
    // Never `println!`: it panics when stdout is gone (a terminal closed under a running Castrel).
    let _ = writeln!(std::io::stdout().lock(), "{text}");
    if let Ok(mut log) = log_file().lock()
        && let Some(file) = log.file.as_mut()
    {
        let _ = writeln!(file, "{text}");
    }
}

/// The log file as written so far.
pub fn read() -> String {
    fs::read_to_string(path()).unwrap_or_default()
}
