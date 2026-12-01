//! The look of a frame drawn over the screen, shared by the area overlay and the region screenshot:
//! a white line with a thin dark outline, white round handles, a dark move disc with the size above
//! it, osd pills, and where a box goes under the frame. Fixed osd colours, as the frame draws over
//! other apps' content in any theme (docs/interface.md).

use castrel_core::area::{self, FRAME_WIDTH, HANDLE_RADIUS, Handle, Rect};
use gtk::gdk;
use gtk::graphene;
use gtk::gsk;
use gtk::prelude::*;

/// Adwaita's destructive red, the recording frame.
pub const RECORD_RED: gdk::RGBA = gdk::RGBA::new(0xe0 as f32 / 255.0, 0x1b as f32 / 255.0, 0x24 as f32 / 255.0, 1.0);
/// The osd background of the pills and the move disc.
pub const OSD: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.72);
pub const WHITE: gdk::RGBA = gdk::RGBA::new(1.0, 1.0, 1.0, 1.0);
/// The frame's thin dark outline, so the white line shows on light content too.
const OUTLINE: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.6);
/// The shadow under a handle.
const SHADOW: gdk::RGBA = gdk::RGBA::new(0.0, 0.0, 0.0, 0.5);
/// A handle's radius, and while it is hovered, pressed or armed for the arrow keys.
const HANDLE_DOT: f32 = 10.0;
const HANDLE_DOT_ACTIVE: f32 = 12.0;
/// Space between the frame and what sits under it (toolbar, recording pill).
pub const GAP: f64 = 12.0;
/// Space between a pill's text and its edge.
const LABEL_PAD: (f32, f32) = (12.0, 5.0);

pub fn circle(cx: f32, cy: f32, radius: f32) -> gsk::Path {
    let builder = gsk::PathBuilder::new();
    builder.add_circle(&graphene::Point::new(cx, cy), radius);
    builder.to_path()
}

pub fn cursor_name(handle: Handle) -> &'static str {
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

/// The outer rectangle of the frame line around `area`, and the white band inside it.
pub fn frame_rects(area: Rect) -> (graphene::Rect, graphene::Rect) {
    let fw = FRAME_WIDTH as f32;
    let outer = graphene::Rect::new(
        area.x as f32 - fw,
        area.y as f32 - fw,
        area.width as f32 + 2.0 * fw,
        area.height as f32 + 2.0 * fw,
    );
    let band = graphene::Rect::new(outer.x() + 1.0, outer.y() + 1.0, outer.width() - 2.0, outer.height() - 2.0);
    (outer, band)
}

/// The frame around `area` with its handles: `pressed` is the handle held (accent fill), `active`
/// says which handles are drawn larger (hovered, pressed, armed); `show_move` draws the move disc.
pub fn frame(
    snapshot: &gtk::Snapshot,
    area: Rect,
    pressed: Option<Handle>,
    active: impl Fn(Handle) -> bool,
    accent: gdk::RGBA,
    show_move: bool,
) {
    let fw = FRAME_WIDTH as f32;
    let (outer, band) = frame_rects(area);
    // The frame: dark outline, white line, dark outline.
    snapshot.append_border(&gsk::RoundedRect::from_rect(outer, 0.0), &[fw; 4], &[OUTLINE; 4]);
    snapshot.append_border(&gsk::RoundedRect::from_rect(band, 0.0), &[fw - 2.0; 4], &[WHITE; 4]);
    for handle in Handle::ALL {
        let (cx, cy) = handle.center(area);
        let (cx, cy) = (cx as f32, cy as f32);
        if handle == Handle::Move {
            if !show_move {
                continue;
            }
            let fill = if pressed == Some(handle) { accent } else { OSD };
            snapshot.append_fill(&circle(cx, cy, HANDLE_RADIUS as f32), gsk::FillRule::Winding, &fill);
            let stroke = gsk::Stroke::new(2.0);
            stroke.set_line_cap(gsk::LineCap::Round);
            snapshot.append_stroke(&move_arrows(cx, cy), &stroke, &WHITE);
            continue;
        }
        let radius = if active(handle) { HANDLE_DOT_ACTIVE } else { HANDLE_DOT };
        let dot = gsk::RoundedRect::from_rect(
            graphene::Rect::new(cx - radius, cy - radius, 2.0 * radius, 2.0 * radius),
            radius,
        );
        snapshot.append_outset_shadow(&dot, &SHADOW, 0.0, 1.0, 0.0, 4.0);
        let fill = if pressed == Some(handle) { accent } else { WHITE };
        snapshot.append_fill(&circle(cx, cy, radius), gsk::FillRule::Winding, &fill);
    }
}

/// White pill text of `widget`'s font; `numeric` for tabular figures.
pub fn label_layout(widget: &impl IsA<gtk::Widget>, text: &str, numeric: bool) -> gtk::pango::Layout {
    let layout = widget.create_pango_layout(Some(text));
    let attrs = gtk::pango::AttrList::new();
    attrs.insert(gtk::pango::AttrInt::new_weight(gtk::pango::Weight::Bold));
    if numeric {
        attrs.insert(gtk::pango::AttrFontFeatures::new("tnum"));
    }
    layout.set_attributes(Some(&attrs));
    layout.set_alignment(gtk::pango::Alignment::Center);
    layout
}

/// `physical`'s size (stream pixels), in a pill above the move disc of `area`.
pub fn size_pill(snapshot: &gtk::Snapshot, widget: &impl IsA<gtk::Widget>, area: Rect, physical: Rect) {
    let layout = label_layout(widget, &format!("{} × {}", physical.width, physical.height), true);
    let (w, h) = pill_size(&layout, false);
    let (cx, cy) = Handle::Move.center(area);
    let (x, y) = (cx - w / 2.0, cy - HANDLE_RADIUS - 10.0 - h);
    pill(snapshot, &layout, x as f32, y as f32, false);
}

/// While `handle` is dragged, the edges it moves, in the stream pixels of `physical`.
pub fn drag_pill(snapshot: &gtk::Snapshot, widget: &impl IsA<gtk::Widget>, area: Rect, handle: Handle, physical: Rect) {
    let layout = label_layout(widget, &area::drag_label(handle, physical), true);
    let (w, h) = pill_size(&layout, false);
    let (x, y) = area::label_origin(handle, area, w, h);
    pill(snapshot, &layout, x as f32, y as f32, false);
}

/// A pill's outer size for `layout`, with room for the recording dot when `dot`.
pub fn pill_size(layout: &gtk::pango::Layout, dot: bool) -> (f64, f64) {
    let (tw, th) = layout.pixel_size();
    let dot = if dot { 16.0 } else { 0.0 };
    (f64::from(tw) + 2.0 * f64::from(LABEL_PAD.0) + dot, f64::from(th) + 2.0 * f64::from(LABEL_PAD.1))
}

/// An osd pill (dark, white text) whose top-left corner is `(x, y)`; `dot` puts the red recording
/// dot before the text.
pub fn pill(snapshot: &gtk::Snapshot, layout: &gtk::pango::Layout, x: f32, y: f32, dot: bool) {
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

/// Where a box `w` × `h` goes under `area`, centred, inside `bounds` (its monitor): above the area
/// when there is no room under it, inside its bottom edge when there is none above either.
pub fn under(area: Rect, bounds: Rect, w: f64, h: f64) -> (f64, f64) {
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
