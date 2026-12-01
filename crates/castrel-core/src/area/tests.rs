use super::*;

const SCREEN: Rect = Rect::new(0, 0, 1920, 1080);

#[test]
fn default_area_matches_the_qt_overlay() {
    assert_eq!(DEFAULT_AREA, Rect::new(200, 200, 320, 200));
}

#[test]
fn handles_sit_on_the_frame_line_and_move_in_the_middle() {
    let a = Rect::new(100, 50, 400, 300);
    let half = FRAME_WIDTH / 2.0;
    assert_eq!(Handle::TopLeft.center(a), (100.0 - half, 50.0 - half));
    assert_eq!(Handle::Top.center(a), (300.0, 50.0 - half));
    assert_eq!(Handle::BottomRight.center(a), (500.0 + half, 350.0 + half));
    assert_eq!(Handle::Left.center(a), (100.0 - half, 200.0));
    assert_eq!(Handle::Move.center(a), (300.0, 200.0));
}

#[test]
fn hit_test_finds_the_handle_under_the_pointer() {
    let a = DEFAULT_AREA;
    assert_eq!(hit_test(a, 360.0, 300.0), Some(Handle::Move));
    assert_eq!(hit_test(a, 198.0, 198.0), Some(Handle::TopLeft));
    assert_eq!(hit_test(a, 198.0 + HANDLE_RADIUS, 198.0), Some(Handle::TopLeft));
    assert_eq!(hit_test(a, 522.0, 300.0), Some(Handle::Right));
    assert_eq!(hit_test(a, 260.0, 300.0), None, "inside the area, away from handles");
    assert_eq!(hit_test(a, 1000.0, 900.0), None, "outside the area");
}

#[test]
fn move_keeps_size_and_stops_at_every_screen_edge() {
    let a = DEFAULT_AREA;
    assert_eq!(drag(Handle::Move, a, 30.0, -20.0, SCREEN), Rect::new(230, 180, 320, 200));
    assert_eq!(drag(Handle::Move, a, -1000.0, -1000.0, SCREEN), Rect::new(0, 0, 320, 200));
    assert_eq!(drag(Handle::Move, a, 5000.0, 5000.0, SCREEN), Rect::new(1600, 880, 320, 200));
}

#[test]
fn bottom_right_grows_and_stops_at_the_screen() {
    let a = DEFAULT_AREA;
    assert_eq!(drag(Handle::BottomRight, a, 100.0, 50.0, SCREEN), Rect::new(200, 200, 420, 250));
    assert_eq!(drag(Handle::BottomRight, a, 5000.0, 5000.0, SCREEN), Rect::new(200, 200, 1720, 880));
}

#[test]
fn top_left_shrinks_to_the_minimum_with_the_opposite_corner_fixed() {
    let a = Rect::new(200, 200, 500, 400);
    assert_eq!(drag(Handle::TopLeft, a, 1000.0, 1000.0, SCREEN), Rect::new(380, 400, MIN_WIDTH, MIN_HEIGHT));
    assert_eq!(drag(Handle::TopLeft, a, -1000.0, -1000.0, SCREEN), Rect::new(0, 0, 700, 600));
}

#[test]
fn edge_handles_move_one_edge_only() {
    let a = Rect::new(200, 200, 500, 400);
    assert_eq!(drag(Handle::Top, a, 999.0, -30.0, SCREEN), Rect::new(200, 170, 500, 430));
    assert_eq!(drag(Handle::Left, a, -50.0, 999.0, SCREEN), Rect::new(150, 200, 550, 400));
    assert_eq!(drag(Handle::Right, a, -400.0, 0.0, SCREEN), Rect::new(200, 200, MIN_WIDTH, 400));
    assert_eq!(drag(Handle::Bottom, a, 0.0, 9999.0, SCREEN), Rect::new(200, 200, 500, 880));
}

#[test]
fn drag_offsets_are_rounded_to_whole_pixels() {
    let a = DEFAULT_AREA;
    assert_eq!(drag(Handle::Move, a, 10.6, -0.4, SCREEN), Rect::new(211, 200, 320, 200));
}

#[test]
fn fit_moves_then_shrinks_into_bounds() {
    assert_eq!(fit(Rect::new(1800, 1000, 320, 200), SCREEN), Rect::new(1600, 880, 320, 200));
    assert_eq!(fit(Rect::new(-50, 10, 3000, 200), SCREEN), Rect::new(0, 10, 1920, 200));
    assert_eq!(fit(DEFAULT_AREA, SCREEN), DEFAULT_AREA);
}

fn covered(rects: &[Rect], x: i32, y: i32) -> bool {
    rects.iter().any(|r| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
}

#[test]
fn input_rects_cover_handles_and_frame_but_not_the_inside() {
    let a = Rect::new(200, 200, 500, 400);
    let rects = input_rects(a);
    for handle in Handle::ALL {
        let (cx, cy) = handle.center(a);
        let (cx, cy) = (cx as i32, cy as i32);
        let r = HANDLE_RADIUS as i32;
        assert!(covered(&rects, cx, cy), "{handle:?} centre");
        assert!(covered(&rects, cx - r, cy) && covered(&rects, cx + r - 1, cy), "{handle:?} width");
    }
    assert!(covered(&rects, 300, 198), "top frame line");
    assert!(covered(&rects, 198, 500), "left frame line");
    assert!(covered(&rects, 702, 300), "right frame line");
    assert!(covered(&rects, 400, 602), "bottom frame line");
    assert!(!covered(&rects, 300, 300), "inside the area");
    assert!(!covered(&rects, 100, 100), "outside the area");
}

fn two_monitors() -> Vec<Monitor> {
    vec![
        Monitor { connector: "DP-4".into(), bounds: Rect::new(0, 0, 1920, 1080), stream_scale: 2.0 },
        Monitor { connector: "DP-5".into(), bounds: Rect::new(1920, 0, 1920, 1080), stream_scale: 2.0 },
    ]
}

#[test]
fn desktop_bounds_hold_every_monitor() {
    assert_eq!(desktop_bounds(&two_monitors()), Rect::new(0, 0, 3840, 1080));
    let mut uneven = two_monitors();
    uneven[1].bounds = Rect::new(1920, -200, 1280, 720);
    assert_eq!(desktop_bounds(&uneven), Rect::new(0, -200, 3200, 1280));
}

#[test]
fn the_monitor_holding_the_centre_owns_the_area() {
    let m = two_monitors();
    assert_eq!(owner(Rect::new(2100, 300, 320, 200), &m), Some(1));
    assert_eq!(owner(Rect::new(1700, 300, 320, 200), &m), Some(0), "centre 1860 is on DP-4");
    assert_eq!(owner(Rect::new(1800, 300, 320, 200), &m), Some(1), "centre 1960 is on DP-5");
    assert_eq!(owner(Rect::new(5000, 300, 320, 200), &m), Some(1), "off every monitor: nearest");
    assert_eq!(owner(DEFAULT_AREA, &[]), None);
}

#[test]
fn a_move_may_cross_monitors_but_a_resize_stays_on_its_monitor() {
    let m = two_monitors();
    let a = Rect::new(1500, 300, 320, 200);
    assert_eq!(drag_bounds(Handle::Move, a, &m), Rect::new(0, 0, 3840, 1080));
    assert_eq!(drag_bounds(Handle::BottomRight, a, &m), Rect::new(0, 0, 1920, 1080));
    let moved = drag(Handle::Move, a, 1000.0, 0.0, drag_bounds(Handle::Move, a, &m));
    assert_eq!(moved, Rect::new(2500, 300, 320, 200));
}

#[test]
fn a_drop_settles_the_area_inside_one_monitor() {
    let m = two_monitors();
    assert_eq!(settle(Rect::new(1800, 300, 320, 200), &m), Rect::new(1920, 300, 320, 200));
    assert_eq!(settle(Rect::new(1700, 300, 320, 200), &m), Rect::new(1600, 300, 320, 200));
    assert_eq!(settle(Rect::new(2100, 300, 320, 200), &m), Rect::new(2100, 300, 320, 200));
    assert_eq!(settle(DEFAULT_AREA, &[]), DEFAULT_AREA);
}

#[test]
fn on_monitor_gives_stream_pixels_relative_to_that_monitor() {
    let m = two_monitors();
    assert_eq!(on_monitor(Rect::new(2120, 200, 320, 200), &m[1]), Rect::new(400, 400, 640, 400));
    let mixed = Monitor { connector: "HDMI-1".into(), bounds: Rect::new(3840, 0, 1920, 1080), stream_scale: 1.0 };
    assert_eq!(on_monitor(Rect::new(3940, 100, 320, 200), &mixed), Rect::new(100, 100, 320, 200));
}

#[test]
fn physical_doubles_at_scale_two() {
    assert_eq!(to_physical(DEFAULT_AREA, 2.0), Rect::new(400, 400, 640, 400));
}

#[test]
fn physical_rounds_each_edge_at_fractional_scale() {
    // x 201 * 1.25 = 251.25 -> 251; right 522 * 1.25 = 652.5 -> 653 (half away from zero).
    assert_eq!(to_physical(Rect::new(201, 0, 321, 100), 1.25), Rect::new(251, 0, 402, 125));
}

#[test]
fn drag_labels_show_the_edges_the_handle_moves() {
    let p = Rect::new(400, 300, 640, 400);
    assert_eq!(drag_label(Handle::TopLeft, p), "x:400\ny:300");
    assert_eq!(drag_label(Handle::Top, p), "y:300");
    assert_eq!(drag_label(Handle::TopRight, p), "x:1040\ny:300");
    assert_eq!(drag_label(Handle::Right, p), "x:1040");
    assert_eq!(drag_label(Handle::BottomRight, p), "x:1040\ny:700");
    assert_eq!(drag_label(Handle::Bottom, p), "y:700");
    assert_eq!(drag_label(Handle::BottomLeft, p), "x:400\ny:700");
    assert_eq!(drag_label(Handle::Left, p), "x:400");
    assert_eq!(drag_label(Handle::Move, p), "x:400\ny:300", "the move handle shows the top-left corner");
}

#[test]
fn drag_labels_sit_inside_the_area_next_to_their_handle() {
    let a = Rect::new(200, 200, 400, 300);
    let r = HANDLE_RADIUS;
    assert_eq!(label_origin(Handle::TopLeft, a, 80.0, 40.0), (200.0 + r, 200.0 + r));
    assert_eq!(label_origin(Handle::Top, a, 80.0, 40.0), (400.0 - 40.0, 200.0 + r));
    assert_eq!(label_origin(Handle::BottomRight, a, 80.0, 40.0), (600.0 - r - 80.0, 500.0 - r - 40.0));
    assert_eq!(label_origin(Handle::Left, a, 80.0, 40.0), (200.0 + r, 350.0 - 20.0));
    assert_eq!(label_origin(Handle::Move, a, 80.0, 40.0), label_origin(Handle::TopLeft, a, 80.0, 40.0));
}

#[test]
fn arrow_keys_nudge_the_edges_of_the_last_handle_by_one_pixel() {
    let m = two_monitors();
    let a = Rect::new(500, 300, 400, 300);
    assert_eq!(nudge(Handle::TopLeft, a, -1, 0, &m), Rect::new(499, 300, 401, 300));
    assert_eq!(nudge(Handle::TopLeft, a, 0, 1, &m), Rect::new(500, 301, 400, 299));
    assert_eq!(nudge(Handle::Top, a, 1, 0, &m), a, "a top handle ignores left and right");
    assert_eq!(nudge(Handle::Right, a, 1, 0, &m), Rect::new(500, 300, 401, 300));
    assert_eq!(nudge(Handle::Move, a, 1, -1, &m), Rect::new(501, 299, 400, 300));
}

#[test]
fn nudges_keep_the_minimum_size_and_the_monitor() {
    let m = two_monitors();
    let small = Rect::new(500, 300, MIN_WIDTH, MIN_HEIGHT);
    assert_eq!(nudge(Handle::Left, small, 1, 0, &m), small);
    let corner = Rect::new(0, 0, 400, 300);
    assert_eq!(nudge(Handle::TopLeft, corner, -1, -1, &m), corner);
    let edge = Rect::new(1520, 300, 400, 300);
    assert_eq!(nudge(Handle::Move, edge, 1, 0, &m), edge, "one pixel over is settled back onto DP-4");
}

#[test]
fn span_draws_from_the_press_point_whichever_way_the_pointer_goes() {
    assert_eq!(span((100.0, 50.0), (300.0, 250.0), SCREEN), Rect::new(100, 50, 200, 200));
    assert_eq!(span((300.0, 250.0), (100.0, 50.0), SCREEN), Rect::new(100, 50, 200, 200), "up and left");
    assert_eq!(span((300.0, 50.0), (100.0, 250.0), SCREEN), Rect::new(100, 50, 200, 200), "down and left");
    assert_eq!(span((100.0, 100.0), (100.4, 100.0), SCREEN), Rect::new(100, 100, 0, 0), "a click is empty");
}

#[test]
fn span_stays_inside_the_monitor() {
    assert_eq!(span((1800.0, 1000.0), (2500.0, 1500.0), SCREEN), Rect::new(1800, 1000, 120, 80));
    assert_eq!(span((50.0, 50.0), (-40.0, -10.0), SCREEN), Rect::new(0, 0, 50, 50));
}

#[test]
fn drag_min_keeps_its_own_smallest_size() {
    let region = Rect::new(100, 100, 40, 30);
    let min = (MIN_REGION, MIN_REGION);
    assert_eq!(drag_min(Handle::Right, region, -100.0, 0.0, SCREEN, min), Rect::new(100, 100, MIN_REGION, 30));
    assert_eq!(drag_min(Handle::TopLeft, region, 10.0, 5.0, SCREEN, min), Rect::new(110, 105, 30, 25));
    assert_eq!(drag(Handle::Right, region, 0.0, 0.0, SCREEN).width, MIN_WIDTH, "the area keeps its own minimum");
}
