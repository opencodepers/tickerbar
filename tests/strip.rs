//! The bar strip: the clock's slot and the two width modes.

use tickerbar::config::WidthMode;
use tickerbar::egui::{Rect, pos2, vec2};
use tickerbar::strip;

const STRIP_LEFT: f32 = 60.0;
const CLOCK_W: f32 = 132.0;

/// Twelve symbols of uneven width.
fn widths(count: usize) -> Vec<f32> {
    (0..count).map(|i| 90.0 + (i % 4) as f32 * 7.0).collect()
}

fn bar(width: f32) -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), vec2(width, strip::ROW_H))
}

#[test]
fn no_block_overlaps_the_clock_at_900_and_380() {
    for mode in [WidthMode::Full, WidthMode::Fit] {
        for width in [900.0, 380.0] {
            let all = widths(12);
            let layout = strip::layout(mode, bar(width), STRIP_LEFT, &all, CLOCK_W, 0.0);
            assert!(!layout.blocks.is_empty(), "{mode:?} at {width}: no block was placed");
            for (_, block) in &layout.blocks {
                assert!(
                    !block.intersects(layout.clock),
                    "{mode:?} at {width}: {block:?} touches the clock {:?}",
                    layout.clock
                );
                assert!(
                    block.right() <= layout.divider_x + 0.5,
                    "{mode:?} at {width}: {block:?} passes the divider"
                );
                assert!(block.left() >= STRIP_LEFT - 0.5, "{mode:?} at {width}");
            }
            // The clock slot sits right of the divider, and the strip ends there.
            assert!(layout.area.right() <= layout.divider_x);
            assert!(layout.divider_x < layout.clock.left());
            assert!(layout.clock.right() <= width - strip::RIGHT_W + 0.5);
            match mode {
                WidthMode::Full => assert_eq!(layout.rows, 2, "{width}: Full wraps onto a second row"),
                WidthMode::Fit => assert_eq!(layout.rows, 1, "{width}: Fit keeps one row"),
            }
        }
    }
}

#[test]
fn the_full_bar_grows_by_one_row() {
    let all = widths(12);
    let layout = strip::layout(WidthMode::Full, bar(900.0), STRIP_LEFT, &all, CLOCK_W, 0.0);
    assert_eq!(layout.rows, 2);
    assert_eq!(layout.height(), 2.0 * strip::ROW_H);
    // The second row starts under the first, at the same left edge.
    let first = layout
        .blocks
        .iter()
        .find(|(_, rect)| rect.top() == 0.0)
        .map(|(_, r)| r.left());
    let second = layout
        .blocks
        .iter()
        .find(|(_, rect)| rect.top() > 0.0)
        .map(|(_, r)| r.left());
    assert_eq!(first, second);
    // One row when the symbols fit.
    let few = widths(2);
    let one = strip::layout(WidthMode::Full, bar(900.0), STRIP_LEFT, &few, CLOCK_W, 0.0);
    assert_eq!(one.rows, 1);
    assert_eq!(one.height(), strip::ROW_H);
}

#[test]
fn the_fit_strip_wraps_its_offset_back_to_zero() {
    let all = widths(12);
    let base = strip::layout(WidthMode::Fit, bar(380.0), STRIP_LEFT, &all, CLOCK_W, 0.0);
    assert!(base.scrolls(), "twelve symbols cannot fit 380 px");
    assert_eq!(base.offset, 0.0);
    let period = base.period;
    assert!(period > base.area.width());

    let wrapped = strip::layout(WidthMode::Fit, bar(380.0), STRIP_LEFT, &all, CLOCK_W, period);
    assert!(wrapped.offset.abs() < 0.01, "offset {}", wrapped.offset);
    let part = strip::layout(WidthMode::Fit, bar(380.0), STRIP_LEFT, &all, CLOCK_W, period + 25.0);
    assert!((part.offset - 25.0).abs() < 0.01, "offset {}", part.offset);

    // One row only, and a scroll that never runs backwards.
    assert_eq!(base.rows, 1);

    // A strip that fits does not scroll at all.
    let few = widths(2);
    let fits = strip::layout(WidthMode::Fit, bar(900.0), STRIP_LEFT, &few, CLOCK_W, 99.0);
    assert!(!fits.scrolls());
    assert_eq!(fits.offset, 0.0);
}
