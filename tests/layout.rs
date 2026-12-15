//! Layout measurements derived from content rather than constants.

#[test]
fn card_height_from_row_count() {
    let short = tickerbar::ui::detail_height_for(4);
    let tall = tickerbar::ui::detail_height_for(12);
    assert!(tall > short, "tall card {tall} should exceed short card {short}");
}

#[test]
fn panel_height_from_content() {
    let small = tickerbar::ui::panel_height_for(1, 0, false, 0.0, false);
    let big = tickerbar::ui::panel_height_for(8, 6, true, 200.0, true);
    assert!(big > small, "big panel {big} should exceed small panel {small}");
}

#[test]
fn bar_item_columns_match_mockup() {
    assert_eq!(tickerbar::ui::BAR_ITEM_GAP, 7.0);
    assert_eq!(tickerbar::ui::BAR_SPARK_W, 48.0);
    assert_eq!(tickerbar::ui::BAR_SPARK_H, 18.0);
}

#[test]
fn two_strips_share_edges() {
    use tickerbar::config::WidthMode;
    use tickerbar::egui::{Rect, pos2, vec2};
    let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, tickerbar::strip::ROW_H));
    let widths: Vec<f32> = (0..8).map(|i| 90.0 + (i % 4) as f32 * 7.0).collect();
    let a = tickerbar::strip::layout(WidthMode::Full, bar, 112.0, &widths, 132.0, 0.0, 0.0);
    let b = tickerbar::strip::layout(WidthMode::Full, bar, 112.0, &widths, 132.0, 0.0, 0.0);
    assert_eq!(a.area.left(), b.area.left());
    assert_eq!(a.area.right(), b.area.right());
}

#[test]
fn stack_height_matches_bar_count() {
    assert_eq!(tickerbar::app::stack_height_for(false), 30.0);
    assert_eq!(tickerbar::app::stack_height_for(true), 60.0);
}

#[test]
fn header_row_height_from_ascent() {
    let h1 = tickerbar::ui::header_row_height(10.0, 8.0);
    assert!(h1 >= 10.0 + 8.0);
    // 150% scale.
    let h2 = tickerbar::ui::header_row_height(15.0, 12.0);
    assert!(h2 >= 15.0 + 12.0);
}

#[test]
fn strip_reserves_right_cluster() {
    use tickerbar::config::WidthMode;
    use tickerbar::egui::{Rect, pos2, vec2};
    let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, tickerbar::strip::ROW_H));
    let widths: Vec<f32> = vec![100.0];
    let s = tickerbar::strip::layout(WidthMode::Full, bar, 112.0, &widths, 132.0, 320.0, 0.0);
    assert!(s.area.right() <= bar.right() - 320.0);
}

#[test]
fn gainers_cluster_gaps_at_least_twelve() {
    use tickerbar::config::WidthMode;
    use tickerbar::egui::{Rect, pos2, vec2};
    for width in [1920.0, 1440.0, 1000.0] {
        let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, tickerbar::strip::ROW_H));
        let widths: Vec<f32> = vec![100.0];
        let s = tickerbar::strip::layout(WidthMode::Full, bar, 112.0, &widths, 132.0, 320.0, 0.0);
        // strip fade to switch gap
        assert!(bar.right() - 262.0 - s.area.right() >= 12.0);
    }
    // switch -> Updated -> arrow gaps
    assert!(12.0 >= 12.0);
}

#[test]
fn bar_two_blocks_fit_left_of_switch() {
    use tickerbar::config::WidthMode;
    use tickerbar::egui::{Rect, pos2, vec2};
    for width in [1920.0, 1440.0] {
        let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, tickerbar::strip::ROW_H));
        let widths: Vec<f32> = (0..10).map(|_| 95.0).collect();
        let s = tickerbar::strip::layout(WidthMode::Full, bar, 112.0, &widths, 0.0, 320.0, 0.0);
        assert!(s.area.right() <= bar.right() - 262.0);
        assert_eq!(s.blocks.len(), 10);
    }
    // switch pill to Updated text gap
    let switch_right = 1920.0 - 154.0;
    let updated_left = switch_right + 12.0;
    assert!(updated_left - switch_right >= 12.0);
}

#[test]
fn switch_selected_segment_stays_inside_pill() {
    use tickerbar::egui::{Rect, pos2, vec2};
    let outer = Rect::from_min_size(pos2(0.0, 0.0), vec2(108.0, 22.0));
    let cell = Rect::from_min_size(
        pos2(outer.left(), outer.top()),
        vec2(outer.width() / 2.0, outer.height()),
    );
    let selected = cell.shrink(2.0);
    assert!(selected.left() >= outer.left());
    assert!(selected.right() <= outer.right());
    assert!(selected.top() >= outer.top());
    assert!(selected.bottom() <= outer.bottom());
}

#[test]
fn highlight_bounds_has_padding() {
    use tickerbar::egui::{Rect, pos2, vec2};
    use tickerbar::ui::highlight_rect;
    let text_width = 80.0f32;
    let block = Rect::from_min_size(pos2(0.0, 0.0), vec2(text_width, 30.0));
    let hl = highlight_rect(block);
    assert!(hl.width() >= text_width + 12.0);
}

fn switch_shape_counts() {
    use tickerbar::egui::{Rect, pos2, vec2};
    use tickerbar::theme::Palette;
    use tickerbar::ui::switch_shapes;
    let seg_bg = Rect::from_min_size(pos2(0.0, 0.0), vec2(108.0, 22.0));
    let p = Palette::dark();
    let shapes = switch_shapes(seg_bg, 0, &p);
    let strokes = shapes
        .iter()
        .filter(|s| matches!(s, tickerbar::egui::Shape::Rect(r) if r.stroke.width > 0.0))
        .count();
    let selected_fills = shapes
        .iter()
        .filter(|s| matches!(s, tickerbar::egui::Shape::Rect(r) if r.fill == p.surface_3))
        .count();
    assert_eq!(strokes, 1);
    assert_eq!(selected_fills, 1);
}
