//! Screenshots: one frame of the Screenshot page's source (Screen, Window, Area), captured as a
//! recording is, then Castrel's own file name, format and folder.

use super::*;

/// How long a screenshot waits for its frame.
pub(super) const GRAB_TIMEOUT: Duration = Duration::from_secs(5);
/// The least wait after the window or the pick card goes, so neither is in the picture.
pub(super) const SETTLE: Duration = Duration::from_millis(300);

impl Controller {
    /// Take Screenshot: the Screenshot page's source is captured as for a recording, then one frame
    /// is taken (`grab_snapshot`).
    pub fn take_snapshot(self: &Rc<Self>) {
        self.snapshot_copy.set(false);
        self.begin(Purpose::Snapshot);
    }

    /// Copy to Clipboard (the area toolbar): the same screenshot, to the clipboard instead of a file.
    pub fn copy_snapshot(self: &Rc<Self>) {
        self.snapshot_copy.set(true);
        self.begin(Purpose::Snapshot);
    }

    /// The capture is there: close the pick card, hide the window if asked (only while nothing
    /// else runs, which is always so here), wait the Delay, take one frame, save it, back to Idle.
    pub(super) fn grab_snapshot(self: &Rc<Self>) {
        self.close_card();
        if self.snapshot.hide_window.is_active() {
            self.window.minimize();
            self.minimized.set(true);
        }
        let tenths = widgets::spin_value(&self.snapshot.wait).clamp(SNAPSHOT_WAIT.min, SNAPSHOT_WAIT.max);
        let wait = Duration::from_millis(u64::try_from(tenths).unwrap_or(0) * 100).max(SETTLE);
        let (this, round) = (self.clone(), self.start_round.get());
        glib::timeout_add_local_once(wait, move || {
            if !this.still_starting(round) {
                return;
            }
            let source = this.capture.borrow().as_ref().map(Capture::source);
            let Some(source) = source else {
                log::line("Screenshot not taken: the capture is gone");
                this.aborted();
                return;
            };
            let (crop, area) = this.area_crop();
            let png = std::env::temp_dir().join(format!("castrel-{}.png", stamp("%Y-%m-%d_%H-%M-%S.%f")));
            let window = this.snapshot.choice.source() == SourceKind::Window;
            let launch =
                castrel_core::pipeline::Snapshot { source, crop, window, location: png.to_string_lossy().into_owned() }
                    .launch();
            log::line(format!("[Snapshot] {}", launch.describe()));
            glib::spawn_future_local(async move {
                let taken = crate::recorder::grab(&launch, area, GRAB_TIMEOUT).await;
                if !this.still_starting(round) {
                    let _ = std::fs::remove_file(&png);
                    return;
                }
                // Back to Idle first (the capture closed, the window shown), so the result shows in it.
                this.aborted();
                match taken {
                    Ok(()) if this.snapshot_copy.get() => match Pixbuf::from_file(&png) {
                        Ok(pixbuf) => this.copy_pixbuf(&pixbuf, &this.clipboard_display()),
                        Err(err) => this.alert("Could Not Copy the Screenshot", &err.to_string()),
                    },
                    Ok(()) => this.save_snapshot(&png, &this.snapshot.folder()),
                    Err(err) => {
                        log::line(format!("[Snapshot] Unable to take a screenshot: {err:#}"));
                        this.alert("Could Not Take the Screenshot", &format!("{err:#}"));
                    }
                }
                let _ = std::fs::remove_file(&png);
            });
        });
    }

    /// The display whose clipboard Castrel can set now: the area overlay's while it is shown (an
    /// XWayland window had the click; mutter passes its X11 selection on), else the main window's.
    fn clipboard_display(&self) -> gdk::Display {
        match self.overlay.borrow().as_ref() {
            Some(overlay) if self.snapshot.choice.source() == SourceKind::Area => WidgetExt::display(&overlay.window),
            _ => WidgetExt::display(&self.window),
        }
    }

    /// Put `pixbuf` on `display`'s clipboard, and say so.
    pub(super) fn copy_pixbuf(&self, pixbuf: &Pixbuf, display: &gdk::Display) {
        display.clipboard().set_texture(&gdk::Texture::for_pixbuf(pixbuf));
        log::line(format!("[Snapshot] {}x{} copied to the clipboard", pixbuf.width(), pixbuf.height()));
        if !self.feedback.hidden() {
            self.feedback.toast(&tr("Screenshot copied"), None);
        } else if self.snapshot.show_in_systray.is_active() {
            self.feedback.notify("castrel-screenshot", "Screenshot Copied", &tr("In the clipboard"), None, &[]);
        }
    }

    /// Save the picture at `original` in the chosen format in `folder`; `original` stays (its caller
    /// owns it).
    pub(super) fn save_snapshot(&self, original: &std::path::Path, folder: &std::path::Path) {
        match Pixbuf::from_file(original) {
            Ok(pixbuf) => self.save_pixbuf(&pixbuf, folder),
            Err(err) => {
                log::line(format!("[Snapshot] Can not read {}: {err}", original.display()));
                self.alert("Could Not Save the Screenshot", &err.to_string());
            }
        }
    }

    /// Save `pixbuf` in the chosen format in `folder`, and say so.
    pub(super) fn save_pixbuf(&self, pixbuf: &Pixbuf, folder: &std::path::Path) {
        let folder = folder.to_path_buf();
        let extension = self.snapshot.extension();
        let target = folder.join(format!("Castrel-{}.{extension}", stamp("%Y-%m-%d_%H-%M-%S.%f")));
        let kind = self.snapshot.pixbuf_kind();
        let saved = pixbuf.savev(&target, &kind, &[]).map_err(|err| err.to_string());
        match saved {
            Ok(()) => {
                log::line(format!("[Snapshot] Saved under: {}", target.display()));
                self.snapshot.set_folder(&folder);
                if !self.feedback.hidden() {
                    self.feedback.toast(&tr("Screenshot saved"), Some(&target));
                } else if self.snapshot.show_in_systray.is_active() {
                    let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    self.feedback.notify(
                        "castrel-screenshot",
                        "Screenshot Saved",
                        &name,
                        Some(("app.show-file", &target)),
                        &[("Open Folder", "app.open-folder", folder.clone())],
                    );
                }
            }
            Err(err) => {
                log::line(format!("[Snapshot] Can not save {}: {err}", target.display()));
                self.alert("Could Not Save the Screenshot", &err);
            }
        }
    }
}
