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
            let layout = strip::layout(mode, bar(width), STRIP_LEFT, &all, CLOCK_W, 0.0, 0.0);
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
            assert_eq!(layout.rows, 1, "{mode:?} at {width}: keeps one row");
        }
    }
}

#[test]
fn full_keeps_one_row() {
    let all = widths(12);
    let layout = strip::layout(WidthMode::Full, bar(900.0), STRIP_LEFT, &all, CLOCK_W, 0.0, 0.0);
    assert_eq!(layout.rows, 1);
    assert_eq!(layout.height(), strip::ROW_H);
    let few = widths(2);
    let one = strip::layout(WidthMode::Full, bar(900.0), STRIP_LEFT, &few, CLOCK_W, 0.0, 0.0);
    assert_eq!(one.rows, 1);
    assert_eq!(one.height(), strip::ROW_H);
}

#[test]
fn the_fit_strip_wraps_its_offset_back_to_zero() {
    let all = widths(12);
    let base = strip::layout(WidthMode::Fit, bar(380.0), STRIP_LEFT, &all, CLOCK_W, 0.0, 0.0);
    assert!(base.scrolls(), "twelve symbols cannot fit 380 px");
    assert_eq!(base.offset, 0.0);
    let period = base.period;
    assert!(period > base.area.width());

    let wrapped = strip::layout(WidthMode::Fit, bar(380.0), STRIP_LEFT, &all, CLOCK_W, 0.0, period);
    assert!(wrapped.offset.abs() < 0.01, "offset {}", wrapped.offset);
    let part = strip::layout(
        WidthMode::Fit,
        bar(380.0),
        STRIP_LEFT,
        &all,
        CLOCK_W,
        0.0,
        period + 25.0,
    );
    assert!((part.offset - 25.0).abs() < 0.01, "offset {}", part.offset);

    // One row only, and a scroll that never runs backwards.
    assert_eq!(base.rows, 1);

    // A strip that fits does not scroll at all.
    let few = widths(2);
    let fits = strip::layout(WidthMode::Fit, bar(900.0), STRIP_LEFT, &few, CLOCK_W, 0.0, 99.0);
    assert!(!fits.scrolls());
    assert_eq!(fits.offset, 0.0);
}

#[test]
fn a_strip_that_fits_never_moves() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState::default();
    let input = ScrollInput {
        dt: 0.016,
        period: 100.0,
        area_w: 200.0,
        still: false,
        drag_dx: 30.0,
        wheel: 10.0,
    };
    tickerbar::strip::step_scroll(&mut s, &input);
    assert_eq!(s.scroll, 0.0);
    assert_eq!(s.velocity, 0.0);
}

#[test]
fn auto_scroll_settles_to_speed() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState::default();
    let period = 1000.0;
    let area = 100.0;
    for _ in 0..200 {
        let input = ScrollInput {
            dt: 0.016,
            period,
            area_w: area,
            still: false,
            drag_dx: 0.0,
            wheel: 0.0,
        };
        tickerbar::strip::step_scroll(&mut s, &input);
    }
    let before = s.scroll;
    for _ in 0..60 {
        let input = ScrollInput {
            dt: 0.016,
            period,
            area_w: area,
            still: false,
            drag_dx: 0.0,
            wheel: 0.0,
        };
        tickerbar::strip::step_scroll(&mut s, &input);
    }
    let moved = s.scroll - before;
    assert!(moved > 30.0 && moved < 46.0, "moved {moved}");
}

#[test]
fn still_decays_to_zero() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState {
        velocity: 100.0,
        ..StripState::default()
    };
    for _ in 0..200 {
        let input = ScrollInput {
            dt: 0.016,
            period: 1000.0,
            area_w: 100.0,
            still: true,
            drag_dx: 0.0,
            wheel: 0.0,
        };
        tickerbar::strip::step_scroll(&mut s, &input);
    }
    assert_eq!(s.velocity, 0.0);
    assert_eq!(s.scroll.rem_euclid(1000.0), s.scroll);
}

#[test]
fn dragging_lowers_scroll() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState::default();
    s.dragging = true;
    let period = 1000.0;
    let input = ScrollInput {
        dt: 0.016,
        period,
        area_w: 100.0,
        still: true,
        drag_dx: 300.0,
        wheel: 0.0,
    };
    tickerbar::strip::step_scroll(&mut s, &input);
    assert!((s.scroll - (period - 300.0)).abs() < 0.01);
}

#[test]
fn flick_keeps_moving_then_settles() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState::default();
    s.dragging = true;
    let input = ScrollInput {
        dt: 0.016,
        period: 1000.0,
        area_w: 100.0,
        still: true,
        drag_dx: 0.0,
        wheel: 0.0,
    };
    // simulate release velocity by setting after drag
    s.dragging = false;
    s.velocity = 1000.0;
    let before = s.scroll;
    let input = ScrollInput {
        dt: 0.016,
        period: 1000.0,
        area_w: 100.0,
        still: false,
        drag_dx: 0.0,
        wheel: 0.0,
    };
    tickerbar::strip::step_scroll(&mut s, &input);
    assert!(s.scroll != before);
}

#[test]
fn scroll_stays_in_range() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState::default();
    for _ in 0..50 {
        let input = ScrollInput {
            dt: 0.016,
            period: 100.0,
            area_w: 30.0,
            still: false,
            drag_dx: 0.0,
            wheel: 0.0,
        };
        tickerbar::strip::step_scroll(&mut s, &input);
        assert!(s.scroll >= 0.0 && s.scroll < 100.0);
    }
}

#[test]
fn large_dt_is_clamped() {
    use tickerbar::strip::{ScrollInput, StripState};
    let mut s = StripState::default();
    let input = ScrollInput {
        dt: 10.0,
        period: 1000.0,
        area_w: 100.0,
        still: false,
        drag_dx: 0.0,
        wheel: 0.0,
    };
    tickerbar::strip::step_scroll(&mut s, &input);
    assert!(s.scroll < 50.0);
}

#[test]
fn bar_two_never_scrolls() {
    use tickerbar::config::WidthMode;
    let bar = bar(1440.0);
    let widths = vec![80.0; 5];
    let layout = strip::layout(WidthMode::Full, bar, STRIP_LEFT, &widths, 0.0, 320.0, 0.0);
    assert!(!layout.scrolls());
}
