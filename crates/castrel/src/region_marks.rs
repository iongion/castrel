//! Drawing the region screenshot's marks (`castrel_core::annotate`) with GSK. The same code draws
//! them on the overlay and into the saved picture (`RegionCanvas::render`), so the file looks as
//! the overlay did.

use castrel_core::annotate::{self, Mark, Point, Shape};
use gtk::gdk;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::graphene;
use gtk::gsk;
use gtk::pango;
use gtk::prelude::*;

/// A Pixelate block, in stream pixels.
const BLOCK: i32 = 14;

/// The colours offered, Adwaita's palette: name, RGBA.
pub const COLORS: [(&str, [f32; 4]); 8] = [
    ("red", [0.878, 0.106, 0.141, 1.0]),
    ("orange", [1.0, 0.471, 0.0, 1.0]),
    ("yellow", [0.965, 0.827, 0.176, 1.0]),
    ("green", [0.2, 0.82, 0.478, 1.0]),
    ("blue", [0.208, 0.518, 0.894, 1.0]),
    ("purple", [0.569, 0.255, 0.675, 1.0]),
    ("white", [1.0, 1.0, 1.0, 1.0]),
    ("black", [0.0, 0.0, 0.0, 1.0]),
];

/// The line widths offered (logical pixels): name, width.
pub const WIDTHS: [(&str, f64); 3] = [("Thin", 2.0), ("Medium", 4.0), ("Thick", 8.0)];

fn rgba(color: [f32; 4]) -> gdk::RGBA {
    gdk::RGBA::new(color[0], color[1], color[2], color[3])
}

fn point(p: Point) -> graphene::Point {
    graphene::Point::new(p.0 as f32, p.1 as f32)
}

fn rect((x, y, w, h): (f64, f64, f64, f64)) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, w as f32, h as f32)
}

/// The pixels of `frame` (stream pixels, `scale` per logical pixel) under `area` (logical), shrunk
/// to one pixel per block: drawn back with nearest-neighbour scaling, they are the blocks.
fn pixelated(frame: &Pixbuf, scale: f64, area: (f64, f64, f64, f64)) -> Option<gdk::Texture> {
    let (x, y, w, h) = area;
    let edge = |v: f64| (v * scale).round() as i32;
    let (x0, y0) = (edge(x).clamp(0, frame.width() - 1), edge(y).clamp(0, frame.height() - 1));
    let (x1, y1) = (edge(x + w).clamp(x0 + 1, frame.width()), edge(y + h).clamp(y0 + 1, frame.height()));
    let part = frame.new_subpixbuf(x0, y0, x1 - x0, y1 - y0);
    let small = part.scale_simple(((x1 - x0) / BLOCK).max(1), ((y1 - y0) / BLOCK).max(1), InterpType::Bilinear)?;
    Some(gdk::Texture::for_pixbuf(&small))
}

/// Bold text `size` logical pixels high, in `widget`'s font.
fn layout(widget: &impl IsA<gtk::Widget>, text: &str, size: f64) -> pango::Layout {
    let layout = widget.create_pango_layout(Some(text));
    let mut font = layout.context().font_description().unwrap_or_default();
    font.set_weight(pango::Weight::Bold);
    font.set_absolute_size(size * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout
}

/// Text height for a line width.
pub fn text_size(width: f64) -> f64 {
    14.0 + 3.0 * width
}

/// A Counter's radius for a line width.
fn counter_radius(width: f64) -> f32 {
    (11.0 + 1.5 * width) as f32
}

/// Draw `mark` in logical pixels; `frame` is the frozen frame for Pixelate.
pub fn draw(snapshot: &gtk::Snapshot, widget: &impl IsA<gtk::Widget>, mark: &Mark, frame: &Pixbuf, scale: f64) {
    let color = rgba(mark.color);
    let stroke = gsk::Stroke::new(mark.width as f32);
    stroke.set_line_cap(gsk::LineCap::Round);
    stroke.set_line_join(gsk::LineJoin::Round);
    let path = gsk::PathBuilder::new();
    match &mark.shape {
        Shape::Pen(points) => {
            let Some((first, rest)) = points.split_first() else { return };
            path.move_to(first.0 as f32, first.1 as f32);
            for p in rest {
                path.line_to(p.0 as f32, p.1 as f32);
            }
        }
        Shape::Line(a, b) => {
            path.move_to(a.0 as f32, a.1 as f32);
            path.line_to(b.0 as f32, b.1 as f32);
        }
        Shape::Arrow(a, b) => {
            path.move_to(a.0 as f32, a.1 as f32);
            path.line_to(b.0 as f32, b.1 as f32);
            let (left, right) = annotate::arrow_head(*a, *b, mark.width);
            path.move_to(left.0 as f32, left.1 as f32);
            path.line_to(b.0 as f32, b.1 as f32);
            path.line_to(right.0 as f32, right.1 as f32);
        }
        Shape::Rectangle(a, b) => path.add_rect(&rect(annotate::corners(*a, *b))),
        Shape::Ellipse(a, b) => {
            let bounds = rect(annotate::corners(*a, *b));
            let corner = graphene::Size::new(bounds.width() / 2.0, bounds.height() / 2.0);
            path.add_rounded_rect(&gsk::RoundedRect::new(bounds, corner, corner, corner, corner));
        }
        Shape::Pixelate(a, b) => {
            let area = annotate::corners(*a, *b);
            if let Some(texture) = pixelated(frame, scale, area) {
                snapshot.append_scaled_texture(&texture, gsk::ScalingFilter::Nearest, &rect(area));
            }
            return;
        }
        Shape::Text(at, text) => {
            let layout = layout(widget, text, text_size(mark.width));
            // A soft shadow keeps the text readable on any content.
            snapshot.push_shadow(&[gsk::Shadow::new(gdk::RGBA::new(0.0, 0.0, 0.0, 0.5), 0.0, 1.0, 3.0)]);
            snapshot.save();
            snapshot.translate(&point(*at));
            snapshot.append_layout(&layout, &color);
            snapshot.restore();
            snapshot.pop();
            return;
        }
        Shape::Counter(at, n) => {
            let radius = counter_radius(mark.width);
            path.add_circle(&point(*at), radius);
            snapshot.append_fill(&path.to_path(), gsk::FillRule::Winding, &color);
            let layout = layout(widget, &n.to_string(), f64::from(radius));
            let (w, h) = layout.pixel_size();
            // White on dark colours, black on light ones.
            let light = 0.299 * mark.color[0] + 0.587 * mark.color[1] + 0.114 * mark.color[2] > 0.6;
            let ink = if light { gdk::RGBA::BLACK } else { gdk::RGBA::WHITE };
            snapshot.save();
            snapshot.translate(&graphene::Point::new(at.0 as f32 - w as f32 / 2.0, at.1 as f32 - h as f32 / 2.0));
            snapshot.append_layout(&layout, &ink);
            snapshot.restore();
            return;
        }
    }
    snapshot.append_stroke(&path.to_path(), &stroke, &color);
}
