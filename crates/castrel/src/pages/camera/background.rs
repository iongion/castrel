//! Background controls and asynchronously loaded still images.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use anyhow::Result;
use castrel_core::camera_matte::Image;
use gtk::{gdk, gio, glib};

use crate::i18n::tr;
use crate::matte::{Background, read_image};
use crate::{log, settings, widgets};

const MODES: [(&str, &str); 5] =
    [("off", "Off"), ("blur", "Blur"), ("color", "Solid Color"), ("image", "Image"), ("cutout", "Cutout")];
const DEFAULT_COLOR: &str = "#26282a";

pub(super) struct BackgroundControls {
    pub(super) group: adw::PreferencesGroup,
    mode: adw::ComboRow,
    color: gtk::ColorDialogButton,
    color_row: adw::ActionRow,
    open: gtk::Button,
    image_row: adw::ActionRow,
    image: RefCell<Option<Arc<Image>>>,
    uri: RefCell<Option<glib::GString>>,
    request: Cell<u64>,
    changed: OnceCell<Box<dyn Fn()>>,
}

impl BackgroundControls {
    pub(super) fn new() -> Rc<Self> {
        let mode = adw::ComboRow::builder().title(tr("Effect")).build();
        let labels: Vec<_> = MODES.iter().map(|(_, label)| tr(label)).collect();
        let labels: Vec<_> = labels.iter().map(String::as_str).collect();
        mode.set_model(Some(&gtk::StringList::new(&labels)));

        let color = gtk::ColorDialogButton::new(Some(
            gtk::ColorDialog::builder().title(tr("Background Color")).with_alpha(false).build(),
        ));
        color.set_rgba(&gdk::RGBA::parse(DEFAULT_COLOR).expect("default color is valid"));
        color.update_property(&[gtk::accessible::Property::Label(&tr("Background Color"))]);
        let color_row = adw::ActionRow::builder().title(tr("Color")).activatable_widget(&color).visible(false).build();
        widgets::suffix(&color_row, &color);

        let open = gtk::Button::builder().label(tr("Choose Image…")).build();
        let image_row = adw::ActionRow::builder()
            .title(tr("Image"))
            .subtitle(tr("No image selected"))
            .activatable_widget(&open)
            .visible(false)
            .build();
        widgets::suffix(&image_row, &open);

        let controls = Rc::new(Self {
            group: widgets::group(
                Some(&tr("Background")),
                &[mode.upcast_ref(), color_row.upcast_ref(), image_row.upcast_ref()],
            ),
            mode,
            color,
            color_row,
            open,
            image_row,
            image: RefCell::default(),
            uri: RefCell::default(),
            request: Cell::default(),
            changed: OnceCell::new(),
        });
        controls.mode.connect_selected_notify(widgets::while_alive(&controls, |this| {
            this.color_row.set_visible(this.key() == "color");
            this.image_row.set_visible(this.key() == "image");
            this.changed();
        }));
        controls.color.connect_rgba_notify(widgets::while_alive(&controls, |this| this.changed()));
        controls.open.connect_clicked(widgets::while_alive(&controls, |this| this.pick()));
        controls
    }

    fn key(&self) -> &'static str {
        MODES.get(self.mode.selected() as usize).map_or("off", |(key, _)| key)
    }

    fn rgb(&self) -> [u8; 3] {
        let color = self.color.rgba();
        [color.red(), color.green(), color.blue()].map(|channel| (channel * 255.0).round() as u8)
    }

    pub(super) fn current(&self) -> Background {
        match self.key() {
            "blur" => Background::Blur,
            "color" => Background::Color(self.rgb()),
            "image" => Background::Image(self.image.borrow().clone()),
            "cutout" => Background::Cutout,
            _ => Background::Off,
        }
    }

    pub(super) fn connect_changed(&self, callback: impl Fn() + 'static) {
        let _ = self.changed.set(Box::new(callback));
    }

    fn changed(&self) {
        if let Some(callback) = self.changed.get() {
            callback();
        }
    }

    pub(super) fn status(&self, error: &str) {
        if error.is_empty() {
            self.mode.set_subtitle("");
        } else {
            log::line(format!("[Camera] Background: {error}"));
            self.mode.set_subtitle(&tr("Camera background effect unavailable"));
        }
    }

    fn pick(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&tr("Images")));
        filter.add_pixbuf_formats();
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog =
            gtk::FileDialog::builder().title(tr("Choose Background Image")).filters(&filters).modal(true).build();
        if let Some(uri) = self.uri.borrow().as_ref() {
            dialog.set_initial_file(Some(&gio::File::for_uri(uri)));
        }
        dialog.open(
            widgets::window_of(&self.image_row).as_ref(),
            None::<&gio::Cancellable>,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |result| {
                    if let Ok(file) = result {
                        this.load_image(file);
                    }
                }
            ),
        );
    }

    fn load_image(self: &Rc<Self>, file: gio::File) {
        let request = self.request.get().wrapping_add(1);
        self.request.set(request);
        self.image_row.set_subtitle(&tr("Loading image…"));
        let complete = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |file: gio::File, result: Result<Arc<Image>>| {
                if this.request.get() != request {
                    return;
                }
                match result {
                    Ok(image) => {
                        this.image.replace(Some(image));
                        this.uri.replace(Some(file.uri()));
                        this.image_row.set_subtitle(
                            &file.basename().map_or_else(String::new, |p| p.to_string_lossy().into_owned()),
                        );
                        this.changed();
                    }
                    Err(error) => {
                        log::line(format!("[Camera] Background image: {error:#}"));
                        this.image_row.set_subtitle(&tr("Could not load background image"));
                    }
                }
            }
        );
        glib::spawn_future_local(async move {
            let result = read_image(&file).await;
            complete(file, result);
        });
    }

    pub(super) fn load(self: &Rc<Self>) {
        use settings::MAIN;
        if let Some(color) =
            settings::string(MAIN, "cameraBackgroundColor").and_then(|value| gdk::RGBA::parse(value).ok())
        {
            self.color.set_rgba(&color);
        }
        if let Some(uri) = settings::string(MAIN, "cameraBackgroundImage").filter(|uri| !uri.is_empty()) {
            self.uri.replace(Some(uri.as_str().into()));
            self.load_image(gio::File::for_uri(&uri));
        }
        if let Some(mode) = settings::string(MAIN, "cameraBackground")
            && let Some(index) = MODES.iter().position(|(key, _)| *key == mode)
        {
            self.mode.set_selected(index as u32);
        }
    }

    pub(super) fn save(&self) {
        use settings::MAIN;
        settings::set_string(MAIN, "cameraBackground", self.key());
        let [r, g, b] = self.rgb();
        settings::set_string(MAIN, "cameraBackgroundColor", &format!("#{r:02x}{g:02x}{b:02x}"));
        if let Some(uri) = self.uri.borrow().as_ref() {
            settings::set_string(MAIN, "cameraBackgroundImage", uri);
        }
    }
}
