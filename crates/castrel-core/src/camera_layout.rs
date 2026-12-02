//! Presenter tile placement in stream pixels.

use crate::area::Rect;

pub const MIN_SIZE: i32 = 10;
pub const MAX_SIZE: i32 = 50;

/// Presets in the order shown in the Position row.
pub const ANCHORS: [(Edge, i32); 8] = [
    (Edge::Top, 0),
    (Edge::Top, 50),
    (Edge::Top, 100),
    (Edge::Left, 50),
    (Edge::Right, 50),
    (Edge::Bottom, 0),
    (Edge::Bottom, 50),
    (Edge::Bottom, 100),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    fn axes(self) -> (i32, i32) {
        match self {
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
            Self::Up => (0, -1),
            Self::Down => (0, 1),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    Top,
    Right,
    #[default]
    Bottom,
    Left,
}

impl Edge {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "top" => Some(Self::Top),
            "right" => Some(Self::Right),
            "bottom" => Some(Self::Bottom),
            "left" => Some(Self::Left),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Right => "right",
            Self::Bottom => "bottom",
            Self::Left => "left",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub edge: Edge,
    /// Percent along the edge, from left to right or top to bottom.
    pub along: i32,
    /// Tile width as a percent of the frame width.
    pub size: i32,
    pub margin: i32,
}

impl Default for Placement {
    fn default() -> Self {
        Self { edge: Edge::Bottom, along: 100, size: 25, margin: 24 }
    }
}

impl Placement {
    pub fn at(self, edge: Edge, along: i32) -> Self {
        let along = along.clamp(0, 100);
        let (edge, along) = match (edge, along) {
            (Edge::Left, 0) => (Edge::Top, 0),
            (Edge::Right, 0) => (Edge::Top, 100),
            (Edge::Left, 100) => (Edge::Bottom, 0),
            (Edge::Right, 100) => (Edge::Bottom, 100),
            _ => (edge, along),
        };
        Self { edge, along, ..self }
    }

    pub fn preset(self) -> Option<usize> {
        let position = self.at(self.edge, self.along);
        ANCHORS.iter().position(|&(edge, along)| position.edge == edge && position.along == along)
    }

    pub fn step(self, direction: Direction, fine: bool) -> Self {
        let (dx, dy) = direction.axes();
        let horizontal = matches!(self.edge, Edge::Top | Edge::Bottom);
        if fine {
            if horizontal && dx != 0 || !horizontal && dy != 0 {
                return self.at(self.edge, self.along + 5 * (dx + dy));
            }
            if horizontal
                && matches!(self.along, 0 | 100)
                && ((self.edge == Edge::Top && dy > 0) || (self.edge == Edge::Bottom && dy < 0))
            {
                let edge = if self.along == 0 { Edge::Left } else { Edge::Right };
                return self.at(edge, if dy > 0 { 5 } else { 95 });
            }
            return self;
        }

        let along = (self.along.clamp(0, 100) + 25) / 50;
        let (x, y) = match self.edge {
            Edge::Top => (along, 0),
            Edge::Right => (2, along),
            Edge::Bottom => (along, 2),
            Edge::Left => (0, along),
        };
        let (mut x, mut y) = ((x + dx).clamp(0, 2), (y + dy).clamp(0, 2));
        if (x, y) == (1, 1) {
            x += dx;
            y += dy;
        }
        match (x, y) {
            (_, 0) => self.at(Edge::Top, x * 50),
            (_, 2) => self.at(Edge::Bottom, x * 50),
            (0, _) => self.at(Edge::Left, y * 50),
            _ => self.at(Edge::Right, y * 50),
        }
    }

    /// Project the tile's wanted centre onto an edge, retaining the current edge near a tie.
    /// `scale` is frame pixels per logical preview pixel.
    pub fn drag_to(self, frame: Rect, aspect: (u32, u32), point: (f64, f64), scale: f64, occupied: &[Rect]) -> Self {
        let Some(top_left) = self.at(Edge::Top, 0).rect(frame, aspect).map(|rect| rect.center()) else { return self };
        let Some(bottom_right) = self.at(Edge::Bottom, 100).rect(frame, aspect).map(|rect| rect.center()) else {
            return self;
        };
        let (x, y) = point;
        let distance = |edge| match edge {
            Edge::Top => (y - top_left.1).abs(),
            Edge::Right => (x - bottom_right.0).abs(),
            Edge::Bottom => (y - bottom_right.1).abs(),
            Edge::Left => (x - top_left.0).abs(),
        };
        let edge = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left]
            .into_iter()
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
            .filter(|&edge| distance(edge) + 8.0 * scale < distance(self.edge))
            .unwrap_or(self.edge);
        let (value, start, end) = match edge {
            Edge::Top | Edge::Bottom => (x, top_left.0, bottom_right.0),
            Edge::Right | Edge::Left => (y, top_left.1, bottom_right.1),
        };
        let length = end - start;
        if length <= 0.0 {
            return self;
        }
        let value = value.clamp(start, end);
        let wanted = ((value - start) * 100.0 / length).round() as i32;
        let along = [0, 50, 100]
            .into_iter()
            .min_by_key(|anchor| (anchor - wanted).abs())
            .filter(|&anchor| (value - (start + length * f64::from(anchor) / 100.0)).abs() <= 14.0 * scale)
            .unwrap_or(wanted);
        let fits = |placement: Self| {
            placement.rect(frame, aspect).is_some_and(|rect| occupied.iter().all(|other| !overlaps(rect, *other)))
        };
        let snapped = self.at(edge, along);
        if fits(snapped) {
            return snapped;
        }
        (0..=100)
            .map(|along| (along, self.at(edge, along)))
            .filter(|(_, position)| fits(*position))
            .min_by_key(|(along, _)| (along - wanted).abs())
            .map_or(self, |(_, position)| position)
    }

    /// Fit the tile inside the given frame, preserving its aspect and inset on all sides.
    pub fn rect(self, frame: Rect, aspect: (u32, u32)) -> Option<Rect> {
        let (aw, ah) = (i64::from(aspect.0), i64::from(aspect.1));
        let (fw, fh) = (i64::from(frame.width), i64::from(frame.height));
        if aw == 0 || ah == 0 || fw <= 0 || fh <= 0 {
            return None;
        }
        let margin = i64::from(self.margin.max(0)).min((fw.min(fh) - 1) / 2);
        let (iw, ih) = (fw - 2 * margin, fh - 2 * margin);
        let w = (fw * i64::from(self.size.clamp(MIN_SIZE, MAX_SIZE)) / 100).clamp(1, iw).min((ih * aw / ah).max(1));
        let h = (w * ah / aw).clamp(1, ih);
        let along = i64::from(self.along.clamp(0, 100));
        let (x, y) = match self.edge {
            Edge::Top => ((iw - w) * along / 100, 0),
            Edge::Right => (iw - w, (ih - h) * along / 100),
            Edge::Bottom => ((iw - w) * along / 100, ih - h),
            Edge::Left => (0, (ih - h) * along / 100),
        };
        Some(Rect::new(
            i32::try_from(i64::from(frame.x) + margin + x).ok()?,
            i32::try_from(i64::from(frame.y) + margin + y).ok()?,
            w as i32,
            h as i32,
        ))
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// The tile corner toward the inside of the frame. Resizing keeps the position on its edge.
#[derive(Clone, Copy)]
pub struct ResizeCorner {
    right: bool,
    bottom: bool,
}

impl ResizeCorner {
    pub fn inward(frame: Rect, tile: Rect) -> Self {
        let (x, y) = tile.center();
        let (mid_x, mid_y) = frame.center();
        Self { right: x <= mid_x, bottom: y <= mid_y }
    }

    pub fn point(self, tile: Rect) -> (f64, f64) {
        (
            f64::from(if self.right { tile.right() } else { tile.x }),
            f64::from(if self.bottom { tile.bottom() } else { tile.y }),
        )
    }

    pub fn forward_slash(self) -> bool {
        self.right != self.bottom
    }

    /// Find a size whose handle lands closest to the pointer, using the same fitted rectangles as capture.
    pub fn resize(self, placement: Placement, frame: Rect, aspect: (u32, u32), target: (f64, f64)) -> Placement {
        (MIN_SIZE..=MAX_SIZE)
            .filter_map(|size| {
                let candidate = Placement { size, ..placement };
                let (x, y) = self.point(candidate.rect(frame, aspect)?);
                let distance = (x - target.0).hypot(y - target.1);
                Some((distance, (size - placement.size).abs(), candidate))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map_or(placement, |(_, _, candidate)| candidate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_uses_area_origin_and_frame_width() {
        let area = Rect::new(720, 440, 1920, 1080);
        assert_eq!(Placement::default().rect(area, (16, 9)), Some(Rect::new(2136, 1226, 480, 270)));
        let window = Rect::new(0, 0, 800, 450);
        assert_eq!(Placement::default().rect(window, (1, 1)), Some(Rect::new(576, 226, 200, 200)));
    }

    #[test]
    fn along_runs_left_to_right_and_top_to_bottom() {
        let frame = Rect::new(0, 0, 1000, 600);
        let positions = [
            (Edge::Top, 50, Rect::new(375, 24, 250, 250)),
            (Edge::Right, 0, Rect::new(726, 24, 250, 250)),
            (Edge::Bottom, 0, Rect::new(24, 326, 250, 250)),
            (Edge::Left, 100, Rect::new(24, 326, 250, 250)),
        ];
        for (edge, along, expected) in positions {
            assert_eq!(Placement { edge, along, ..Placement::default() }.rect(frame, (1, 1)), Some(expected));
            assert_eq!(Edge::from_key(edge.key()), Some(edge));
        }
    }

    #[test]
    fn oversized_margin_and_tall_tiles_fit() {
        let frame = Rect::new(0, 0, 800, 300);
        assert_eq!(Placement::default().rect(frame, (1, 2)), Some(Rect::new(650, 24, 126, 252)));
        let placement = Placement { margin: 300, ..Placement::default() };
        assert_eq!(placement.rect(Rect::new(0, 0, 3, 3), (16, 9)), Some(Rect::new(1, 1, 1, 1)));
        assert!(placement.rect(Rect::default(), (16, 9)).is_none());
    }

    #[test]
    fn drag_snaps_and_keeps_corners_canonical() {
        let frame = Rect::new(0, 0, 1000, 600);
        let start = Placement::default();
        assert_eq!(start.drag_to(frame, (1, 1), (503.0, 450.0), 1.0, &[]).preset(), Some(6));
        assert_eq!(start.drag_to(frame, (1, 1), (850.0, 153.0), 1.0, &[]).preset(), Some(2));
        let near_corner = start.drag_to(frame, (1, 1), (849.0, 446.0), 1.0, &[]);
        assert_eq!(near_corner.edge, Edge::Bottom);
        assert_eq!(near_corner.preset(), Some(7));
    }

    #[test]
    fn drag_finds_space_beside_an_occupied_anchor() {
        let frame = Rect::new(0, 0, 1000, 600);
        let center = Placement::default().at(Edge::Bottom, 50);
        let other = center.rect(frame, (1, 1)).unwrap();
        let placed = center.drag_to(frame, (1, 1), other.center(), 1.0, &[other]);
        assert!(!overlaps(placed.rect(frame, (1, 1)).unwrap(), other));
        assert_eq!(placed.edge, Edge::Bottom);
    }

    #[test]
    fn keyboard_steps_and_slides() {
        let start = Placement::default();
        assert_eq!(start.step(Direction::Up, false).preset(), Some(4));
        assert_eq!(start.step(Direction::Left, false).preset(), Some(6));
        assert_eq!(start.step(Direction::Left, true), start.at(Edge::Bottom, 95));
        assert_eq!(start.step(Direction::Up, true), start.at(Edge::Right, 95));
        assert_eq!(start.at(Edge::Top, 50).step(Direction::Down, false).preset(), Some(6));
    }

    #[test]
    fn resize_tracks_the_handle_and_keeps_the_anchor() {
        let frame = Rect::new(0, 0, 1000, 600);
        let start = Placement::default();
        let grip = ResizeCorner::inward(frame, start.rect(frame, (16, 9)).unwrap());
        let larger = Placement { size: 39, ..start };
        let target = grip.point(larger.rect(frame, (16, 9)).unwrap());
        assert_eq!(grip.resize(start, frame, (16, 9), target), larger);
        assert_eq!(grip.resize(start, frame, (16, 9), (-1000.0, -1000.0)).size, MAX_SIZE);
        assert_eq!(grip.resize(start, frame, (16, 9), (2000.0, 2000.0)).size, MIN_SIZE);
    }
}
