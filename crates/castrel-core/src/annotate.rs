//! Annotations on a region screenshot: the marks as drawn, in the overlay's logical pixels, and
//! their undo history. Drawing them is the app's (`region_marks.rs`).

/// A point in the overlay's logical pixels.
pub type Point = (f64, f64);

/// A drawing tool on the region toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    Text,
    Pixelate,
    Counter,
}

impl Tool {
    pub const ALL: [Tool; 8] =
        [Tool::Pen, Tool::Line, Tool::Arrow, Tool::Rectangle, Tool::Ellipse, Tool::Text, Tool::Pixelate, Tool::Counter];

    /// A click places it (Text, Counter); the others are dragged.
    pub fn is_placed(self) -> bool {
        matches!(self, Tool::Text | Tool::Counter)
    }
}

/// What a mark is, where.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Pen(Vec<Point>),
    Line(Point, Point),
    Arrow(Point, Point),
    Rectangle(Point, Point),
    Ellipse(Point, Point),
    Text(Point, String),
    Pixelate(Point, Point),
    Counter(Point, u32),
}

/// A mark: its shape, colour (RGBA) and line width (logical pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub color: [f32; 4],
    pub width: f64,
}

impl Shape {
    /// A dragged tool's shape from the press point to the pointer; `None` for a placed tool.
    pub fn dragged(tool: Tool, from: Point, to: Point) -> Option<Shape> {
        Some(match tool {
            Tool::Pen => Shape::Pen(vec![from, to]),
            Tool::Line => Shape::Line(from, to),
            Tool::Arrow => Shape::Arrow(from, to),
            Tool::Rectangle => Shape::Rectangle(from, to),
            Tool::Ellipse => Shape::Ellipse(from, to),
            Tool::Pixelate => Shape::Pixelate(from, to),
            Tool::Text | Tool::Counter => return None,
        })
    }

    /// The shape as the pointer moves on to `to`: a pen gains a point, the others move their end.
    pub fn extend(&mut self, to: Point) {
        match self {
            Shape::Pen(points) => points.push(to),
            Shape::Line(_, end)
            | Shape::Arrow(_, end)
            | Shape::Rectangle(_, end)
            | Shape::Ellipse(_, end)
            | Shape::Pixelate(_, end) => *end = to,
            Shape::Text(..) | Shape::Counter(..) => {}
        }
    }

    /// Too small to keep (a click with a dragged tool).
    pub fn is_empty(&self) -> bool {
        let tiny = |a: Point, b: Point| (a.0 - b.0).abs() < 2.0 && (a.1 - b.1).abs() < 2.0;
        match self {
            Shape::Pen(points) => points.len() < 2,
            Shape::Line(a, b)
            | Shape::Arrow(a, b)
            | Shape::Rectangle(a, b)
            | Shape::Ellipse(a, b)
            | Shape::Pixelate(a, b) => tiny(*a, *b),
            Shape::Text(_, text) => text.trim().is_empty(),
            Shape::Counter(..) => false,
        }
    }
}

/// `(x, y, width, height)` of the box between two corners, whichever way they lie.
pub fn corners(a: Point, b: Point) -> (f64, f64, f64, f64) {
    (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
}

/// The two ends of an arrow head at `to`, for a shaft from `from` drawn `width` wide: 30 degrees
/// off the shaft, longer for wider lines.
pub fn arrow_head(from: Point, to: Point, width: f64) -> (Point, Point) {
    let length = 10.0 + 3.0 * width;
    let angle = (to.1 - from.1).atan2(to.0 - from.0);
    let spread = std::f64::consts::FRAC_PI_6;
    let end = |a: f64| (to.0 - length * a.cos(), to.1 - length * a.sin());
    (end(angle - spread), end(angle + spread))
}

/// The number the next Counter shows: one more than the highest so far.
pub fn next_counter(marks: &[Mark]) -> u32 {
    marks
        .iter()
        .filter_map(|mark| match mark.shape {
            Shape::Counter(_, n) => Some(n),
            _ => None,
        })
        .max()
        .unwrap_or(0)
        + 1
}

/// The marks, with undo and redo: a new mark drops what was undone.
#[derive(Clone, Debug, Default)]
pub struct History {
    marks: Vec<Mark>,
    undone: Vec<Mark>,
}

impl History {
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn push(&mut self, mark: Mark) {
        self.marks.push(mark);
        self.undone.clear();
    }

    /// Take the last mark back; false when there is none.
    pub fn undo(&mut self) -> bool {
        self.marks.pop().map(|mark| self.undone.push(mark)).is_some()
    }

    /// Put the last undone mark back; false when there is none.
    pub fn redo(&mut self) -> bool {
        self.undone.pop().map(|mark| self.marks.push(mark)).is_some()
    }

    pub fn can_undo(&self) -> bool {
        !self.marks.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(shape: Shape) -> Mark {
        Mark { shape, color: [1.0, 0.0, 0.0, 1.0], width: 4.0 }
    }

    #[test]
    fn a_dragged_shape_follows_the_pointer_and_a_pen_keeps_every_point() {
        let mut line = Shape::dragged(Tool::Line, (0.0, 0.0), (1.0, 1.0)).unwrap();
        line.extend((40.0, 30.0));
        assert_eq!(line, Shape::Line((0.0, 0.0), (40.0, 30.0)));
        let mut pen = Shape::dragged(Tool::Pen, (0.0, 0.0), (1.0, 1.0)).unwrap();
        pen.extend((5.0, 2.0));
        assert_eq!(pen, Shape::Pen(vec![(0.0, 0.0), (1.0, 1.0), (5.0, 2.0)]));
        assert_eq!(Shape::dragged(Tool::Text, (0.0, 0.0), (1.0, 1.0)), None, "text is placed, not dragged");
    }

    #[test]
    fn a_click_with_a_dragged_tool_is_dropped() {
        assert!(Shape::Rectangle((10.0, 10.0), (11.0, 10.5)).is_empty());
        assert!(!Shape::Rectangle((10.0, 10.0), (30.0, 10.0)).is_empty(), "a flat box is still a line");
        assert!(Shape::Text((0.0, 0.0), "  ".into()).is_empty());
        assert!(!Shape::Counter((0.0, 0.0), 1).is_empty());
    }

    #[test]
    fn corners_give_the_box_whichever_way_it_was_drawn() {
        assert_eq!(corners((50.0, 40.0), (10.0, 100.0)), (10.0, 40.0, 40.0, 60.0));
    }

    #[test]
    fn the_arrow_head_points_back_along_the_shaft() {
        let (a, b) = arrow_head((0.0, 0.0), (100.0, 0.0), 4.0);
        let length = 10.0 + 3.0 * 4.0;
        let back = length * std::f64::consts::FRAC_PI_6.cos();
        assert!((a.0 - (100.0 - back)).abs() < 1e-9 && (b.0 - (100.0 - back)).abs() < 1e-9);
        assert!((a.1 + b.1).abs() < 1e-9, "symmetric about the shaft");
        assert!(a.1.abs() > 1.0);
    }

    #[test]
    fn counters_number_on_from_the_highest() {
        let marks = vec![mark(Shape::Counter((0.0, 0.0), 1)), mark(Shape::Line((0.0, 0.0), (5.0, 5.0)))];
        assert_eq!(next_counter(&marks), 2);
        assert_eq!(next_counter(&[]), 1);
    }

    #[test]
    fn undo_and_redo_walk_the_marks_and_a_new_mark_drops_the_undone() {
        let mut history = History::default();
        history.push(mark(Shape::Counter((0.0, 0.0), 1)));
        history.push(mark(Shape::Counter((0.0, 0.0), 2)));
        assert!(history.undo());
        assert_eq!(history.marks().len(), 1);
        assert!(history.can_redo());
        assert!(history.redo());
        assert_eq!(history.marks().len(), 2);
        assert!(history.undo());
        history.push(mark(Shape::Line((0.0, 0.0), (5.0, 5.0))));
        assert!(!history.can_redo(), "a new mark drops the undone one");
        assert!(history.undo() && history.undo() && !history.undo());
    }
}
