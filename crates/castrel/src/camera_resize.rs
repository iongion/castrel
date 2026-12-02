//! Aspect-constrained pointer resizing for the frameless presenter window.

use std::cell::Cell;
use std::rc::Rc;

use gst::prelude::GObjectExtManualGst;
use gtk::prelude::*;
use gtk::{gdk, glib};

const CORNER_SIZE: i32 = 24;
const BORDER_SIZE: i32 = 8;

#[derive(Clone, Copy)]
struct Edge(i32, i32);

impl Edge {
    fn at(width: i32, height: i32, x: f64, y: f64) -> Option<Self> {
        let axis = |position: f64, length: i32, band: i32| {
            if position < f64::from(band) {
                -1
            } else if position >= f64::from(length - band) {
                1
            } else {
                0
            }
        };
        let corner = (axis(x, width, CORNER_SIZE), axis(y, height, CORNER_SIZE));
        if corner.0 != 0 && corner.1 != 0 {
            return Some(Self(corner.0, corner.1));
        }
        let border = (axis(x, width, BORDER_SIZE), axis(y, height, BORDER_SIZE));
        (border != (0, 0)).then_some(Self(border.0, border.1))
    }

    fn appearance(self) -> (&'static str, &'static str) {
        match (self.0, self.1) {
            (-1, -1) => ("nw-resize", "bottom-right"),
            (0, -1) => ("n-resize", "bottom"),
            (1, -1) => ("ne-resize", "bottom-left"),
            (-1, 0) => ("w-resize", "right"),
            (1, 0) => ("e-resize", "left"),
            (-1, 1) => ("sw-resize", "top-right"),
            (0, 1) => ("s-resize", "top"),
            _ => ("se-resize", "top-left"),
        }
    }

    fn origin_offset(self, (before_w, before_h): (i32, i32), (now_w, now_h): (i32, i32)) -> (i32, i32) {
        let offset = |direction, before, now| match direction {
            -1 => before - now,
            0 => before / 2 - now / 2,
            _ => 0,
        };
        (offset(self.0, before_w, now_w), offset(self.1, before_h, now_h))
    }

    fn width_delta(self, dx: f64, dy: f64, ratio: f64) -> f64 {
        let along_x = f64::from(self.0) * dx;
        let along_y = f64::from(self.1) * dy;
        match (self.0, self.1) {
            (0, _) => along_y * ratio,
            (_, 0) => along_x,
            _ => (along_x + along_y / ratio) / (1.0 + 1.0 / (ratio * ratio)),
        }
    }
}

#[derive(Clone, Copy)]
struct Resize {
    edge: Edge,
    start: (i32, i32),
    pointer: (f64, f64),
    ratio: f64,
    max_width: f64,
}

impl Resize {
    fn start(window: &gtk::Window, frame: &gtk::AspectFrame, edge: Edge, pointer: (f64, f64)) -> Self {
        let ratio = f64::from(frame.ratio());
        let max_width = window.surface().and_then(|surface| surface.display().monitor_at_surface(&surface)).map_or(
            f64::from(i32::MAX),
            |monitor| {
                let area = monitor.geometry();
                f64::from(area.width()).min(f64::from(area.height()) * ratio)
            },
        );
        Self { edge, start: (window.width(), window.height()), pointer, ratio, max_width }
    }

    fn size(self, now: (i32, i32), (x, y): (f64, f64)) -> (i32, i32) {
        // The opposite edge stays anchored. Convert the moving surface's pointer coordinates back
        // into the coordinate space where the drag began.
        let (ox, oy) = self.edge.origin_offset(self.start, now);
        let dx = x - self.pointer.0 + f64::from(ox);
        let dy = y - self.pointer.1 + f64::from(oy);
        let min_width = minimum_width(self.ratio);
        let width = (f64::from(self.start.0) + self.edge.width_delta(dx, dy, self.ratio))
            .clamp(min_width, self.max_width.max(min_width))
            .round();
        (width as i32, (width / self.ratio).round() as i32)
    }
}

fn minimum_width(ratio: f64) -> f64 {
    f64::from(CORNER_SIZE * 2) * ratio.max(1.0)
}

pub fn set_aspect(window: &gtk::Window, frame: &gtk::AspectFrame, ratio: f32) {
    if frame.ratio() == ratio {
        return;
    }
    frame.set_ratio(ratio);
    let ratio = f64::from(ratio);
    let (width, height) = window.default_size();
    let width = f64::from(width).min(f64::from(height) * ratio).max(minimum_width(ratio)).round();
    window.set_default_size(width as i32, (width / ratio).round() as i32);
}

pub fn contents(picture: &gtk::Picture, frame: &gtk::AspectFrame) -> gtk::Overlay {
    let mover = gtk::WindowHandle::new();
    mover.set_child(Some(picture));
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&mover));
    overlay.set_size_request(2 * CORNER_SIZE, 2 * CORNER_SIZE);

    let active = Rc::new(Cell::new(None::<Resize>));
    let motion = gtk::EventControllerMotion::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    motion.connect_motion({
        let active = active.clone();
        move |motion, x, y| {
            if let Some(widget) = motion.widget() {
                let edge =
                    active.get().map(|resize| resize.edge).or_else(|| Edge::at(widget.width(), widget.height(), x, y));
                widget.set_cursor_from_name(edge.map(|edge| edge.appearance().0));
            }
        }
    });
    overlay.add_controller(motion);

    let drag = gtk::GestureDrag::builder()
        .button(gdk::BUTTON_PRIMARY)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    drag.connect_drag_begin(glib::clone!(
        #[strong]
        active,
        #[weak]
        frame,
        move |drag, x, y| {
            let Some(widget) = drag.widget() else { return };
            let Some(edge) = Edge::at(widget.width(), widget.height(), x, y) else {
                drag.set_state(gtk::EventSequenceState::Denied);
                return;
            };
            let Some(window) = widget.root().and_downcast::<gtk::Window>() else { return };
            let Some(pointer) = drag.current_event().and_then(|event| event.position()) else { return };
            let (cursor, gravity) = edge.appearance();
            // GNOME 50's GTK supports the toplevel gravity property for client resizes.
            window.set_property_from_str("gravity", gravity);
            widget.set_cursor_from_name(Some(cursor));
            active.set(Some(Resize::start(&window, &frame, edge, pointer)));
            drag.set_state(gtk::EventSequenceState::Claimed);
        }
    ));
    drag.connect_drag_update({
        let active = active.clone();
        move |drag, _, _| {
            let Some(resize) = active.get() else { return };
            let Some(window) = drag.widget().and_then(|widget| widget.root()).and_downcast::<gtk::Window>() else {
                return;
            };
            let Some(event) = drag.current_event() else { return };
            // GTK also dispatches untimed motion after allocation, using the old local coordinates.
            if event.time() == gdk::CURRENT_TIME {
                return;
            }
            let Some(pointer) = event.position() else { return };
            let (width, height) = resize.size((window.width(), window.height()), pointer);
            if window.default_size() != (width, height) {
                window.set_default_size(width, height);
            }
        }
    });
    drag.connect_drag_end({
        let active = active.clone();
        move |_, _, _| active.set(None)
    });
    drag.connect_cancel(move |_, _| active.set(None));
    overlay.add_controller(drag);
    overlay
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_scale_both_dimensions_and_keep_the_opposite_edge() {
        let mut resize = Resize {
            edge: Edge(1, 0),
            start: (640, 360),
            pointer: (640.0, 180.0),
            ratio: 16.0 / 9.0,
            max_width: 1000.0,
        };
        assert_eq!(resize.size((640, 360), (800.0, 180.0)), (800, 450));
        resize.edge = Edge(-1, 0);
        resize.pointer = (1.0, 180.0);
        assert_eq!(resize.size((800, 450), (1.0, 225.0)), (800, 450));
        resize.edge = Edge(0, -1);
        resize.pointer = (320.0, 1.0);
        assert_eq!(resize.size((640, 360), (320.0, -89.0)), (800, 450));
    }

    #[test]
    fn corner_drag_tracks_the_pointer_after_window_origin_moves() {
        let resize =
            Resize { edge: Edge(-1, -1), start: (640, 360), pointer: (4.0, 4.0), ratio: 16.0 / 9.0, max_width: 1000.0 };
        assert_eq!(resize.edge.origin_offset(resize.start, (688, 387)), (-48, -27));
        assert_eq!(resize.size((640, 360), (-44.0, -23.0)), (688, 387));
        assert_eq!(resize.size((688, 387), (4.0, 4.0)), (688, 387));
        assert_eq!(resize.size((688, 387), (52.0, 31.0)), (640, 360));
    }
}
