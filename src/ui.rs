//! Drawing for the bar, the strip and the panel, using Meridian tokens.

use crate::app::{App, DETAIL_W, Entry, PANEL_GAP, PANEL_X};
use crate::config::{POLL_CHOICES, Source};
use crate::model::{fmt_local, fmt_local_now, fmt_local_time, fmt_volume};
use crate::theme::{self, Palette, R_LG, R_MD, R_SM};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    ViewportCommand, pos2, vec2,
};
use std::time::Duration;

const PAD: f32 = 12.0;
const PANEL_PAD: f32 = 12.0;
const HEADER_H: f32 = 22.0;
const ROW_H: f32 = 40.0;
const GAP: f32 = 14.0;
const FIELD_H: f32 = 34.0;
const HIT_H: f32 = 28.0;
const NOTE_H: f32 = 20.0;
const SETTINGS_H: f32 = 26.0;
const SETTINGS_GAP: f32 = 12.0;
const SETTING_ROW_H: f32 = 30.0;
const FOOTER_H: f32 = 64.0;
/// The Test and Save row.
const BUTTON_H: f32 = 26.0;
/// The `--debug-input` line.
const DEBUG_H: f32 = 18.0;
/// Width of the tiny sparkline inside a bar block.
const SPARK_W: f32 = 40.0;
/// Mockup top-bar block gap and sparkline size.
pub const BAR_ITEM_GAP: f32 = 7.0;
pub const BAR_SPARK_W: f32 = 48.0;
pub const BAR_SPARK_H: f32 = 18.0;
/// One grey line under a control.
const GREY_H: f32 = 16.0;
/// The Source segmented control, ending on the panel's right edge.
const SOURCE_W: f32 = 190.0;
/// The left column of labels in the Data rows.
const LABEL_W: f32 = 58.0;
/// Show and Paste, inside the token row.
const TOKEN_ACTIONS_W: f32 = 100.0;
/// The hint and the value in a text field.
const FIELD_TEXT: f32 = 14.0;
/// The Crypto line in the Data block.
const CRYPTO_H: f32 = 18.0;

/// One source of truth for the panel's height, used by the window and the renderer.
/// Height of the Data block: label, Source, User ID, API key, Chart list,
/// the buttons, and the fallback line when there is one.
pub(crate) fn data_height(chartswatcher: bool, line: bool) -> f32 {
    let mut height = SETTINGS_GAP + SETTING_ROW_H + GREY_H + CRYPTO_H;
    if chartswatcher {
        height += SETTING_ROW_H + GREY_H; // user id, its grey line
        height += SETTING_ROW_H + GREY_H; // api key, its grey line
        height += SETTING_ROW_H + GREY_H; // chart list, its grey line
        height += BUTTON_H;
        if line {
            height += GREY_H;
        }
    }
    height
}

pub fn panel_height_for(stocks: usize, hits: usize, note: bool, data: f32, debug: bool) -> f32 {
    PANEL_PAD
        + HEADER_H
        + stocks as f32 * ROW_H
        + GAP
        + FIELD_H
        + if hits > 0 { 6.0 + hits as f32 * HIT_H } else { 0.0 }
        + if note { NOTE_H } else { 0.0 }
        + SETTINGS_GAP
        + SETTINGS_H
        + 5.0 * SETTING_ROW_H
        + data
        + if debug { DEBUG_H } else { 0.0 }
        + FOOTER_H
        + PANEL_PAD
}

/// Height of the detail card for a given number of content rows.
pub fn detail_height_for(rows: usize) -> f32 {
    227.0 + rows as f32 * 19.0
}

/// Header row height from a font ascent plus padding.
pub const fn header_row_height(ascent: f32, padding: f32) -> f32 {
    ascent + padding
}

/// One legible geometry helper: the i-th cell of a segmented control.
fn seg_cell(rect: Rect, index: usize, count: usize) -> Rect {
    let width = rect.width() / count.max(1) as f32;
    Rect::from_min_size(
        pos2(rect.left() + width * index as f32, rect.top()),
        vec2(width, rect.height()),
    )
}

/// Draw a small line chart of `values` inside `rect`.
fn sparkline(painter: &egui::Painter, rect: Rect, values: &[f32], color: Color32, width: f32) {
    let usable: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if usable.len() < 2 {
        return;
    }
    let mut low = usable[0];
    let mut high = usable[0];
    for value in &usable {
        low = low.min(*value);
        high = high.max(*value);
    }
    let span = (high - low).max(1e-6);
    let step = rect.width() / (usable.len() - 1) as f32;
    let points: Vec<Pos2> = usable
        .iter()
        .enumerate()
        .map(|(i, value)| {
            pos2(
                rect.left() + step * i as f32,
                rect.bottom() - (value - low) / span * rect.height(),
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, stroke(width, color)));
}

fn paint_edge_fade(painter: &egui::Painter, area: Rect, colour: Color32) {
    let fade = 30.0;
    if area.width() <= fade * 2.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    // Left fade: opaque on the left, transparent on the right.
    let i0 = mesh.vertices.len();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.left(), area.top()),
        uv: egui::Pos2::ZERO,
        color: colour,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.left() + fade, area.top()),
        uv: egui::Pos2::ZERO,
        color: Color32::from_rgba_premultiplied(colour.r(), colour.g(), colour.b(), 0),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.left() + fade, area.bottom()),
        uv: egui::Pos2::ZERO,
        color: Color32::from_rgba_premultiplied(colour.r(), colour.g(), colour.b(), 0),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.left(), area.bottom()),
        uv: egui::Pos2::ZERO,
        color: colour,
    });
    mesh.add_triangle(i0 as u32, (i0 + 1) as u32, (i0 + 2) as u32);
    mesh.add_triangle(i0 as u32, (i0 + 2) as u32, (i0 + 3) as u32);
    // Right fade.
    let j0 = mesh.vertices.len();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.right() - fade, area.top()),
        uv: egui::Pos2::ZERO,
        color: Color32::from_rgba_premultiplied(colour.r(), colour.g(), colour.b(), 0),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.right(), area.top()),
        uv: egui::Pos2::ZERO,
        color: colour,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.right(), area.bottom()),
        uv: egui::Pos2::ZERO,
        color: colour,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: pos2(area.right() - fade, area.bottom()),
        uv: egui::Pos2::ZERO,
        color: Color32::from_rgba_premultiplied(colour.r(), colour.g(), colour.b(), 0),
    });
    mesh.add_triangle(j0 as u32, (j0 + 1) as u32, (j0 + 2) as u32);
    mesh.add_triangle(j0 as u32, (j0 + 2) as u32, (j0 + 3) as u32);
    painter.add(egui::Shape::mesh(mesh));
}

fn corner(r: f32) -> CornerRadius {
    CornerRadius::same(r as u8)
}

fn stroke(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

impl App {
    /// A larger card for one stock: the sparkline, day range, open, volume and
    /// previous close. Opened by clicking a block, closed by Esc or another click.
    pub(crate) fn detail_card(&mut self, ui: &mut Ui, _ctx: &egui::Context, index: usize) {
        let p = self.palette;
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        let full = ui.max_rect();
        let block_x = self
            .block_rects
            .get(index)
            .map(|r| r.left())
            .unwrap_or(full.left() + 60.0);
        let x = block_x.min(full.right() - DETAIL_W - 6.0).max(full.left() + 6.0);
        let rect = Rect::from_min_size(
            pos2(x, self.stack_height() + PANEL_GAP),
            vec2(DETAIL_W, self.detail_height()),
        );
        self.detail_rect = Some(rect);
        let frame = ui.painter().with_clip_rect(full);
        frame.rect_filled(rect, corner(R_LG), p.surface_2);
        frame.rect_stroke(rect, corner(R_LG), stroke(1.0, p.line), StrokeKind::Inside);
        let painter = ui.painter().with_clip_rect(rect.shrink(1.5));
        // Clicks on the card itself must not fall through to the bar.
        let _ = ui.interact(rect, ui.scope_id().with("detail-bg"), Sense::click());
        let left = rect.left() + PAD;
        let right = rect.right() - PAD;
        let colour = self.quote_color(&entry);
        let mut y = rect.top() + 14.0;
        txt(&painter, left, y, &entry.symbol, theme::f_text(13.0), p.text);
        txt_r(
            &painter,
            right,
            y,
            entry
                .quote
                .as_ref()
                .map(|q| q.market_state.label().to_uppercase())
                .unwrap_or_default(),
            theme::f_label(),
            p.faint,
        );
        y += 17.0;
        let name = truncate(ui, &entry.name, theme::f_text(11.0), right - left);
        txt(&painter, left, y, name, theme::f_text(11.0), p.muted);
        y += 24.0;
        let (price, change, pct, currency, exchange, quote_time) = match &entry.quote {
            Some(q) => (
                q.price_str(),
                q.change_str(),
                q.pct_str(),
                q.currency.clone(),
                q.exchange.clone(),
                fmt_local(q.quote_time),
            ),
            None => (
                "fetch failed".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "—".to_string(),
            ),
        };
        txt(
            &painter,
            left,
            y,
            &price,
            theme::f_mono(23.0),
            if entry.quote.is_some() { colour } else { p.danger },
        );
        if !currency.is_empty() {
            let price_w = Self::text_width(ui, &price, theme::f_mono(23.0));
            txt(
                &painter,
                left + price_w + 6.0,
                y + 4.0,
                &currency,
                theme::f_label(),
                p.faint,
            );
        }
        if !change.is_empty() {
            let text = format!("{change}  {pct}");
            txt_r(&painter, right, y + 1.0, text, theme::f_mono(12.5), colour);
        }
        y += 26.0;
        let spark = Rect::from_min_size(pos2(left, y), vec2(right - left, 62.0));
        match entry.quote.as_ref().map(|q| q.candles.as_slice()) {
            Some(candles) if candles.len() >= 2 => sparkline(&painter, spark, candles, colour, 1.4),
            _ => txt(
                &painter,
                left,
                spark.center().y,
                "No intraday candle data yet",
                theme::f_label(),
                p.faint,
            ),
        }
        y = spark.bottom() + 12.0;
        painter.rect_filled(Rect::from_min_size(pos2(left, y), vec2(right - left, 1.0)), 0.0, p.line);
        y += 8.0;
        let rows: [(&str, String); 6] = [
            (
                "Day range",
                match entry.quote.as_ref() {
                    Some(q) => match (q.day_low, q.day_high) {
                        (Some(low), Some(high)) => format!(
                            "{} – {}",
                            crate::model::fmt_price(low, q.decimals),
                            crate::model::fmt_price(high, q.decimals)
                        ),
                        _ => "—".to_string(),
                    },
                    None => "—".to_string(),
                },
            ),
            (
                "Open",
                entry
                    .quote
                    .as_ref()
                    .and_then(|q| q.open.map(|v| crate::model::fmt_price(v, q.decimals)))
                    .unwrap_or_else(|| "—".to_string()),
            ),
            (
                "Previous close",
                entry
                    .quote
                    .as_ref()
                    .map(|q| crate::model::fmt_price(q.previous_close, q.decimals))
                    .unwrap_or_else(|| "—".to_string()),
            ),
            (
                "Volume",
                entry
                    .quote
                    .as_ref()
                    .and_then(|q| q.volume)
                    .map(fmt_volume)
                    .unwrap_or_else(|| "—".to_string()),
            ),
            (
                "Exchange",
                if exchange.is_empty() {
                    "—".to_string()
                } else {
                    exchange
                },
            ),
            ("Last quote", quote_time),
        ];
        for (label, value) in rows {
            txt(&painter, left, y + 7.0, label.to_uppercase(), theme::f_label(), p.faint);
            txt_r(&painter, right, y + 7.0, value, theme::f_mono(10.5), p.text);
            y += 19.0;
        }
        if let (Some(after), Some(text)) = (
            entry.quote.as_ref().and_then(|q| q.after.as_ref()),
            entry.quote.as_ref().and_then(|q| q.after_str()),
        ) {
            let colour = if after.change > 0.0 {
                p.success
            } else if after.change < 0.0 {
                p.danger
            } else {
                p.muted
            };
            txt(
                &painter,
                left,
                y + 7.0,
                after.session.label().to_uppercase(),
                theme::f_label(),
                p.faint,
            );
            txt_r(&painter, right, y + 7.0, text, theme::f_mono(10.5), colour);
            y += 19.0;
        }
        // Price alerts for this symbol.
        y += 4.0;
        txt(&painter, left, y + 7.0, "ALERTS", theme::f_label(), p.faint);
        y += 18.0;
        let above = self.alert_dir_above;
        let chip_w = 62.0;
        for (i, (label, dir)) in [("Above", true), ("Below", false)].iter().enumerate() {
            let chip = Rect::from_min_size(pos2(left + i as f32 * (chip_w + 4.0), y), vec2(chip_w, 18.0));
            let resp = ui.interact(chip, ui.scope_id().with(("alert-dir", *dir)), Sense::click());
            let sel = above == *dir;
            if sel || resp.hovered() {
                painter.rect_filled(chip, corner(R_SM), p.surface_3);
            }
            txt(
                &painter,
                chip.center().x,
                chip.center().y + 4.0,
                *label,
                theme::f_text(10.5),
                if sel { p.text } else { p.muted },
            );
            if resp.clicked() {
                self.alert_dir_above = *dir;
            }
        }
        let price_rect = Rect::from_min_size(pos2(left + 132.0, y), vec2(70.0, 18.0));
        let _ = text_field(ui, price_rect, &mut self.alert_price, "price", false, p);
        let add_rect = Rect::from_min_size(pos2(left + 208.0, y), vec2(62.0, 18.0));
        let add_resp = ui.interact(add_rect, ui.scope_id().with("alert-add"), Sense::click());
        painter.rect_filled(add_rect, corner(R_SM), p.surface_3);
        txt(
            &painter,
            add_rect.center().x,
            add_rect.center().y + 4.0,
            "Add",
            theme::f_text(10.5),
            p.text,
        );
        if add_resp.clicked()
            && let Some(price) = App::parse_alert_price(&self.alert_price)
        {
            let symbol = entry.symbol.clone();
            let direction = if self.alert_dir_above {
                crate::config::AlertDirection::Above
            } else {
                crate::config::AlertDirection::Below
            };
            self.add_alert(&symbol, direction, price);
            self.alert_price.clear();
        }
        y += 22.0;
        let symbol = entry.symbol.clone();
        let alerts = self.alerts_for(&symbol);
        for (i, alert) in alerts.iter().enumerate() {
            let row_y = y + i as f32 * 18.0;
            let state = if alert.state == crate::config::AlertState::Fired {
                "fired"
            } else {
                "armed"
            };
            let colour = if alert.state == crate::config::AlertState::Fired {
                p.warning
            } else {
                p.muted
            };
            txt(
                &painter,
                left,
                row_y + 7.0,
                format!("{:?} {}  {}", alert.direction, alert.price, state),
                theme::f_mono(10.0),
                colour,
            );
            let del_rect = Rect::from_min_size(pos2(right - 40.0, row_y), vec2(18.0, 18.0));
            let del_resp = ui.interact(del_rect, ui.scope_id().with(("alert-del", i)), Sense::click());
            txt(
                &painter,
                del_rect.center().x,
                del_rect.center().y + 4.0,
                "x",
                theme::f_text(11.0),
                p.danger,
            );
            if del_resp.clicked() {
                self.remove_alert(&symbol, i);
            }
            if alert.state == crate::config::AlertState::Fired {
                let ra_rect = Rect::from_min_size(pos2(right - 20.0, row_y), vec2(18.0, 18.0));
                let ra_resp = ui.interact(ra_rect, ui.scope_id().with(("alert-ra", i)), Sense::click());
                txt(
                    &painter,
                    ra_rect.center().x,
                    ra_rect.center().y + 4.0,
                    "R",
                    theme::f_text(11.0),
                    p.success,
                );
                if ra_resp.clicked() {
                    self.rearm_alert(&symbol, i);
                }
            }
        }
        y += alerts.len() as f32 * 18.0;

        let (dot, text) = self.stream_line();
        painter.circle_filled(pos2(left + 3.0, y + 8.0), 3.0, dot);
        let line = truncate(ui, &text, theme::f_mono(10.0), right - left - 12.0);
        txt(&painter, left + 12.0, y + 8.0, line, theme::f_mono(10.0), p.muted);
    }

    /// The footer.s stream line: a dot and one short sentence.
    fn stream_line(&self) -> (Color32, String) {
        let p = self.palette;
        if self.stream_state.is_live() {
            let last = match &self.stream_last {
                Some((symbol, time)) => format!(" · last {symbol} {}", fmt_local_time(*time)),
                None => " · no tick yet".to_string(),
            };
            (p.success, format!("Stream live · {} ticks{last}", self.stream_ticks))
        } else {
            (
                p.danger,
                format!(
                    "Stream {} · polling every {} s",
                    self.stream_state.label(),
                    self.cfg.poll_secs
                ),
            )
        }
    }

    fn quote_color(&self, entry: &Entry) -> Color32 {
        let p = self.palette;
        match (&entry.quote, self.is_stale(entry)) {
            (None, _) => p.danger,
            (Some(_), true) => p.muted,
            (Some(q), false) => {
                if q.change() > 0.0 {
                    p.success
                } else if q.change() < 0.0 {
                    p.danger
                } else {
                    p.muted
                }
            }
        }
    }

    /// Flash green on an up tick, red on a down tick, fading back over ~0.6 s.
    fn pulsed(&self, symbol: &str, base: Color32) -> Color32 {
        let Some(pulse) = self.pulse.get(symbol) else {
            return base;
        };
        let age = self.now - pulse.start;
        if age >= 0.6 {
            return base;
        }
        let t = theme::ease_out((age / 0.6) as f32);
        let flash = if pulse.alert {
            self.palette.warning
        } else if pulse.up {
            self.palette.success
        } else {
            self.palette.danger
        };
        theme::mix(flash, base, t)
    }

    fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
        ui.painter()
            .layout_no_wrap(text.to_string(), font, Color32::WHITE)
            .size()
            .x
    }

    fn paint_divider(painter: &egui::Painter, x: f32, center_y: f32, color: Color32) {
        painter.rect_filled(
            Rect::from_min_size(pos2(x, center_y - 7.0), vec2(1.0, 14.0)),
            0.0,
            color,
        );
    }

    // ---------------------------------------------------------------- bar ----

    pub(crate) fn bar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.context_menu_rect = None;
        let p = self.palette;
        let full = ui.max_rect();
        let narrow = full.width() < 1500.0;
        let show_clock = !narrow;
        let clock_text = fmt_local_now();
        let clock_w = if show_clock {
            Self::text_width(ui, &clock_text, theme::f_clock())
        } else {
            0.0
        };
        let row_h = crate::strip::ROW_H;
        // One block, measured but not yet placed.
        #[derive(Clone)]
        struct BlockPiece {
            symbol: String,
            name: Option<String>,
            price: String,
            pct: String,
            after: Option<String>,
            colour: Color32,
            has_quote: bool,
            stale: bool,
            candles: Vec<f32>,
            width: f32,
            freshness: &'static str,
            rank: Option<usize>,
        }
        let gap = crate::ui::BAR_ITEM_GAP;
        let mut pieces: Vec<BlockPiece> = Vec::with_capacity(self.entries.len());
        for index in 0..self.entries.len() {
            let entry = &self.entries[index];
            let symbol = entry.symbol.clone();
            let colour = self.pulsed(&symbol, self.quote_color(entry));
            let has_quote = entry.quote.is_some();
            let stale = self.is_stale(entry);
            let (price, pct, after) = match &entry.quote {
                Some(q) => (
                    q.price_str(),
                    q.pct_str(),
                    if self.cfg.show_after_hours { q.after_str() } else { None },
                ),
                None => ("fetch failed".to_string(), String::new(), None),
            };
            let freshness = self.freshness(entry);
            let candles: Vec<f32> = entry.quote.as_ref().map(|q| q.candles.clone()).unwrap_or_default();
            let sym_w = Self::text_width(ui, &symbol, theme::f_text_semibold(13.0));
            let price_w = Self::text_width(
                ui,
                &price,
                FontId::new(13.0, egui::FontFamily::Name(theme::FONT_MONO_MEDIUM.into())),
            );
            let pct_w = Self::text_width(ui, &pct, theme::f_mono(12.0));
            let after_w = after
                .as_deref()
                .and_then(|s| s.split_once(' '))
                .map(|(label, value)| {
                    Self::text_width(ui, label, theme::f_mono(11.0))
                        + gap
                        + Self::text_width(ui, value, theme::f_mono(12.0))
                })
                .unwrap_or(0.0);
            let spark_w = if candles.len() >= 2 {
                crate::ui::BAR_SPARK_W
            } else {
                0.0
            };
            let spark_gap = if spark_w > 0.0 { gap } else { 0.0 };
            let after_gap = if after_w > 0.0 { gap } else { 0.0 };
            let width = sym_w + gap + price_w + gap + pct_w + after_gap + after_w + spark_gap + spark_w + gap;
            pieces.push(BlockPiece {
                symbol,
                name: None,
                price,
                pct,
                after,
                colour,
                has_quote,
                stale,
                candles,
                width,
                freshness,
                rank: None,
            });
        }
        let widths: Vec<f32> = pieces.iter().map(|piece| piece.width).collect();
        // The strip starts right of the drag handle and the menu glyph.
        let base = full.left();
        let strip_left = base + 9.0 + 14.0 + 4.0 + 18.0 + 4.0 + 18.0 + 12.0;
        let show_updated = !narrow;
        let updated_w = if show_updated {
            Self::text_width(ui, "Updated 00:00:00", theme::f_mono(12.0))
        } else {
            0.0
        };
        let right_reserved = 280.0f32.max(122.0 + clock_w);
        let _ = updated_w;
        let strip = crate::strip::layout(
            self.cfg.width_mode,
            full,
            strip_left,
            &widths,
            clock_w,
            right_reserved,
            self.watch_strip.scroll,
        );
        // The Fit strip moves left, slowly. It stops under the pointer, and a
        // strip that fits never moves at all.
        if strip.scrolls() {
            let hovering = ctx
                .pointer_hover_pos()
                .is_some_and(|pos| self.block_rects.iter().any(|rect| rect.contains(pos)));
            if hovering {
                ctx.request_repaint_after(Duration::from_millis(200));
            } else {
                let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.05) as f32;
                self.watch_strip.scroll =
                    (self.watch_strip.scroll + dt * crate::strip::SCROLL_SPEED).rem_euclid(strip.period);
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        } else {
            self.watch_strip.scroll = 0.0;
        }
        self.bar_rows = strip.rows;
        self.clock_rect = strip.clock;
        self.refresh_rect = strip.refresh;
        let bar = Rect::from_min_size(full.min, vec2(full.width(), strip.height()));
        self.bar_rect = bar;
        let painter = ui.painter();
        painter.rect_filled(bar, 0.0, p.bg);
        // The bottom line sits on the last row, however many rows there are.
        painter.rect_filled(
            Rect::from_min_size(pos2(bar.left(), bar.bottom() - 1.0), vec2(bar.width(), 1.0)),
            0.0,
            p.line,
        );
        let background = ui.interact(bar, ui.scope_id().with("bar-background"), Sense::click_and_drag());
        if background.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut child_click = false;
        // Drag handle + menu glyph.
        let handle = Rect::from_min_size(pos2(base + 9.0, bar.top()), vec2(14.0, row_h));
        let drag = ui.interact(handle, ui.scope_id().with("bar-drag"), Sense::drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        paint_drag_handle(&painter, handle.center(), p.faint);
        let menu_rect = Rect::from_min_size(pos2(base + 9.0 + 14.0 + 4.0, bar.top()), vec2(18.0, row_h));
        let menu = ui.interact(menu_rect, ui.scope_id().with("bar-menu"), Sense::click());
        if menu.hovered() {
            painter.rect_filled(
                Rect::from_center_size(menu_rect.center(), vec2(20.0, 20.0)),
                R_SM,
                p.surface_2,
            );
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_menu(&painter, menu_rect.center(), p.muted);
        if menu.clicked() {
            child_click = true;
            self.toggle_panel(self.now);
        }
        // Gainers toggle on bar 1.
        let gain_toggle_rect = Rect::from_min_size(
            pos2(base + 9.0 + 14.0 + 4.0 + 18.0 + 4.0, bar.top() + (row_h - 18.0) / 2.0),
            vec2(18.0, 18.0),
        );
        let gain_toggle = ui.interact(gain_toggle_rect, ui.scope_id().with("bar-gain-toggle"), Sense::click());
        if gain_toggle.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let gain_colour = if self.gainers_open { p.success } else { p.muted };
        painter.rect_stroke(
            gain_toggle_rect,
            corner(3.0),
            stroke(1.2, gain_colour),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                pos2(gain_toggle_rect.left() + 2.0, gain_toggle_rect.center().y),
                pos2(gain_toggle_rect.right() - 2.0, gain_toggle_rect.center().y),
            ],
            stroke(1.2, gain_colour),
        );
        // emphasise the lower half
        painter.rect_filled(
            Rect::from_min_max(
                pos2(gain_toggle_rect.left() + 1.0, gain_toggle_rect.center().y + 1.0),
                pos2(gain_toggle_rect.right() - 1.0, gain_toggle_rect.bottom() - 1.0),
            ),
            corner(2.0),
            gain_colour,
        );
        if gain_toggle.clicked() {
            child_click = true;
            self.gainers_open = !self.gainers_open;
            self.cfg.gainers_open = self.gainers_open;
            self.save();
        }
        // Blocks, clipped to the strip: nothing reaches the clock.
        self.block_rects.clear();
        let mut bar1_drag_dx = 0.0;
        let mut detail_pick: Option<usize> = None;
        let strip_clip = Rect::from_min_size(
            pos2(strip.area.left(), bar.top()),
            vec2(strip.area.width(), strip.height()),
        );
        let strip_painter = painter.with_clip_rect(strip_clip);
        for (index, block) in strip.blocks.clone() {
            let piece = &pieces[index];
            let cy = block.center().y;
            let resp = ui.interact(block, ui.scope_id().with(("bar-stock", index)), Sense::click_and_drag());
            let mut block_drag_dx = 0.0;
            if strip.scrolls() {
                if resp.drag_started() {
                    self.watch_strip.dragging = true;
                    self.watch_strip.drag_samples.clear();
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        self.watch_strip.drag_samples.push((self.now, pos.x));
                    }
                }
                if self.watch_strip.dragging {
                    block_drag_dx += resp.drag_delta().x;
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        self.watch_strip.drag_samples.push((self.now, pos.x));
                        while self.watch_strip.drag_samples.len() > 2
                            && self.now - self.watch_strip.drag_samples[0].0 > 0.09
                        {
                            self.watch_strip.drag_samples.remove(0);
                        }
                    }
                }
                if resp.drag_stopped() {
                    let mut v = 0.0;
                    if let (Some(first), Some(last)) = (
                        self.watch_strip.drag_samples.first().copied(),
                        self.watch_strip.drag_samples.last().copied(),
                    ) {
                        let dt = (last.0 - first.0) as f32;
                        if dt > 0.01 {
                            v = (last.1 - first.1) / dt;
                        }
                        if self.now - last.0 > 0.09 {
                            v = 0.0;
                        }
                    }
                    self.watch_strip.velocity = v.clamp(-3000.0, 3000.0);
                    self.watch_strip.dragging = false;
                    self.watch_strip.drag_samples.clear();
                }
                if resp.clicked() {
                    child_click = true;
                    detail_pick = Some(index);
                }
                if strip.scrolls() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if self.watch_strip.dragging {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            } else if resp.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                if resp.clicked() {
                    child_click = true;
                    detail_pick = Some(index);
                }
            } else if resp.clicked() {
                child_click = true;
                detail_pick = Some(index);
            }
            bar1_drag_dx += block_drag_dx;
            if resp.secondary_clicked() {
                child_click = true;
                self.selected = Some(index);
                self.context_menu = Some(index);
            }
            let card_open = self.panel_open || self.detail.is_some();
            if resp.hovered() && !card_open {
                self.hover = Some(index);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if self.selected == Some(index) {
                painter.rect_stroke(
                    block.shrink2(vec2(1.0, 5.0)),
                    R_SM,
                    stroke(1.5, p.text),
                    StrokeKind::Inside,
                );
            }
            if resp.hovered() && !card_open {
                painter.rect_filled(block.shrink2(vec2(0.0, 5.0)), R_SM, p.surface_2);
            }
            // Each piece is measured before it is drawn: a block that is
            // narrower than its content shows a prefix with an ellipsis, and
            // the trailing pieces are left out instead of drawn on top.
            let full = block.width() >= piece.width - 0.5;
            let sym_font = theme::f_text_semibold(13.0);
            let price_font = FontId::new(13.0, egui::FontFamily::Name(theme::FONT_MONO_MEDIUM.into()));
            let pct_font = theme::f_mono(12.0);
            let after_label_font = theme::f_mono(11.0);
            let after_price_font = theme::f_mono(12.0);
            let mut tx = block.left();
            let sym_w = Self::text_width(ui, &piece.symbol, sym_font.clone());
            txt(&strip_painter, tx, cy + 0.5, &piece.symbol, sym_font, p.text);
            tx += sym_w + gap;
            let mut price = piece.price.clone();
            let price_colour = if piece.freshness == "stale" {
                price = "--".to_string();
                p.danger
            } else if piece.freshness == "dim" {
                price = format!("{} ~", price);
                p.muted
            } else if piece.has_quote {
                piece.colour
            } else {
                p.danger
            };
            let price_w = Self::text_width(ui, &price, price_font.clone());
            txt(&strip_painter, tx, cy + 0.5, &price, price_font, price_colour);
            tx += price_w + gap;
            let pct_w = Self::text_width(ui, &piece.pct, pct_font.clone());
            txt(&strip_painter, tx, cy + 0.5, &piece.pct, pct_font, piece.colour);
            tx += pct_w;
            if let Some(after) = &piece.after {
                if let Some((label, value)) = after.split_once(' ') {
                    tx += gap;
                    let label_w = Self::text_width(ui, label, after_label_font.clone());
                    txt(&strip_painter, tx, cy + 0.5, label, after_label_font, p.muted);
                    tx += label_w + gap;
                    txt(&strip_painter, tx, cy + 0.5, value, after_price_font.clone(), p.muted);
                    tx += Self::text_width(ui, value, after_price_font.clone());
                }
            }
            if full && piece.candles.len() >= 2 {
                tx += gap;
                let spark =
                    Rect::from_min_size(pos2(tx, cy - 9.0), vec2(crate::ui::BAR_SPARK_W, crate::ui::BAR_SPARK_H));
                sparkline(&strip_painter, spark, &piece.candles, piece.colour, 1.1);
            }
            if full && piece.stale && piece.has_quote {
                painter.circle_filled(pos2(block.right() - 10.0, cy), 2.0, p.muted);
            }
            self.block_rects.push(block);
        }
        // Step scroll for bar 1.
        let bar1_wheel = if strip.scrolls() {
            let over = ctx.pointer_hover_pos().is_some_and(|p| strip.area.contains(p));
            if over {
                let d = ui.input(|i| i.smooth_scroll_delta);
                if d.x.abs() > d.y.abs() { d.x } else { d.y }
            } else {
                0.0
            }
        } else {
            0.0
        };
        let bar1_still = strip.scrolls()
            && (ctx.pointer_hover_pos().is_some_and(|p| strip.area.contains(p)) || self.watch_strip.dragging);
        let input = crate::strip::ScrollInput {
            dt: ui.input(|i| i.stable_dt),
            period: strip.period,
            area_w: strip.area.width(),
            still: bar1_still,
            drag_dx: bar1_drag_dx,
            wheel: bar1_wheel,
        };
        crate::strip::step_scroll(&mut self.watch_strip, &input);
        if strip.scrolls()
            && (self.watch_strip.dragging
                || self.watch_strip.velocity.abs() > 0.05
                || bar1_drag_dx != 0.0
                || bar1_wheel != 0.0)
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        // Edge fade for bar 1.
        if strip.scrolls() {
            paint_edge_fade(&ui.painter(), strip.area, p.bg);
        }

        // ---- second bar (gainers) ----
        if self.gainers_open {
            let gain_data: Vec<crate::model::Mover> = if self.gainers_tab == 0 {
                self.top_movers.clone()
            } else {
                self.top_crypto.clone()
            };
            let mut gain_pieces: Vec<BlockPiece> = Vec::new();
            for (rank, mover) in gain_data.iter().take(12).enumerate() {
                let symbol = mover.symbol.clone();
                let price = mover.price;
                let pct = mover.change_pct;
                let price_s = format!("{:.2}", price);
                let pct_s = format!("{:+.2}%", pct);
                let colour = if pct >= 0.0 { p.success } else { p.danger };
                let sym_w = Self::text_width(ui, &symbol, theme::f_text_semibold(13.0));
                let price_w = Self::text_width(
                    ui,
                    &price_s,
                    FontId::new(13.0, egui::FontFamily::Name(theme::FONT_MONO_MEDIUM.into())),
                );
                let pct_font = theme::f_mono(12.0);
                let pct_w = Self::text_width(ui, &pct_s, pct_font.clone()).max(Self::text_width(
                    ui,
                    "+00.00%",
                    pct_font.clone(),
                ));
                let candles = mover.candles.clone();
                let spark_w = if candles.len() >= 2 {
                    crate::ui::BAR_SPARK_W
                } else {
                    0.0
                };
                let spark_gap = if spark_w > 0.0 { gap } else { 0.0 };
                let width = 14.0 + gap + sym_w + gap + price_w + gap + pct_w + spark_gap + spark_w + gap;
                gain_pieces.push(BlockPiece {
                    symbol,
                    name: Some(mover.name.clone()),
                    price: price_s,
                    pct: pct_s,
                    after: None,
                    colour,
                    has_quote: true,
                    stale: false,
                    candles,
                    width,
                    freshness: "fresh",
                    rank: Some(rank + 1),
                });
            }
            // fetch candles not yet (Step 4); sparkline omitted for now
            let gain_widths: Vec<f32> = gain_pieces.iter().map(|piece| piece.width).collect();
            let bar2_layout_rect =
                Rect::from_min_size(pos2(full.left(), bar.bottom()), vec2(full.width(), crate::strip::ROW_H));
            let strip2 = crate::strip::layout(
                self.cfg.width_mode,
                bar2_layout_rect,
                strip_left,
                &gain_widths,
                0.0,
                right_reserved,
                self.gain_strip.scroll,
            );
            let bar2_rect =
                Rect::from_min_size(pos2(full.left(), bar.bottom()), vec2(full.width(), crate::strip::ROW_H));
            self.bar2_rect = Some(bar2_rect);
            let bar2_painter = ui.painter();
            bar2_painter.rect_filled(bar2_rect, 0.0, p.bg);
            // GAINERS tag on the left (edge-l)
            let tag_x = full.left() + 12.0;
            bar2_painter.circle_filled(pos2(tag_x + 3.0, bar2_rect.center().y), 3.0, p.success);
            txt(
                &bar2_painter,
                tag_x + 12.0,
                bar2_rect.center().y,
                "GAINERS",
                theme::f_text_semibold(10.5),
                p.text,
            );
            let strip2_clip = Rect::from_min_size(
                pos2(strip2.area.left(), bar2_rect.top()),
                vec2(strip2.area.width(), crate::strip::ROW_H),
            );
            let strip2_painter = bar2_painter.with_clip_rect(strip2_clip);
            let mut bar2_drag_dx = 0.0;
            for (index, block) in strip2.blocks.clone() {
                let piece = &gain_pieces[index];
                let cy = block.center().y;
                let resp = ui.interact(block, ui.scope_id().with(("gainer", index)), Sense::click_and_drag());
                let mut b2dx = 0.0;
                if strip2.scrolls() {
                    if resp.drag_started() {
                        self.gain_strip.dragging = true;
                        self.gain_strip.drag_samples.clear();
                        if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                            self.gain_strip.drag_samples.push((self.now, pos.x));
                        }
                    }
                    if self.gain_strip.dragging {
                        b2dx += resp.drag_delta().x;
                        if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                            self.gain_strip.drag_samples.push((self.now, pos.x));
                            while self.gain_strip.drag_samples.len() > 2
                                && self.now - self.gain_strip.drag_samples[0].0 > 0.09
                            {
                                self.gain_strip.drag_samples.remove(0);
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        let mut v = 0.0;
                        if let (Some(first), Some(last)) = (
                            self.gain_strip.drag_samples.first().copied(),
                            self.gain_strip.drag_samples.last().copied(),
                        ) {
                            let dt = (last.0 - first.0) as f32;
                            if dt > 0.01 {
                                v = (last.1 - first.1) / dt;
                            }
                            if self.now - last.0 > 0.09 {
                                v = 0.0;
                            }
                        }
                        self.gain_strip.velocity = v.clamp(-3000.0, 3000.0);
                        self.gain_strip.dragging = false;
                        self.gain_strip.drag_samples.clear();
                    }
                    if strip2.scrolls() {
                        ctx.set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if self.gain_strip.dragging {
                        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                } else if resp.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                bar2_drag_dx += b2dx;
                if resp.clicked() {
                    child_click = true;
                    let sym = piece.symbol.clone();
                    if !self.entries.iter().any(|e| e.symbol == sym) {
                        self.entries.push(crate::app::Entry {
                            symbol: sym.clone(),
                            name: sym.clone(),
                            quote: None,
                            error: None,
                            last_ok: None,
                            last_ok_unix: None,
                            feed: None,
                        });
                        self.need_fetch = true;
                        self.ensure_stream();
                    }
                    if let Some(i) = self.entries.iter().position(|e| e.symbol == sym) {
                        self.selected = Some(i);
                        self.toggle_detail(i);
                    }
                }
                let rank_font = theme::f_mono(10.0);
                let rank_text = piece.rank.map(|r| r.to_string()).unwrap_or_default();
                txt_r(
                    &strip2_painter,
                    block.left() + 14.0,
                    cy + 0.5,
                    rank_text,
                    rank_font,
                    p.faint,
                );
                let sym_font = theme::f_text_semibold(13.0);
                let price_font = FontId::new(13.0, egui::FontFamily::Name(theme::FONT_MONO_MEDIUM.into()));
                let pct_font = theme::f_mono(12.0);
                let mut tx = block.left() + 14.0 + gap;
                let sym_w = Self::text_width(ui, &piece.symbol, sym_font.clone());
                txt(&strip2_painter, tx, cy + 0.5, &piece.symbol, sym_font, p.text);
                tx += sym_w + gap;
                let price_w = Self::text_width(ui, &piece.price, price_font.clone());
                txt(&strip2_painter, tx, cy + 0.5, &piece.price, price_font, piece.colour);
                tx += price_w + gap;
                txt(
                    &strip2_painter,
                    tx,
                    cy + 0.5,
                    &piece.pct,
                    pct_font.clone(),
                    piece.colour,
                );
                tx += Self::text_width(ui, &piece.pct, pct_font);
                if piece.candles.len() >= 2 {
                    tx += gap;
                    let spark =
                        Rect::from_min_size(pos2(tx, cy - 9.0), vec2(crate::ui::BAR_SPARK_W, crate::ui::BAR_SPARK_H));
                    sparkline(&strip2_painter, spark, &piece.candles, piece.colour, 1.1);
                }
            }
            // Step scroll for bar 2.
            let bar2_wheel = if strip2.scrolls() {
                let over = ctx.pointer_hover_pos().is_some_and(|p| strip2.area.contains(p));
                if over {
                    let d = ui.input(|i| i.smooth_scroll_delta);
                    if d.x.abs() > d.y.abs() { d.x } else { d.y }
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let bar2_still = strip2.scrolls()
                && (ctx.pointer_hover_pos().is_some_and(|p| strip2.area.contains(p)) || self.gain_strip.dragging);
            let input2 = crate::strip::ScrollInput {
                dt: ui.input(|i| i.stable_dt),
                period: strip2.period,
                area_w: strip2.area.width(),
                still: bar2_still,
                drag_dx: bar2_drag_dx,
                wheel: bar2_wheel,
            };
            crate::strip::step_scroll(&mut self.gain_strip, &input2);
            if strip2.scrolls()
                && (self.gain_strip.dragging
                    || self.gain_strip.velocity.abs() > 0.05
                    || bar2_drag_dx != 0.0
                    || bar2_wheel != 0.0)
            {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            if strip2.scrolls() {
                paint_edge_fade(&bar2_painter, strip2.area, p.bg);
            }

            // right cluster for bar2
            let seg_rect = Rect::from_min_size(
                pos2(bar2_rect.right() - 272.0 + 10.0, bar2_rect.top() + 4.0),
                vec2(108.0, 22.0),
            );
            // Stocks/Crypto switch
            let seg_bg = Rect::from_min_size(seg_rect.min, seg_rect.size());
            bar2_painter.rect_filled(seg_bg, corner(8.0), p.surface);
            bar2_painter.rect_stroke(seg_bg, corner(8.0), stroke(1.0, p.line), StrokeKind::Inside);
            let labels = ["Stocks", "Crypto"];
            let cell_w = seg_bg.width() / 2.0;
            for (i, label) in labels.iter().enumerate() {
                let cell = Rect::from_min_size(
                    pos2(seg_bg.left() + cell_w * i as f32, seg_bg.top()),
                    vec2(cell_w, seg_bg.height()),
                );
                let btn = ui.interact(cell, ui.scope_id().with(("gainer-tab", *label)), Sense::click());
                if btn.clicked() {
                    self.gainers_tab = i;
                    self.cfg.gainers_crypto = i == 1;
                    self.gain_strip.scroll = 0.0;
                    self.gain_strip.velocity = 0.0;
                    self.save();
                }
                if self.gainers_tab == i {
                    bar2_painter.rect_filled(cell.shrink(2.0), corner(6.0), p.surface_3);
                }
                txt(
                    &bar2_painter,
                    cell.center().x,
                    cell.center().y,
                    *label,
                    theme::f_text_semibold(11.0),
                    if self.gainers_tab == i { p.text } else { p.muted },
                );
            }
            // Updated time
            let upd_text = self
                .movers_updated
                .map(|t| format!("Updated {}", t.format("%H:%M:%S")))
                .unwrap_or_else(|| "Updated --:--:--".to_string());
            let upd_colour = if self.movers_age.map(|a| a.elapsed().as_secs() > 300).unwrap_or(false) {
                p.danger
            } else {
                p.muted
            };
            if show_updated {
                let upd_w = Self::text_width(ui, &upd_text, theme::f_mono(12.0));
                let upd_right = seg_rect.right() + 12.0 + upd_w;
                txt_r(
                    &bar2_painter,
                    upd_right,
                    bar2_rect.center().y,
                    upd_text.clone(),
                    theme::f_mono(12.0),
                    upd_colour,
                );
                let arrow_left = upd_right + gap;
                // arrow position uses arrow_left below via a stored variable
                let _ = arrow_left;
            }
            let arrow_left = if show_updated {
                let upd_w = Self::text_width(ui, &upd_text.clone(), theme::f_mono(12.0));
                seg_rect.right() + 12.0 + upd_w + 12.0
            } else {
                seg_rect.right() + 12.0
            };
            // hide arrow
            let arrow_rect = Rect::from_min_size(pos2(arrow_left, bar2_rect.center().y - 8.0), vec2(16.0, 16.0));
            let arrow = ui.interact(arrow_rect, ui.scope_id().with("gainer-hide"), Sense::click());
            if arrow.clicked() {
                child_click = true;
                self.gainers_open = false;
                self.cfg.gainers_open = false;
                self.save();
            }
            if arrow.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            // draw up arrow
            bar2_painter.line_segment(
                [
                    pos2(arrow_rect.center().x - 4.0, arrow_rect.center().y + 2.0),
                    pos2(arrow_rect.center().x, arrow_rect.center().y - 3.0),
                ],
                stroke(1.5, p.muted),
            );
            bar2_painter.line_segment(
                [
                    pos2(arrow_rect.center().x, arrow_rect.center().y - 3.0),
                    pos2(arrow_rect.center().x + 4.0, arrow_rect.center().y + 2.0),
                ],
                stroke(1.5, p.muted),
            );
        } else {
            self.bar2_rect = None;
        }

        // Right-click context menu for a block.
        if let Some(menu_index) = self.context_menu {
            let anchor = self.block_rects.get(menu_index).copied().unwrap_or(bar);
            let menu_w = 132.0;
            let item_h = 20.0;
            let menu_h = item_h * crate::app::CONTEXT_MENU_ITEMS.len() as f32 + 8.0;
            let mut menu_rect = Rect::from_min_size(
                pos2(anchor.right().min(full.right() - menu_w - 4.0), anchor.bottom()),
                vec2(menu_w, menu_h),
            );
            if menu_rect.bottom() > full.bottom() {
                menu_rect = Rect::from_min_size(pos2(menu_rect.left(), anchor.top() - menu_h), vec2(menu_w, menu_h));
            }
            painter.rect_filled(menu_rect, corner(R_MD), p.surface);
            painter.rect_stroke(menu_rect, corner(R_MD), stroke(1.0, p.line_strong), StrokeKind::Inside);
            self.context_menu_rect = Some(menu_rect);
            let mut action: Option<&str> = None;
            for (i, label) in crate::app::CONTEXT_MENU_ITEMS.iter().enumerate() {
                let row = Rect::from_min_size(
                    pos2(menu_rect.left() + 4.0, menu_rect.top() + 4.0 + i as f32 * item_h),
                    vec2(menu_w - 8.0, item_h),
                );
                let resp = ui.interact(row, ui.scope_id().with(("ctx-menu", *label)), Sense::click());
                if resp.hovered() {
                    painter.rect_filled(row, R_SM, p.surface_2);
                }
                txt(
                    &painter,
                    row.left() + 6.0,
                    row.center().y,
                    *label,
                    theme::f_text(11.5),
                    p.text,
                );
                if resp.clicked() {
                    action = Some(*label);
                }
            }
            // Close on a left click outside.
            if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary))
                && !menu_rect.contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default())
            {
                self.context_menu = None;
            }
            if let Some(label) = action {
                match label {
                    "Open details" => {
                        self.detail = Some(menu_index);
                        self.context_menu = None;
                    }
                    "Move left" => {
                        self.move_stock(menu_index, true);
                        self.context_menu = None;
                    }
                    "Move right" => {
                        if menu_index + 1 < self.entries.len() {
                            self.move_stock(menu_index, false);
                        }
                        self.context_menu = None;
                    }
                    "Remove" => {
                        self.confirm_remove = Some((menu_index, self.now));
                        self.context_menu = None;
                    }
                    _ => {
                        self.context_menu = None;
                    }
                }
            }
        }
        // A click on a block only selects it: no popup, no second window.
        if let Some(index) = detail_pick {
            self.selected = Some(index);
            self.toggle_detail(index);
        }
        // The detail card sits under the bar when one is open.
        if self.detail.is_some() && !self.panel_open {
            if let Some(index) = self.detail {
                self.detail_card(ui, ctx, index);
            }
        }
        let painter = ui.painter();
        // Divider, refresh and the clock's own slot, measured from its text.
        Self::paint_divider(&painter, strip.divider_x, bar.center().y, p.line_strong);
        let refresh = strip.refresh;
        let refresh_resp = ui.interact(refresh, ui.scope_id().with("bar-refresh"), Sense::click());
        if refresh_resp.hovered() {
            painter.rect_filled(refresh, R_SM, p.surface_2);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let turns = match self.spin_start {
            Some(start) => {
                let age = self.now - start;
                if age < theme::DUR_3 {
                    ctx.request_repaint();
                    theme::ease_out((age / theme::DUR_3) as f32)
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        paint_refresh(&painter, refresh.center(), 5.5, p.muted, turns * std::f32::consts::TAU);
        if refresh_resp.clicked() {
            child_click = true;
            self.last_attempt = None;
            self.need_fetch = true;
        }
        let (label, value) = clock_text.split_at("Local Time:".len());
        let clock_right = strip.clock.right();
        // The clock is clipped to its own slot: a narrow bar cuts the text,
        // it never spills over the strip. A slot too narrow for the label
        // keeps the time only.
        let clock_painter = painter.with_clip_rect(strip.clock);
        let full_w = Self::text_width(ui, &clock_text, theme::f_clock());
        if full_w > strip.clock.width() - 6.0 {
            let short = truncate(ui, value, theme::f_clock(), strip.clock.width() - 6.0);
            txt_r(
                &clock_painter,
                clock_right,
                bar.center().y,
                short,
                theme::f_clock(),
                p.muted,
            );
        } else {
            let value_w = Self::text_width(ui, value, theme::f_clock());
            txt_r(
                &clock_painter,
                clock_right,
                bar.center().y,
                value,
                theme::f_clock(),
                p.muted,
            );
            txt_r(
                &clock_painter,
                clock_right - value_w,
                bar.center().y,
                label,
                theme::f_clock(),
                p.faint,
            );
        }
        // Right cluster: theme toggle + close.
        let close_rect = Rect::from_min_size(pos2(bar.right() - 28.0, bar.center().y - 9.0), vec2(18.0, 18.0));
        let close = ui.interact(close_rect, ui.scope_id().with("bar-close"), Sense::click());
        if close.hovered() {
            painter.rect_filled(close_rect, R_SM, p.surface_2);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_close(&painter, close_rect.center(), p.muted);
        if close.clicked() {
            child_click = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let theme_rect = Rect::from_min_size(pos2(close_rect.left() - 26.0, bar.center().y - 9.0), vec2(18.0, 18.0));
        let theme_resp = ui.interact(theme_rect, ui.scope_id().with("bar-theme"), Sense::click());
        if theme_resp.hovered() {
            painter.rect_filled(theme_rect, R_SM, p.surface_2);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_theme(&painter, theme_rect.center(), 6.0, p.text, p.bg);
        if theme_resp.clicked() {
            child_click = true;
            let dark = self.cfg.theme == crate::config::Theme::Light;
            self.set_theme(dark);
        }
        if background.clicked() && !child_click && self.panel_open {
            self.close_panel();
        }
        // Width for fit-content mode: the blocks, the refresh, the clock slot
        // and the right cluster, all measured.
        let content_w = (strip_left - full.left())
            + strip.period
            + crate::strip::DIVIDER_PAD
            + crate::strip::CLOCK_PAD
            + 18.0
            + crate::strip::CLOCK_PAD * 2.0
            + clock_w
            + crate::strip::RIGHT_W
            + 12.0;
        self.bar_width = content_w.max(260.0);
    }

    // -------------------------------------------------------------- panel ----

    pub(crate) fn panel(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let height = self.panel_height();
        let alpha = if self.render_panel {
            1.0
        } else {
            ((self.now - self.panel_opened_at) / theme::DUR_2).clamp(0.0, 1.0) as f32
        };
        let eased = theme::ease_out(alpha);
        let slide = (1.0 - eased) * 12.0;
        let p = self.palette.faded(eased);
        let full = ui.max_rect();
        let bar = Rect::from_min_size(pos2(full.min.x, full.min.y), vec2(full.width(), self.bar_height()));
        self.bar_rect = bar;
        // A narrow window gets a narrow panel, never one cut at the right edge.
        let panel_w = self.panel_w.min(full.width() - PANEL_X * 2.0).max(240.0);
        let panel = Rect::from_min_size(
            pos2(
                bar.left() + PANEL_X,
                full.min.y + self.stack_height() + PANEL_GAP - slide,
            ),
            vec2(panel_w, height),
        );
        self.panel_rect = if self.panel_open { Some(panel) } else { None };
        let frame = ui.painter().with_clip_rect(full);
        frame.rect_filled(panel, corner(R_LG), p.surface);
        // The panel keeps a click from falling through to the bar. It is
        // registered BEFORE the controls: egui gives the click to the widget
        // added last, so a background registered here can never sit on top of
        // a button. (Registered at the end it swallowed every click.)
        let background = ui.interact(panel, ui.scope_id().with("panel-bg"), Sense::click());
        let _ = &background;
        self.register_passive("panel", panel);
        let painter = ui.painter().with_clip_rect(panel.shrink(1.5));
        let left = panel.left() + PANEL_PAD;
        let right = panel.right() - PANEL_PAD;
        let mut y = panel.top() + PANEL_PAD;
        // Header: section label and how many rows.
        txt(&painter, left, y + 7.0, "Stocks", theme::f_label(), p.faint);
        txt_r(
            &painter,
            right,
            y + 7.0,
            format!("{}", self.entries.len()),
            theme::f_mono(10.5),
            p.faint,
        );
        y += HEADER_H;
        let mut remove_index = None;
        let mut move_index = None;
        for index in 0..self.entries.len() {
            let row = Rect::from_min_size(pos2(left - 6.0, y), vec2(right - left + 12.0, ROW_H));
            let hovered = ui
                .interact(row, ui.scope_id().with(("panel-row", index)), Sense::hover())
                .hovered();
            if hovered {
                painter.rect_filled(row.shrink2(vec2(0.0, 2.0)), R_MD, p.surface_2);
            }
            let entry = &self.entries[index];
            let colour = self.quote_color(&entry);
            let symbol = entry.symbol.clone();
            let stale = self.is_stale(entry);
            let name = truncate(
                ui,
                if entry.name.is_empty() { &symbol } else { &entry.name },
                theme::f_text(11.0),
                150.0,
            );
            let price = entry
                .quote
                .as_ref()
                .map(|q| format!("{}  {}", q.price_str(), q.pct_str()))
                .unwrap_or_else(|| "fetch failed".to_string());
            txt(&painter, left, y + 14.0, &symbol, theme::f_text(12.5), p.text);
            txt(&painter, left, y + 28.0, name, theme::f_text(11.0), p.muted);
            // Which feed answered this row: a small mark after the symbol.
            if let Some(feed) = entry.feed {
                txt(
                    &painter,
                    left + 70.0,
                    y + 14.0,
                    feed.mark(),
                    theme::f_mono(9.5),
                    p.faint,
                );
            }
            txt_r(&painter, right - 82.0, y + 20.0, price, theme::f_mono(11.5), colour);
            if stale && entry.quote.is_some() {
                painter.circle_filled(pos2(right - 78.0, y + 20.0), 2.0, p.muted);
            }
            let remove_rect = Rect::from_min_size(pos2(right - 22.0, y + 9.0), vec2(22.0, 22.0));
            let down_rect = Rect::from_min_size(pos2(right - 48.0, y + 9.0), vec2(22.0, 22.0));
            let up_rect = Rect::from_min_size(pos2(right - 74.0, y + 9.0), vec2(22.0, 22.0));
            let confirming = matches!(self.confirm_remove, Some((i, _)) if i == index);
            let up = icon_button(ui, &painter, up_rect, p, index > 0, Icon::Up) == Some(true);
            if index > 0 {
                self.track(format!("row{index}-up"), up_rect, up, ctx);
            } else {
                self.register_passive(format!("row{index}-up"), up_rect);
            }
            if up {
                move_index = Some((index, true));
            }
            let down =
                icon_button(ui, &painter, down_rect, p, index + 1 < self.entries.len(), Icon::Down) == Some(true);
            if index + 1 < self.entries.len() {
                self.track(format!("row{index}-down"), down_rect, down, ctx);
            } else {
                self.register_passive(format!("row{index}-down"), down_rect);
            }
            if down {
                move_index = Some((index, false));
            }
            let removed = icon_button(
                ui,
                &painter,
                remove_rect,
                p,
                true,
                if confirming { Icon::Check } else { Icon::Close },
            ) == Some(true);
            self.track(format!("row{index}-remove"), remove_rect, removed, ctx);
            if removed {
                if confirming {
                    remove_index = Some(index);
                } else {
                    self.confirm_remove = Some((index, self.now));
                }
            }
            if confirming {
                txt_r(
                    &painter,
                    right - 78.0,
                    y + 20.0,
                    "Remove?",
                    theme::f_mono(10.0),
                    p.danger,
                );
            }
            y += ROW_H;
        }
        if let Some((index, up)) = move_index {
            self.move_stock(index, up);
        }
        if let Some(index) = remove_index {
            self.remove(index);
        }
        // Add a stock. The field carries no outline: the panel needs no frame.
        y += GAP;
        let field = Rect::from_min_size(pos2(left, y), vec2(right - left, FIELD_H));
        painter.rect_filled(field, corner(R_MD), p.surface_2);
        self.register_passive("add-field", field);
        let edit_rect = field.shrink2(vec2(9.0, 0.0));
        let response = ui.put(
            edit_rect,
            egui::TextEdit::singleline(&mut self.add_text)
                .frame(egui::Frame::NONE)
                .font(theme::f_mono(12.0))
                .text_color(p.text)
                .hint_text(egui::RichText::new("Add a symbol, e.g. TSLA").color(p.faint))
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(edit_rect.width()),
        );
        if self.focus_add {
            response.request_focus();
            self.focus_add = false;
        }
        if response.changed() {
            self.update_search(self.now);
        }
        // Ctrl+V in the search field, from the paste taken at the top of the frame.
        if response.has_focus() {
            self.paste_target = crate::app::PasteTarget::Search;
            if let Some(text) = self.take_paste_event() {
                self.paste_search(&text);
            }
        }
        if response.has_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.enter();
        }
        y += FIELD_H;
        // Search results. The picked row is the one Enter adds.
        let hits: Vec<crate::yahoo::Hit> = self.search_hits.clone();
        let picked = self.search_picked.min(hits.len().saturating_sub(1));
        if !hits.is_empty() {
            y += 6.0;
            let dropdown_top = y;
            for (index, hit) in hits.iter().enumerate() {
                let row = Rect::from_min_size(pos2(left - 6.0, y), vec2(right - left + 12.0, HIT_H));
                let resp = ui.interact(
                    row,
                    ui.scope_id().with(("search-hit", hit.symbol.clone())),
                    Sense::click(),
                );
                let chosen = index == picked;
                if chosen || resp.hovered() {
                    painter.rect_filled(row.shrink2(vec2(0.0, 1.0)), R_SM, p.surface_3);
                }
                if chosen {
                    painter.rect_stroke(
                        row.shrink2(vec2(0.0, 1.0)),
                        R_SM,
                        stroke(1.0, p.line_strong),
                        StrokeKind::Inside,
                    );
                }
                if chosen {
                    // A small bar on the left marks what Enter takes.
                    painter.rect_filled(
                        Rect::from_min_size(pos2(row.left() + 1.0, row.top() + 7.0), vec2(2.0, 14.0)),
                        1.0,
                        p.text,
                    );
                }
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                txt(&painter, left, y + 14.0, &hit.symbol, theme::f_mono(11.5), p.text);
                let name = truncate(ui, &hit.name, theme::f_text(11.0), (right - left) - 150.0);
                txt(&painter, left + 70.0, y + 14.0, name, theme::f_text(11.0), p.muted);
                let right_text = hit.why.clone().unwrap_or_else(|| hit.exchange.clone());
                let right_text = right_text.trim().to_string();
                let right_text = if right_text.is_empty() {
                    crate::find::mark(&hit.kind).to_string()
                } else {
                    right_text
                };
                let colour = if hit.why.is_some() { p.muted } else { p.faint };
                txt_r(&painter, right, y + 14.0, right_text, theme::f_mono(10.0), colour);
                let clicked = resp.clicked();
                self.track(format!("hit:{}", hit.symbol), row, clicked, ctx);
                if clicked {
                    self.search_picked = index;
                    self.add_picked();
                }
                y += HIT_H;
            }
            self.dropdown_rect = Some(Rect::from_min_max(pos2(left - 6.0, dropdown_top), pos2(right + 6.0, y)));
        } else {
            self.dropdown_rect = None;
        }
        if let Some(note) = self.search_note() {
            let colour = if self.search_err.is_some() { p.danger } else { p.faint };
            let note = truncate(ui, &note, theme::f_text(11.0), right - left);
            txt(&painter, left, y + NOTE_H / 2.0, note, theme::f_text(11.0), colour);
            y += NOTE_H;
        }
        // Settings.
        y += 12.0;
        txt(&painter, left, y + 6.0, "Settings", theme::f_label(), p.faint);
        y += SETTINGS_H;
        let settings_y = y;
        for (row, label) in ["Poll interval", "Width", "Theme", "After-hours", "Quotes"]
            .iter()
            .enumerate()
        {
            txt(
                &painter,
                left,
                settings_y + row as f32 * SETTING_ROW_H + SETTING_ROW_H / 2.0,
                *label,
                theme::f_text(11.5),
                p.muted,
            );
        }
        let mut poll_change = None;
        let chips_w = 5.0 * 34.0;
        let poll_rect = Rect::from_min_size(pos2(right - chips_w, y + 5.0), vec2(chips_w, 20.0));
        let poll_labels = ["1s", "2s", "5s", "10s", "30s"];
        let poll_pick = segmented(
            ui,
            &painter,
            poll_rect,
            &poll_labels,
            POLL_CHOICES.iter().position(|s| *s == self.cfg.poll_secs),
            p,
        );
        for (index, label) in poll_labels.iter().enumerate() {
            self.track(
                format!("poll:{label}"),
                seg_cell(poll_rect, index, poll_labels.len()),
                poll_pick == Some(index),
                ctx,
            );
        }
        if let Some(pick) = poll_pick {
            poll_change = POLL_CHOICES.get(pick).copied();
        }
        y += SETTING_ROW_H;
        let width_rect = Rect::from_min_size(pos2(right - 88.0, y + 5.0), vec2(88.0, 20.0));
        let width_labels = ["Full", "Fit"];
        let width_pick = segmented(
            ui,
            &painter,
            width_rect,
            &width_labels,
            Some(if self.cfg.width_mode == crate::config::WidthMode::Full {
                0
            } else {
                1
            }),
            p,
        );
        for (index, label) in width_labels.iter().enumerate() {
            self.track(
                format!("width:{label}"),
                seg_cell(width_rect, index, width_labels.len()),
                width_pick == Some(index),
                ctx,
            );
        }
        if let Some(pick) = width_pick {
            self.cfg.width_mode = if pick == 0 {
                crate::config::WidthMode::Full
            } else {
                crate::config::WidthMode::Fit
            };
            self.requested_size = Vec2::ZERO;
            self.save();
        }
        y += SETTING_ROW_H;
        let theme_rect = Rect::from_min_size(pos2(right - 120.0, y + 5.0), vec2(120.0, 20.0));
        let theme_labels = ["Dark", "Light"];
        let theme_pick = segmented(
            ui,
            &painter,
            theme_rect,
            &theme_labels,
            Some(if self.cfg.theme == crate::config::Theme::Dark {
                0
            } else {
                1
            }),
            p,
        );
        for (index, label) in theme_labels.iter().enumerate() {
            self.track(
                format!("theme:{label}"),
                seg_cell(theme_rect, index, theme_labels.len()),
                theme_pick == Some(index),
                ctx,
            );
        }
        y += SETTING_ROW_H;
        let toggle_rect = Rect::from_min_size(pos2(right - 34.0, y + 8.0), vec2(34.0, 18.0));
        let toggle = ui.interact(toggle_rect, ui.scope_id().with("toggle-after"), Sense::click());
        paint_toggle(&painter, toggle_rect, self.cfg.show_after_hours, p, toggle.hovered());
        self.track("after-hours", toggle_rect, toggle.clicked(), ctx);
        if toggle.clicked() {
            self.toggle_after_hours();
        }
        y += SETTING_ROW_H;
        let check_rect = Rect::from_min_size(pos2(right - 78.0, y + 4.0), vec2(78.0, 22.0));
        let check = ui.interact(check_rect, ui.scope_id().with("check-now"), Sense::click());
        painter.rect_filled(check_rect, corner(R_MD), p.surface_2);
        painter.rect_stroke(check_rect, corner(R_MD), stroke(1.0, p.line_strong), StrokeKind::Inside);
        if check.hovered() {
            painter.rect_filled(check_rect, corner(R_MD), p.surface_3);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        painter.text(
            check_rect.center(),
            Align2::CENTER_CENTER,
            if self.fetching { "Checking…" } else { "Check now" },
            theme::f_text(11.0),
            p.text,
        );
        self.track("check-now", check_rect, check.clicked(), ctx);
        if check.clicked() {
            self.last_attempt = None;
            self.need_fetch = true;
        }
        y += SETTING_ROW_H;
        // Data: Yahoo needs nothing. ChartsWatcher needs a token and a chart
        // list, so those two rows appear only when it is picked.
        y += SETTINGS_GAP;
        txt(
            &painter,
            left,
            y + SETTING_ROW_H / 2.0,
            "Data",
            theme::f_label(),
            p.faint,
        );
        // The socket's word, when ChartsWatcher is picked.
        if self.cfg.source == Source::ChartsWatcher {
            let (dot, word) = match &self.cw_live {
                crate::cwlive::State::Live => (p.success, "Live"),
                crate::cwlive::State::Connecting => (p.muted, "Connecting"),
                crate::cwlive::State::Off => (p.faint, "Polling"),
                crate::cwlive::State::Polling { .. } => (p.danger, "Polling"),
            };
            let word_y = y + SETTING_ROW_H / 2.0;
            painter.circle_filled(pos2(left + 34.0, word_y), 3.0, dot);
            txt(&painter, left + 42.0, word_y, word, theme::f_mono(9.5), p.muted);
        }
        let source_rect = Rect::from_min_size(pos2(right - SOURCE_W, y + 5.0), vec2(SOURCE_W, 20.0));
        let source_labels = ["Yahoo", "ChartsWatcher"];
        let source_pick = segmented(
            ui,
            &painter,
            source_rect,
            &source_labels,
            Some(match self.cfg.source {
                Source::Yahoo => 0,
                Source::ChartsWatcher => 1,
            }),
            p,
        );
        for (index, label) in source_labels.iter().enumerate() {
            self.track(
                format!("source:{label}"),
                seg_cell(source_rect, index, source_labels.len()),
                source_pick == Some(index),
                ctx,
            );
        }
        y += SETTING_ROW_H;
        let hint = "ChartsWatcher reads a saved chart list. Yahoo needs nothing.";
        let hint = truncate(ui, hint, theme::f_text(11.0), right - left);
        txt(&painter, left, y + GREY_H / 2.0, hint, theme::f_text(11.0), p.faint);
        y += GREY_H;
        // Crypto: one Binance socket holds every coin in the bar.
        let coin_word = self.binance_live.word();
        txt(&painter, left, y + CRYPTO_H / 2.0, "Crypto", theme::f_label(), p.faint);
        txt(
            &painter,
            left + LABEL_W,
            y + CRYPTO_H / 2.0,
            coin_word,
            theme::f_mono(10.0),
            if self.binance_live.is_live() { p.muted } else { p.faint },
        );
        y += CRYPTO_H;
        if self.cfg.source == Source::ChartsWatcher {
            // User ID: plain text, as the account page shows it.
            txt(&painter, left, y + 14.0, "User ID", theme::f_text(11.5), p.muted);
            let user_rect = Rect::from_min_size(pos2(left + LABEL_W, y + 3.0), vec2(right - (left + LABEL_W), 24.0));
            painter.rect_filled(user_rect, corner(R_MD), p.surface_2);
            self.register_passive("user-field", user_rect);
            let user_edit = Rect::from_min_size(
                pos2(user_rect.left() + 8.0, user_rect.top()),
                vec2(user_rect.width() - 16.0, 24.0),
            );
            let _ = text_field(ui, user_edit, &mut self.cw_user, "UserID", false, p);
            y += SETTING_ROW_H;
            let line = "Your UserID from the account page.";
            let line = truncate(ui, line, theme::f_text(11.0), right - left);
            txt(&painter, left, y + GREY_H / 2.0, line, theme::f_text(11.0), p.faint);
            y += GREY_H;
            // API key: masked, with Show and Paste inside the same row.
            txt(&painter, left, y + 14.0, "API key", theme::f_text(11.5), p.muted);
            let key_rect = Rect::from_min_size(pos2(left + LABEL_W, y + 3.0), vec2(right - (left + LABEL_W), 24.0));
            painter.rect_filled(key_rect, corner(R_MD), p.surface_2);
            self.register_passive("token-field", key_rect);
            let edit_rect = Rect::from_min_size(
                pos2(key_rect.left() + 8.0, key_rect.top()),
                vec2(key_rect.width() - 16.0 - TOKEN_ACTIONS_W, 24.0),
            );
            let response = text_field(ui, edit_rect, &mut self.cw_key, "API key", !self.cw_show_key, p);
            // Ctrl+V in this field: egui's own paste can miss the window, so
            // take the event here and keep it from the text field twice.
            if response.has_focus() {
                self.paste_target = crate::app::PasteTarget::Token;
                if let Some(text) = self.take_paste_event() {
                    self.put_key(&text);
                }
            }
            let show_rect = Rect::from_min_size(pos2(right - 92.0, y + 4.0), vec2(38.0, 22.0));
            let show = ui.interact(show_rect, ui.scope_id().with("cw-show"), Sense::click());
            if show.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            painter.text(
                show_rect.center(),
                Align2::CENTER_CENTER,
                if self.cw_show_key { "Hide" } else { "Show" },
                theme::f_mono(10.0),
                if show.hovered() { p.text } else { p.faint },
            );
            self.track("show-key", show_rect, show.clicked(), ctx);
            if show.clicked() {
                self.cw_show_key = !self.cw_show_key;
            }
            let paste_rect = Rect::from_min_size(pos2(right - 48.0, y + 4.0), vec2(48.0, 22.0));
            let paste = ui.interact(paste_rect, ui.scope_id().with("cw-paste"), Sense::click());
            if paste.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            painter.text(
                paste_rect.center(),
                Align2::CENTER_CENTER,
                "Paste",
                theme::f_mono(10.0),
                if paste.hovered() { p.text } else { p.faint },
            );
            self.track("paste-key", paste_rect, paste.clicked(), ctx);
            if paste.clicked() {
                self.paste_key();
            }
            y += SETTING_ROW_H;
            let line = "From your ChartsWatcher account page. Stays on this PC.";
            let line = truncate(ui, line, theme::f_text(11.0), right - left);
            txt(&painter, left, y + GREY_H / 2.0, line, theme::f_text(11.0), p.faint);
            y += GREY_H;
            // Chart list: the id of the saved toplist that holds the prices.
            txt(&painter, left, y + 14.0, "Chart list", theme::f_text(11.5), p.muted);
            let list_rect = Rect::from_min_size(pos2(left + LABEL_W, y + 3.0), vec2(right - (left + LABEL_W), 24.0));
            painter.rect_filled(list_rect, corner(R_MD), p.surface_2);
            self.register_passive("chart-field", list_rect);
            let list_edit = Rect::from_min_size(
                pos2(list_rect.left() + 8.0, list_rect.top()),
                vec2(list_rect.width() - 16.0, 24.0),
            );
            let _ = text_field(ui, list_edit, &mut self.cw_config, "Toplist config id", false, p);
            y += SETTING_ROW_H;
            let line = "The id of the saved chart list with the prices.";
            let line = truncate(ui, line, theme::f_text(11.0), right - left);
            txt(&painter, left, y + GREY_H / 2.0, line, theme::f_text(11.0), p.faint);
            y += GREY_H;
            let test_rect = Rect::from_min_size(pos2(right - 124.0, y + 2.0), vec2(58.0, 22.0));
            let save_rect = Rect::from_min_size(pos2(right - 60.0, y + 2.0), vec2(60.0, 22.0));
            if let Some(line) = self.cw_test.clone() {
                let colour = if self.cw_err.is_some() { p.danger } else { p.faint };
                let line = truncate(ui, &line, theme::f_mono(9.5), right - 140.0 - left);
                txt(&painter, left, y + 13.0, line, theme::f_mono(9.5), colour);
            }
            let tested = small_button(ui, &painter, test_rect, "Test", p);
            self.track("test", test_rect, tested, ctx);
            if tested {
                self.test_connection();
            }
            let saved = small_button(ui, &painter, save_rect, "Save", p);
            self.track("save", save_rect, saved, ctx);
            if saved {
                self.save_data();
            }
            y += BUTTON_H;
            let line = self.cw_note.clone().or_else(|| {
                self.cw_fallback
                    .clone()
                    .map(|reason| format!("Yahoo fallback: {reason}"))
            });
            if let Some(text) = line {
                let line = truncate(ui, &text, theme::f_mono(9.5), right - left);
                txt(&painter, left, y + GREY_H / 2.0, line, theme::f_mono(9.5), p.danger);
                y += GREY_H;
            }
        }
        if let Some(pick) = source_pick {
            self.set_source(if pick == 0 {
                Source::Yahoo
            } else {
                Source::ChartsWatcher
            });
        }
        if let Some(poll) = poll_change {
            self.set_poll(poll);
        }
        if let Some(pick) = theme_pick {
            self.set_theme(pick == 0);
        }
        // Footer: polling status, then the stream status, each with a dot.
        painter.rect_filled(
            Rect::from_min_size(pos2(left, y + 1.0), vec2(right - left, 1.0)),
            0.0,
            p.line,
        );
        let footer_y = y + 16.0;
        let (dot, text) = match (&self.status, self.last_ok_at) {
            (Some(reason), _) => (p.danger, format!("Fetch failed: {reason}")),
            (None, Some(_)) => (
                p.success,
                format!("Updated {}", fmt_local(self.last_ok_unix.unwrap_or(0))),
            ),
            (None, None) => (p.faint, "Waiting for the first quote".to_string()),
        };
        painter.circle_filled(pos2(left + 3.0, footer_y), 3.0, dot);
        let clipped = truncate(ui, &text, theme::f_mono(10.5), right - left - 14.0);
        txt(&painter, left + 12.0, footer_y, clipped, theme::f_mono(10.5), p.muted);
        let (stream_dot, stream_text) = self.stream_line();
        let stream_y = footer_y + 18.0;
        painter.circle_filled(pos2(left + 3.0, stream_y), 3.0, stream_dot);
        let stream_clipped = truncate(ui, &stream_text, theme::f_mono(10.5), right - left - 14.0);
        txt(
            &painter,
            left + 12.0,
            stream_y,
            stream_clipped,
            theme::f_mono(10.5),
            p.muted,
        );
        let status_y = stream_y + 18.0;
        let status_text = self.status_line();
        let status_clipped = truncate(ui, &status_text, theme::f_mono(10.5), right - left - 14.0);
        txt(
            &painter,
            left + 12.0,
            status_y,
            status_clipped,
            theme::f_mono(10.5),
            p.muted,
        );
        // A paste that no field claimed still has a home: the token field when
        // it is the field in use, otherwise the search field.
        if let Some(text) = self.paste_pending.take() {
            if self.paste_target == crate::app::PasteTarget::Token && self.cfg.source == Source::ChartsWatcher {
                self.put_key(&text);
            } else {
                self.paste_search(&text);
            }
        }
    }
}

fn txt(painter: &egui::Painter, x: f32, y: f32, text: impl ToString, font: FontId, color: Color32) {
    painter.text(pos2(x, y), Align2::LEFT_CENTER, text, font, color);
}

fn txt_r(painter: &egui::Painter, x: f32, y: f32, text: impl ToString, font: FontId, color: Color32) {
    painter.text(pos2(x, y), Align2::RIGHT_CENTER, text, font, color);
}

/// One single-line field. Its inner rect is centred on whole pixels, so the
/// hint and the value share one line, at one 14 px size.
fn text_field(ui: &mut Ui, rect: Rect, value: &mut String, hint: &str, password: bool, p: Palette) -> Response {
    let centre = rect.center();
    let size = vec2(rect.width().max(1.0), 18.0);
    let inner = Rect::from_min_size(pos2(centre.x - size.x / 2.0, centre.y - size.y / 2.0), size);
    ui.put(
        inner,
        egui::TextEdit::singleline(value)
            .frame(egui::Frame::NONE)
            .font(theme::f_mono(FIELD_TEXT))
            .text_color(p.text)
            .password(password)
            .hint_text(egui::RichText::new(hint).font(theme::f_mono(FIELD_TEXT)).color(p.faint))
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    )
}

pub fn truncate(ui: &Ui, text: &str, font: FontId, max_w: f32) -> String {
    if App::text_width(ui, text, font.clone()) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        probe.push('…');
        if App::text_width(ui, &probe, font.clone()) > max_w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn shadow(painter: &egui::Painter, rect: Rect, p: Palette, theme: crate::config::Theme) {
    let base: u8 = match theme {
        crate::config::Theme::Dark => 120,
        crate::config::Theme::Light => 34,
    };
    for i in 0..6 {
        let spread = 2.0 + i as f32 * 5.0;
        let alpha = base.saturating_sub(i as u8 * 18) as f32 / 255.0;
        let color = Color32::from_rgba_unmultiplied(0, 0, 0, (alpha * 255.0) as u8);
        painter.rect_filled(
            rect.expand(spread).translate(vec2(0.0, 8.0 + i as f32 * 4.0)),
            corner(R_LG + spread),
            color,
        );
    }
    let _ = p;
}

// ---------------------------------------------------------------- icons ----

fn paint_drag_handle(painter: &egui::Painter, center: Pos2, color: Color32) {
    for row in 0..3 {
        for col in 0..2 {
            painter.circle_filled(
                pos2(center.x - 1.5 + col as f32 * 3.0, center.y - 3.0 + row as f32 * 3.0),
                0.9,
                color,
            );
        }
    }
}

fn paint_menu(painter: &egui::Painter, center: Pos2, color: Color32) {
    for i in 0..3 {
        let y = center.y - 3.5 + i as f32 * 3.5;
        painter.line_segment([pos2(center.x - 5.5, y), pos2(center.x + 5.5, y)], stroke(1.4, color));
    }
}

fn paint_refresh(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, angle: f32) {
    let start = -std::f32::consts::FRAC_PI_2 + angle;
    let sweep = std::f32::consts::TAU * 0.78;
    let steps = 18;
    let mut previous = pos2(center.x + radius * start.cos(), center.y + radius * start.sin());
    for i in 1..=steps {
        let a = start + sweep * (i as f32 / steps as f32);
        let point = pos2(center.x + radius * a.cos(), center.y + radius * a.sin());
        painter.line_segment([previous, point], stroke(1.3, color));
        previous = point;
    }
    let end = start + sweep;
    let tip = pos2(center.x + radius * end.cos(), center.y + radius * end.sin());
    let tangent = vec2(-end.sin(), end.cos());
    let inward = vec2(end.cos(), end.sin());
    painter.line_segment([tip, tip - tangent * 3.4 + inward * 1.2], stroke(1.3, color));
    painter.line_segment([tip, tip - tangent * 3.4 - inward * 1.2], stroke(1.3, color));
}

fn paint_close(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = 3.6;
    painter.line_segment(
        [pos2(center.x - s, center.y - s), pos2(center.x + s, center.y + s)],
        stroke(1.3, color),
    );
    painter.line_segment(
        [pos2(center.x + s, center.y - s), pos2(center.x - s, center.y + s)],
        stroke(1.3, color),
    );
}

fn paint_theme(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, bg: Color32) {
    // A half disc, cut by the bar's own background: light on one side, dark on the other.
    painter.circle_filled(center, radius, color);
    let cut = Rect::from_min_size(
        pos2(center.x, center.y - radius - 1.0),
        vec2(radius + 1.0, radius * 2.0 + 2.0),
    );
    painter.rect_filled(cut, 0.0, bg);
    painter.circle_stroke(center, radius, stroke(1.1, color));
}

fn paint_check(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.line_segment(
        [pos2(center.x - 3.5, center.y), pos2(center.x - 0.5, center.y + 3.0)],
        stroke(1.4, color),
    );
    painter.line_segment(
        [
            pos2(center.x - 0.5, center.y + 3.0),
            pos2(center.x + 4.0, center.y - 3.5),
        ],
        stroke(1.4, color),
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Up,
    Down,
    Close,
    Check,
}

/// A 22 px icon button. Returns `None` when the button is disabled.
fn icon_button(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    p: Palette,
    enabled: bool,
    icon: Icon,
) -> Option<bool> {
    if !enabled {
        paint_icon(painter, rect.center(), p.faint.gamma_multiply(0.5), icon);
        return None;
    }
    let resp: Response = ui.interact(
        rect,
        ui.scope_id().with(("icon", rect.min.x as i32, rect.min.y as i32)),
        Sense::click(),
    );
    if resp.hovered() {
        painter.rect_filled(rect, corner(R_SM), p.surface_3);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = if icon == Icon::Close && resp.hovered() {
        p.danger
    } else {
        p.muted
    };
    paint_icon(painter, rect.center(), color, icon);
    Some(resp.clicked())
}

fn paint_icon(painter: &egui::Painter, center: Pos2, color: Color32, icon: Icon) {
    match icon {
        Icon::Up | Icon::Down => {
            let dir = if icon == Icon::Up { -1.0 } else { 1.0 };
            painter.line_segment(
                [
                    pos2(center.x - 3.5, center.y + dir * 1.8),
                    pos2(center.x, center.y - dir * 1.8),
                ],
                stroke(1.4, color),
            );
            painter.line_segment(
                [
                    pos2(center.x, center.y - dir * 1.8),
                    pos2(center.x + 3.5, center.y + dir * 1.8),
                ],
                stroke(1.4, color),
            );
        }
        Icon::Close => paint_close(painter, center, color),
        Icon::Check => paint_check(painter, center, color),
    }
}

fn paint_toggle(painter: &egui::Painter, rect: Rect, on: bool, p: Palette, hovered: bool) {
    let track = if on {
        p.text
    } else if hovered {
        p.line_strong
    } else {
        p.line_strong
    };
    painter.rect_filled(rect, corner(9.0), track);
    let knob_x = if on { rect.right() - 9.0 } else { rect.left() + 9.0 };
    painter.circle_filled(pos2(knob_x, rect.center().y), 6.0, p.bg);
}

/// A small text button in the panel's own style. Returns true when clicked.
fn small_button(ui: &mut Ui, painter: &egui::Painter, rect: Rect, label: &str, p: Palette) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("small", label)), Sense::click());
    painter.rect_filled(rect, corner(R_MD), p.surface_2);
    painter.rect_stroke(rect, corner(R_MD), stroke(1.0, p.line_strong), StrokeKind::Inside);
    if resp.hovered() {
        painter.rect_filled(rect, corner(R_MD), p.surface_3);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, label, theme::f_text(11.0), p.text);
    resp.clicked()
}

/// A small segmented control. Returns the picked index.
fn segmented(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    labels: &[&str],
    selected: Option<usize>,
    p: Palette,
) -> Option<usize> {
    painter.rect_filled(rect, corner(R_MD), p.surface_2);
    painter.rect_stroke(rect, corner(R_MD), stroke(1.0, p.line), StrokeKind::Inside);
    let n = labels.len().max(1);
    let width = rect.width() / n as f32;
    let mut picked = None;
    for (i, label) in labels.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(rect.left() + width * i as f32, rect.top()),
            vec2(width, rect.height()),
        );
        let resp = ui.interact(
            cell,
            ui.scope_id().with(("seg", rect.min.x as i32, rect.min.y as i32, i)),
            Sense::click(),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if selected == Some(i) {
            painter.rect_filled(cell.shrink(2.0), corner(R_SM + 2.0), p.surface_3);
            painter.rect_stroke(
                cell.shrink(2.0),
                corner(R_SM + 2.0),
                stroke(1.0, p.line_strong),
                StrokeKind::Inside,
            );
        }
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            *label,
            theme::f_mono(10.0),
            if selected == Some(i) { p.text } else { p.muted },
        );
        if resp.clicked() {
            picked = Some(i);
        }
    }
    picked
}
