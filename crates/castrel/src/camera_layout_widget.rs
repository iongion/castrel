//! The recording frame with a focusable presenter tile and a mouse resize handle.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;

use castrel_core::area::Rect;
use castrel_core::camera_layout::{Direction, Edge, Placement, ResizeCorner};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

use crate::camera::Shape;
use crate::camera_tile::{CameraTile, Frame};
use crate::i18n::tr;

pub const POSITION_LABELS: [&str; 9] = [
    "Top Left",
    "Top Center",
    "Top Right",
    "Left Center",
    "Right Center",
    "Bottom Left",
    "Bottom Center",
    "Bottom Right",
    "Custom",
];
const EXAMPLE_FRAME: (i32, i32) = (1920, 1080);
const HEIGHT: i32 = 248;
const RESIZE_GRIP_SIZE: i32 = 24;

type OnMove = Box<dyn Fn(Placement)>;

#[derive(Clone, Copy)]
struct Drag {
    start: Placement,
    frame: Rect,
    aspect: (u32, u32),
    scale: (f64, f64),
    origin: (f64, f64),
    resize: Option<ResizeCorner>,
}

pub struct CameraLayout {
    pub root: gtk::Box,
    frame: gtk::AspectFrame,
    caption: gtk::Label,
    canvas: LayoutCanvas,
}

impl CameraLayout {
    pub fn new() -> Self {
        let canvas = glib::Object::new::<LayoutCanvas>();
        let frame = gtk::AspectFrame::new(0.5, 0.5, 16.0 / 9.0, false);
        frame.set_child(Some(&canvas));
        frame.set_height_request(HEIGHT);
        let heading = gtk::Label::builder().label(tr("Camera Layout")).xalign(0.0).css_classes(["heading"]).build();
        let caption = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        for child in [heading.upcast_ref::<gtk::Widget>(), frame.upcast_ref(), caption.upcast_ref()] {
            root.append(child);
        }
        let layout = Self { root, frame, caption, canvas };
        layout.set_source("Screen", None);
        layout
    }

    pub fn set_source(&self, source: &str, size: Option<(i32, i32)>) {
        let size = size.filter(|&(w, h)| w > 0 && h > 0);
        let source = tr(source);
        let text = size.map_or_else(
            || format!("{source} · {}", tr("Estimated Frame")),
            |(width, height)| format!("{source} · {width} × {height}"),
        );
        if self.caption.label() == text {
            return;
        }
        self.caption.set_label(&text);
        let (w, h) = size.unwrap_or(EXAMPLE_FRAME);
        self.frame.set_ratio(w as f32 / h as f32);
        self.canvas.imp().frame.set(Rect::new(0, 0, w, h));
        self.canvas.queue_allocate();
    }

    pub fn set_tile_shape(&self, shape: Shape, aspect: (u32, u32)) {
        let imp = self.canvas.imp();
        imp.fallback.set(if shape == Shape::Circle { (1, 1) } else { aspect });
        if shape == Shape::Rectangle {
            imp.tile.remove_css_class("castrel-camera-round");
        } else {
            imp.tile.add_css_class("castrel-camera-round");
        }
        self.canvas.queue_allocate();
    }

    pub fn set_placement(&self, placement: Placement) {
        self.canvas.set_placement(placement);
    }

    pub fn connect_changed(&self, callback: impl Fn(Placement) + 'static) {
        let _ = self.canvas.imp().changed.set(Box::new(callback));
    }

    pub fn set_live(&self, live: Option<CameraTile>) {
        let imp = self.canvas.imp();
        if let Some(tick) = imp.tick.take() {
            tick.remove();
        }
        self.canvas.show_frame(None);
        if let Some(live) = live {
            let tick = self.canvas.add_tick_callback(move |canvas, _| {
                canvas.show_frame(live.latest());
                glib::ControlFlow::Continue
            });
            imp.tick.set(Some(tick));
        }
    }
}

glib::wrapper! {
    pub struct LayoutCanvas(ObjectSubclass<imp::LayoutCanvas>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LayoutCanvas {
        pub(super) tile: gtk::Button,
        pub(super) grip: gtk::Image,
        pub(super) face: gtk::Stack,
        pub(super) picture: gtk::Picture,
        pub(super) frame: Cell<Rect>,
        pub(super) fallback: Cell<(u32, u32)>,
        pub(super) placement: Cell<Placement>,
        pub(super) drag: Cell<Option<Drag>>,
        pub(super) changed: OnceCell<OnMove>,
        pub(super) shown: RefCell<Option<Arc<Frame>>>,
        pub(super) tick: Cell<Option<gtk::TickCallbackId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LayoutCanvas {
        const NAME: &'static str = "CastrelCameraLayout";
        type Type = super::LayoutCanvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for LayoutCanvas {
        fn constructed(&self) {
            self.parent_constructed();
            let canvas = self.obj();
            canvas.add_css_class("castrel-camera-frame");
            canvas.set_overflow(gtk::Overflow::Hidden);
            self.frame.set(Rect::new(0, 0, EXAMPLE_FRAME.0, EXAMPLE_FRAME.1));
            self.fallback.set((16, 9));

            let icon = gtk::Image::from_icon_name("camera-web-symbolic");
            self.picture.set_content_fit(gtk::ContentFit::Fill);
            self.picture.set_can_shrink(true);
            self.face.add_named(&icon, Some("placeholder"));
            self.face.add_named(&self.picture, Some("live"));
            self.tile.set_child(Some(&self.face));
            self.tile.add_css_class("castrel-camera-tile");
            self.tile.set_cursor_from_name(Some("grab"));
            self.tile.set_tooltip_text(Some(&tr("Move Camera")));
            self.tile.update_property(&[gtk::accessible::Property::Label(&tr("Camera"))]);
            self.tile.set_parent(&*canvas);

            self.grip.set_icon_name(Some("view-fullscreen-symbolic"));
            self.grip.add_css_class("castrel-camera-grip");
            let resize = tr("Resize Camera");
            self.grip.set_tooltip_text(Some(&resize));
            self.grip.update_property(&[gtk::accessible::Property::Label(&resize)]);
            self.grip.set_parent(&*canvas);
            canvas.set_placement(Placement::default());
            canvas.wire_input();
        }

        fn dispose(&self) {
            if let Some(tick) = self.tick.take() {
                tick.remove();
            }
            for child in [self.tile.upcast_ref::<gtk::Widget>(), self.grip.upcast_ref()] {
                if child.parent().is_some() {
                    child.unparent();
                }
            }
        }
    }

    impl WidgetImpl for LayoutCanvas {
        fn size_allocate(&self, w: i32, h: i32, _baseline: i32) {
            let canvas = self.obj();
            let frame = self.frame.get();
            let Some(tile) = self.placement.get().rect(frame, canvas.aspect()) else { return };
            let scale = (f64::from(w) / f64::from(frame.width), f64::from(h) / f64::from(frame.height));
            let (x, y) = scaled((f64::from(tile.x), f64::from(tile.y)), scale);
            let (right, bottom) = scaled((f64::from(tile.right()), f64::from(tile.bottom())), scale);
            allocate(&self.tile, x, y, (right - x).max(1), (bottom - y).max(1));

            let corner = ResizeCorner::inward(frame, tile);
            let (x, y) = scaled(corner.point(tile), scale);
            let half = RESIZE_GRIP_SIZE / 2;
            allocate(&self.grip, x - half, y - half, RESIZE_GRIP_SIZE, RESIZE_GRIP_SIZE);
            self.grip.set_cursor_from_name(Some(if corner.forward_slash() { "ne-resize" } else { "nw-resize" }));
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let canvas = self.obj();
            canvas.snapshot_child(&self.tile, snapshot);
            canvas.snapshot_child(&self.grip, snapshot);
        }
    }

    fn scaled(point: (f64, f64), scale: (f64, f64)) -> (i32, i32) {
        ((point.0 * scale.0).round() as i32, (point.1 * scale.1).round() as i32)
    }

    fn allocate(widget: &impl IsA<gtk::Widget>, x: i32, y: i32, w: i32, h: i32) {
        let transform = gsk::Transform::new().translate(&graphene::Point::new(x as f32, y as f32));
        widget.allocate(w, h, -1, Some(transform));
    }
}

impl LayoutCanvas {
    fn aspect(&self) -> (u32, u32) {
        self.imp().shown.borrow().as_ref().map_or_else(|| self.imp().fallback.get(), |frame| frame.size())
    }

    fn show_frame(&self, frame: Option<Arc<Frame>>) {
        let imp = self.imp();
        let mut shown = imp.shown.borrow_mut();
        if match (&*shown, &frame) {
            (Some(last), Some(next)) => Arc::ptr_eq(last, next),
            (None, None) => true,
            _ => false,
        } {
            return;
        }
        let old_aspect = shown.as_ref().map(|frame| frame.size());
        let texture = frame.as_ref().and_then(|frame| frame.texture());
        imp.picture.set_paintable(texture.as_ref());
        if texture.is_some() {
            imp.face.set_visible_child_name("live");
            imp.tile.add_css_class("live");
        } else {
            imp.face.set_visible_child_name("placeholder");
            imp.tile.remove_css_class("live");
        }
        *shown = frame.filter(|_| texture.is_some());
        if old_aspect != shown.as_ref().map(|frame| frame.size()) {
            self.queue_allocate();
        }
    }

    fn set_placement(&self, placement: Placement) {
        self.imp().placement.set(placement);
        self.imp().tile.update_property(&[gtk::accessible::Property::Description(&describe(placement))]);
        self.queue_allocate();
    }

    fn change(&self, placement: Placement) -> bool {
        if placement == self.imp().placement.get() {
            return false;
        }
        self.set_placement(placement);
        if let Some(changed) = self.imp().changed.get() {
            changed(placement);
        }
        true
    }

    fn announce_position(&self) {
        self.imp().tile.announce(&describe(self.imp().placement.get()), gtk::AccessibleAnnouncementPriority::Medium);
    }

    fn wire_input(&self) {
        let drag = gtk::GestureDrag::builder()
            .button(gdk::BUTTON_PRIMARY)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |gesture, x, y| {
                if canvas.start_drag(x, y) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                } else {
                    gesture.set_state(gtk::EventSequenceState::Denied);
                }
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, x, y| canvas.drag_to(x, y)
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, _, _| canvas.end_drag()
        ));
        drag.connect_cancel(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, _| canvas.end_drag()
        ));
        self.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| canvas.key(key, state)
        ));
        self.imp().tile.add_controller(keys);
    }

    fn start_drag(&self, x: f64, y: f64) -> bool {
        let imp = self.imp();
        let frame = imp.frame.get();
        let start = imp.placement.get();
        let aspect = self.aspect();
        let Some(tile) = start.rect(frame, aspect) else { return false };
        let scale = (
            f64::from(frame.width) / f64::from(self.width().max(1)),
            f64::from(frame.height) / f64::from(self.height().max(1)),
        );
        let corner = ResizeCorner::inward(frame, tile);
        let point = corner.point(tile);
        let half = f64::from(RESIZE_GRIP_SIZE) / 2.0;
        let resize = ((x - point.0 / scale.0).abs() <= half && (y - point.1 / scale.1).abs() <= half).then_some(corner);
        let (px, py) = (x * scale.0, y * scale.1);
        if resize.is_none() && !(f64::from(tile.x)..=f64::from(tile.right())).contains(&px) {
            return false;
        }
        if resize.is_none() && !(f64::from(tile.y)..=f64::from(tile.bottom())).contains(&py) {
            return false;
        }
        imp.tile.grab_focus();
        if resize.is_none() {
            imp.tile.set_cursor_from_name(Some("grabbing"));
        }
        let origin = if resize.is_some() { point } else { tile.center() };
        imp.drag.set(Some(Drag { start, frame, aspect, scale, origin, resize }));
        true
    }

    fn drag_to(&self, dx: f64, dy: f64) {
        let Some(drag) = self.imp().drag.get() else { return };
        let target = (drag.origin.0 + dx * drag.scale.0, drag.origin.1 + dy * drag.scale.1);
        let placement = if let Some(corner) = drag.resize {
            corner.resize(drag.start, drag.frame, drag.aspect, target)
        } else {
            self.imp().placement.get().drag_to(drag.frame, drag.aspect, target, drag.scale.0, &[])
        };
        self.change(placement);
    }

    fn end_drag(&self) {
        if let Some(drag) = self.imp().drag.take() {
            self.imp().tile.set_cursor_from_name(Some("grab"));
            if drag.start != self.imp().placement.get() {
                self.announce_position();
            }
        }
    }

    fn key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        if modifiers
            .intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK)
        {
            return glib::Propagation::Proceed;
        }
        let placement = self.imp().placement.get();
        let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        let moved = match key {
            gdk::Key::Left | gdk::Key::KP_Left => placement.step(Direction::Left, shift),
            gdk::Key::Right | gdk::Key::KP_Right => placement.step(Direction::Right, shift),
            gdk::Key::Up | gdk::Key::KP_Up => placement.step(Direction::Up, shift),
            gdk::Key::Down | gdk::Key::KP_Down => placement.step(Direction::Down, shift),
            gdk::Key::Home | gdk::Key::KP_Home => placement.at(placement.edge, 0),
            gdk::Key::End | gdk::Key::KP_End => placement.at(placement.edge, 100),
            _ => return glib::Propagation::Proceed,
        };
        if self.change(moved) {
            self.announce_position();
        }
        glib::Propagation::Stop
    }
}

fn describe(placement: Placement) -> String {
    let position = placement.preset().map_or_else(
        || {
            let edge = tr(match placement.edge {
                Edge::Top => "Top",
                Edge::Right => "Right",
                Edge::Bottom => "Bottom",
                Edge::Left => "Left",
            });
            format!("{edge} · {}%", placement.along)
        },
        |index| tr(POSITION_LABELS[index]),
    );
    format!("{position}, {}%", placement.size)
}
