//! The region screenshot overlay: one fullscreen window per monitor over that monitor's frozen
//! frame (docs/overlays.md). A normal Wayland window, not an XWayland overlay, so it has the
//! keyboard (Escape, Enter) and the clipboard. Dragging anywhere draws the region with the area
//! frame's look (`frame_look`); its handles resize it, a drag inside moves it, a drag outside
//! starts a new one. The rest of the frame is dimmed.

use std::cell::{Cell, OnceCell, RefCell};

use castrel_core::area::{self, Handle, MIN_REGION, Rect};
use gtk::gdk;
use gtk::glib;
use gtk::graphene;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use crate::frame_look;
use crate::i18n::tr;
use crate::widgets;

/// The dimming over everything but the region.
const DIM: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.45);

/// One of [`RegionActions`].
#[derive(Clone, Copy, Debug)]
enum Action {
    Copy,
    Save,
    Cancel,
    Begin,
}

/// What the overlay asks for: Copy (Ctrl+C), Save (Enter, Ctrl+S), Cancel (Escape), and Begin when a
/// new region starts here (the other monitors drop theirs).
pub struct RegionActions {
    pub copy: Box<dyn Fn()>,
    pub save: Box<dyn Fn()>,
    pub cancel: Box<dyn Fn()>,
    pub begin: Box<dyn Fn()>,
}

/// What a drag holds: a new region from its press point, or a handle of the region as it was.
#[derive(Clone, Copy, Debug)]
pub enum Grip {
    New(f64, f64),
    Handle(Handle, Rect),
}

fn canvas_of(controller: &impl IsA<gtk::EventController>) -> Option<RegionCanvas> {
    controller.widget().and_downcast()
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct RegionCanvas {
        /// The monitor's frozen frame, in stream pixels.
        pub texture: RefCell<Option<gdk::Texture>>,
        /// Stream pixels per logical pixel on this monitor.
        pub scale: Cell<f64>,
        pub region: Cell<Option<Rect>>,
        pub grip: Cell<Option<Grip>>,
        pub hover: Cell<Option<Handle>>,
        /// Copy, Save and Cancel, under the region.
        pub bar: OnceCell<gtk::Box>,
        pub actions: OnceCell<RegionActions>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RegionCanvas {
        const NAME: &'static str = "CastrelRegionCanvas";
        type Type = super::RegionCanvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for RegionCanvas {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            let obj = &*obj;
            obj.set_cursor_from_name(Some("crosshair"));

            let drag = gtk::GestureDrag::new();
            drag.set_button(gdk::BUTTON_PRIMARY);
            drag.connect_drag_begin(|gesture, x, y| {
                let Some(obj) = canvas_of(gesture) else { return };
                // A press on the toolbar is its buttons', not a drag.
                if obj.imp().on_bar(x, y) {
                    gesture.set_state(gtk::EventSequenceState::Denied);
                    return;
                }
                gesture.set_state(gtk::EventSequenceState::Claimed);
                obj.imp().begin_drag(x, y);
            });
            drag.connect_drag_update(|gesture, dx, dy| {
                if let Some(obj) = canvas_of(gesture) {
                    obj.imp().update_drag(dx, dy);
                }
            });
            drag.connect_drag_end(|gesture, _, _| {
                if let Some(obj) = canvas_of(gesture) {
                    obj.imp().end_drag();
                }
            });
            obj.add_controller(drag);

            let motion = gtk::EventControllerMotion::new();
            motion.connect_motion(|motion, x, y| {
                if let Some(obj) = canvas_of(motion) {
                    obj.imp().hover_at(x, y);
                }
            });
            obj.add_controller(motion);

            // Copy and Save as one linked pill, Cancel apart (GNOME's osd toolbar).
            let copy = gtk::Button::from_icon_name("edit-copy-symbolic");
            copy.set_tooltip_text(Some(&tr("Copy to Clipboard")));
            copy.connect_clicked(widgets::while_alive(obj, |obj| obj.act(Action::Copy)));
            let save = gtk::Button::builder()
                .child(&adw::ButtonContent::builder().icon_name("document-save-symbolic").label(tr("Save")).build())
                .tooltip_text(tr("Save the Screenshot"))
                .build();
            save.connect_clicked(widgets::while_alive(obj, |obj| obj.act(Action::Save)));
            let group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            group.add_css_class("linked");
            group.add_css_class("castrel-split-pill");
            for button in [&copy, &save] {
                button.add_css_class("suggested-action");
                group.append(button);
            }
            let close = widgets::icon_button("window-close-symbolic", &tr("Cancel"));
            close.add_css_class("circular");
            close.connect_clicked(widgets::while_alive(obj, |obj| obj.act(Action::Cancel)));
            let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            for class in ["osd", "toolbar", "castrel-osd-bar"] {
                bar.add_css_class(class);
            }
            bar.append(&group);
            bar.append(&close);
            bar.set_cursor_from_name(Some("default"));
            bar.set_visible(false);
            bar.set_parent(obj);
            let _ = self.bar.set(bar);
        }

        fn dispose(&self) {
            if let Some(bar) = self.bar.get() {
                bar.unparent();
            }
        }
    }

    impl WidgetImpl for RegionCanvas {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            let Some(bar) = self.bar.get() else { return };
            let region = self.region.get().filter(|_| self.grip.get().is_none());
            bar.set_visible(region.is_some());
            if let Some(region) = region {
                let (_, w, _, _) = bar.measure(gtk::Orientation::Horizontal, -1);
                let (_, h, _, _) = bar.measure(gtk::Orientation::Vertical, w);
                let bounds = Rect::new(0, 0, width, height);
                let (x, y) = frame_look::under(region, bounds, f64::from(w), f64::from(h));
                bar.size_allocate(&gtk::Allocation::new(x.round() as i32, y.round() as i32, w, h), -1);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let (width, height) = (obj.width() as f32, obj.height() as f32);
            if let Some(texture) = self.texture.borrow().as_ref() {
                snapshot.append_texture(texture, &graphene::Rect::new(0.0, 0.0, width, height));
            }
            let Some(region) = self.region.get() else {
                snapshot.append_color(&DIM, &graphene::Rect::new(0.0, 0.0, width, height));
                let layout = frame_look::label_layout(&*obj, &tr("Drag to select a region · Escape to cancel"), false);
                let (w, _) = frame_look::pill_size(&layout, false);
                frame_look::pill(snapshot, &layout, (f64::from(width) - w) as f32 / 2.0, height / 3.0, false);
                return;
            };
            // The dimming around the region: above, below, left, right.
            let (x, y, w, h) = (region.x as f32, region.y as f32, region.width as f32, region.height as f32);
            for rect in [
                graphene::Rect::new(0.0, 0.0, width, y),
                graphene::Rect::new(0.0, y + h, width, height - y - h),
                graphene::Rect::new(0.0, y, x, h),
                graphene::Rect::new(x + w, y, width - x - w, h),
            ] {
                snapshot.append_color(&DIM, &rect);
            }
            let pressed = match self.grip.get() {
                Some(Grip::Handle(handle, _)) => Some(handle),
                _ => None,
            };
            let accent = adw::StyleManager::for_display(&obj.display()).accent_color_rgba();
            let active = |handle| pressed == Some(handle) || self.hover.get() == Some(handle);
            frame_look::frame(snapshot, region, pressed, active, accent);
            let physical = area::to_physical(region, self.scale.get());
            frame_look::size_pill(snapshot, &*obj, region, physical);
            if let Some(handle) = pressed.filter(|handle| *handle != Handle::Move) {
                frame_look::drag_pill(snapshot, &*obj, region, handle, physical);
            }
            if let Some(bar) = self.bar.get() {
                obj.snapshot_child(bar, snapshot);
            }
        }
    }

    impl RegionCanvas {
        /// Is `(x, y)` on the toolbar?
        pub fn on_bar(&self, x: f64, y: f64) -> bool {
            let obj = self.obj();
            self.bar
                .get()
                .filter(|bar| bar.is_visible())
                .and_then(|bar| bar.compute_bounds(&*obj))
                .is_some_and(|bounds| bounds.contains_point(&graphene::Point::new(x as f32, y as f32)))
        }

        fn bounds(&self) -> Rect {
            let obj = self.obj();
            Rect::new(0, 0, obj.width(), obj.height())
        }

        /// The handle under `(x, y)`; anywhere inside the region moves it.
        fn handle_at(&self, x: f64, y: f64) -> Option<Handle> {
            let region = self.region.get()?;
            area::hit_test(region, x, y).or_else(|| {
                let inside = x >= f64::from(region.x)
                    && x < f64::from(region.right())
                    && y >= f64::from(region.y)
                    && y < f64::from(region.bottom());
                inside.then_some(Handle::Move)
            })
        }

        fn begin_drag(&self, x: f64, y: f64) {
            match (self.region.get(), self.handle_at(x, y)) {
                (Some(region), Some(handle)) => self.grip.set(Some(Grip::Handle(handle, region))),
                _ => {
                    self.grip.set(Some(Grip::New(x, y)));
                    self.region.set(None);
                    self.obj().act(Action::Begin);
                }
            }
            self.obj().queue_allocate();
            self.obj().queue_draw();
        }

        fn update_drag(&self, dx: f64, dy: f64) {
            let next = match self.grip.get() {
                Some(Grip::New(x, y)) => area::span((x, y), (x + dx, y + dy), self.bounds()),
                Some(Grip::Handle(handle, start)) => {
                    area::drag_min(handle, start, dx, dy, self.bounds(), (MIN_REGION, MIN_REGION))
                }
                None => return,
            };
            self.region.set(Some(next));
            self.obj().queue_draw();
        }

        fn end_drag(&self) {
            if self.grip.take().is_none() {
                return;
            }
            // A press that hardly moved is a click, not a region.
            if self.region.get().is_some_and(|r| r.width < MIN_REGION || r.height < MIN_REGION) {
                self.region.set(None);
            }
            self.obj().queue_allocate();
            self.obj().queue_draw();
        }

        fn hover_at(&self, x: f64, y: f64) {
            if self.grip.get().is_some() {
                return;
            }
            let handle = self.handle_at(x, y);
            if handle != self.hover.get() {
                self.hover.set(handle);
                self.obj().set_cursor_from_name(Some(handle.map_or("crosshair", frame_look::cursor_name)));
                self.obj().queue_draw();
            }
        }
    }
}

glib::wrapper! {
    pub struct RegionCanvas(ObjectSubclass<imp::RegionCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl RegionCanvas {
    /// A canvas over `texture`, a monitor's frame with `scale` stream pixels per logical pixel.
    pub fn new(texture: gdk::Texture, scale: f64, actions: RegionActions) -> Self {
        let canvas: Self = glib::Object::new();
        let imp = canvas.imp();
        imp.texture.replace(Some(texture));
        imp.scale.set(scale);
        let _ = imp.actions.set(actions);
        canvas
    }

    /// Run one of the actions; Copy and Save wait for a region.
    fn act(&self, action: Action) {
        let imp = self.imp();
        let Some(actions) = imp.actions.get() else { return };
        let has_region = imp.region.get().is_some();
        match action {
            Action::Copy if has_region => (actions.copy)(),
            Action::Save if has_region => (actions.save)(),
            Action::Cancel => (actions.cancel)(),
            Action::Begin => (actions.begin)(),
            Action::Copy | Action::Save => {}
        }
    }

    /// The region in this monitor's stream pixels, once one is drawn.
    pub fn physical_region(&self) -> Option<Rect> {
        self.imp().region.get().map(|region| area::to_physical(region, self.imp().scale.get()))
    }

    /// Drop the region (another monitor started one).
    pub fn clear(&self) {
        if self.imp().region.take().is_some() {
            self.queue_allocate();
            self.queue_draw();
        }
    }
}

/// One monitor's overlay window.
pub struct RegionWindow {
    pub window: gtk::Window,
    pub canvas: RegionCanvas,
}

impl RegionWindow {
    /// A window over `texture` for the monitor it is later shown on.
    pub fn new(app: Option<&gtk::Application>, texture: gdk::Texture, scale: f64, actions: RegionActions) -> Self {
        let canvas = RegionCanvas::new(texture, scale, actions);
        let window = gtk::Window::builder().title(tr("Screenshot of a Region")).decorated(false).child(&canvas).build();
        window.set_application(app);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            canvas,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
                match key {
                    gdk::Key::Escape => canvas.act(Action::Cancel),
                    gdk::Key::Return | gdk::Key::KP_Enter => canvas.act(Action::Save),
                    gdk::Key::s | gdk::Key::S if ctrl => canvas.act(Action::Save),
                    gdk::Key::c | gdk::Key::C if ctrl => canvas.act(Action::Copy),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        window.add_controller(keys);
        Self { window, canvas }
    }

    /// Cover `monitor`, above everything; mutter gives a new window the keyboard. Shown, not
    /// presented: `present` asks for an xdg-activation token, which GNOME Shell shows as a busy
    /// cursor until the activation completes, and with one window per monitor one never does.
    pub fn show_on(&self, monitor: &gdk::Monitor) {
        self.window.fullscreen_on_monitor(monitor);
        self.window.set_visible(true);
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
