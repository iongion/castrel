//! The area overlay: a transparent window with a draggable frame.
//!
//! How it works:
//! - one XWayland override-redirect window spans every monitor and stays above all windows, so the
//!   area can move to another monitor (docs/overlays.md); without XWayland, a Wayland fullscreen window on
//!   one monitor;
//! - drawn with GSK render nodes at the monitor's scale (crisp at 200 %, no full-screen image);
//! - repaints go through the GTK frame clock, one per frame (repainting per pointer event lags
//!   behind the cursor at 4K);
//! - the look: a white frame with a thin dark outline, white round handles, a dark
//!   move disc with the size above it, a floating toolbar under the area (Record, Reset the Area,
//!   Close the Area, real buttons), and while recording a red frame with the time under it.

use std::cell::{Cell, OnceCell, RefCell};

use anyhow::{Context, Result};
use castrel_core::area::{self, DEFAULT_AREA, FRAME_WIDTH, HANDLE_RADIUS, Handle, Monitor, Rect};
use gtk::gdk;
use gtk::glib;
use gtk::graphene;
use gtk::gsk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use crate::widgets;
use crate::xwayland::{make_override_redirect, overlay_monitors, xwayland_display};

// Fixed osd colours, as the frame draws over other apps' content in any theme (docs/interface.md).
/// Adwaita's destructive red, the recording frame.
const RECORD_RED: gdk::RGBA = gdk::RGBA::new(0xe0 as f32 / 255.0, 0x1b as f32 / 255.0, 0x24 as f32 / 255.0, 1.0);
/// The osd background of the pills and the move disc.
const OSD: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.72);
const WHITE: gdk::RGBA = gdk::RGBA::new(1.0, 1.0, 1.0, 1.0);
/// The frame's thin dark outline, so the white line shows on light content too.
const OUTLINE: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.6);
/// The shadow under a handle.
const SHADOW: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.5);
/// A handle's radius, and while it is hovered, pressed or armed for the arrow keys.
const HANDLE_DOT: f32 = 10.0;
const HANDLE_DOT_ACTIVE: f32 = 12.0;
/// Space between the area and what sits under it (toolbar, recording pill).
const GAP: f64 = 12.0;

/// The selector an event controller of it belongs to.
fn selector_of(controller: &impl IsA<gtk::EventController>) -> Option<AreaSelector> {
    controller.widget().and_downcast()
}

/// Run a toolbar callback, if one is set.
fn run(callback: &RefCell<Option<Callback>>) {
    if let Some(callback) = callback.borrow().as_ref() {
        callback();
    }
}

fn circle(cx: f32, cy: f32, radius: f32) -> gsk::Path {
    let builder = gsk::PathBuilder::new();
    builder.add_circle(&graphene::Point::new(cx, cy), radius);
    builder.to_path()
}

fn cursor_name(handle: Handle) -> &'static str {
    match handle {
        Handle::TopLeft => "nw-resize",
        Handle::Top => "n-resize",
        Handle::TopRight => "ne-resize",
        Handle::Right => "e-resize",
        Handle::BottomRight => "se-resize",
        Handle::Bottom => "s-resize",
        Handle::BottomLeft => "sw-resize",
        Handle::Left => "w-resize",
        Handle::Move => "move",
    }
}

/// The four arrows on the move disc.
fn move_arrows(cx: f32, cy: f32) -> gsk::Path {
    let builder = gsk::PathBuilder::new();
    let (tail, tip, head) = (0.0, 12.0, 4.0);
    for (ux, uy) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0_f32, 0.0_f32)] {
        let (tx, ty) = (cx + ux * tip, cy + uy * tip);
        builder.move_to(cx - ux * tail, cy - uy * tail);
        builder.line_to(tx, ty);
        // Arrow head: two strokes back from the tip, at +/- 45 degrees.
        for (px, py) in [(-uy, ux), (uy, -ux)] {
            builder.move_to(tx, ty);
            builder.line_to(tx - (ux - px) * head, ty - (uy - py) * head);
        }
    }
    builder.to_path()
}

/// Space between a pill's text and its edge.
const LABEL_PAD: (f32, f32) = (12.0, 5.0);

/// Called with the logical area whenever it changes.
type ChangedCallback = Box<dyn Fn(Rect)>;
type Callback = Box<dyn Fn()>;

/// The floating toolbar under the area.
pub struct Toolbar {
    pub bar: gtk::Box,
    pub record: gtk::Button,
}

impl Toolbar {
    fn new() -> (Self, gtk::Button, gtk::Button) {
        let record = gtk::Button::with_label(&crate::i18n::tr("Record"));
        record.add_css_class("pill");
        record.add_css_class("suggested-action");
        let icon = |name: &str, tooltip: &str| {
            let button = crate::widgets::icon_button(name, tooltip);
            button.add_css_class("circular");
            button
        };
        let reset = icon("edit-undo-symbolic", &crate::i18n::tr("Reset the Area"));
        let close = icon("window-close-symbolic", &crate::i18n::tr("Close the Area"));
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for class in ["osd", "toolbar", "castrel-osd-bar"] {
            bar.add_css_class(class);
        }
        bar.append(&record);
        bar.append(&reset);
        bar.append(&close);
        (Self { bar, record }, reset, close)
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct AreaSelector {
        pub area: Cell<Rect>,
        /// The handle held, the area when the drag began, and where the drag may go.
        pub drag: Cell<Option<(Handle, Rect, Rect)>>,
        /// Monitors in this widget's coordinates; empty means "the widget is one monitor".
        pub monitors: RefCell<Vec<Monitor>>,
        pub hover: Cell<Option<Handle>>,
        pub on_changed: RefCell<Option<ChangedCallback>>,
        /// While recording: only the frame, no handles, every click goes through.
        pub record: Cell<bool>,
        /// The handle the arrow keys move (`handleKeyPressed`): the last one pressed, until the
        /// main window gets a click.
        pub armed: Cell<Option<Handle>>,
        pub toolbar: OnceCell<Toolbar>,
        pub on_record: RefCell<Option<Callback>>,
        pub on_close: RefCell<Option<Callback>>,
        /// The time under the area while recording ("00:12").
        pub record_time: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AreaSelector {
        const NAME: &'static str = "CastrelAreaSelector";
        type Type = super::AreaSelector;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for AreaSelector {
        fn constructed(&self) {
            self.parent_constructed();
            self.area.set(DEFAULT_AREA);
            let obj = self.obj();
            let obj = &*obj;

            // The controllers belong to the widget, so their handlers reach it through `widget()`.
            let drag = gtk::GestureDrag::new();
            drag.set_button(gdk::BUTTON_PRIMARY);
            drag.connect_drag_begin(|gesture, x, y| {
                if let Some(obj) = selector_of(gesture) {
                    obj.imp().begin_drag(gesture, x, y);
                }
            });
            drag.connect_drag_update(|gesture, dx, dy| {
                if let Some(obj) = selector_of(gesture) {
                    obj.imp().update_drag(dx, dy);
                }
            });
            drag.connect_drag_end(|gesture, _, _| {
                if let Some(obj) = selector_of(gesture) {
                    obj.imp().end_drag();
                }
            });
            obj.add_controller(drag);

            let motion = gtk::EventControllerMotion::new();
            motion.connect_motion(|motion, x, y| {
                if let Some(obj) = selector_of(motion) {
                    obj.imp().hover_at(Some((x, y)));
                }
            });
            motion.connect_leave(widgets::while_alive(obj, |obj| obj.imp().hover_at(None)));
            obj.add_controller(motion);

            let (toolbar, reset, close) = Toolbar::new();
            toolbar.bar.set_parent(obj);
            toolbar.record.connect_clicked(widgets::while_alive(obj, |obj| run(&obj.imp().on_record)));
            reset.connect_clicked(widgets::while_alive(obj, super::AreaSelector::reset));
            close.connect_clicked(widgets::while_alive(obj, |obj| run(&obj.imp().on_close)));
            let _ = self.toolbar.set(toolbar);
        }

        fn dispose(&self) {
            if let Some(toolbar) = self.toolbar.get() {
                toolbar.bar.unparent();
            }
        }
    }

    impl WidgetImpl for AreaSelector {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            // While a drag runs the area may span two monitors; it settles on drop.
            let dragging = self.drag.get().is_some();
            if width > 0 && height > 0 && !dragging {
                let fitted = area::settle(self.area.get(), &self.monitors());
                if fitted != self.area.get() {
                    self.area.set(fitted);
                    self.notify_changed();
                }
            }
            if let Some(toolbar) = self.toolbar.get() {
                let (_, w, _, _) = toolbar.bar.measure(gtk::Orientation::Horizontal, -1);
                let (_, h, _, _) = toolbar.bar.measure(gtk::Orientation::Vertical, w);
                let (x, y) = self.under_area(f64::from(w), f64::from(h));
                toolbar.bar.size_allocate(&gtk::Allocation::new(x.round() as i32, y.round() as i32, w, h), -1);
            }
            if dragging {
                return;
            }
            // GTK sets its own input region while it lays the window out; put ours back after.
            let weak = self.obj().downgrade();
            glib::idle_add_local_once(move || {
                if let Some(obj) = weak.upgrade() {
                    obj.imp().apply_input_region();
                }
            });
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let area = self.area.get();
            let fw = FRAME_WIDTH as f32;
            let outer = graphene::Rect::new(
                area.x as f32 - fw,
                area.y as f32 - fw,
                area.width as f32 + 2.0 * fw,
                area.height as f32 + 2.0 * fw,
            );
            let band = graphene::Rect::new(outer.x() + 1.0, outer.y() + 1.0, outer.width() - 2.0, outer.height() - 2.0);
            if self.record.get() {
                // Recording: a red frame outside the area, the time under it, nothing inside.
                snapshot.append_border(&gsk::RoundedRect::from_rect(band, 0.0), &[fw - 2.0; 4], &[RECORD_RED; 4]);
                let time = self.record_time.borrow();
                if !time.is_empty() {
                    let text = format!("{}  {}", crate::i18n::tr("Recording"), time);
                    let layout = self.label_layout(&text, true);
                    let (w, h) = pill_size(&layout, true);
                    let (x, y) = self.under_area(w, h);
                    snapshot_pill(snapshot, &layout, x as f32, y as f32, true);
                }
                return;
            }
            // The frame: dark outline, white line, dark outline.
            snapshot.append_border(&gsk::RoundedRect::from_rect(outer, 0.0), &[fw; 4], &[OUTLINE; 4]);
            snapshot.append_border(&gsk::RoundedRect::from_rect(band, 0.0), &[fw - 2.0; 4], &[WHITE; 4]);

            let pressed = self.drag.get().map(|(handle, _, _)| handle);
            let accent = adw::StyleManager::for_display(&self.obj().display()).accent_color_rgba();
            for handle in Handle::ALL {
                let (cx, cy) = handle.center(area);
                let (cx, cy) = (cx as f32, cy as f32);
                let active =
                    pressed == Some(handle) || self.hover.get() == Some(handle) || self.armed.get() == Some(handle);
                if handle == Handle::Move {
                    let radius = HANDLE_RADIUS as f32;
                    let fill = if pressed == Some(handle) { accent } else { OSD };
                    snapshot.append_fill(&circle(cx, cy, radius), gsk::FillRule::Winding, &fill);
                    let stroke = gsk::Stroke::new(2.0);
                    stroke.set_line_cap(gsk::LineCap::Round);
                    snapshot.append_stroke(&move_arrows(cx, cy), &stroke, &WHITE);
                    continue;
                }
                let radius = if active { HANDLE_DOT_ACTIVE } else { HANDLE_DOT };
                let dot = gsk::RoundedRect::from_rect(
                    graphene::Rect::new(cx - radius, cy - radius, 2.0 * radius, 2.0 * radius),
                    radius,
                );
                snapshot.append_outset_shadow(&dot, &SHADOW, 0.0, 1.0, 0.0, 4.0);
                let fill = if pressed == Some(handle) { accent } else { WHITE };
                snapshot.append_fill(&circle(cx, cy, radius), gsk::FillRule::Winding, &fill);
            }

            self.snapshot_size_label(snapshot, area);
            if let Some(handle) = pressed {
                self.snapshot_drag_label(snapshot, area, handle);
            }
            if let Some(toolbar) = self.toolbar.get() {
                self.obj().snapshot_child(&toolbar.bar, snapshot);
            }
        }
    }

    impl AreaSelector {
        /// The monitors set by the window, or the widget itself as a single monitor.
        pub fn monitors(&self) -> Vec<Monitor> {
            let monitors = self.monitors.borrow();
            if !monitors.is_empty() {
                return monitors.clone();
            }
            let obj = self.obj();
            vec![Monitor {
                connector: String::new(),
                bounds: Rect::new(0, 0, obj.width(), obj.height()),
                stream_scale: self.scale(),
            }]
        }

        /// The owning monitor's connector, the area in its stream pixels, and the stream size.
        pub fn capture(&self) -> (String, Rect, i32, i32) {
            let area = self.area.get();
            let monitors = self.monitors();
            match area::owner(area, &monitors) {
                Some(i) => {
                    let m = &monitors[i];
                    let width = (f64::from(m.bounds.width) * m.stream_scale).round() as i32;
                    let height = (f64::from(m.bounds.height) * m.stream_scale).round() as i32;
                    (m.connector.clone(), area::on_monitor(area, m), width, height)
                }
                None => {
                    let scale = self.scale();
                    let obj = self.obj();
                    let size = |v: i32| (f64::from(v) * scale).round() as i32;
                    (String::new(), area::to_physical(area, scale), size(obj.width()), size(obj.height()))
                }
            }
        }

        /// The owning monitor's connector and the area in its stream pixels.
        pub fn placement(&self) -> (String, Rect) {
            let (connector, area, ..) = self.capture();
            (connector, area)
        }

        pub fn scale(&self) -> f64 {
            self.obj().native().and_then(|native| native.surface()).map_or(1.0, |surface| surface.scale())
        }

        /// Where a box `w` × `h` goes under the area, centred, on the area's monitor: above the area
        /// when there is no room under it, inside its bottom edge when there is none above either.
        pub fn under_area(&self, w: f64, h: f64) -> (f64, f64) {
            let area = self.area.get();
            let monitors = self.monitors();
            let bounds = area::owner(area, &monitors).map_or_else(
                || Rect::new(0, 0, self.obj().width(), self.obj().height()),
                |index| monitors[index].bounds,
            );
            let (left, right) = (f64::from(bounds.x) + 8.0, f64::from(bounds.right()) - w - 8.0);
            let x = (area.center().0 - w / 2.0).clamp(left, right.max(left));
            let mut y = f64::from(area.bottom()) + FRAME_WIDTH + GAP;
            if y + h > f64::from(bounds.bottom()) - 8.0 {
                y = f64::from(area.y) - FRAME_WIDTH - GAP - h;
            }
            if y < f64::from(bounds.y) + 8.0 {
                y = f64::from(area.bottom()) - GAP - h;
            }
            (x, y)
        }

        pub fn notify_changed(&self) {
            if let Some(callback) = self.on_changed.borrow().as_ref() {
                callback(self.area.get());
            }
        }

        fn begin_drag(&self, gesture: &gtk::GestureDrag, x: f64, y: f64) {
            if self.record.get() {
                gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            }
            match area::hit_test(self.area.get(), x, y) {
                Some(handle) => {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    let start = self.area.get();
                    self.drag.set(Some((handle, start, area::drag_bounds(handle, start, &self.monitors()))));
                    self.armed.set(Some(handle));
                    self.obj().queue_draw();
                }
                None => {
                    gesture.set_state(gtk::EventSequenceState::Denied);
                }
            }
        }

        fn update_drag(&self, dx: f64, dy: f64) {
            let Some((handle, start, bounds)) = self.drag.get() else { return };
            let next = area::drag(handle, start, dx, dy, bounds);
            if next != self.area.get() {
                self.area.set(next);
                self.obj().queue_allocate();
                self.notify_changed();
            }
        }

        fn end_drag(&self) {
            if self.drag.take().is_some() {
                self.area.set(area::settle(self.area.get(), &self.monitors()));
                self.obj().queue_allocate();
                self.notify_changed();
            }
        }

        fn hover_at(&self, point: Option<(f64, f64)>) {
            if self.drag.get().is_some() {
                return;
            }
            let handle = point.and_then(|(x, y)| area::hit_test(self.area.get(), x, y));
            if handle != self.hover.get() {
                self.hover.set(handle);
                self.obj().set_cursor_from_name(handle.map(cursor_name));
                self.obj().queue_draw();
            }
        }

        /// Clicks land on the handles and the frame line only; the rest goes to the windows below.
        pub fn apply_input_region(&self) {
            let obj = self.obj();
            let Some(native) = obj.native() else { return };
            let Some(surface) = native.surface() else { return };
            let (sx, sy) = native.surface_transform();
            let origin = obj
                .compute_point(&native, &graphene::Point::new(0.0, 0.0))
                .unwrap_or_else(|| graphene::Point::new(0.0, 0.0));
            let (ox, oy) = ((sx + f64::from(origin.x())).round() as i32, (sy + f64::from(origin.y())).round() as i32);
            let mut rects = if self.record.get() { Vec::new() } else { area::input_rects(self.area.get()) };
            if let Some(toolbar) = self.toolbar.get().filter(|toolbar| toolbar.bar.is_visible())
                && let Some(bounds) = toolbar.bar.compute_bounds(&*obj)
            {
                rects.push(Rect::new(
                    bounds.x().floor() as i32,
                    bounds.y().floor() as i32,
                    bounds.width().ceil() as i32 + 1,
                    bounds.height().ceil() as i32 + 1,
                ));
            }
            let rects: Vec<gtk::cairo::RectangleInt> = rects
                .into_iter()
                .map(|r| gtk::cairo::RectangleInt::new(r.x + ox, r.y + oy, r.width, r.height))
                .collect();
            surface.set_input_region(Some(&gtk::cairo::Region::create_rectangles(&rects)));
            // GDK sends a new input region with the next frame it commits (gdksurface-wayland.c,
            // gdk_wayland_surface_sync); ask for one, or the region waits for the next repaint.
            obj.queue_draw();
        }

        /// White pill text; `numeric` for tabular figures.
        fn label_layout(&self, text: &str, numeric: bool) -> gtk::pango::Layout {
            let layout = self.obj().create_pango_layout(Some(text));
            let attrs = gtk::pango::AttrList::new();
            attrs.insert(gtk::pango::AttrInt::new_weight(gtk::pango::Weight::Bold));
            if numeric {
                attrs.insert(gtk::pango::AttrFontFeatures::new("tnum"));
            }
            layout.set_attributes(Some(&attrs));
            layout.set_alignment(gtk::pango::Alignment::Center);
            layout
        }

        /// The area's size in stream pixels, in a pill above the move disc.
        fn snapshot_size_label(&self, snapshot: &gtk::Snapshot, area: Rect) {
            let (_, physical) = self.placement();
            let layout = self.label_layout(&format!("{} × {}", physical.width, physical.height), true);
            let (w, h) = pill_size(&layout, false);
            let (cx, cy) = Handle::Move.center(area);
            let (x, y) = (cx - w / 2.0, cy - HANDLE_RADIUS - 10.0 - h);
            snapshot_pill(snapshot, &layout, x as f32, y as f32, false);
        }

        /// While a handle is dragged, the edges it moves in stream pixels (`HandleTopLeftSize`...).
        fn snapshot_drag_label(&self, snapshot: &gtk::Snapshot, area: Rect, handle: Handle) {
            let (_, physical) = self.placement();
            let layout = self.label_layout(&area::drag_label(handle, physical), true);
            let (w, h) = pill_size(&layout, false);
            let (x, y) = area::label_origin(handle, area, w, h);
            snapshot_pill(snapshot, &layout, x as f32, y as f32, false);
        }
    }
}

/// A pill's outer size for `layout`, with room for the recording dot when `dot`.
fn pill_size(layout: &gtk::pango::Layout, dot: bool) -> (f64, f64) {
    let (tw, th) = layout.pixel_size();
    let dot = if dot { 16.0 } else { 0.0 };
    (f64::from(tw) + 2.0 * f64::from(LABEL_PAD.0) + dot, f64::from(th) + 2.0 * f64::from(LABEL_PAD.1))
}

/// An osd pill (dark, white text) whose top-left corner is `(x, y)`; `dot` puts the red recording
/// dot before the text.
fn snapshot_pill(snapshot: &gtk::Snapshot, layout: &gtk::pango::Layout, x: f32, y: f32, dot: bool) {
    let (w, h) = pill_size(layout, dot);
    let (w, h) = (w as f32, h as f32);
    let bg = graphene::Rect::new(x, y, w, h);
    let rounded = gsk::RoundedRect::from_rect(bg, (h / 2.0).min(14.0));
    snapshot.push_rounded_clip(&rounded);
    snapshot.append_color(&OSD, &bg);
    snapshot.pop();
    let mut text_x = x + LABEL_PAD.0;
    if dot {
        snapshot.append_fill(&circle(text_x + 5.0, y + h / 2.0, 5.0), gsk::FillRule::Winding, &RECORD_RED);
        text_x += 16.0;
    }
    snapshot.save();
    snapshot.translate(&graphene::Point::new(text_x, y + LABEL_PAD.1));
    snapshot.append_layout(layout, &WHITE);
    snapshot.restore();
}

glib::wrapper! {
    pub struct AreaSelector(ObjectSubclass<imp::AreaSelector>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for AreaSelector {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl AreaSelector {
    /// The record area in logical pixels of the monitor.
    pub fn area(&self) -> Rect {
        self.imp().area.get()
    }

    /// The monitor that owns the area (its connector) and the area in that monitor's stream pixels,
    /// the coordinates a monitor screencast uses.
    pub fn placement(&self) -> (String, Rect) {
        self.imp().placement()
    }

    /// The monitors the overlay covers, in this widget's coordinates.
    pub fn set_monitors(&self, monitors: Vec<Monitor>) {
        *self.imp().monitors.borrow_mut() = monitors;
        let imp = self.imp();
        imp.area.set(area::settle(imp.area.get(), &imp.monitors()));
        self.queue_allocate();
    }

    /// See `imp::AreaSelector::capture`: connector, area in stream pixels, stream width and height.
    pub fn capture(&self) -> (String, Rect, i32, i32) {
        self.imp().capture()
    }

    /// Recording look: red frame and the time, click-through everywhere (`set_recordMode`).
    pub fn set_record_mode(&self, record: bool) {
        let imp = self.imp();
        imp.record.set(record);
        imp.hover.set(None);
        if !record {
            imp.record_time.borrow_mut().clear();
        }
        if let Some(toolbar) = imp.toolbar.get() {
            toolbar.bar.set_visible(!record);
        }
        imp.apply_input_region();
        self.queue_allocate();
    }

    /// The time under the area while recording.
    pub fn set_record_time(&self, time: &str) {
        *self.imp().record_time.borrow_mut() = time.to_owned();
        self.queue_draw();
    }

    /// Record on the floating toolbar.
    pub fn connect_record(&self, callback: impl Fn() + 'static) {
        *self.imp().on_record.borrow_mut() = Some(Box::new(callback));
    }

    /// Close the Area on the floating toolbar.
    pub fn connect_close(&self, callback: impl Fn() + 'static) {
        *self.imp().on_close.borrow_mut() = Some(Box::new(callback));
    }

    /// Move the area to `area` (logical), kept on a monitor (saved position).
    pub fn set_area(&self, area: Rect) {
        let imp = self.imp();
        imp.area.set(area::settle(area, &imp.monitors()));
        imp.notify_changed();
        self.queue_allocate();
    }

    /// Put the area back to its start position and size.
    pub fn reset(&self) {
        let imp = self.imp();
        imp.area.set(area::settle(DEFAULT_AREA, &imp.monitors()));
        imp.notify_changed();
        self.queue_allocate();
    }

    /// Arrow keys: move the edges of the last pressed handle by `(dx, dy)` pixels.
    /// False when no handle is armed or while recording, so the key does its usual job.
    pub fn nudge(&self, dx: i32, dy: i32) -> bool {
        let imp = self.imp();
        let Some(handle) = imp.armed.get().filter(|_| !imp.record.get()) else { return false };
        let next = area::nudge(handle, imp.area.get(), dx, dy, &imp.monitors());
        if next != imp.area.get() {
            imp.area.set(next);
            imp.notify_changed();
            self.queue_allocate();
        }
        true
    }

    /// The arrow keys go back to the main window (a click there).
    pub fn disarm(&self) {
        if self.imp().armed.take().is_some() {
            self.queue_draw();
        }
    }

    /// Called with the logical area whenever it changes.
    pub fn connect_changed(&self, callback: impl Fn(Rect) + 'static) {
        *self.imp().on_changed.borrow_mut() = Some(Box::new(callback));
    }
}

/// How the overlay window is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One XWayland override-redirect window over every monitor, above all windows.
    XWayland,
    /// A Wayland fullscreen window on one monitor; other windows can cover it.
    Wayland,
}

/// The overlay window that holds an [`AreaSelector`].
pub struct AreaWindow {
    pub window: gtk::Window,
    pub selector: AreaSelector,
    pub mode: Mode,
}

impl Default for AreaWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl AreaWindow {
    /// The XWayland overlay when XWayland is there, else the Wayland one.
    pub fn new() -> Self {
        Self::new_xwayland().unwrap_or_else(|err| {
            crate::log::line(format!("Area overlay: {err:#}; using a Wayland window on one monitor"));
            Self::new_wayland()
        })
    }

    pub fn new_wayland() -> Self {
        let selector = AreaSelector::default();
        let window = gtk::Window::builder().title("Area").decorated(false).child(&selector).build();
        window.add_css_class("castrel-area");
        Self { window, selector, mode: Mode::Wayland }
    }

    /// One transparent window over the whole XWayland screen. Override-redirect windows stay above
    /// every managed window in mutter (`meta_stack_tracker_keep_override_redirect_on_top`) and KWin,
    /// and the input region becomes an X shape, which both use for click-through.
    pub fn new_xwayland() -> Result<Self> {
        let wayland = gdk::Display::default().context("no default display")?;
        let (x11, name) = xwayland_display()?;

        let monitors = overlay_monitors(&x11, &wayland);
        let desktop = area::desktop_bounds(&monitors);
        let local: Vec<Monitor> = monitors
            .into_iter()
            .map(|m| Monitor {
                bounds: Rect::new(m.bounds.x - desktop.x, m.bounds.y - desktop.y, m.bounds.width, m.bounds.height),
                ..m
            })
            .collect();

        let selector = AreaSelector::default();
        selector.set_monitors(local);
        let window = gtk::Window::builder().title("Area").decorated(false).child(&selector).build();
        window.set_display(&x11);
        window.add_css_class("castrel-area");
        window.set_default_size(desktop.width, desktop.height);
        make_override_redirect(&window, &name, desktop)?;
        Ok(Self { window, selector, mode: Mode::XWayland })
    }

    /// Show the overlay; `monitor` is where the Wayland fallback goes.
    /// The toolbar's start button: Record, or Take Screenshot on the Screenshot page.
    pub fn set_start_label(&self, label: &str) {
        if let Some(toolbar) = self.selector.imp().toolbar.get() {
            toolbar.record.set_label(label);
        }
    }

    pub fn show(&self, monitor: &gdk::Monitor) {
        if self.mode == Mode::Wayland {
            let g = monitor.geometry();
            let connector = monitor.connector().map(|c| c.to_string()).unwrap_or_default();
            self.selector.set_monitors(vec![Monitor {
                connector,
                bounds: Rect::new(0, 0, g.width(), g.height()),
                stream_scale: monitor.scale(),
            }]);
            self.window.fullscreen_on_monitor(monitor);
        }
        self.window.present();
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    /// The X window id of the XWayland overlay, once realized.
    pub fn x11_window_id(&self) -> Option<u32> {
        let surface = self.window.surface()?.downcast::<gdk_x11::X11Surface>().ok()?;
        u32::try_from(surface.xid()).ok()
    }
}
