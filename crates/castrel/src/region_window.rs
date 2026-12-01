//! The region screenshot overlay: one fullscreen window per monitor over that monitor's frozen
//! frame (docs/overlays.md). A normal Wayland window, not an XWayland overlay, so it has the
//! keyboard (Escape, Enter) and the clipboard. Dragging anywhere draws the region with the area
//! frame's look (`frame_look`); its handles resize it, a drag inside moves it, a drag outside
//! starts a new one. The rest of the frame is dimmed. With a tool on (`region_tools`), a drag or
//! a click inside the region draws a mark (`region_marks`) instead; Save and Copy render the region
//! with its marks (`RegionCanvas::render`).

use std::cell::{Cell, OnceCell, RefCell};

use castrel_core::annotate::{self, History, Mark, Shape, Tool};
use castrel_core::area::{self, Handle, MIN_REGION, Rect};
use gtk::gdk;
use gtk::gdk_pixbuf::Pixbuf;
use gtk::glib;
use gtk::graphene;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use crate::frame_look;
use crate::i18n::tr;
use crate::region_marks;
use crate::region_tools::RegionTools;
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

/// What a drag holds: a new region from its press point, a handle of the region as it was, or a
/// mark being drawn from its press point.
#[derive(Clone, Copy, Debug)]
pub enum Grip {
    New(f64, f64),
    Handle(Handle, Rect),
    Draw(f64, f64),
}

fn canvas_of(controller: &impl IsA<gtk::EventController>) -> Option<RegionCanvas> {
    controller.widget().and_downcast()
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct RegionCanvas {
        /// The monitor's frozen frame, in stream pixels, and as a texture to draw.
        pub frame: RefCell<Option<Pixbuf>>,
        pub texture: RefCell<Option<gdk::Texture>>,
        /// Stream pixels per logical pixel on this monitor.
        pub scale: Cell<f64>,
        pub region: Cell<Option<Rect>>,
        pub grip: Cell<Option<Grip>>,
        pub hover: Cell<Option<Handle>>,
        /// The tools, Undo and Redo, Copy, Save and Cancel, under the region.
        pub tools: OnceCell<RegionTools>,
        pub actions: OnceCell<RegionActions>,
        pub history: RefCell<History>,
        /// The mark being dragged.
        pub drawing: RefCell<Option<Mark>>,
        /// The Text tool's entry, and where its text goes.
        pub text: OnceCell<(gtk::Popover, gtk::Entry)>,
        pub text_at: Cell<(f64, f64)>,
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

            let tools = RegionTools::default();
            tools.copy.connect_clicked(widgets::while_alive(obj, |obj| obj.act(Action::Copy)));
            tools.save.connect_clicked(widgets::while_alive(obj, |obj| obj.act(Action::Save)));
            tools.cancel.connect_clicked(widgets::while_alive(obj, |obj| obj.act(Action::Cancel)));
            tools.undo.connect_clicked(widgets::while_alive(obj, super::RegionCanvas::undo));
            tools.redo.connect_clicked(widgets::while_alive(obj, super::RegionCanvas::redo));
            let weak = obj.downgrade();
            tools.connect_tool_changed(move || {
                if let Some(obj) = weak.upgrade() {
                    obj.queue_draw();
                }
            });
            tools.bar.set_visible(false);
            tools.bar.set_parent(obj);
            let _ = self.tools.set(tools);

            let entry = gtk::Entry::builder().placeholder_text(tr("Text")).width_chars(24).build();
            let popover = gtk::Popover::builder().child(&entry).build();
            popover.set_parent(obj);
            entry.connect_activate(widgets::while_alive(obj, |obj| obj.imp().place_text()));
            let _ = self.text.set((popover, entry));
        }

        fn dispose(&self) {
            if let Some(tools) = self.tools.get() {
                tools.bar.unparent();
            }
            if let Some((popover, _)) = self.text.get() {
                popover.unparent();
            }
        }
    }

    impl WidgetImpl for RegionCanvas {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            if let Some((popover, _)) = self.text.get() {
                popover.present();
            }
            let Some(bar) = self.tools.get().map(|tools| &tools.bar) else { return };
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
            // The marks, inside the region only.
            snapshot.push_clip(&graphene::Rect::new(x, y, w, h));
            if let Some(frame) = self.frame.borrow().as_ref() {
                let scale = self.scale.get();
                for mark in self.history.borrow().marks().iter().chain(self.drawing.borrow().as_ref()) {
                    region_marks::draw(snapshot, &*obj, mark, frame, scale);
                }
            }
            snapshot.pop();
            let pressed = match self.grip.get() {
                Some(Grip::Handle(handle, _)) => Some(handle),
                _ => None,
            };
            let accent = adw::StyleManager::for_display(&obj.display()).accent_color_rgba();
            let active = |handle| pressed == Some(handle) || self.hover.get() == Some(handle);
            // While a tool is on, the move disc would sit on the drawing: the handles only.
            frame_look::frame(snapshot, region, pressed, active, accent, self.tool().is_none());
            let physical = area::to_physical(region, self.scale.get());
            frame_look::size_pill(snapshot, &*obj, region, physical);
            if let Some(handle) = pressed.filter(|handle| *handle != Handle::Move) {
                frame_look::drag_pill(snapshot, &*obj, region, handle, physical);
            }
            if let Some(tools) = self.tools.get() {
                obj.snapshot_child(&tools.bar, snapshot);
            }
        }
    }

    impl RegionCanvas {
        /// Is `(x, y)` on the toolbar?
        pub fn on_bar(&self, x: f64, y: f64) -> bool {
            let obj = self.obj();
            self.tools
                .get()
                .map(|tools| &tools.bar)
                .filter(|bar| bar.is_visible())
                .and_then(|bar| bar.compute_bounds(&*obj))
                .is_some_and(|bounds| bounds.contains_point(&graphene::Point::new(x as f32, y as f32)))
        }

        fn bounds(&self) -> Rect {
            let obj = self.obj();
            Rect::new(0, 0, obj.width(), obj.height())
        }

        pub fn tool(&self) -> Option<Tool> {
            self.tools.get().and_then(RegionTools::tool)
        }

        fn inside(&self, x: f64, y: f64) -> bool {
            self.region.get().is_some_and(|r| {
                x >= f64::from(r.x) && x < f64::from(r.right()) && y >= f64::from(r.y) && y < f64::from(r.bottom())
            })
        }

        /// The handle under `(x, y)`; anywhere inside the region moves it, unless a tool is on (then
        /// only the resize handles adjust it).
        fn handle_at(&self, x: f64, y: f64) -> Option<Handle> {
            let region = self.region.get()?;
            if self.tool().is_some() {
                return area::hit_test(region, x, y).filter(|handle| *handle != Handle::Move);
            }
            area::hit_test(region, x, y).or_else(|| {
                let inside = x >= f64::from(region.x)
                    && x < f64::from(region.right())
                    && y >= f64::from(region.y)
                    && y < f64::from(region.bottom());
                inside.then_some(Handle::Move)
            })
        }

        fn begin_drag(&self, x: f64, y: f64) {
            if let Some(tool) = self.tool()
                && self.inside(x, y)
                && self.handle_at(x, y).is_none()
            {
                self.begin_mark(tool, x, y);
                return;
            }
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
                Some(Grip::Draw(x, y)) => {
                    if let Some(mark) = self.drawing.borrow_mut().as_mut() {
                        mark.shape.extend((x + dx, y + dy));
                    }
                    self.obj().queue_draw();
                    return;
                }
                None => return,
            };
            self.region.set(Some(next));
            self.obj().queue_draw();
        }

        fn end_drag(&self) {
            let Some(grip) = self.grip.take() else { return };
            if let Grip::Draw(..) = grip {
                if let Some(mark) = self.drawing.take().filter(|mark| !mark.shape.is_empty()) {
                    self.add(mark);
                }
                self.obj().queue_allocate();
                self.obj().queue_draw();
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

        /// A press with `tool` on inside the region: a placed mark goes down at once (Counter) or
        /// asks for its text (Text); a dragged one follows the pointer.
        fn begin_mark(&self, tool: Tool, x: f64, y: f64) {
            let Some((color, width)) = self.tools.get().map(RegionTools::style) else { return };
            match tool {
                Tool::Counter => {
                    let n = annotate::next_counter(self.history.borrow().marks());
                    self.add(Mark { shape: Shape::Counter((x, y), n), color, width });
                }
                Tool::Text => {
                    self.text_at.set((x, y));
                    if let Some((popover, entry)) = self.text.get() {
                        entry.set_text("");
                        let at = gdk::Rectangle::new(x.round() as i32, y.round() as i32, 1, 1);
                        popover.set_pointing_to(Some(&at));
                        popover.popup();
                        entry.grab_focus();
                    }
                }
                _ => {
                    if let Some(shape) = Shape::dragged(tool, (x, y), (x, y)) {
                        self.drawing.replace(Some(Mark { shape, color, width }));
                        self.grip.set(Some(Grip::Draw(x, y)));
                    }
                }
            }
            self.obj().queue_draw();
        }

        /// The Text entry's Enter: the text goes where the Text tool was pressed.
        fn place_text(&self) {
            let Some((popover, entry)) = self.text.get() else { return };
            let text = entry.text().to_string();
            popover.popdown();
            let Some((color, width)) = self.tools.get().map(RegionTools::style) else { return };
            let mark = Mark { shape: Shape::Text(self.text_at.get(), text), color, width };
            if !mark.shape.is_empty() {
                self.add(mark);
            }
        }

        pub fn add(&self, mark: Mark) {
            self.history.borrow_mut().push(mark);
            self.history_changed();
        }

        pub fn history_changed(&self) {
            if let Some(tools) = self.tools.get() {
                let history = self.history.borrow();
                tools.undo.set_sensitive(history.can_undo());
                tools.redo.set_sensitive(history.can_redo());
            }
            self.obj().queue_draw();
        }
    }
}

glib::wrapper! {
    pub struct RegionCanvas(ObjectSubclass<imp::RegionCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl RegionCanvas {
    /// A canvas over `frame`, a monitor's frame with `scale` stream pixels per logical pixel.
    pub fn new(frame: Pixbuf, scale: f64, actions: RegionActions) -> Self {
        // GTK 4.22 crashes in a worker thread drawing a texture without alpha (seen on X11, GL and
        // cairo alike): give the frame an alpha channel.
        let frame = if frame.has_alpha() { frame } else { frame.add_alpha(false, 0, 0, 0).unwrap_or(frame) };
        let canvas: Self = glib::Object::new();
        let imp = canvas.imp();
        imp.texture.replace(Some(gdk::Texture::for_pixbuf(&frame)));
        imp.frame.replace(Some(frame));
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

    /// Show `region` (logical pixels) as drawn: `region_look`'s pictures.
    pub fn set_region(&self, region: Rect) {
        self.imp().region.set(Some(region));
        self.queue_allocate();
        self.queue_draw();
    }

    /// Add a mark as if drawn: `region_look`'s pictures.
    pub fn add_mark(&self, mark: Mark) {
        self.imp().add(mark);
    }

    /// Turn `tool` on (or every tool off).
    pub fn set_tool(&self, tool: Option<Tool>) {
        if let Some(tools) = self.imp().tools.get() {
            tools.set_tool(tool);
        }
    }

    /// A region is drawn.
    pub fn has_region(&self) -> bool {
        self.imp().region.get().is_some()
    }

    /// Undo the last mark (Ctrl+Z).
    pub fn undo(&self) {
        if self.imp().history.borrow_mut().undo() {
            self.imp().history_changed();
        }
    }

    /// Redo the last undone mark (Ctrl+Shift+Z).
    pub fn redo(&self) {
        if self.imp().history.borrow_mut().redo() {
            self.imp().history_changed();
        }
    }

    /// The Text entry is open: the keys are its own.
    pub fn editing_text(&self) -> bool {
        self.imp().text.get().is_some_and(|(popover, _)| popover.is_visible())
    }

    /// The region with its marks, in this monitor's stream pixels, drawn by the window's renderer
    /// with the same code as on screen.
    pub fn render(&self) -> Option<gdk::Texture> {
        let imp = self.imp();
        let region = imp.region.get()?;
        let scale = imp.scale.get();
        let physical = area::to_physical(region, scale);
        let snapshot = gtk::Snapshot::new();
        snapshot.scale(scale as f32, scale as f32);
        snapshot.translate(&graphene::Point::new(-region.x as f32, -region.y as f32));
        snapshot.push_clip(&graphene::Rect::new(
            region.x as f32,
            region.y as f32,
            region.width as f32,
            region.height as f32,
        ));
        if let Some(texture) = imp.texture.borrow().as_ref() {
            snapshot.append_texture(texture, &graphene::Rect::new(0.0, 0.0, self.width() as f32, self.height() as f32));
        }
        if let Some(frame) = imp.frame.borrow().as_ref() {
            for mark in imp.history.borrow().marks() {
                region_marks::draw(&snapshot, self, mark, frame, scale);
            }
        }
        snapshot.pop();
        let node = snapshot.to_node()?;
        let viewport = graphene::Rect::new(0.0, 0.0, physical.width as f32, physical.height as f32);
        Some(self.native()?.renderer()?.render_texture(&node, Some(&viewport)))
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
    /// A window over `frame` for the monitor it is later shown on.
    pub fn new(app: Option<&gtk::Application>, frame: Pixbuf, scale: f64, actions: RegionActions) -> Self {
        let canvas = RegionCanvas::new(frame, scale, actions);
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
                if canvas.editing_text() {
                    return glib::Propagation::Proceed;
                }
                let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
                let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
                match key {
                    gdk::Key::z | gdk::Key::Z if ctrl && shift => canvas.redo(),
                    gdk::Key::z | gdk::Key::Z if ctrl => canvas.undo(),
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
