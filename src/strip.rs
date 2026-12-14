//! The bar strip: where the symbol blocks go, and the clock's own slot.
//!
//! A block is never placed right of the divider: the strip gets only the space
//! left of the clock. In `Full` mode a second row takes the overflow; in `Fit`
//! mode one row scrolls left in a loop.

use crate::config::WidthMode;
use eframe::egui::{Rect, pos2, vec2};

/// One row of the strip: the same height as the single-row bar.
pub const ROW_H: f32 = 30.0;
/// The theme and close glyphs on the right of the bar.
pub const RIGHT_W: f32 = 56.0;
/// Space between the clock text and the divider, and between the divider and
/// the blocks.
pub const CLOCK_PAD: f32 = 12.0;
pub const DIVIDER_PAD: f32 = 12.0;
/// How far the Fit strip moves each second.
pub const SCROLL_SPEED: f32 = 18.0;
/// The strip keeps at least this much room; the clock text is cut instead.
pub const MIN_STRIP: f32 = 150.0;

/// Auto-scroll speed in points per second.
pub const AUTO_SPEED: f32 = 38.0;

/// State for one scrolling strip.
#[derive(Clone, Debug)]
pub struct StripState {
    pub scroll: f32,
    pub velocity: f32,
    pub dragging: bool,
    pub drag_samples: Vec<(f64, f32)>,
}

impl Default for StripState {
    fn default() -> Self {
        Self {
            scroll: 0.0,
            velocity: 0.0,
            dragging: false,
            drag_samples: Vec::new(),
        }
    }
}

/// One layout of the strip for one width and one mode.
#[derive(Clone, Debug)]
pub struct Strip {
    /// The blocks on screen, with the index of their entry.
    pub blocks: Vec<(usize, Rect)>,
    /// The space the blocks may use: left of the divider, one row high.
    pub area: Rect,
    /// The clock's own slot, measured from the text width.
    pub clock: Rect,
    /// The refresh glyph, between the divider and the clock.
    pub refresh: Rect,
    /// The divider between the strip and the refresh glyph.
    pub divider_x: f32,
    /// One or two.
    pub rows: usize,
    /// The scroll offset in use, wrapped into one loop.
    pub offset: f32,
    /// One full loop: the width of every block.
    pub period: f32,
}

impl Strip {
    /// Height of the bar for this strip.
    pub fn height(&self) -> f32 {
        self.rows as f32 * ROW_H
    }

    /// True when the Fit strip holds more than the area can show.
    pub fn scrolls(&self) -> bool {
        self.period > self.area.width() + 0.5
    }
}

/// Lay the strip out. `widths` is one width per entry, in bar order. Only the
/// bar's left, right and top matter: the height follows from the rows.
pub fn layout(
    mode: WidthMode,
    bar: Rect,
    strip_left: f32,
    widths: &[f32],
    clock_w: f32,
    right_reserved: f32,
    scroll: f32,
) -> Strip {
    let clock_right = bar.right() - RIGHT_W;
    let clock_x = (clock_right - CLOCK_PAD - clock_w)
        .max(strip_left + MIN_STRIP)
        .max(bar.left() + 24.0)
        .round();
    // The clock slot spans every row, so a two-row bar never cuts the text.
    let clock = Rect::from_min_size(
        pos2(clock_x, bar.top()),
        vec2((clock_right - clock_x).max(0.0), bar.height().max(ROW_H)),
    );
    let refresh_x = (clock_x - CLOCK_PAD - 18.0).max(bar.left() + 12.0);
    let refresh = Rect::from_min_size(pos2(refresh_x, bar.top() + 6.0), vec2(18.0, 18.0));
    let divider_x = (refresh_x - CLOCK_PAD).round();
    let strip_right = (bar.right() - right_reserved)
        .max(strip_left)
        .min(divider_x - DIVIDER_PAD)
        .max(strip_left);
    let area = Rect::from_min_size(
        pos2(strip_left, bar.top()),
        vec2((strip_right - strip_left).max(0.0), ROW_H),
    );
    let period: f32 = widths.iter().sum();
    let mut blocks = Vec::new();
    let mut rows = 1usize;
    let mut offset = 0.0f32;

    match mode {
        WidthMode::Full => {
            // One row. A bar that overflows scrolls like Fit mode, drawing a
            // second copy of the blocks one period later so the loop is seamless.
            let overflow = period > area.width() + 0.5;
            offset = if overflow && period > 0.0 {
                scroll.rem_euclid(period)
            } else {
                0.0
            };
            let copies = if overflow { 2 } else { 1 };
            let mut start = 0.0;
            for (index, width) in widths.iter().copied().enumerate() {
                for copy in 0..copies {
                    let x = strip_left + start + copy as f32 * period - offset;
                    let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, ROW_H));
                    let visible = rect.intersect(area);
                    if visible.width() > 0.5 && visible.height() > 0.5 {
                        blocks.push((index, visible));
                    }
                }
                start += width;
            }
            rows = 1;
        }
        WidthMode::Fit => {
            // One row, one loop: the strip moves left and the tail follows it,
            // so every symbol passes.
            let overflow = period > area.width() + 0.5;
            offset = if overflow && period > 0.0 {
                scroll.rem_euclid(period)
            } else {
                0.0
            };
            let copies = if overflow { 2 } else { 1 };
            let mut start = 0.0;
            for (index, width) in widths.iter().copied().enumerate() {
                for copy in 0..copies {
                    let x = strip_left + start + copy as f32 * period - offset;
                    let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, ROW_H));
                    let visible = rect.intersect(area);
                    if visible.width() > 0.5 && visible.height() > 0.5 {
                        blocks.push((index, visible));
                    }
                }
                start += width;
            }
        }
    }

    Strip {
        blocks,
        area,
        clock,
        refresh,
        divider_x,
        rows,
        offset,
        period,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ScrollInput {
    pub dt: f32,
    pub period: f32,
    pub area_w: f32,
    pub still: bool,
    pub drag_dx: f32,
    pub wheel: f32,
}

pub fn step_scroll(s: &mut StripState, i: &ScrollInput) {
    let dt = i.dt.clamp(0.0, 0.05);
    let overflow = i.period > i.area_w + 0.5;
    if !overflow || i.period <= 0.0 {
        s.scroll = 0.0;
        s.velocity = 0.0;
        return;
    }
    if s.dragging {
        s.scroll -= i.drag_dx;
    } else if i.wheel != 0.0 {
        s.scroll -= i.wheel;
        s.velocity = 0.0;
    } else {
        let target = if i.still { 0.0 } else { AUTO_SPEED };
        s.velocity += (target - s.velocity) * (1.0 - (-dt * 3.2).exp());
        if target == 0.0 && s.velocity.abs() < 0.05 {
            s.velocity = 0.0;
        }
        s.scroll += s.velocity * dt;
    }
    s.scroll = s.scroll.rem_euclid(i.period);
}
