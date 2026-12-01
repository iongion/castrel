//! The application actions desktop notifications use: their buttons
//! run while Castrel's window may be hidden, so they take a path as their target.

use gtk::prelude::*;
use gtk::{gio, glib};

/// `app.open-folder(s)` shows a folder, `app.open-file(s)` opens a file in its app,
/// `app.show-file(s)` selects a file in the file manager.
pub fn install_actions(app: &gtk::Application) {
    let path_action = |name: &str, run: fn(&str)| {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        action.connect_activate(move |_, parameter| {
            if let Some(path) = parameter.and_then(|value| value.get::<String>()) {
                run(&path);
            }
        });
        app.add_action(&action);
    };
    path_action("open-folder", launch);
    path_action("open-file", launch);
    path_action("show-file", |path| crate::feedback::show_in_folder(None, std::path::Path::new(path)));
}

/// Open `path` with its default app (a folder in the file manager).
fn launch(path: &str) {
    gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
        None::<&gtk::Window>,
        None::<&gio::Cancellable>,
        |_| {},
    );
}
