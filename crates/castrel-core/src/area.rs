//! Geometry of the record area, in logical pixels of one monitor.
//!
//! The canonical value is the rectangle that
//! gets recorded; the blue frame is drawn just outside it, and the handles sit on the frame line.

/// Width of the frame line drawn around the record area, outside it.
pub const FRAME_WIDTH: f64 = 4.0;
/// Radius of a handle circle.
pub const HANDLE_RADIUS: f64 = 20.0;
/// Smallest record area.
pub const MIN_WIDTH: i32 = 320;
/// Smallest record area.
pub const MIN_HEIGHT: i32 = 200;
/// Smallest region screenshot, either side; a press with less movement is a click, not a region.
pub const MIN_REGION: i32 = 8;

/// An integer rectangle: `x`, `y` is the top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// Centre point, in the same units.
    pub fn center(&self) -> (f64, f64) {
        (f64::from(self.x) + f64::from(self.width) / 2.0, f64::from(self.y) + f64::from(self.height) / 2.0)
    }
}

/// A monitor as the overlay sees it: where it is in overlay coordinates, and how many stream
/// (physical) pixels one overlay pixel is on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub connector: String,
    pub bounds: Rect,
    pub stream_scale: f64,
}

/// The record area the overlay starts with.
pub const DEFAULT_AREA: Rect = Rect::new(200, 200, MIN_WIDTH, MIN_HEIGHT);

/// A grip on the frame: eight resize handles and the move handle in the middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
    Move,
}

impl Handle {
    pub const ALL: [Handle; 9] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
        Handle::Move,
    ];

    /// Centre of this handle for `area`: on the frame line, or the middle of the area for `Move`.
    pub fn center(self, area: Rect) -> (f64, f64) {
        let half = FRAME_WIDTH / 2.0;
        let left = f64::from(area.x) - half;
        let right = f64::from(area.right()) + half;
        let top = f64::from(area.y) - half;
        let bottom = f64::from(area.bottom()) + half;
        let cx = f64::from(area.x) + f64::from(area.width) / 2.0;
        let cy = f64::from(area.y) + f64::from(area.height) / 2.0;
        match self {
            Handle::TopLeft => (left, top),
            Handle::Top => (cx, top),
            Handle::TopRight => (right, top),
            Handle::Right => (right, cy),
            Handle::BottomRight => (right, bottom),
            Handle::Bottom => (cx, bottom),
            Handle::BottomLeft => (left, bottom),
            Handle::Left => (left, cy),
            Handle::Move => (cx, cy),
        }
    }

    fn moves_left(self) -> bool {
        matches!(self, Handle::TopLeft | Handle::Left | Handle::BottomLeft)
    }

    fn moves_right(self) -> bool {
        matches!(self, Handle::TopRight | Handle::Right | Handle::BottomRight)
    }

    fn moves_top(self) -> bool {
        matches!(self, Handle::TopLeft | Handle::Top | Handle::TopRight)
    }

    fn moves_bottom(self) -> bool {
        matches!(self, Handle::BottomLeft | Handle::Bottom | Handle::BottomRight)
    }
}

/// The handle under the point `(x, y)`, if any.
pub fn hit_test(area: Rect, x: f64, y: f64) -> Option<Handle> {
    Handle::ALL.into_iter().find(|handle| {
        let (cx, cy) = handle.center(area);
        (x - cx).hypot(y - cy) <= HANDLE_RADIUS + 1.0
    })
}

/// The area after dragging `handle` by `(dx, dy)` from where the drag started (`start`).
///
/// Edges a handle does not move stay put; the area keeps at least `MIN_WIDTH` x `MIN_HEIGHT` and
/// stays inside `bounds`.
pub fn drag(handle: Handle, start: Rect, dx: f64, dy: f64, bounds: Rect) -> Rect {
    drag_min(handle, start, dx, dy, bounds, (MIN_WIDTH, MIN_HEIGHT))
}

/// [`drag`] with its own smallest size, `(width, height)`.
pub fn drag_min(handle: Handle, start: Rect, dx: f64, dy: f64, bounds: Rect, min: (i32, i32)) -> Rect {
    let (min_width, min_height) = min;
    let dx = dx.round() as i32;
    let dy = dy.round() as i32;
    if handle == Handle::Move {
        return fit(Rect::new(start.x + dx, start.y + dy, start.width, start.height), bounds);
    }
    let mut left = start.x;
    let mut top = start.y;
    let mut right = start.right();
    let mut bottom = start.bottom();
    if handle.moves_left() {
        left = between(start.x + dx, bounds.x, right - min_width);
    }
    if handle.moves_right() {
        right = between(right + dx, left + min_width, bounds.right());
    }
    if handle.moves_top() {
        top = between(start.y + dy, bounds.y, bottom - min_height);
    }
    if handle.moves_bottom() {
        bottom = between(bottom + dy, top + min_height, bounds.bottom());
    }
    Rect::new(left, top, right - left, bottom - top)
}

/// The rectangle drawn from the press point `from` to the pointer `to`, whichever way the pointer
/// went, kept inside `bounds`.
pub fn span(from: (f64, f64), to: (f64, f64), bounds: Rect) -> Rect {
    let clamp_x = |v: f64| between(v.round() as i32, bounds.x, bounds.right());
    let clamp_y = |v: f64| between(v.round() as i32, bounds.y, bounds.bottom());
    let (x0, x1) = (clamp_x(from.0), clamp_x(to.0));
    let (y0, y1) = (clamp_y(from.1), clamp_y(to.1));
    Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
}

/// `area` moved and, if needed, shrunk to fit inside `bounds`.
pub fn fit(area: Rect, bounds: Rect) -> Rect {
    let width = area.width.min(bounds.width);
    let height = area.height.min(bounds.height);
    let x = between(area.x, bounds.x, bounds.right() - width);
    let y = between(area.y, bounds.y, bounds.bottom() - height);
    Rect::new(x, y, width, height)
}

/// The area in physical pixels for a monitor `scale`; each edge is rounded on its own, so
/// adjacent areas still share their edge.
pub fn to_physical(area: Rect, scale: f64) -> Rect {
    let edge = |v: i32| (f64::from(v) * scale).round() as i32;
    let (x0, y0) = (edge(area.x), edge(area.y));
    Rect::new(x0, y0, edge(area.right()) - x0, edge(area.bottom()) - y0)
}

/// The smallest rectangle holding every monitor.
pub fn desktop_bounds(monitors: &[Monitor]) -> Rect {
    let Some(first) = monitors.first() else { return Rect::default() };
    let (mut left, mut top, mut right, mut bottom) =
        (first.bounds.x, first.bounds.y, first.bounds.right(), first.bounds.bottom());
    for m in &monitors[1..] {
        left = left.min(m.bounds.x);
        top = top.min(m.bounds.y);
        right = right.max(m.bounds.right());
        bottom = bottom.max(m.bounds.bottom());
    }
    Rect::new(left, top, right - left, bottom - top)
}

/// Index of the monitor that owns `area`: the one holding its centre, else the nearest one.
pub fn owner(area: Rect, monitors: &[Monitor]) -> Option<usize> {
    let (cx, cy) = area.center();
    let distance = |b: Rect| {
        let dx = (f64::from(b.x) - cx).max(cx - f64::from(b.right())).max(0.0);
        let dy = (f64::from(b.y) - cy).max(cy - f64::from(b.bottom())).max(0.0);
        dx.hypot(dy)
    };
    let inside = |b: Rect| {
        cx >= f64::from(b.x) && cx < f64::from(b.right()) && cy >= f64::from(b.y) && cy < f64::from(b.bottom())
    };
    monitors.iter().position(|m| inside(m.bounds)).or_else(|| {
        (0..monitors.len()).min_by(|&a, &b| distance(monitors[a].bounds).total_cmp(&distance(monitors[b].bounds)))
    })
}

/// Where a drag of `handle` may go: the whole desktop for a move (the area can travel to another
/// monitor), the owning monitor for a resize.
pub fn drag_bounds(handle: Handle, start: Rect, monitors: &[Monitor]) -> Rect {
    if handle == Handle::Move && !monitors.is_empty() {
        return desktop_bounds(monitors);
    }
    owner(start, monitors).map_or(start, |i| monitors[i].bounds)
}

/// `area` fitted inside the monitor that owns it, as after a drop: one monitor stream records it.
pub fn settle(area: Rect, monitors: &[Monitor]) -> Rect {
    owner(area, monitors).map_or(area, |i| fit(area, monitors[i].bounds))
}

/// `area` relative to `monitor`, in that monitor's stream pixels.
pub fn on_monitor(area: Rect, monitor: &Monitor) -> Rect {
    let b = monitor.bounds;
    to_physical(Rect::new(area.x - b.x, area.y - b.y, area.width, area.height), monitor.stream_scale)
}

/// The parts of the overlay that take pointer input: each handle's square and the frame line.
/// Everything else (the inside of the area, the rest of the screen) lets clicks through.
pub fn input_rects(area: Rect) -> Vec<Rect> {
    let fw = FRAME_WIDTH as i32;
    let reach = HANDLE_RADIUS as i32 + 2;
    let mut rects = vec![
        Rect::new(area.x - fw, area.y - fw, area.width + 2 * fw, fw),
        Rect::new(area.x - fw, area.bottom(), area.width + 2 * fw, fw),
        Rect::new(area.x - fw, area.y, fw, area.height),
        Rect::new(area.right(), area.y, fw, area.height),
    ];
    rects.extend(Handle::ALL.into_iter().map(|handle| {
        let (cx, cy) = handle.center(area);
        let (cx, cy) = (cx.round() as i32, cy.round() as i32);
        Rect::new(cx - reach, cy - reach, 2 * reach, 2 * reach)
    }));
    rects
}

/// The text shown next to `handle` while it is dragged (`HandleTopLeftSize` and its siblings):
/// the edges it moves, in the stream pixels of `physical`, one per line. The move handle shows the
/// top-left corner.
pub fn drag_label(handle: Handle, physical: Rect) -> String {
    let handle = if handle == Handle::Move { Handle::TopLeft } else { handle };
    let x = if handle.moves_left() {
        Some(physical.x)
    } else if handle.moves_right() {
        Some(physical.right())
    } else {
        None
    };
    let y = if handle.moves_top() {
        Some(physical.y)
    } else if handle.moves_bottom() {
        Some(physical.bottom())
    } else {
        None
    };
    let parts: Vec<String> = [x.map(|x| format!("x:{x}")), y.map(|y| format!("y:{y}"))].into_iter().flatten().collect();
    parts.join("\n")
}

/// Top-left corner of a `width` x `height` drag label for `handle`: inside `area`, a handle radius
/// in from the handle's centre, so it covers neither the handle nor anything outside the area.
pub fn label_origin(handle: Handle, area: Rect, width: f64, height: f64) -> (f64, f64) {
    let handle = if handle == Handle::Move { Handle::TopLeft } else { handle };
    let (cx, cy) = area.center();
    let place = |near: Option<i32>, far: Option<i32>, centre: f64, size: f64| match (near, far) {
        (Some(edge), _) => f64::from(edge) + HANDLE_RADIUS,
        (_, Some(edge)) => f64::from(edge) - HANDLE_RADIUS - size,
        _ => centre - size / 2.0,
    };
    let edge = |moves: bool, value: i32| moves.then_some(value);
    (
        place(edge(handle.moves_left(), area.x), edge(handle.moves_right(), area.right()), cx, width),
        place(edge(handle.moves_top(), area.y), edge(handle.moves_bottom(), area.bottom()), cy, height),
    )
}

/// The area after an arrow key: one pixel on the edges `handle` moves along that
/// axis (the whole area for the move handle), within the minimum size, settled on its monitor.
pub fn nudge(handle: Handle, area: Rect, dx: i32, dy: i32, monitors: &[Monitor]) -> Rect {
    let bounds = drag_bounds(handle, area, monitors);
    settle(drag(handle, area, f64::from(dx), f64::from(dy), bounds), monitors)
}

/// `value` limited to `lo..=hi`; when the range is empty, `hi` wins (unlike `clamp`, never panics).
fn between(value: i32, lo: i32, hi: i32) -> i32 {
    value.max(lo).min(hi)
}

#[cfg(test)]
mod tests;
