//! Camera controls, capture tile and the optional presenter mirror.

mod background;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use castrel_core::camera_layout::{ANCHORS, Edge, MAX_SIZE, MIN_SIZE, Placement};
use castrel_core::camera_modes::{self, Mode};
use gtk::glib;

use self::background::BackgroundControls;
use crate::camera::{self, CameraDevice, Shape, VideoEvent, VideoWindow};
use crate::camera_layout_widget::{CameraLayout, POSITION_LABELS};
use crate::camera_tile::CameraOverlay;
use crate::i18n::tr;
use crate::log;
use crate::widgets;

/// The shape toggles: name, icon, tooltip, INI key.
const SHAPES: [(&str, &str, &str, &str); 4] = [
    ("rectangle", "castrel-shape-rectangle-symbolic", "Rectangle", "toolButton_camera_view_rectangle"),
    ("rounded", "castrel-shape-rounded-symbolic", "Rounded Rectangle", "toolButton_camera_view_rounded"),
    ("circle", "castrel-shape-circle-symbolic", "Circle", "toolButton_camera_view_circle"),
    ("ellipse", "castrel-shape-ellipse-symbolic", "Ellipse", "toolButton_camera_view_ellipse"),
];

const EFFECTS: [(&str, &str); 3] =
    [("Border", "cameraOverlayBorder"), ("Shadow", "cameraOverlayShadow"), ("Accent Ring", "cameraOverlayRing")];

/// The chosen camera's id.
const CAMERA_KEY: &str = "comboBoxCamera";

/// Zoom, in tenths: 1.0× to 4.0×.
const ZOOM: (f64, f64) = (10.0, 40.0);

type OnChanged = Box<dyn Fn(bool)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CapturePreview {
    Idle,
    Hidden,
    Window,
}

pub struct CameraPage {
    pub root: adw::ToolbarView,
    devices: Vec<CameraDevice>,
    modes: Vec<Vec<Mode>>,
    camera: adw::ComboRow,
    format: adw::ComboRow,
    resolution: adw::ComboRow,
    shapes: adw::ToggleGroup,
    effects: [adw::SwitchRow; 3],
    background: Rc<BackgroundControls>,
    mirror_horizontal: gtk::ToggleButton,
    mirror_vertical: gtk::ToggleButton,
    size: gtk::Scale,
    zoom: gtk::Scale,
    show: gtk::Button,
    layout: CameraLayout,
    position: adw::ComboRow,
    status: gtk::Label,
    controls: gtk::Widget,
    in_recordings: adw::SwitchRow,
    placement: Cell<Placement>,
    syncing_placement: Cell<bool>,
    /// Format and resolution text per camera id, as the settings keep them.
    choices: RefCell<HashMap<String, (String, String)>>,
    /// Set while the page refills a combo row, so the change is not taken as the user's.
    filling: Cell<bool>,
    window: RefCell<Option<VideoWindow>>,
    mirror_on: Cell<bool>,
    capture_preview: Cell<CapturePreview>,
    region_grab: Cell<bool>,
    keep_for_capture: Cell<bool>,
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

        let layout = CameraLayout::default();
        let status = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).css_classes(["error"]).build();
        layout.root.append(&status);
        let positions = POSITION_LABELS[..ANCHORS.len()].iter().map(|name| tr(name)).collect::<Vec<_>>();
        let position =
            widgets::combo_row(&tr("Position"), None, &positions.iter().map(String::as_str).collect::<Vec<_>>());
        let (size_row, size) =
            scale_row(&tr("Size"), (MIN_SIZE.into(), MAX_SIZE.into()), 1.0, |value| format!("{value:.0}\u{202f}%"));
        size_row.set_subtitle(&tr("Percent of the recorded frame width"));
        let layout_rows = widgets::group(None, &[position.upcast_ref(), size_row.upcast_ref()]);

        // Camera.
        let labels: Vec<String> = devices.iter().map(CameraDevice::label).collect();
        let camera = widgets::combo_row(&tr("Camera"), None, &labels.iter().map(String::as_str).collect::<Vec<_>>());
        let format = widgets::combo_row(&tr("Format"), None, &[]);
        let resolution = widgets::combo_row(&tr("Resolution"), None, &[]);
        let in_recordings = adw::SwitchRow::builder()
            .title(tr("In Recordings"))
            .subtitle(tr("Add the camera to recordings and broadcasts"))
            .build();
        let camera_group = widgets::group(
            Some(&tr("Camera")),
            &[camera.upcast_ref(), format.upcast_ref(), resolution.upcast_ref(), in_recordings.upcast_ref()],
        );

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
        let (zoom_row, zoom) = scale_row(&tr("Zoom"), ZOOM, 1.0, |value| format!("{:.1}×", value / 10.0));
        zoom.set_value(ZOOM.0);
        let effects = EFFECTS.map(|(title, _)| adw::SwitchRow::builder().title(tr(title)).build());
        let look = widgets::group(
            Some(&tr("Look")),
            &[
                shape_row.upcast_ref(),
                mirror_row.upcast_ref(),
                zoom_row.upcast_ref(),
                effects[0].upcast_ref(),
                effects[1].upcast_ref(),
                effects[2].upcast_ref(),
            ],
        );
        let background = BackgroundControls::new();

        let settings = widgets::settings_column(&[
            layout.root.upcast_ref(),
            layout_rows.upcast_ref(),
            camera_group.upcast_ref(),
            look.upcast_ref(),
            background.group.upcast_ref(),
        ]);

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
            effects,
            background,
            mirror_horizontal,
            mirror_vertical,
            size,
            zoom,
            show,
            layout,
            position,
            status,
            controls: settings.upcast(),
            in_recordings,
            placement: Cell::default(),
            syncing_placement: Cell::new(false),
            choices: RefCell::default(),
            filling: Cell::new(false),
            window: RefCell::default(),
            mirror_on: Cell::new(false),
            capture_preview: Cell::new(CapturePreview::Idle),
            region_grab: Cell::new(false),
            keep_for_capture: Cell::new(false),
            on_changed: RefCell::default(),
        });
        page.fill_formats();
        page.set_placement(Placement::default());
        page.apply_view();
        page.wire();
        page
    }

    fn wire(self: &Rc<Self>) {
        self.camera.connect_selected_notify(widgets::while_alive(self, |this| {
            this.set_on(false);
            this.fill_formats();
            this.apply_view();
        }));
        self.format.connect_selected_notify(widgets::while_alive(self, |this| this.mode_chosen(true)));
        self.resolution.connect_selected_notify(widgets::while_alive(self, |this| this.mode_chosen(false)));
        self.shapes.connect_active_name_notify(widgets::while_alive(self, |this| this.apply_view()));
        for effect in &self.effects {
            effect.connect_active_notify(widgets::while_alive(self, |this| this.apply_view()));
        }
        let style = adw::StyleManager::default();
        style.connect_accent_color_notify(widgets::while_alive(self, |this| this.apply_view()));
        style.connect_dark_notify(widgets::while_alive(self, |this| this.apply_view()));
        for button in [&self.mirror_horizontal, &self.mirror_vertical] {
            button.connect_toggled(widgets::while_alive(self, |this| this.apply_view()));
        }
        self.zoom.connect_value_changed(widgets::while_alive(self, |this| this.apply_zoom()));
        self.size.connect_value_changed(widgets::while_alive(self, |this| {
            if !this.syncing_placement.get() {
                this.set_placement(Placement { size: this.size.value() as i32, ..this.placement.get() });
            }
        }));
        self.position.connect_selected_notify(widgets::while_alive(self, |this| {
            if !this.syncing_placement.get()
                && let Some(&(edge, along)) = ANCHORS.get(this.position.selected() as usize)
            {
                this.set_placement(this.placement.get().at(edge, along));
            }
        }));
        self.layout.connect_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |placement| this.set_placement(placement)
        ));
        self.background.connect_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move || this.apply_background()
        ));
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
        self.apply_view();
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
        self.shapes.active_name().as_deref().and_then(Shape::from_key).unwrap_or_default()
    }

    /// Camera shape in the layout and shape and mirror on the presenter window.
    fn apply_view(&self) {
        let aspect = self.mode().map_or((16, 9), |mode| (mode.width.max(1) as u32, mode.height.max(1) as u32));
        let shape = self.shape();
        self.layout.set_tile_shape(shape, aspect);
        if let Some(window) = self.window.borrow().as_ref() {
            let [border, shadow, ring] = &self.effects;
            let style = camera::themed_style(shape, border.is_active(), shadow.is_active(), ring.is_active());
            window.set_style(style, aspect.0 as f32 / aspect.1 as f32);
            window.set_mirror(self.mirror_horizontal.is_active(), self.mirror_vertical.is_active());
        }
    }

    fn apply_background(&self) {
        if let Some(window) = self.window.borrow().as_ref() {
            window.set_background(self.background.current());
        }
    }

    fn set_placement(&self, placement: Placement) {
        let placement = placement.at(placement.edge, placement.along);
        let preset = placement.preset();
        let custom = ANCHORS.len() as u32;
        self.syncing_placement.set(true);
        self.placement.set(placement);
        self.size.set_value(f64::from(placement.size));
        if let Some(model) = self.position.model().and_downcast::<gtk::StringList>() {
            if preset.is_none() && model.n_items() == custom {
                model.append(&tr(POSITION_LABELS[ANCHORS.len()]));
            } else if preset.is_some() && model.n_items() > custom {
                model.remove(custom);
            }
        }
        self.position.set_selected(preset.map_or(custom, |index| index as u32));
        self.syncing_placement.set(false);
        self.layout.set_placement(placement);
    }

    pub fn set_frame_source(&self, source: &str, size: Option<(i32, i32)>) {
        self.layout.set_source(source, size);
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
        if self.is_on() {
            self.close();
            self.set_on(true);
        }
    }

    pub fn is_on(&self) -> bool {
        self.mirror_on.get()
    }

    /// Show Camera or Hide Camera (the pill, the tray).
    pub fn toggle(self: &Rc<Self>) {
        if self.preview_allowed() {
            self.set_on(!self.is_on());
        }
    }

    pub fn connect_on(&self, callback: impl Fn(bool) + 'static) {
        self.on_changed.borrow_mut().push(Box::new(callback));
    }

    fn set_on(self: &Rc<Self>, on: bool) {
        let on = on && self.open().map_err(|error| self.camera_error(&format!("{error:#}"))).is_ok();
        self.mirror_on.set(on);
        if !on && !self.keep_for_capture.get() {
            self.close();
        }
        self.update_preview();
        for callback in self.on_changed.borrow().iter() {
            callback(on);
        }
    }

    fn open(self: &Rc<Self>) -> anyhow::Result<()> {
        if self.window.borrow().is_some() {
            return Ok(());
        }
        let index = self.current().ok_or_else(|| anyhow::anyhow!("{}", tr("No Camera Found")))?;
        let mode = self.mode();
        let on_event = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |event: VideoEvent| {
                let text = match event {
                    VideoEvent::Error(text) => format!("{}: {text}", tr("Camera error")),
                    VideoEvent::Eos => tr("The camera stream ended"),
                    VideoEvent::TileStatus(error) => {
                        this.background.status(&error);
                        return;
                    }
                };
                this.keep_for_capture.set(false);
                this.set_on(false);
                this.camera_error(&text);
            }
        );
        let window = VideoWindow::camera(&self.devices[index], mode.as_ref(), on_event)?;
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
        self.status.set_visible(false);
        *self.window.borrow_mut() = Some(window);
        self.apply_view();
        self.apply_background();
        self.apply_zoom();
        Ok(())
    }

    fn camera_error(&self, text: &str) {
        log::line(format!("[Camera] {text}"));
        self.status.set_label(text);
        self.status.set_visible(true);
    }

    fn preview_allowed(&self) -> bool {
        self.capture_preview.get() != CapturePreview::Hidden && !self.region_grab.get()
    }

    pub fn preview_visible(&self) -> bool {
        self.preview_allowed() && self.is_on()
    }

    fn update_preview(&self) {
        let allowed = self.preview_allowed();
        let window = self.window.borrow();
        let visible = self.preview_visible();
        let live = visible && self.capture_preview.get() == CapturePreview::Idle;
        if let Some(window) = window.as_ref() {
            window.window.set_visible(visible);
        }
        self.layout.set_live(window.as_ref().filter(|_| live).map(|window| window.tile.clone()));
        self.show.set_sensitive(allowed);
        self.show.set_label(&tr(if self.is_on() { "Hide Camera" } else { "Show Camera" }));
        if self.is_on() {
            self.show.remove_css_class("suggested-action");
        } else {
            self.show.add_css_class("suggested-action");
        }
    }

    pub fn begin_capture(&self) {
        self.capture_preview.set(CapturePreview::Hidden);
        self.controls.set_sensitive(false);
        self.update_preview();
    }

    pub fn window_capture_started(&self) {
        self.capture_preview.set(CapturePreview::Window);
        self.update_preview();
    }

    pub fn end_capture(&self) {
        self.capture_preview.set(CapturePreview::Idle);
        self.controls.set_sensitive(true);
        if self.keep_for_capture.replace(false) && !self.is_on() {
            self.close();
        }
        self.update_preview();
    }

    pub fn region_grab(&self, grabbing: bool) {
        self.region_grab.set(grabbing);
        self.update_preview();
    }

    pub fn capture_tile(self: &Rc<Self>) -> anyhow::Result<Option<CameraOverlay>> {
        if !self.in_recordings.is_active() {
            return Ok(None);
        }
        for element in ["imagefreeze", "overlaycomposition"] {
            anyhow::ensure!(gst::ElementFactory::find(element).is_some(), "{element} is missing");
        }
        self.open()?;
        self.keep_for_capture.set(true);
        self.update_preview();
        Ok(self.window.borrow().as_ref().map(|window| window.tile.overlay(self.placement.get())))
    }

    /// Restore shape, mirror and each camera's format and resolution.
    pub fn load_settings(&self) {
        use crate::settings::{self, MAIN};
        self.in_recordings.set_active(settings::bool(MAIN, "cameraInRecordings").unwrap_or(false));
        self.background.load();
        let defaults = Placement::default();
        let placement = Placement {
            edge: settings::string(MAIN, "cameraOverlayEdge")
                .as_deref()
                .and_then(Edge::from_key)
                .unwrap_or(defaults.edge),
            size: settings::int(MAIN, "cameraOverlaySize").unwrap_or(defaults.size).clamp(MIN_SIZE, MAX_SIZE),
            along: settings::int(MAIN, "cameraOverlayAlong").unwrap_or(defaults.along),
            margin: settings::int(MAIN, "cameraOverlayMargin").unwrap_or(defaults.margin),
        };
        self.set_placement(placement);
        self.zoom.set_value(settings::int(MAIN, "cameraZoom").map_or(ZOOM.0, f64::from));
        if let Some(index) =
            settings::string(MAIN, CAMERA_KEY).and_then(|id| self.devices.iter().position(|device| device.id == id))
        {
            self.camera.set_selected(index as u32);
        }
        if let Some((name, ..)) = SHAPES.iter().find(|(.., key)| settings::bool(MAIN, key) == Some(true)) {
            self.shapes.set_active_name(Some(name));
        }
        for (row, (_, key)) in self.effects.iter().zip(EFFECTS) {
            row.set_active(settings::bool(MAIN, key).unwrap_or(false));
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
        self.apply_view();
    }

    pub fn save_settings(&self) {
        use crate::settings::{self, MAIN};
        let placement = self.placement.get();
        settings::set_bool(MAIN, "cameraInRecordings", self.in_recordings.is_active());
        self.background.save();
        for (row, (_, key)) in self.effects.iter().zip(EFFECTS) {
            settings::set_bool(MAIN, key, row.is_active());
        }
        settings::set_string(MAIN, "cameraOverlayEdge", placement.edge.key());
        settings::set_int(MAIN, "cameraOverlaySize", placement.size);
        settings::set_int(MAIN, "cameraOverlayAlong", placement.along);
        settings::set_int(MAIN, "cameraOverlayMargin", placement.margin);
        settings::set_int(MAIN, "cameraZoom", self.zoom.value() as i32);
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
            self.background.status("");
        }
    }
}
