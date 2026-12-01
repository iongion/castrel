//! How Castrel says what happened (docs/interface.md): a toast while the window is on screen, a
//! desktop notification while it is hidden or minimized, an alert dialog for what went wrong.

use std::path::{Path, PathBuf};

use adw::prelude::*;
use gtk::gio;

use crate::i18n::tr;
use crate::log;

#[derive(Clone)]
pub struct Feedback {
    window: gtk::ApplicationWindow,
    toasts: adw::ToastOverlay,
}

/// Select `file` in the file manager.
pub fn show_in_folder(window: Option<&gtk::Window>, file: &Path) {
    let shown = file.display().to_string();
    gtk::FileLauncher::new(Some(&gio::File::for_path(file))).open_containing_folder(
        window,
        None::<&gio::Cancellable>,
        move |result| {
            if let Err(err) = result {
                log::line(format!("Can not show {shown} in its folder: {err}"));
            }
        },
    );
}

impl Feedback {
    pub fn new(window: &gtk::ApplicationWindow, toasts: &adw::ToastOverlay) -> Self {
        Self { window: window.clone(), toasts: toasts.clone() }
    }

    /// Out of sight: minimized, hidden, or not shown at all.
    pub fn hidden(&self) -> bool {
        !self.window.is_visible() || self.window.is_suspended()
    }

    /// A toast; with `file`, its button shows the file in its folder.
    pub fn toast(&self, title: &str, file: Option<&Path>) {
        let toast = adw::Toast::new(title);
        // File and folder names are shown as written, never read as markup.
        toast.set_use_markup(false);
        if let Some(file) = file {
            toast.set_button_label(Some(&tr("Show in Folder")));
            let (file, window) = (file.to_owned(), self.window.clone());
            toast.connect_button_clicked(move |_| show_in_folder(Some(window.upcast_ref()), &file));
        }
        self.toasts.add_toast(toast);
    }

    /// A toast whose button opens `folder`.
    pub fn toast_folder(&self, title: &str, folder: &Path) {
        let toast = adw::Toast::new(title);
        toast.set_use_markup(false);
        toast.set_button_label(Some(&tr("Open Folder")));
        let (folder, window) = (folder.to_owned(), self.window.clone());
        toast.connect_button_clicked(move |_| crate::widgets::open_folder(&window, &folder));
        self.toasts.add_toast(toast);
    }

    /// An alert with Close; `heading` and `body` are English, translated here.
    pub fn alert(&self, heading: &str, body: &str) {
        log::line(format!("{heading}: {body}"));
        let dialog = adw::AlertDialog::new(Some(&tr(heading)), Some(&tr(body)));
        dialog.add_response("close", &tr("Close"));
        dialog.set_default_response(Some("close"));
        dialog.present(Some(&self.window));
    }

    /// An alert with Cancel and `action` (suggested); `then` runs on `action`.
    pub fn ask(&self, heading: &str, body: &str, action: &str, then: impl Fn() + 'static) {
        log::line(format!("{heading}: {body}"));
        let dialog = adw::AlertDialog::new(Some(&tr(heading)), Some(&tr(body)));
        dialog.add_response("cancel", &tr("Cancel"));
        dialog.add_response("go", &tr(action));
        dialog.set_response_appearance("go", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("go"));
        dialog.set_close_response("cancel");
        dialog.connect_response(Some("go"), move |_, _| then());
        dialog.present(Some(&self.window));
    }

    /// A desktop notification: `title`, `body`, a click opens `open` (a folder or a file), and
    /// `buttons` (label, `app.*` action, path).
    pub fn notify(
        &self,
        id: &str,
        title: &str,
        body: &str,
        open: Option<(&str, &Path)>,
        buttons: &[(&str, &str, PathBuf)],
    ) {
        let Some(app) = self.window.application() else { return };
        let notification = gio::Notification::new(&tr(title));
        notification.set_body(Some(body));
        if let Some((action, path)) = open {
            notification.set_default_action_and_target_value(action, Some(&path.to_string_lossy().to_variant()));
        }
        for (label, action, path) in buttons {
            notification.add_button_with_target_value(&tr(label), action, Some(&path.to_string_lossy().to_variant()));
        }
        app.send_notification(Some(id), &notification);
    }
}
