//! The Camera page: the live preview inline at the top, then the camera, its format
//! and resolution, and the look of the camera window (shape, mirror, size, zoom); Show Camera in
//! the bottom bar opens that window, which the screencast records. One camera at a time; the INI
//! keys stay.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use castrel_core::camera_modes::{self, Mode};
use gtk::glib;

use crate::camera::{self, CameraDevice, Shape, VideoEvent, VideoWindow};
use crate::i18n::tr;
use crate::log;
use crate::widgets;

/// The shape toggles: name, icon, tooltip, INI key.
const SHAPES: [(&str, &str, &str, &str); 3] = [
    ("rectangle", "castrel-shape-rectangle-symbolic", "Rectangle", "toolButton_camera_view_rectangle"),
    ("circle", "castrel-shape-circle-symbolic", "Circle", "toolButton_camera_view_circle"),
    ("ellipse", "castrel-shape-ellipse-symbolic", "Ellipse", "toolButton_camera_view_ellipse"),
];

/// The chosen camera's id.
const CAMERA_KEY: &str = "comboBoxCamera";

/// What the preview says while the camera is off.
const OFF_TEXT: &str = "Show Camera opens the camera in its own window, which the screencast records";

/// The inline preview's height.
const PREVIEW_HEIGHT: i32 = 270;

/// The window width, in percent of the camera's width.
const SIZE: (f64, f64) = (25.0, 100.0);
/// Zoom, in tenths: 1.0× to 4.0×.
const ZOOM: (f64, f64) = (10.0, 40.0);

type OnChanged = Box<dyn Fn(bool)>;

pub struct CameraPage {
    pub root: adw::ToolbarView,
    devices: Vec<CameraDevice>,
    modes: Vec<Vec<Mode>>,
    camera: adw::ComboRow,
    format: adw::ComboRow,
    resolution: adw::ComboRow,
    shapes: adw::ToggleGroup,
    mirror_horizontal: gtk::ToggleButton,
    mirror_vertical: gtk::ToggleButton,
    size: gtk::Scale,
    zoom: gtk::Scale,
    show: gtk::Button,
    preview_stack: gtk::Stack,
    preview_frame: gtk::AspectFrame,
    preview_picture: gtk::Picture,
    off: adw::StatusPage,
    /// Format and resolution text per camera id, as the settings keep them.
    choices: RefCell<HashMap<String, (String, String)>>,
    /// Set while the page refills a combo row, so the change is not taken as the user's.
    filling: Cell<bool>,
    window: RefCell<Option<VideoWindow>>,
    /// Called with on/off whenever the camera window opens or closes (the tray's item).
    on_changed: RefCell<Vec<OnChanged>>,
}

/// An action row whose suffix is a slider showing its value with `format`.
fn scale_row(title: &str, range: (f64, f64), step: f64, format: fn(f64) -> String) -> (adw::ActionRow, gtk::Scale) {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, range.0, range.1, step);
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Left);
    scale.set_format_value_func(move |_, value| format(value));
    scale.set_hexpand(true);
    scale.set_width_request(200);
    scale.add_css_class("numeric");
    scale.update_property(&[gtk::accessible::Property::Label(title)]);
    let row = adw::ActionRow::builder().title(title).build();
    widgets::suffix(&row, &scale);
    (row, scale)
}

fn flat_toggle(icon: &str, tooltip: &str) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).build();
    button.add_css_class("flat");
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    button
}

impl CameraPage {
    pub fn new() -> Rc<Self> {
        let devices = camera::list_cameras();
        let modes: Vec<Vec<Mode>> = devices.iter().map(CameraDevice::modes).collect();

        // The preview: the camera window's own picture while it is open.
        let off = adw::StatusPage::builder()
            .icon_name("camera-web-symbolic")
            .title(tr("Camera Off"))
            .description(tr(OFF_TEXT))
            .build();
        off.add_css_class("compact");
        let preview_picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).build();
        preview_picture.set_overflow(gtk::Overflow::Hidden);
        preview_picture.add_css_class("castrel-inline");
        let preview_frame = gtk::AspectFrame::new(0.5, 0.5, 16.0 / 9.0, false);
        preview_frame.set_child(Some(&preview_picture));
        let preview_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .height_request(PREVIEW_HEIGHT)
            .build();
        preview_stack.add_named(&off, Some("off"));
        preview_stack.add_named(&preview_frame, Some("on"));

        // Camera.
        let labels: Vec<String> = devices.iter().map(CameraDevice::label).collect();
        let camera = widgets::combo_row(&tr("Camera"), None, &labels.iter().map(String::as_str).collect::<Vec<_>>());
        let format = widgets::combo_row(&tr("Format"), None, &[]);
        let resolution = widgets::combo_row(&tr("Resolution"), None, &[]);
        let camera_group =
            widgets::group(Some(&tr("Camera")), &[camera.upcast_ref(), format.upcast_ref(), resolution.upcast_ref()]);

        // Look.
        let shapes = adw::ToggleGroup::builder().valign(gtk::Align::Center).build();
        for (name, icon, tooltip, _) in SHAPES {
            shapes.add(adw::Toggle::builder().name(name).icon_name(icon).tooltip(tr(tooltip)).build());
        }
        shapes.set_active_name(Some(SHAPES[0].0));
        let shape_row = adw::ActionRow::builder().title(tr("Shape")).build();
        widgets::suffix(&shape_row, &shapes);
        let mirror_horizontal = flat_toggle("object-flip-horizontal-symbolic", &tr("Mirror Horizontally"));
        let mirror_vertical = flat_toggle("object-flip-vertical-symbolic", &tr("Mirror Vertically"));
        let mirror_row = adw::ActionRow::builder().title(tr("Mirror")).build();
        widgets::suffix(&mirror_row, &mirror_horizontal);
        widgets::suffix(&mirror_row, &mirror_vertical);
        let (size_row, size) = scale_row(&tr("Size"), SIZE, 5.0, |value| format!("{value:.0}\u{202f}%"));
        size.set_value(SIZE.1);
        let (zoom_row, zoom) = scale_row(&tr("Zoom"), ZOOM, 1.0, |value| format!("{:.1}×", value / 10.0));
        zoom.set_value(ZOOM.0);
        let look = widgets::group(
            Some(&tr("Look")),
            &[shape_row.upcast_ref(), mirror_row.upcast_ref(), size_row.upcast_ref(), zoom_row.upcast_ref()],
        );

        let settings =
            widgets::settings_column(&[preview_stack.upcast_ref(), camera_group.upcast_ref(), look.upcast_ref()]);

        let show = widgets::pill(&tr("Show Camera"), Some("suggested-action"));
        let bar = widgets::pill_bar(&show);

        let root = adw::ToolbarView::new();
        if devices.is_empty() {
            let none = adw::StatusPage::builder()
                .icon_name("camera-web-symbolic")
                .title(tr("No Camera Found"))
                .description(tr("Connect a camera, then start Castrel again"))
                .build();
            root.set_content(Some(&none));
        } else {
            root.set_content(Some(&settings));
            root.add_bottom_bar(&bar);
        }

        let page = Rc::new(Self {
            root,
            devices,
            modes,
            camera,
            format,
            resolution,
            shapes,
            mirror_horizontal,
            mirror_vertical,
            size,
            zoom,
            show,
            preview_stack,
            preview_frame,
            preview_picture,
            off,
            choices: RefCell::default(),
            filling: Cell::new(false),
            window: RefCell::default(),
            on_changed: RefCell::default(),
        });
        page.fill_formats();
        page.wire();
        page
    }

    fn wire(self: &Rc<Self>) {
        self.camera.connect_selected_notify(widgets::while_alive(self, |this| {
            this.set_on(false);
            this.fill_formats();
        }));
        self.format.connect_selected_notify(widgets::while_alive(self, |this| this.mode_chosen(true)));
        self.resolution.connect_selected_notify(widgets::while_alive(self, |this| this.mode_chosen(false)));
        self.shapes.connect_active_name_notify(widgets::while_alive(self, |this| this.apply_view()));
        for button in [&self.mirror_horizontal, &self.mirror_vertical] {
            button.connect_toggled(widgets::while_alive(self, |this| this.apply_view()));
        }
        self.size.connect_value_changed(widgets::while_alive(self, |this| this.apply_size()));
        self.zoom.connect_value_changed(widgets::while_alive(self, |this| this.apply_zoom()));
        self.show.connect_clicked(widgets::while_alive(self, |this| this.toggle()));
    }

    /// The user picked a format (its resolutions refilled first) or a resolution: save it and
    /// restart the preview in it. Nothing while the rows are being filled.
    fn mode_chosen(self: &Rc<Self>, format: bool) {
        if self.filling.get() {
            return;
        }
        if format {
            self.fill_resolutions(None);
        }
        self.remember();
        self.restart();
    }

    fn current(&self) -> Option<usize> {
        let index = self.camera.selected() as usize;
        (index < self.devices.len()).then_some(index)
    }

    /// The chosen camera's formats, then its saved format and resolution.
    fn fill_formats(&self) {
        let Some(index) = self.current() else { return };
        let saved = self.choices.borrow().get(&self.devices[index].id).cloned();
        self.filling.set(true);
        widgets::set_combo_items(&self.format, &camera_modes::formats(&self.modes[index]));
        self.format.set_selected(0);
        if let Some((format, _)) = &saved {
            widgets::select_combo_text(&self.format, format);
        }
        self.filling.set(false);
        self.fill_resolutions(saved.as_ref().map(|(_, resolution)| resolution.as_str()));
    }

    /// The chosen format's resolutions ("1920 × 1080"), selecting the one whose stored settings text
    /// ("1920 x 1080 YUY2") is `wanted`.
    fn fill_resolutions(&self, wanted: Option<&str>) {
        let Some(index) = self.current() else { return };
        let format = widgets::combo_text(&self.format).unwrap_or_default();
        let sizes = camera_modes::resolutions(&self.modes[index], &format);
        let texts: Vec<String> = sizes.iter().map(|(width, height)| format!("{width} × {height}")).collect();
        self.filling.set(true);
        widgets::set_combo_items(&self.resolution, &texts.iter().map(String::as_str).collect::<Vec<_>>());
        let chosen = wanted.and_then(|wanted| {
            sizes.iter().position(|&(width, height)| camera_modes::resolution_text(width, height, &format) == wanted)
        });
        self.resolution.set_selected(chosen.unwrap_or(0) as u32);
        self.filling.set(false);
    }

    /// Keep the chosen camera's format and resolution for the settings, in the stored text form.
    fn remember(&self) {
        let (Some(index), Some(mode)) = (self.current(), self.mode()) else { return };
        let resolution = camera_modes::resolution_text(mode.width, mode.height, &mode.format);
        self.choices.borrow_mut().insert(self.devices[index].id.clone(), (mode.format, resolution));
    }

    /// The mode in the format and resolution rows.
    fn mode(&self) -> Option<Mode> {
        let index = self.current()?;
        let format = widgets::combo_text(&self.format)?;
        let (width, height) =
            *camera_modes::resolutions(&self.modes[index], &format).get(self.resolution.selected() as usize)?;
        Some(Mode { format, width, height })
    }

    fn shape(&self) -> Shape {
        match self.shapes.active_name().as_deref() {
            Some("circle") => Shape::Circle,
            Some("ellipse") => Shape::Ellipse,
            _ => Shape::Rectangle,
        }
    }

    /// Shape and mirror on the camera window and the inline preview.
    fn apply_view(&self) {
        let ratio = self.mode().map_or(16.0 / 9.0, |mode| mode.width as f32 / mode.height.max(1) as f32);
        let shape = self.shape();
        self.preview_frame.set_ratio(if shape == Shape::Circle { 1.0 } else { ratio });
        for (class, on) in [("castrel-circle", shape == Shape::Circle), ("castrel-ellipse", shape == Shape::Ellipse)] {
            if on {
                self.preview_picture.add_css_class(class);
            } else {
                self.preview_picture.remove_css_class(class);
            }
        }
        if let Some(window) = self.window.borrow().as_ref() {
            window.set_shape(shape, ratio);
            window.set_mirror(self.mirror_horizontal.is_active(), self.mirror_vertical.is_active());
        }
    }

    fn apply_size(&self) {
        let width = self.mode().map_or(640, |mode| mode.width);
        if let Some(window) = self.window.borrow().as_ref() {
            window.set_width((f64::from(width) * self.size.value() / 100.0).round() as i32);
        }
    }

    /// Zoom z cuts width/2 × (1 − 1/z) from each side.
    fn apply_zoom(&self) {
        let Some(mode) = self.mode() else { return };
        let side = (f64::from(mode.width) / 2.0 * (1.0 - ZOOM.0 / self.zoom.value().max(ZOOM.0))).round() as i32;
        if let Some(window) = self.window.borrow().as_ref() {
            window.set_zoom(side, mode.width, mode.height);
        }
    }

    /// Re-open the camera window after its mode changed (off, then on).
    fn restart(self: &Rc<Self>) {
        if self.window.borrow().is_some() {
            self.set_on(false);
            self.set_on(true);
        }
    }

    pub fn is_on(&self) -> bool {
        self.window.borrow().is_some()
    }

    /// Show Camera or Hide Camera (the pill, the tray).
    pub fn toggle(self: &Rc<Self>) {
        let on = !self.is_on();
        self.set_on(on);
    }

    pub fn connect_on(&self, callback: impl Fn(bool) + 'static) {
        self.on_changed.borrow_mut().push(Box::new(callback));
    }

    fn set_on(self: &Rc<Self>, on: bool) {
        self.open(on);
        let on = self.is_on();
        for callback in self.on_changed.borrow().iter() {
            callback(on);
        }
    }

    fn open(self: &Rc<Self>, on: bool) {
        self.close();
        self.preview_picture.set_paintable(None::<&gtk::gdk::Paintable>);
        self.preview_stack.set_visible_child_name("off");
        self.show.set_label(&tr("Show Camera"));
        self.show.add_css_class("suggested-action");
        let Some(index) = self.current() else { return };
        if !on {
            return;
        }
        let mode = self.mode();
        let on_event = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |event: VideoEvent| {
                let text = match event {
                    VideoEvent::Error(text) => format!("{}: {text}", tr("Camera error")),
                    VideoEvent::Eos => tr("The camera stream ended"),
                };
                log::line(format!("[Camera] {text}"));
                this.set_on(false);
                this.off.set_description(Some(&text));
            }
        );
        match VideoWindow::camera(&self.devices[index], mode.as_ref(), on_event) {
            Ok(window) => {
                window.window.connect_close_request(glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    #[upgrade_or]
                    glib::Propagation::Stop,
                    move |_| {
                        this.set_on(false);
                        glib::Propagation::Stop
                    }
                ));
                log::line(format!("[Camera] on: {} {mode:?}", self.devices[index].label()));
                self.off.set_description(Some(&tr(OFF_TEXT)));
                self.preview_picture.set_paintable(Some(&window.paintable));
                self.preview_stack.set_visible_child_name("on");
                self.show.set_label(&tr("Hide Camera"));
                self.show.remove_css_class("suggested-action");
                *self.window.borrow_mut() = Some(window);
                self.apply_view();
                self.apply_size();
                self.apply_zoom();
            }
            Err(err) => {
                log::line(format!("[Camera] failed: {err:#}"));
                self.off.set_description(Some(&format!("{}: {err:#}", tr("The camera did not open"))));
            }
        }
    }

    /// Restore shape, mirror and each camera's format and resolution.
    pub fn load_settings(&self) {
        use crate::settings::{self, MAIN};
        if let Some(index) =
            settings::string(MAIN, CAMERA_KEY).and_then(|id| self.devices.iter().position(|device| device.id == id))
        {
            self.camera.set_selected(index as u32);
        }
        if let Some((name, ..)) = SHAPES.iter().find(|(.., key)| settings::bool(MAIN, key) == Some(true)) {
            self.shapes.set_active_name(Some(name));
        }
        for (button, key) in [
            (&self.mirror_vertical, "toolButtonCameraMirrorVertical"),
            (&self.mirror_horizontal, "toolButtonCameraMirrorHorizontal"),
        ] {
            if let Some(value) = settings::bool(MAIN, key) {
                button.set_active(value);
            }
        }
        {
            let mut choices = self.choices.borrow_mut();
            for device in &self.devices {
                let get = |key: &str| settings::string(MAIN, &format!("{key}{}", device.id));
                if let (Some(format), Some(resolution)) =
                    (get("comboBoxCameraPixelformatVideoID_"), get("comboBoxCameraResolutionVideoID_"))
                {
                    choices.insert(device.id.clone(), (format, resolution));
                }
            }
        }
        self.fill_formats();
    }

    pub fn save_settings(&self) {
        use crate::settings::{self, MAIN};
        let shape = self.shapes.active_name();
        for (name, .., key) in SHAPES {
            settings::set_bool(MAIN, key, shape.as_deref() == Some(name));
        }
        settings::set_bool(MAIN, "toolButtonCameraMirrorVertical", self.mirror_vertical.is_active());
        settings::set_bool(MAIN, "toolButtonCameraMirrorHorizontal", self.mirror_horizontal.is_active());
        self.remember();
        if let Some(index) = self.current() {
            settings::set_string(MAIN, CAMERA_KEY, &self.devices[index].id);
        }
        for (id, (format, resolution)) in self.choices.borrow().iter() {
            settings::set_string(MAIN, &format!("comboBoxCameraPixelformatVideoID_{id}"), format);
            settings::set_string(MAIN, &format!("comboBoxCameraResolutionVideoID_{id}"), resolution);
        }
    }

    /// Close the camera window with the main window.
    pub fn close(&self) {
        let previous = self.window.borrow_mut().take();
        if let Some(window) = previous {
            window.close();
        }
    }
}
