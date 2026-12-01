//! The Screenshot page: what to take (Screen, Window, Area, as on the Screencast page), delay, hide
//! window, pointer, then format, notification and folder; Take Screenshot in the bottom bar.
//! `bindings.rs` keeps its INI keys.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use castrel_core::controls::{SNAPSHOT_FORMAT, SNAPSHOT_WAIT};
use gtk::gdk_pixbuf::Pixbuf;
use gtk::glib;

use super::source::SourceChoice;
use crate::i18n::tr;
use crate::widgets::{self, Unit};

/// One entry of the Format row: a GdkPixbuf saver and the suffix its files get.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ImageFormat {
    label: String,
    /// GdkPixbuf's type name, for `savev`.
    kind: String,
    extension: String,
    /// Every suffix of the type, so a stored setting like "jpeg" still finds JPEG.
    extensions: Vec<String>,
}

/// The entry for a writable GdkPixbuf type, or `None` for ICO (screenshots are larger than the
/// 256 px it can hold).
fn image_format(kind: &str, extensions: &[&str]) -> Option<ImageFormat> {
    if kind == "ico" || extensions.is_empty() {
        return None;
    }
    let label = match kind {
        "jxl" => "JPEG XL".to_owned(),
        "webp" => "WebP".to_owned(),
        _ => kind.to_uppercase(),
    };
    let extension = ["jpg", kind].into_iter().find(|wanted| extensions.contains(wanted)).unwrap_or(extensions[0]);
    Some(ImageFormat {
        label,
        kind: kind.to_owned(),
        extension: extension.to_owned(),
        extensions: extensions.iter().map(|&suffix| suffix.to_owned()).collect(),
    })
}

/// The image types GTK can write, one per type (not one per suffix), by label.
fn image_formats() -> Vec<ImageFormat> {
    let mut formats: Vec<ImageFormat> = Pixbuf::formats()
        .iter()
        .filter(|format| format.is_writable())
        .filter_map(|format| {
            let kind = format.name()?;
            let extensions = format.extensions();
            image_format(&kind, &extensions.iter().map(|suffix| suffix.as_str()).collect::<Vec<_>>())
        })
        .collect();
    formats.sort_by(|a, b| a.label.cmp(&b.label));
    formats.dedup_by(|a, b| a.kind == b.kind);
    formats
}

/// The default picture folder: the XDG Pictures folder, else home.
pub fn default_picture_folder() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Pictures).unwrap_or_else(glib::home_dir)
}

/// Where screenshots go: GNOME's Screenshots folder in Pictures when there is one, else Pictures.
fn default_screenshot_folder() -> PathBuf {
    let pictures = default_picture_folder();
    let screenshots = pictures.join("Screenshots");
    if screenshots.is_dir() { screenshots } else { pictures }
}

pub struct SnapshotPage {
    pub root: adw::ToolbarView,
    pub wait: adw::SpinRow,
    pub hide_window: adw::SwitchRow,
    pub show_pointer: adw::SwitchRow,
    /// What to take: Screen, Window or Area, and the row for it.
    pub choice: SourceChoice,
    pub format: adw::ComboRow,
    formats: Vec<ImageFormat>,
    pub show_in_systray: adw::SwitchRow,
    folder_row: adw::ActionRow,
    folder: Rc<RefCell<PathBuf>>,
}

impl SnapshotPage {
    pub fn build() -> Self {
        // What to take.
        let choice = SourceChoice::default();

        // Capture.
        let wait = widgets::spin_row_with_reset(
            &tr("Delay"),
            Some(&tr("Wait before the screenshot")),
            SNAPSHOT_WAIT,
            Unit::Tenths,
        );
        let hide_window = widgets::switch_row(&tr("Hide Window"), Some(&tr("Keep Castrel out of the screenshot")));
        let show_pointer = widgets::switch_row(&tr("Show Pointer"), None);
        let capture = widgets::group(
            Some(&tr("Capture")),
            &[wait.upcast_ref(), hide_window.upcast_ref(), show_pointer.upcast_ref()],
        );

        // Output.
        let formats = image_formats();
        let labels: Vec<&str> = formats.iter().map(|format| format.label.as_str()).collect();
        let format = widgets::combo_row(&tr("Format"), None, &labels);
        widgets::searchable(&format);
        let show_in_systray = widgets::switch_row(&tr("Notification"), Some(&tr("Notify when a screenshot is saved")));
        show_in_systray.set_active(true);
        let folder_row = adw::ActionRow::builder().title(tr("Screenshots Folder")).use_markup(false).build();
        let open = widgets::icon_button("folder-open-symbolic", &tr("Open Screenshots Folder"));
        widgets::suffix(&folder_row, &open);
        folder_row.set_activatable_widget(Some(&open));
        let output = widgets::group(
            Some(&tr("Output")),
            &[format.upcast_ref(), show_in_systray.upcast_ref(), folder_row.upcast_ref()],
        );

        let body = widgets::settings_column(&[
            choice.sources.upcast_ref(),
            choice.group.upcast_ref(),
            capture.upcast_ref(),
            output.upcast_ref(),
        ]);

        // The bottom bar: the same action as the sidebar header's camera button.
        let take = widgets::pill(&tr("Take Screenshot"), Some("suggested-action"));
        take.set_action_name(Some("win.screenshot"));
        let bar = widgets::pill_bar(&take);

        let root = adw::ToolbarView::new();
        root.set_content(Some(&body));
        root.add_bottom_bar(&bar);

        let page = Self {
            root,
            wait,
            hide_window,
            show_pointer,
            choice,
            format,
            formats,
            show_in_systray,
            folder_row,
            folder: Rc::new(RefCell::new(default_screenshot_folder())),
        };
        page.select_format(SNAPSHOT_FORMAT);
        if let Some(png) = page.formats.iter().find(|format| format.extension == SNAPSHOT_FORMAT) {
            widgets::reset_combo(&page.format, &png.label, &tr("Reset"));
        }
        page.update_folder_row();
        open.connect_clicked({
            let folder = page.folder.clone();
            move |button| widgets::open_folder(button, &folder.borrow())
        });
        page
    }

    fn selected_format(&self) -> Option<&ImageFormat> {
        self.formats.get(self.format.selected() as usize)
    }

    /// The suffix of the chosen image type ("png", "jpg"); also its INI value.
    pub fn extension(&self) -> String {
        self.selected_format().map_or_else(|| SNAPSHOT_FORMAT.to_owned(), |format| format.extension.clone())
    }

    /// GdkPixbuf's type name for the chosen format.
    pub fn pixbuf_kind(&self) -> String {
        self.selected_format().map_or_else(|| SNAPSHOT_FORMAT.to_owned(), |format| format.kind.clone())
    }

    /// Choose the type that writes `extension` (any of its suffixes).
    pub fn select_format(&self, extension: &str) {
        let extension = extension.to_lowercase();
        if let Some(index) = self.formats.iter().position(|format| format.extensions.contains(&extension)) {
            self.format.set_selected(index as u32);
        }
    }

    pub fn folder(&self) -> PathBuf {
        self.folder.borrow().clone()
    }

    /// The folder the last screenshot went to.
    pub fn set_folder(&self, folder: &Path) {
        *self.folder.borrow_mut() = folder.to_owned();
        self.update_folder_row();
    }

    fn update_folder_row(&self) {
        self.folder_row.set_subtitle(&widgets::tilde(&self.folder.borrow()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_entry_per_type_with_the_usual_suffix() {
        let jpeg = image_format("jpeg", &["jpeg", "jpe", "jpg"]).unwrap();
        assert_eq!((jpeg.label.as_str(), jpeg.extension.as_str()), ("JPEG", "jpg"));
        assert!(jpeg.extensions.contains(&"jpeg".to_owned()));
        let tiff = image_format("tiff", &["tiff", "tif"]).unwrap();
        assert_eq!((tiff.label.as_str(), tiff.extension.as_str()), ("TIFF", "tiff"));
        let png = image_format("png", &["png"]).unwrap();
        assert_eq!((png.label.as_str(), png.extension.as_str()), ("PNG", "png"));
        assert_eq!(image_format("jxl", &["jxl"]).unwrap().label, "JPEG XL");
        assert_eq!(image_format("webp", &["webp"]).unwrap().label, "WebP");
    }

    #[test]
    fn ico_is_not_offered() {
        assert_eq!(image_format("ico", &["ico", "cur"]), None);
    }
}
