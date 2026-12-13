//! Clipping: the interactive rect list for a frame.

use tickerbar::app::{collect_clip_rects, point_in_rects};
use tickerbar::egui::{Rect, pos2, vec2};

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[test]
fn card_open_adds_detail_rect() {
    let bar = r(0.0, 0.0, 800.0, 30.0);
    let list = collect_clip_rects(bar, None, Some(r(10.0, 40.0, 200.0, 300.0)), None);
    assert_eq!(list.len(), 2);
}

#[test]
fn dropdown_open_adds_dropdown_rect() {
    let bar = r(0.0, 0.0, 800.0, 30.0);
    let list = collect_clip_rects(bar, None, None, Some(r(100.0, 10.0, 120.0, 80.0)));
    assert_eq!(list.len(), 2);
}

#[test]
fn both_open_adds_both() {
    let bar = r(0.0, 0.0, 800.0, 30.0);
    let list = collect_clip_rects(
        bar,
        None,
        Some(r(10.0, 40.0, 200.0, 300.0)),
        Some(r(100.0, 10.0, 120.0, 80.0)),
    );
    assert_eq!(list.len(), 3);
}

#[test]
fn list_changes_when_card_opens() {
    let bar = r(0.0, 0.0, 800.0, 30.0);
    let closed = collect_clip_rects(bar, None, None, None);
    let open = collect_clip_rects(bar, None, Some(r(10.0, 40.0, 200.0, 300.0)), None);
    assert_ne!(closed, open);
}

#[test]
fn point_in_empty_area_is_outside() {
    let bar = r(0.0, 0.0, 800.0, 30.0);
    let rects = collect_clip_rects(bar, None, None, None);
    assert!(!point_in_rects(pos2(400.0, 200.0), &rects));
    assert!(point_in_rects(pos2(10.0, 10.0), &rects));
}
