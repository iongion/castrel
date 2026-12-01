use adw::prelude::*;
use gtk::glib;

fn main() -> glib::ExitCode {
    castrel::probe::run_child_if_asked();
    if let Err(err) = gst::init() {
        eprintln!("GStreamer failed to start: {err}");
        return glib::ExitCode::FAILURE;
    }
    castrel::icons::register();
    let app = adw::Application::builder().application_id(castrel::app::APP_ID).build();
    app.connect_activate(castrel::app::build_ui);
    let code = app.run();
    if castrel::app::RESTART.load(std::sync::atomic::Ordering::Relaxed) {
        // This run has closed its window and saved its settings; the new one reads them.
        use std::os::unix::process::CommandExt as _;
        if let Ok(exe) = std::env::current_exe() {
            let err = std::process::Command::new(exe).exec();
            eprintln!("Castrel could not start again: {err}");
        }
    }
    code
}
