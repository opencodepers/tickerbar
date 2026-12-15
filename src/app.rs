//! Application state: config, quotes, fetches, window geometry.

use crate::binance;
use crate::config::{Config, Source, WidthMode};
use crate::cw;
use crate::cwlive;
use crate::model::Quote;
use crate::proto::Pricing;
use crate::stream::{Stream, StreamEvent, StreamState};
use crate::theme::{self, Palette};
use crate::tray::{self, Tray};
use crate::worker::{Feed, FeedCfg, Fetcher, QuoteResult};
use crate::yahoo::Hit as YahooHit;
use eframe::egui::{self, Context, Vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Height of the bar strip, in points.
pub const BAR_H: f32 = 30.0;
pub const PANEL_W: f32 = 420.0;
pub const PANEL_X: f32 = 8.0;
pub const PANEL_GAP: f32 = 6.0;
pub const DETAIL_W: f32 = 328.0;

pub struct Pulse {
    pub start: f64,
    pub up: bool,
    pub alert: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    PassThrough,
    Interactive,
}

fn direction_label(d: crate::config::AlertDirection) -> &'static str {
    match d {
        crate::config::AlertDirection::Above => "above",
        crate::config::AlertDirection::Below => "below",
    }
}

/// Snap a value toward an edge if it is within `threshold` of it.
pub fn snap_edge(value: f32, origin: f32, size: f32, window: f32, threshold: f32) -> f32 {
    if (value - origin).abs() <= threshold {
        origin
    } else if (value + window - (origin + size)).abs() <= threshold {
        origin + size - window
    } else {
        value
    }
}

/// Snap a position to the monitor edges when within `threshold`.
pub fn snap(pos: (f32, f32), monitor: (f32, f32), window: (f32, f32), threshold: f32) -> (f32, f32) {
    snap_position(pos, monitor, window, threshold)
}

pub fn snap_to_edges(pos: (f32, f32), monitor: (f32, f32), window: (f32, f32), threshold: f32) -> (f32, f32) {
    snap_position(pos, monitor, window, threshold)
}

/// Backoff steps (seconds) for a dropped or rate-limited source.
pub const BACKOFF: [u64; 5] = [1, 2, 4, 8, 15];
pub const BACKOFF_STEPS: [u64; 5] = [1, 2, 4, 8, 15];

/// Items in the right-click menu of a symbol block.
pub const CONTEXT_MENU_ITEMS: &[&str] = &[
    "Open details",
    "Add alert",
    "Copy symbol",
    "Copy price",
    "Move left",
    "Move right",
    "Remove",
];

/// Symbols fetched for the top movers.
pub const MOVER_SYMBOLS: &[&str] = &[
    "AAPL", "MSFT", "NVDA", "AMZN", "GOOGL", "META", "TSLA", "BRK-B", "UNH", "JNJ", "V", "XOM", "JPM", "PG", "MA",
    "HD", "CVX", "MRK", "ABBV", "PEP", "KO", "AVGO", "COST", "WMT", "BAC", "NFLX", "ADBE", "CRM", "AMD", "INTC",
];

pub const MOVER_CRYPTO: &[&str] = &[
    "BTC-USD", "ETH-USD", "SOL-USD", "BNB-USD", "XRP-USD", "ADA-USD", "DOGE-USD", "AVAX-USD", "DOT-USD", "LINK-USD",
];
pub const FIELDS: &[&str] = &[
    "symbol",
    "price",
    "change",
    "change_pct",
    "day_high",
    "day_low",
    "open",
    "previous_close",
    "volume",
    "market_cap",
    "bid",
    "ask",
    "currency",
];

/// Fixed display width of one field, so a block stays the same size when a
/// value changes (e.g. 9.99 to 10.01).
pub fn field_width(field: &str) -> f32 {
    match normalise_field(field).as_str() {
        "symbol" => 52.0,
        "price" => 62.0,
        "change" => 52.0,
        "change_pct" => 58.0,
        "day_high" | "day_low" | "open" | "previous_close" => 62.0,
        "volume" => 52.0,
        "market_cap" => 62.0,
        "bid" | "ask" => 62.0,
        "currency" => 36.0,
        _ => 48.0,
    }
}

pub fn normalise_field(field: &str) -> String {
    field
        .trim()
        .to_lowercase()
        .replace(' ', "_")
        .replace("per_cent", "pct")
        .replace("change_percent", "change_pct")
        .replace("last_price", "price")
        .replace("day high", "day_high")
        .replace("day low", "day_low")
        .replace("previous close", "previous_close")
        .replace("market cap", "market_cap")
}

/// Read one field from an entry. A source that lacks it reads "--".
pub fn field_text(entry: &Entry, field: &str) -> String {
    let f = normalise_field(field);
    match (f.as_str(), &entry.quote) {
        ("symbol", _) => entry.symbol.clone(),
        (_, None) => "--".to_string(),
        ("price", Some(q)) => q.price_str(),
        ("change", Some(q)) => q.change_str(),
        ("change_pct", Some(q)) => q.pct_str(),
        ("day_high", Some(q)) => q
            .day_high
            .map(|v| crate::model::fmt_price(v, q.decimals))
            .unwrap_or_else(|| "--".to_string()),
        ("day_low", Some(q)) => q
            .day_low
            .map(|v| crate::model::fmt_price(v, q.decimals))
            .unwrap_or_else(|| "--".to_string()),
        ("open", Some(q)) => q
            .open
            .map(|v| crate::model::fmt_price(v, q.decimals))
            .unwrap_or_else(|| "--".to_string()),
        ("previous_close", Some(q)) => crate::model::fmt_price(q.previous_close, q.decimals),
        ("volume", Some(q)) => q
            .volume
            .map(crate::model::fmt_volume)
            .unwrap_or_else(|| "--".to_string()),
        ("currency", Some(q)) => {
            if q.currency.is_empty() {
                "--".to_string()
            } else {
                q.currency.clone()
            }
        }
        ("market_cap" | "bid" | "ask", _) => "--".to_string(),
        _ => "--".to_string(),
    }
}

pub fn snap_position(pos: (f32, f32), monitor: (f32, f32), window: (f32, f32), threshold: f32) -> (f32, f32) {
    (
        snap_edge(pos.0, 0.0, monitor.0, window.0, threshold),
        snap_edge(pos.1, 0.0, monitor.1, window.1, threshold),
    )
}

/// One interactive area of the panel, kept so a click can be traced to it.
#[derive(Clone, Debug)]
pub struct Control {
    pub name: String,
    pub rect: egui::Rect,
    /// False for text fields: they take focus, and a click is not a command.
    pub clickable: bool,
}

#[derive(Clone)]
pub struct Entry {
    pub symbol: String,
    pub name: String,
    pub quote: Option<Quote>,
    pub error: Option<String>,
    pub last_ok: Option<Instant>,
    pub last_ok_unix: Option<i64>,
    /// The feed that gave the price on this row.
    pub feed: Option<Feed>,
}

/// Where a paste goes when no field claims it in the frame it arrives.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PasteTarget {
    Search,
    Token,
}

/// The clipboard, behind a trait so a test can hand in a stub.
pub trait Clipboard {
    fn read(&self) -> Option<String>;
}

/// The system clipboard. It is read only when the user asks for a paste.
pub struct SystemClipboard;

impl Clipboard for SystemClipboard {
    fn read(&self) -> Option<String> {
        system_clipboard_read()
    }
}

#[cfg(windows)]
fn system_clipboard_read() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

#[cfg(not(windows))]
fn system_clipboard_read() -> Option<String> {
    None
}

pub struct App {
    pub cfg: Config,
    pub entries: Vec<Entry>,
    pub palette: Palette,
    pub now: f64,
    pub now_unix: i64,
    pub panel_open: bool,
    pub panel_opened_at: f64,
    pub hover: Option<usize>,
    pub confirm_remove: Option<(usize, f64)>,
    pub add_text: String,
    pub focus_add: bool,
    pub alert_price: String,
    pub alert_dir_above: bool,
    pub notifications: Vec<String>,
    pub toasts: Vec<String>,
    pub search_hits: Vec<YahooHit>,
    pub search_err: Option<String>,
    /// The text the current rows belong to.
    pub search_query: String,
    /// Rows from the bundled list, kept so a Yahoo answer can be merged in.
    pub local_hits: Vec<YahooHit>,
    pub search_seq: u64,
    pub search_due: Option<f64>,
    /// Row that Enter takes.
    pub search_picked: usize,
    /// The text Yahoo is answering, and when it was asked. Cleared by the
    /// answer, by a new text or by the 8 s abandon rule.
    pub yahoo_for: Option<String>,
    pub yahoo_sent_at: f64,
    /// Tests turn this off: the built-in list needs no network.
    pub net_search: bool,
    /// Where a paste goes. A stub replaces it in tests.
    pub clipboard: Box<dyn Clipboard>,
    /// The text of a paste event taken this frame, before a field claims it.
    pub paste_pending: Option<String>,
    /// The field that had focus last: the fallback for an unclaimed paste.
    pub paste_target: PasteTarget,
    /// ChartsWatcher fields as the panel edits them, before Save.
    pub cw_user: String,
    pub cw_key: String,
    pub cw_config: String,
    pub cw_show_key: bool,
    /// Set when the last auth check failed, so the line reads as an error.
    pub cw_err: Option<String>,
    pub cw_listing: bool,
    /// The last Test connection line, or a plain error.
    pub cw_test: Option<String>,
    /// Why the ChartsWatcher feed fell back to Yahoo, when it did.
    pub cw_fallback: Option<String>,
    /// The live ChartsWatcher socket, when the source, id, key and list are set.
    pub cw_socket: Option<cwlive::Ticker>,
    /// What the socket is doing: Live, Polling, Connecting or Off.
    pub cw_live: cwlive::State,
    /// The column ids the socket's `column_desc` named.
    pub cw_columns: cwlive::Columns,
    /// The last socket line, already redacted.
    pub cw_note: Option<String>,
    /// The one Binance socket, for every coin in the bar.
    pub binance_socket: Option<binance::Socket>,
    /// What the coin socket is doing.
    pub binance_live: binance::State,
    /// The pairs the socket was built for, so a symbol change restarts it.
    binance_pairs: Vec<String>,
    cw_seq: u64,
    cw_pending: u64,
    /// Rects of the panel controls, filled while the panel is drawn.
    pub controls: Vec<Control>,
    /// The last control that answered a click, with the pointer position.
    pub last_click: Option<(String, egui::Pos2)>,
    /// `--debug-input`: show the click line at the bottom of the panel.
    pub debug_input: bool,
    pub dump_state: bool,
    pub dump_last: f64,
    pub debug_line: Option<String>,
    /// Recent search and click events, oldest first.
    pub debug_log: Vec<String>,
    /// Width of the panel, so a narrow screen can be checked.
    pub panel_w: f32,
    pub pulse: HashMap<String, Pulse>,
    pub spin_start: Option<f64>,
    pub last_attempt: Option<f64>,
    pub last_ok_at: Option<f64>,
    pub last_ok_unix: Option<i64>,
    pub status: Option<String>,
    pub fetching: bool,
    pub need_fetch: bool,
    pub bar_width: f32,
    /// One row, or two when the Full strip wraps.
    pub bar_rows: usize,
    /// Scroll state for the top (watchlist) bar.
    pub watch_strip: crate::strip::StripState,
    /// Scroll state for the gainers bar.
    /// Screen rects of the stock blocks, filled while the bar is drawn.
    pub block_rects: Vec<egui::Rect>,
    pub requested_size: Vec2,
    pub headless: bool,
    pub render_panel: bool,
    pub persist: bool,
    /// The block a click picked. It is only a highlight: no popup opens.
    pub selected: Option<usize>,
    pub context_menu: Option<usize>,
    pub context_menu_rect: Option<egui::Rect>,
    pub gainers_open: bool,
    pub gainers_tab: usize,
    pub top_movers: Vec<crate::model::Mover>,
    pub top_crypto: Vec<crate::model::Mover>,
    /// Where the stock gainers list and its quotes came from.
    pub gainers_source: String,
    pub crypto_age: Option<std::time::Instant>,
    pub crypto_last_fetch: f64,
    pub movers_age: Option<std::time::Instant>,
    pub movers_updated: Option<chrono::DateTime<chrono::Local>>,
    pub movers_backoff: f64,
    pub movers_last_fetch: f64,
    #[cfg(windows)]
    pub hwnd: Option<usize>,
    pub movers_rx:
        Option<std::sync::mpsc::Receiver<Result<(Vec<crate::model::Mover>, Vec<crate::model::Mover>, String), String>>>,
    pub snapped_pending: Option<(f32, f32)>,
    /// The block whose detail card is open.
    pub detail: Option<usize>,
    pub detail_rects: Vec<egui::Rect>,
    /// Rects recorded while drawing, for the hit test.
    pub bar_rect: egui::Rect,
    pub bar2_rect: Option<egui::Rect>,
    pub panel_rect: Option<egui::Rect>,
    pub clock_rect: egui::Rect,
    pub refresh_rect: egui::Rect,
    pub detail_rect: Option<egui::Rect>,
    pub dropdown_rect: Option<egui::Rect>,
    pub clip_rects_prev: Vec<(i32, i32, i32, i32)>,
    pub check_clip: bool,
    pub clip_printed: bool,
    /// Live socket state and how many ticks it has delivered.
    pub stream_state: StreamState,
    pub stream_ticks: u64,
    pub stream_last: Option<(String, i64)>,
    pub stream: Option<Stream>,
    /// Set while Yahoo has asked us to slow down (HTTP 429).
    pub rate_limit_until: Option<f64>,
    pub rate_backoff: f64,
    /// False until the bar has been put on the right monitor for this start.
    placed: bool,
    /// True while the tray keeps the bar hidden.
    pub hidden: bool,
    pub pin_on_top: bool,
    pub hidden_since: Option<f64>,
    pub sockets_stopped: bool,
    pub cw_rate_state: Option<(String, f64)>,
    pub frames_drawn: u64,
    pub frame_requested: bool,
    tray: Option<Tray>,
    fetch_seq: u64,
    fetch_pending: u64,
    fetcher: Fetcher,
    save_position: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        let mut app = Self::with_config(Config::load());
        app.persist = true;
        app.pin_on_top = app.cfg.pin_on_top;
        app.ensure_stream();
        // The notification-area icon: same picture as the window icon. A tray
        // that cannot be made leaves the bar running without one.
        if let Some((width, height, rgba)) = crate::icon::load() {
            app.tray = Tray::new(&rgba, width, height, app.pin_on_top);
        }
        app
    }

    /// True when the bar owns a notification-area icon.
    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    /// Run the menu action the user picked.
    fn handle_tray(&mut self, ctx: &Context) {
        let actions = self.tray.as_mut().map(Tray::poll).unwrap_or_default();
        for action in actions {
            match action {
                tray::Action::ToggleShow => self.toggle_hidden(ctx),
                tray::Action::TogglePin => self.toggle_pin(ctx),
                tray::Action::Quit => {
                    self.save();
                    if let Some(tray) = self.tray.take() {
                        tray.remove();
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    /// Put the bar back on the monitor it was left on, once that monitor is
    /// known. The window is created at the last position; this moves it only
    /// when the saved spot for this screen is different.
    fn place_once(&mut self, ctx: &Context) {
        if self.placed || self.headless {
            return;
        }
        let Some(size) = ctx.input(|i| i.viewport().monitor_size) else {
            return;
        };
        let scale = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
        let key = crate::config::monitor_key((size.x, size.y), scale);
        let want = self.cfg.restore_position(&key, (size.x, size.y));
        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
            let now = (rect.min.x.round(), rect.min.y.round());
            if (now.0 - want.0).abs() > 2.0 || (now.1 - want.1).abs() > 2.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(want.0, want.1)));
            }
        }
        self.apply_pin(ctx);
        self.placed = true;
    }

    pub fn with_config(mut cfg: Config) -> Self {
        let entries = cfg
            .stocks
            .iter()
            .map(|s| Entry {
                symbol: s.symbol.clone(),
                name: s.name.clone(),
                quote: None,
                error: None,
                last_ok: None,
                last_ok_unix: None,
                feed: None,
            })
            .collect();
        let palette = Palette::of(cfg.theme);
        let cw_user = cfg.cw_user.clone();
        let cw_key = cfg.cw_key.clone();
        let cw_config = cfg.cw_config.clone();
        let pin_on_top = cfg.pin_on_top;
        let gainers_open = cfg.gainers_open;
        let gainers_tab = if cfg.gainers_crypto { 1 } else { 0 };
        if cfg.fields.is_empty() {
            cfg.fields = crate::config::default_fields();
        }
        if !cfg.fields.iter().any(|f| f == "symbol") {
            cfg.fields.insert(0, "symbol".to_string());
        }
        if !cfg.fields.iter().any(|f| f == "price") {
            cfg.fields.insert(1.min(cfg.fields.len()), "price".to_string());
        }
        Self {
            cfg,
            entries,
            palette,
            now: 0.0,
            now_unix: 0,
            panel_open: false,
            panel_opened_at: 0.0,
            hover: None,
            confirm_remove: None,
            add_text: String::new(),
            focus_add: false,
            alert_price: String::new(),
            alert_dir_above: true,
            notifications: Vec::new(),
            toasts: Vec::new(),
            search_hits: Vec::new(),
            search_err: None,
            search_query: String::new(),
            local_hits: Vec::new(),
            search_seq: 0,
            search_due: None,
            search_picked: 0,
            yahoo_for: None,
            yahoo_sent_at: 0.0,
            net_search: true,
            clipboard: Box::new(SystemClipboard),
            paste_pending: None,
            paste_target: PasteTarget::Search,
            cw_user,
            cw_key,
            cw_config,
            cw_show_key: false,
            cw_err: None,
            cw_listing: false,
            cw_test: None,
            cw_fallback: None,
            cw_socket: None,
            cw_live: cwlive::State::Off,
            cw_columns: cwlive::Columns::default(),
            cw_note: None,
            binance_socket: None,
            binance_live: binance::State::Off,
            binance_pairs: Vec::new(),
            cw_seq: 0,
            cw_pending: 0,
            panel_w: PANEL_W,
            controls: Vec::new(),
            last_click: None,
            debug_input: false,
            dump_state: false,
            dump_last: 0.0,
            debug_line: None,
            debug_log: Vec::new(),
            pulse: HashMap::new(),
            spin_start: None,
            last_attempt: None,
            last_ok_at: None,
            last_ok_unix: None,
            status: None,
            fetching: false,
            need_fetch: true,
            bar_width: 640.0,
            bar_rows: 1,
            watch_strip: crate::strip::StripState::default(),
            block_rects: Vec::new(),
            requested_size: Vec2::new(0.0, BAR_H),
            headless: false,
            render_panel: false,
            persist: false,
            selected: None,
            context_menu: None,
            context_menu_rect: None,
            gainers_open,
            gainers_tab,
            top_movers: Vec::new(),
            top_crypto: Vec::new(),
            gainers_source: "Yahoo list, Yahoo quotes".to_string(),
            crypto_age: None,
            crypto_last_fetch: 0.0,
            movers_age: None,
            movers_updated: None,
            movers_backoff: 0.0,
            movers_last_fetch: 0.0,
            #[cfg(windows)]
            hwnd: None,
            movers_rx: None,
            snapped_pending: None,
            detail: None,
            detail_rects: Vec::new(),
            bar_rect: egui::Rect::NOTHING,
            bar2_rect: None,
            panel_rect: None,
            clock_rect: egui::Rect::NOTHING,
            refresh_rect: egui::Rect::NOTHING,
            detail_rect: None,
            dropdown_rect: None,
            clip_rects_prev: Vec::new(),
            check_clip: false,
            clip_printed: false,
            stream_state: StreamState::Off {
                reason: "not started".to_string(),
            },
            stream_ticks: 0,
            stream_last: None,
            stream: None,
            rate_limit_until: None,
            rate_backoff: 0.0,
            placed: false,
            hidden: false,
            pin_on_top,
            hidden_since: None,
            sockets_stopped: false,
            cw_rate_state: None,
            frames_drawn: 0,
            frame_requested: false,
            tray: None,
            fetch_seq: 0,
            fetch_pending: 0,
            fetcher: Fetcher::spawn(),
            save_position: false,
        }
    }

    /// Start the live socket once, with the current symbols.
    pub fn ensure_stream(&mut self) {
        if self.stream.is_some() || self.headless || self.entries.is_empty() {
            return;
        }
        self.stream = Some(Stream::spawn(self.symbols()));
    }

    fn resubscribe(&self) {
        if let Some(stream) = &self.stream {
            stream.subscribe(&self.symbols());
        }
    }

    /// Start the ChartsWatcher socket when everything it needs is saved. There
    /// is only ever one: the old one is dropped before a new one connects.
    pub fn ensure_cw_socket(&mut self) {
        let ready = self.cfg.source == Source::ChartsWatcher
            && !self.cfg.cw_user.trim().is_empty()
            && !self.cfg.cw_key.trim().is_empty()
            && !self.cfg.cw_config.trim().is_empty();
        if !ready || self.headless || !self.persist {
            if self.cw_socket.take().is_some() {
                self.cw_live = cwlive::State::Off;
            }
            return;
        }
        if self.cw_socket.is_some() {
            return;
        }
        self.cw_live = cwlive::State::Connecting;
        self.cw_socket = Some(cwlive::Ticker::connect(
            cwlive::HOST,
            &self.cfg.cw_user,
            &self.cfg.cw_key,
            &self.cfg.cw_config,
        ));
    }

    /// One Binance socket for every coin in the bar. A changed coin list
    /// drops the old socket first.
    pub fn ensure_binance_socket(&mut self) {
        let pairs = binance::pairs_for(&self.symbols());
        if pairs != self.binance_pairs {
            self.binance_socket = None;
            self.binance_live = binance::State::Off;
            self.binance_pairs = pairs.clone();
        }
        if self.headless || !self.persist || pairs.is_empty() || self.binance_socket.is_some() {
            return;
        }
        self.binance_live = binance::State::Connecting;
        self.binance_socket = Some(binance::Socket::connect(pairs));
    }

    /// Drain the coin socket. True when anything arrived.
    pub fn ingest_binance(&mut self, now: f64, now_unix: i64) -> bool {
        let mut events = Vec::new();
        if let Some(socket) = &self.binance_socket {
            while let Ok(event) = socket.events.try_recv() {
                events.push(event);
            }
        }
        let changed = !events.is_empty();
        for event in events {
            match event {
                binance::Event::State(state) => self.binance_live = state,
                binance::Event::Tick(tick) => self.apply_binance_tick(&tick, now, now_unix),
            }
        }
        changed
    }

    /// One miniTicker event into the bar: price, change and per cent.
    pub fn apply_binance_tick(&mut self, tick: &binance::StreamTick, now: f64, now_unix: i64) {
        let Some(symbol) = binance::coin(&tick.pair) else {
            return;
        };
        let tick = Pricing {
            symbol: symbol.to_string(),
            price: tick.price,
            time_ms: now_unix.saturating_mul(1000),
            currency: "USD".to_string(),
            exchange: "Binance".to_string(),
            hours_code: None,
            kind_code: None,
            change: Some(tick.change),
            change_pct: Some(tick.pct),
            day_high: None,
            day_low: None,
            volume: None,
            last_size: None,
            price_hint: None,
            short_name: None,
        };
        self.apply_tick(tick, now);
    }

    /// Open the detail card for a block, or close it on a second click.
    pub fn toggle_detail(&mut self, index: usize) {
        self.detail = if self.detail == Some(index) { None } else { Some(index) };
        if self.detail.is_some() {
            self.close_panel();
        }
    }

    /// Height of the detail card plus its gap under the bar.
    pub fn detail_height(&self) -> f32 {
        if let Some(idx) = self.detail {
            if let Some(entry) = self.entries.get(idx) {
                let has_after = entry.quote.as_ref().and_then(|q| q.after.as_ref()).is_some()
                    && entry.quote.as_ref().and_then(|q| q.after_str()).is_some();
                let alerts = self.alerts_for(&entry.symbol).len();
                let rows = 6 + if has_after { 1 } else { 0 } + alerts;
                return crate::ui::detail_height_for(rows);
            }
        }
        crate::ui::detail_height_for(6)
    }

    /// Drop the socket, so a saved change starts a fresh subscription.
    pub fn restart_cw_socket(&mut self) {
        self.cw_socket = None;
        self.cw_live = cwlive::State::Off;
        self.cw_columns = cwlive::Columns::default();
        self.cw_note = None;
        self.ensure_cw_socket();
    }

    /// Drain the socket: state, the column map, rows and errors. True when
    /// anything arrived, so the bar repaints at once.
    pub fn ingest_cw(&mut self, now: f64, now_unix: i64) -> bool {
        let mut events = Vec::new();
        if let Some(socket) = &self.cw_socket {
            while let Ok(event) = socket.events.try_recv() {
                events.push(event);
            }
        }
        let changed = !events.is_empty();
        for event in events {
            match event {
                cwlive::Event::State(state) => self.cw_live = state,
                cwlive::Event::Columns(columns) => {
                    self.cw_note = columns.missing();
                    self.cw_columns = columns;
                }
                cwlive::Event::Row(row) => self.apply_cw_row(&row, now, now_unix),
                cwlive::Event::Error { code, msg } => {
                    self.cw_note = Some(self.clean(&format!("socket error {code}: {msg}")));
                    self.cw_live = cwlive::State::Polling { reason: msg };
                }
            }
        }
        changed
    }

    /// One live row as a tick: price, change and per cent into the bar.
    pub fn apply_cw_row(&mut self, row: &cwlive::RowValues, now: f64, now_unix: i64) {
        let Some(price) = row.price.filter(|price| *price > 0.0) else {
            return;
        };
        let tick = Pricing {
            symbol: row.symbol.clone(),
            price,
            time_ms: now_unix.saturating_mul(1000),
            currency: String::new(),
            exchange: String::new(),
            hours_code: None,
            kind_code: None,
            change: row.change,
            change_pct: row.pct,
            day_high: None,
            day_low: None,
            volume: None,
            last_size: None,
            price_hint: None,
            short_name: None,
        };
        self.apply_tick(tick, now);
    }

    pub fn symbols(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.symbol.clone()).collect()
    }

    pub fn save(&self) {
        if self.persist {
            self.cfg.save();
        }
    }

    /// ChartsWatcher: 30 s while its socket is live, 10 s when it is not.
    /// Yahoo: the chosen poll while a market is open, 30 s when all are closed.
    pub fn effective_poll(&self) -> f64 {
        if self.cfg.source == Source::ChartsWatcher {
            return if self.cw_live.is_live() { 30.0 } else { 10.0 };
        }
        let any_live = self.entries.iter().any(|e| match &e.quote {
            Some(q) => q.market_state.is_live(),
            None => true,
        });
        if any_live {
            (self.cfg.poll_secs as f64).max(1.0)
        } else {
            30.0
        }
    }

    /// Older than 60 s, or never fetched.
    pub fn is_stale(&self, entry: &Entry) -> bool {
        self.price_age(entry) > 60.0
    }

    /// Seconds since this entry's price last arrived.
    pub fn price_age(&self, entry: &Entry) -> f64 {
        match entry.last_ok {
            Some(at) => at.elapsed().as_secs_f64(),
            None => f64::INFINITY,
        }
    }

    /// Fresh under 10 s, dimmed under 60 s, stale after that.
    pub fn freshness(&self, entry: &Entry) -> &'static str {
        let age = self.price_age(entry);
        if age < 10.0 {
            "fresh"
        } else if age < 60.0 {
            "dim"
        } else {
            "stale"
        }
    }

    /// Short status line for the panel: source, age of newest tick, stale count.
    pub fn status_line(&self) -> String {
        let source = match self.cfg.source {
            Source::Yahoo => "Yahoo",
            Source::ChartsWatcher => "ChartsWatcher",
        };
        let newest = self
            .entries
            .iter()
            .filter_map(|e| e.last_ok)
            .map(|t| t.elapsed().as_secs())
            .min()
            .map(|s| format!("{s}s ago"))
            .unwrap_or_else(|| "no tick".to_string());
        let stale = self.entries.iter().filter(|e| self.is_stale(e)).count();
        format!("{source} \u{00b7} newest {newest} \u{00b7} {stale} stale \u{00b7} gainers: {}", self.gainers_source)
    }

    pub fn toggle_panel(&mut self, now: f64) {
        self.panel_open = !self.panel_open;
        if self.panel_open {
            self.panel_opened_at = now;
            self.focus_add = true;
        } else {
            self.confirm_remove = None;
        }
    }

    pub fn close_panel(&mut self) {
        self.panel_open = false;
        self.confirm_remove = None;
        self.search_due = None;
    }

    pub fn apply_pin(&self, ctx: &Context) {
        let level = if self.pin_on_top {
            egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop)
        } else {
            egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal)
        };
        ctx.send_viewport_cmd(level);
    }

    pub fn hide(&mut self, ctx: &Context) {
        if self.hidden {
            return;
        }
        self.hidden = true;
        self.hidden_since = Some(self.now);
        self.sockets_stopped = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        if let Some(tray) = &mut self.tray {
            tray.set_show_label(true);
        }
        self.save();
    }

    pub fn show(&mut self, ctx: &Context) {
        if !self.hidden {
            return;
        }
        self.hidden = false;
        self.hidden_since = None;
        self.sockets_stopped = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.resume_sockets();
        if let Some(tray) = &mut self.tray {
            tray.set_show_label(false);
        }
    }

    pub fn hide_bar(&mut self, ctx: &Context) {
        self.hide(ctx);
    }

    pub fn show_bar(&mut self, ctx: &Context) {
        self.show(ctx);
    }

    pub fn toggle_hidden(&mut self, ctx: &Context) {
        if self.hidden {
            self.show(ctx);
        } else {
            self.hide(ctx);
        }
    }

    pub fn toggle_pin(&mut self, ctx: &Context) {
        self.pin_on_top = !self.pin_on_top;
        self.cfg.pin_on_top = self.pin_on_top;
        self.apply_pin(ctx);
        if let Some(tray) = &mut self.tray {
            tray.set_pin_checked(self.pin_on_top);
        }
        self.save();
    }

    pub fn resume_sockets(&mut self) {
        self.ensure_stream();
        if let Some(stream) = &self.stream {
            stream.subscribe(&self.symbols());
        }
        self.ensure_binance_socket();
        self.ensure_cw_socket();
    }

    pub fn apply_theme(&mut self) {
        self.palette = Palette::of(self.cfg.theme);
    }

    pub fn trigger_fetch(&mut self, now: f64) {
        if self.fetching {
            return;
        }
        self.fetch_seq += 1;
        let seq = self.fetch_seq;
        self.fetcher.request(seq, self.symbols(), self.feed_cfg());
        self.fetch_pending = seq;
        self.fetching = true;
        self.need_fetch = false;
        self.last_attempt = Some(now);
    }

    /// Fold one live tick into the matching row. The tick carries its own
    /// change, so a price that arrives before the first poll still has a
    /// previous close (price minus change) instead of a made-up one.
    pub fn apply_tick(&mut self, tick: Pricing, now: f64) {
        self.pulse.retain(|_, p| now - p.start < 0.6);
        let symbol = tick.symbol.clone();
        let (changed, up) = match self.entries.iter().find(|e| e.symbol == symbol) {
            Some(entry) => (
                entry.quote.as_ref().map(|q| (q.price - tick.price).abs() > 1e-9),
                entry.quote.as_ref().map(|q| q.price < tick.price),
            ),
            None => return,
        };
        if changed == Some(true) {
            self.pulse.insert(
                symbol.clone(),
                Pulse {
                    start: now,
                    up: up.unwrap_or(true),
                    alert: false,
                },
            );
        }
        let previous = tick.previous_close();
        let Some(entry) = self.entries.iter_mut().find(|e| e.symbol == symbol) else {
            return;
        };
        match &mut entry.quote {
            Some(quote) => {
                quote.price = tick.price;
                if let Some(previous) = previous {
                    quote.previous_close = previous;
                }
                if let Some(high) = tick.day_high {
                    quote.day_high = Some(high);
                }
                if let Some(low) = tick.day_low {
                    quote.day_low = Some(low);
                }
                if let Some(volume) = tick.volume {
                    quote.volume = Some(volume);
                }
                if !tick.currency.is_empty() {
                    quote.currency = tick.currency.clone();
                }
                if tick.time_secs() > quote.quote_time {
                    quote.quote_time = tick.time_secs();
                }
            }
            slot => {
                *slot = Some(Quote {
                    symbol: symbol.clone(),
                    name: if entry.name.is_empty() {
                        tick.short_name.clone().unwrap_or_else(|| tick.symbol.clone())
                    } else {
                        entry.name.clone()
                    },
                    exchange: tick.exchange.clone(),
                    currency: tick.currency.clone(),
                    price: tick.price,
                    previous_close: previous.unwrap_or(tick.price),
                    open: None,
                    day_low: tick.day_low,
                    day_high: tick.day_high,
                    volume: tick.volume,
                    market_state: crate::model::MarketState::Open,
                    quote_time: tick.time_secs(),
                    decimals: 2,
                    after: None,
                    candles: Vec::new(),
                });
            }
        }
        entry.error = None;
        entry.last_ok = Some(Instant::now());
        entry.last_ok_unix = Some(tick.time_secs());
        self.check_alerts(&symbol, tick.price, now);
        self.stream_ticks += 1;
        self.stream_last = Some((symbol, tick.time_secs()));
        self.last_ok_at = Some(now);
        self.last_ok_unix = Some(chrono::Local::now().timestamp());
    }

    /// Drain the socket's events: state changes and ticks.
    pub fn ingest_stream(&mut self, now: f64) {
        let mut events = Vec::new();
        if let Some(stream) = &self.stream {
            while let Ok(event) = stream.events.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                StreamEvent::State(state) => {
                    if state != self.stream_state {
                        self.stream_state = state;
                    }
                }
                StreamEvent::Tick(tick) => self.apply_tick(tick, now),
            }
        }
    }

    /// Take fetch and search results from the worker threads.
    pub fn ingest(&mut self, now: f64, now_unix: i64) {
        while let Ok(msg) = self.fetcher.results.try_recv() {
            if msg.seq == self.fetch_pending {
                let at = Instant::now();
                self.apply_results(msg.results, now, at);
            }
        }
        while let Ok(msg) = self.fetcher.checks_rx.try_recv() {
            if msg.seq == self.cw_pending {
                self.apply_check(msg.result);
            }
        }
        while let Ok(msg) = self.fetcher.searches_rx.try_recv() {
            let _ = now_unix;
            self.apply_search(msg.query, msg.result);
        }
    }

    /// Merge a fetch result. A failure keeps the last good price, marks it stale,
    /// and never writes a zero.
    pub fn apply_results(&mut self, results: Vec<QuoteResult>, now: f64, at: Instant) {
        self.fetching = false;
        self.last_attempt = Some(now);
        let mut first_error = None;
        let mut any_ok = false;
        let mut fallback = None;
        let mut checked: Vec<(String, f64)> = Vec::new();
        // Redact with both the saved and the typed token.
        let saved = self.cfg.cw_key.clone();
        let typed = self.cw_key.clone();
        for QuoteResult {
            symbol,
            result,
            feed,
            fallback: cw_error,
        } in results
        {
            let Some(entry) = self.entries.iter_mut().find(|e| e.symbol == symbol) else {
                continue;
            };
            if let Some(reason) = cw_error {
                fallback = Some(reason);
            }
            match result {
                Ok(quote) => {
                    any_ok = true;
                    let (changed, up) = match &entry.quote {
                        Some(old) => ((old.price - quote.price).abs() > 1e-9, old.price < quote.price),
                        None => (false, true),
                    };
                    if changed {
                        self.pulse.insert(
                            symbol.clone(),
                            Pulse {
                                start: now,
                                up,
                                alert: false,
                            },
                        );
                    }
                    if entry.name.is_empty() {
                        entry.name = quote.name.clone();
                    }
                    let price = quote.price;
                    entry.last_ok_unix = Some(quote.quote_time);
                    entry.quote = Some(quote);
                    checked.push((symbol.clone(), price));
                    entry.error = None;
                    entry.last_ok = Some(at);
                    entry.feed = Some(feed);
                }
                Err(err) => {
                    let err = cw::redact(&cw::redact(&err, &saved), &typed);
                    if first_error.is_none() {
                        first_error = Some(err.clone());
                    }
                    // Keep whatever price we last saw; it will render as stale.
                    entry.error = Some(err);
                    entry.feed = Some(feed);
                }
            }
        }
        for (symbol, price) in checked {
            self.check_alerts(&symbol, price, now);
        }
        self.cw_fallback = fallback.map(|reason| self.clean(&reason));
        if any_ok {
            self.last_ok_at = Some(now);
            self.last_ok_unix = Some(chrono::Local::now().timestamp());
            self.rate_backoff = 0.0;
            self.rate_limit_until = None;
        }
        if let Some(error) = &first_error
            && crate::yahoo::is_rate_limited(error)
        {
            self.rate_backoff = crate::yahoo::next_backoff(self.rate_backoff);
            self.rate_limit_until = Some(now + self.rate_backoff);
        }
        self.status = first_error;
        if self.status.is_none() {
            self.spin_start = Some(now);
        }
    }

    /// The wait before Yahoo is asked. The built-in list answers at once.
    pub const SEARCH_DEBOUNCE: f64 = 0.15;
    /// The longest the note may say "Searching".
    pub const SEARCH_WAIT: f64 = 2.0;
    /// After this, an unanswered Yahoo request is forgotten.
    pub const SEARCH_ABANDON: f64 = 4.0;
    /// The whole search must answer within this many seconds.
    pub const SEARCH_TIMEOUT: f64 = 4.0;

    /// Run the search for the current text. The built-in list is matched in
    /// this frame, so `tlsa` finds TSLA with no network at all. Yahoo is asked
    /// after a 150 ms debounce, as an extra source.
    pub fn update_search(&mut self, now: f64) {
        let text = self.add_text.trim().to_string();
        if text.is_empty() {
            // A blank box keeps the last searches on screen.
            self.search_err = None;
            self.search_due = None;
            self.search_picked = 0;
            self.yahoo_for = None;
            self.search_query.clear();
            return;
        }
        if text != self.search_query {
            self.search_query = text.clone();
            let mut local = crate::find::search(&text, crate::find::LIMIT);
            let added: Vec<(String, String)> = self
                .entries
                .iter()
                .map(|e| (e.symbol.clone(), e.name.clone()))
                .collect();
            for hit in crate::find::search_entries(&text, &added, crate::find::LIMIT) {
                if !local.iter().any(|existing| existing.symbol == hit.symbol) {
                    local.push(hit);
                }
            }
            local.truncate(crate::find::LIMIT);
            self.local_hits = local.clone();
            self.search_hits = local;
            self.search_picked = 0;
            self.search_err = None;
            self.search_due = Some(now + Self::SEARCH_DEBOUNCE);
            // The old request can no longer speak for this text.
            self.yahoo_for = None;
            self.log(format!(
                "type \u{201c}{text}\u{201d}: {} built-in rows",
                self.local_hits.len()
            ));
        }
        if let Some(due) = self.search_due
            && now >= due
        {
            self.search_due = None;
            if self.net_search {
                self.search_seq += 1;
                let seq = self.search_seq;
                self.yahoo_for = Some(text.clone());
                self.yahoo_sent_at = now;
                self.log(format!("search send #{seq} \u{201c}{text}\u{201d}"));
                self.fetcher.search(seq, text);
            }
        }
        if let Some(for_text) = &self.yahoo_for
            && (now - self.yahoo_sent_at > Self::SEARCH_ABANDON || *for_text != self.search_query)
        {
            self.log(format!("search abandoned for \u{201c}{for_text}\u{201d}"));
            self.yahoo_for = None;
        }
    }

    /// Take one Yahoo answer. It only adds rows for the text it was asked
    /// about; anything else is logged and dropped.
    pub fn apply_search(&mut self, query: String, result: Result<Vec<YahooHit>, String>) {
        self.log(format!("search recv for \u{201c}{query}\u{201d}"));
        if query != self.search_query {
            self.log(format!("search dropped \u{201c}{query}\u{201d}"));
            return;
        }
        self.yahoo_for = None;
        match result {
            Ok(extra) => {
                self.search_err = None;
                self.search_hits = merge(self.local_hits.clone(), extra);
                self.search_picked = 0;
                self.log(format!("search {query}: {} rows", self.search_hits.len()));
            }
            Err(err) => self.search_err = Some(err),
        }
    }

    /// Move the Enter marker, wrapping at both ends.
    pub fn pick(&mut self, delta: i32) {
        if self.search_hits.is_empty() {
            self.search_picked = 0;
            return;
        }
        let len = self.search_hits.len() as i32;
        self.search_picked = (self.search_picked as i32 + delta).rem_euclid(len) as usize;
    }

    /// Add the row the marker points at. Returns true when a row was added.
    pub fn add_picked(&mut self) -> bool {
        let Some(hit) = self.search_hits.get(self.search_picked).cloned() else {
            return false;
        };
        self.add_hit(&hit);
        true
    }

    /// Commit the search field: a highlighted row, or an exact symbol with no
    /// round trip to Yahoo. Returns true when something was added.
    pub fn enter(&mut self) -> bool {
        if !self.search_hits.is_empty() {
            return self.add_picked();
        }
        let text = self.add_text.trim().to_string();
        if App::looks_like_symbol(&text) {
            self.add_symbol(text, String::new());
            return true;
        }
        false
    }

    /// The paste event that arrived this frame. A field with focus must not read
    /// the clipboard on its own: that would paste on every frame.
    pub fn take_paste_event(&mut self) -> Option<String> {
        self.paste_pending.take().filter(|text| !text.is_empty())
    }

    /// Take the paste that arrived this frame, or read the clipboard. Only a
    /// Paste action calls this.
    pub fn take_paste(&mut self) -> Option<String> {
        self.take_paste_event()
            .or_else(|| self.clipboard.read().filter(|text| !text.is_empty()))
    }

    /// The `Paste` action beside the key: read the clipboard into the field.
    pub fn paste_key(&mut self) {
        if let Some(text) = self.take_paste() {
            self.put_key(&text);
        }
    }

    /// A key is one line, no spaces around it.
    pub fn put_key(&mut self, text: &str) {
        let clean: String = text
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .filter(|c| c.is_ascii_graphic())
            .collect();
        if clean.is_empty() {
            return;
        }
        self.cw_key = clean;
        self.cw_err = None;
        self.save();
    }

    /// Pasted into the search field: the text lands after what is typed.
    pub fn paste_search(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
        if clean.trim().is_empty() {
            return;
        }
        self.add_text.push_str(clean.trim());
        self.update_search(self.now);
    }

    /// The plain line under the field when there is nothing to click.
    pub fn search_note(&self) -> Option<String> {
        let typed = self.add_text.trim();
        if typed.is_empty() {
            return Some("Type a symbol or a name".to_string());
        }
        if !self.search_hits.is_empty() {
            return None;
        }
        if let Some(err) = &self.search_err {
            return Some(format!("Search failed: {err}"));
        }
        // "Searching" is allowed for the 2 s wait only, and only with no rows.
        let waiting = self.yahoo_for.as_deref() == Some(typed) && self.now - self.yahoo_sent_at <= Self::SEARCH_WAIT;
        if waiting {
            return Some("Searching".to_string());
        }
        Some(match crate::suggest::nearest_few(typed, 3).as_slice() {
            [] => format!("No match for \u{201c}{typed}\u{201d}"),
            few => format!("No match for \u{201c}{typed}\u{201d}, did you mean {}?", few.join(", ")),
        })
    }

    pub fn add_hit(&mut self, hit: &YahooHit) {
        self.add_symbol(hit.symbol.clone(), hit.name.clone());
    }

    /// Add a symbol typed by hand. The name stays empty until a fetch fills it.
    pub fn add_symbol(&mut self, symbol: String, name: String) {
        let symbol = symbol.trim().to_uppercase();
        if symbol.is_empty() || self.entries.iter().any(|e| e.symbol == symbol) {
            self.add_text.clear();
            self.search_hits.clear();
            return;
        }
        self.entries.push(Entry {
            symbol: symbol.clone(),
            name,
            quote: None,
            error: None,
            last_ok: None,
            last_ok_unix: None,
            feed: None,
        });
        self.cfg
            .stocks
            .push(crate::config::StockCfg::new(symbol, String::new()));
        self.add_text.clear();
        self.search_hits.clear();
        self.local_hits.clear();
        self.search_err = None;
        self.search_query.clear();
        self.yahoo_for = None;
        self.focus_add = true;
        self.need_fetch = true;
        self.resubscribe();
        self.save();
    }

    /// Parse a price box value: accepts 250, 250.5 and 1,250.
    pub fn parse_alert_price(text: &str) -> Option<f64> {
        let cleaned: String = text
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
            .collect();
        let cleaned = cleaned.replace(',', "");
        let value: f64 = cleaned.trim().parse().ok()?;
        if value.is_finite() && value > 0.0 {
            Some(value)
        } else {
            None
        }
    }

    pub fn alerts_for(&self, symbol: &str) -> Vec<crate::config::AlertCfg> {
        self.cfg
            .stocks
            .iter()
            .find(|s| s.symbol.eq_ignore_ascii_case(symbol))
            .map(|s| s.alerts.clone())
            .unwrap_or_default()
    }

    pub fn add_alert(&mut self, symbol: &str, direction: crate::config::AlertDirection, price: f64) {
        let symbol = symbol.trim().to_uppercase();
        if let Some(stock) = self
            .cfg
            .stocks
            .iter_mut()
            .find(|s| s.symbol.eq_ignore_ascii_case(&symbol))
        {
            stock.alerts.push(crate::config::AlertCfg {
                direction,
                price,
                state: crate::config::AlertState::Armed,
            });
        } else {
            let mut stock = crate::config::StockCfg::new(symbol.clone(), String::new());
            stock.alerts.push(crate::config::AlertCfg {
                direction,
                price,
                state: crate::config::AlertState::Armed,
            });
            self.cfg.stocks.push(stock);
        }
        self.save();
    }

    pub fn remove_alert(&mut self, symbol: &str, index: usize) {
        if let Some(stock) = self
            .cfg
            .stocks
            .iter_mut()
            .find(|s| s.symbol.eq_ignore_ascii_case(symbol))
            && index < stock.alerts.len()
        {
            stock.alerts.remove(index);
            self.save();
        }
    }

    pub fn rearm_alert(&mut self, symbol: &str, index: usize) {
        if let Some(stock) = self
            .cfg
            .stocks
            .iter_mut()
            .find(|s| s.symbol.eq_ignore_ascii_case(symbol))
            && let Some(alert) = stock.alerts.get_mut(index)
        {
            alert.state = crate::config::AlertState::Armed;
            self.save();
        }
    }

    /// Check armed alerts against a new price. A crossing fires once.
    pub fn check_alerts(&mut self, symbol: &str, price: f64, now: f64) {
        let mut fired_indices = Vec::new();
        if let Some(stock) = self.cfg.stocks.iter().find(|s| s.symbol.eq_ignore_ascii_case(symbol)) {
            for (i, alert) in stock.alerts.iter().enumerate() {
                if alert.state != crate::config::AlertState::Armed {
                    continue;
                }
                let cross = match alert.direction {
                    crate::config::AlertDirection::Above => price >= alert.price,
                    crate::config::AlertDirection::Below => price <= alert.price,
                };
                if cross {
                    fired_indices.push((i, alert.direction, alert.price));
                }
            }
        }
        for (i, direction, level) in &fired_indices {
            if let Some(stock) = self
                .cfg
                .stocks
                .iter_mut()
                .find(|s| s.symbol.eq_ignore_ascii_case(symbol))
                && let Some(alert) = stock.alerts.get_mut(*i)
            {
                alert.state = crate::config::AlertState::Fired;
            }
            self.pulse.insert(
                symbol.to_string(),
                Pulse {
                    start: now,
                    up: true,
                    alert: true,
                },
            );
            let text = format!("{symbol} {} {} at {}", direction_label(*direction), level, price);
            self.notifications.push(text.clone());
            self.toasts.push(text.clone());
            self.debug_log.push(text.clone());
            self.post_toast(&text);
        }
        if !fired_indices.is_empty() {
            self.save();
        }
    }

    fn post_toast(&self, text: &str) {
        #[cfg(windows)]
        if !self.headless {
            let _ = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]|Out-Null;$t=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText01);$t.GetElementsByTagName('text').Item(0).AppendChild($t.CreateTextNode('{}'))|Out-Null;[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Tickerbar').Show([Windows.UI.Notifications.ToastNotification]::new($t))",
                        text.replace('\'', "''")
                    ),
                ])
                .spawn();
        }
        let _ = text;
    }

    /// A typed symbol: letters, digits and the punctuation Yahoo tickers use.
    pub fn looks_like_symbol(text: &str) -> bool {
        let text = text.trim();
        !text.is_empty()
            && text.len() <= 12
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '^' | '='))
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
            if index < self.cfg.stocks.len() {
                self.cfg.stocks.remove(index);
            }
            self.confirm_remove = None;
            if self.selected == Some(index) {
                self.selected = None;
            }
            if self.detail == Some(index) {
                self.detail = None;
            }
            self.resubscribe();
            self.save();
        }
    }

    pub fn move_stock(&mut self, index: usize, up: bool) {
        let target = if up {
            index.checked_sub(1)
        } else if index + 1 < self.entries.len() {
            Some(index + 1)
        } else {
            None
        };
        let Some(target) = target else {
            return;
        };
        self.entries.swap(index, target);
        if index < self.cfg.stocks.len() && target < self.cfg.stocks.len() {
            self.cfg.stocks.swap(index, target);
        }
        if self.selected == Some(index) {
            self.selected = Some(target);
        } else if self.selected == Some(target) {
            self.selected = Some(index);
        }
        self.save();
    }

    /// How long to wait before the next poll, including any 429 backoff.
    pub fn poll_wait(&self) -> f64 {
        let poll = self.effective_poll();
        match self.rate_limit_until {
            Some(until) => (until - self.now).max(poll),
            None => poll,
        }
    }

    pub fn set_poll(&mut self, secs: u64) {
        self.cfg.poll_secs = secs;
        self.last_attempt = None;
        self.save();
    }

    pub fn set_theme(&mut self, dark: bool) {
        self.cfg.theme = if dark {
            crate::config::Theme::Dark
        } else {
            crate::config::Theme::Light
        };
        self.apply_theme();
        self.save();
    }

    pub fn toggle_after_hours(&mut self) {
        self.cfg.show_after_hours = !self.cfg.show_after_hours;
        self.save();
    }

    // ---------------------------------------------------- ChartsWatcher ----

    /// The feed the next fetch uses, from the saved config.
    pub fn feed_cfg(&self) -> FeedCfg {
        FeedCfg {
            feed: match self.cfg.source {
                Source::Yahoo => Feed::Yahoo,
                Source::ChartsWatcher => Feed::ChartsWatcher,
            },
            base: cw::BASE.to_string(),
            binance: binance::API.to_string(),
            user: self.cfg.cw_user.clone(),
            key: self.cfg.cw_key.clone(),
            config: self.cfg.cw_config.clone(),
        }
    }

    /// Never let the key reach a message.
    fn clean(&self, text: &str) -> String {
        cw::redact(&cw::redact(text, &self.cfg.cw_key), &self.cw_key)
    }

    pub fn set_source(&mut self, source: Source) {
        if self.cfg.source == source {
            return;
        }
        self.cfg.source = source;
        self.need_fetch = true;
        self.last_attempt = None;
        self.cw_fallback = None;
        self.save();
        self.restart_cw_socket();
    }

    /// Write the user id, the key and the chart list to config.json.
    pub fn save_data(&mut self) {
        self.cfg.cw_user = self.cw_user.trim().to_string();
        self.cfg.cw_key = self.cw_key.trim().to_string();
        self.cfg.cw_config = self.cw_config.trim().to_string();
        self.cw_user = self.cfg.cw_user.clone();
        self.cw_key = self.cfg.cw_key.clone();
        self.cw_config = self.cfg.cw_config.clone();
        self.cw_test = Some(if self.cfg.cw_user.is_empty() || self.cfg.cw_key.is_empty() {
            "Saved. Add the user id and the API key next.".to_string()
        } else if self.cfg.cw_config.is_empty() {
            "Saved. Add the chart list id next.".to_string()
        } else {
            "Saved. The user id, key and chart list are set.".to_string()
        });
        self.need_fetch = true;
        self.last_attempt = None;
        self.save();
        self.restart_cw_socket();
    }

    /// Test connection: `GET /data/v1/symbols` is the auth check. It uses the
    /// fields as typed, so Test works before Save.
    pub fn test_connection(&mut self) {
        self.cw_test = None;
        if self.cw_listing {
            return;
        }
        if self.cw_user.trim().is_empty() || self.cw_key.trim().is_empty() {
            let reason = "Add the ChartsWatcher user id and API key first.".to_string();
            self.cw_err = Some(reason.clone());
            self.cw_test = Some(reason);
            return;
        }
        self.cw_listing = true;
        self.cw_err = None;
        self.cw_test = Some("Talking to ChartsWatcher\u{2026}".to_string());
        self.cw_seq += 1;
        self.cw_pending = self.cw_seq;
        self.fetcher.check(
            self.cw_seq,
            FeedCfg {
                feed: Feed::ChartsWatcher,
                base: cw::BASE.to_string(),
                binance: binance::API.to_string(),
                user: self.cw_user.trim().to_string(),
                key: self.cw_key.trim().to_string(),
                config: self.cw_config.trim().to_string(),
            },
        );
    }

    /// The answer to the auth check: how many symbols the account can see.
    pub fn apply_check(&mut self, result: Result<usize, String>) {
        self.cw_listing = false;
        match result {
            Ok(count) => {
                self.cw_err = None;
                self.cw_test = Some(match count {
                    1 => "Connected. 1 symbol available.".to_string(),
                    n => format!("Connected. {n} symbols available."),
                });
            }
            Err(err) => {
                let err = self.clean(&err);
                let state = if err.contains("429") {
                    Some(("slow down".to_string(), self.now))
                } else if err.contains("401") {
                    Some(("bad key".to_string(), self.now))
                } else if err.contains("403") {
                    Some(("no access".to_string(), self.now))
                } else {
                    None
                };
                if state.is_some() {
                    self.cw_rate_state = state;
                }
                self.cw_test = Some(err.clone());
                self.cw_err = Some(err);
            }
        }
    }
    /// Minimum width the panel needs so no label is clipped.
    pub fn panel_min_width(&self) -> f32 {
        320.0
    }

    pub fn panel_height(&self) -> f32 {
        let note = self.search_note().is_some();
        crate::ui::panel_height_for(
            self.entries.len(),
            self.search_hits.len(),
            note,
            self.data_height(),
            self.debug_input,
        )
    }

    /// Height of the Data block, so the window and the renderer agree.
    pub fn data_height(&self) -> f32 {
        crate::ui::data_height(
            self.cfg.source == Source::ChartsWatcher,
            self.cw_fallback.is_some() || self.cw_note.is_some(),
        )
    }

    /// Drop flashes that have faded out.
    pub fn expire_pulses(&mut self) {
        self.pulse.retain(|_, p| self.now - p.start < 0.6);
    }

    /// Pure hit test: does this point land on an interactive control?
    pub fn hit_test(&self, point: egui::Pos2) -> Hit {
        // Panel and detail card are interactive as a whole.
        if let Some(r) = self.bar2_rect {
            if r.contains(point) {
                return Hit::Interactive;
            }
        }
        if let Some(r) = self.panel_rect {
            if r.contains(point) {
                return Hit::Interactive;
            }
        }
        if let Some(r) = self.detail_rect {
            if r.contains(point) {
                return Hit::Interactive;
            }
        }
        if let Some(r) = self.dropdown_rect {
            if r.contains(point) {
                return Hit::Interactive;
            }
        }
        if self.bar_rect.contains(point) {
            for r in &self.block_rects {
                if r.contains(point) {
                    return Hit::Interactive;
                }
            }
            if self.clock_rect.contains(point) {
                return Hit::Interactive;
            }
            if self.refresh_rect.contains(point) {
                return Hit::Interactive;
            }
            return Hit::PassThrough;
        }
        Hit::PassThrough
    }

    pub fn tick(&mut self, ctx: &Context) {
        self.pulse.retain(|_, p| self.now - p.start < 0.6);
        let now = self.now;
        self.handle_tray(ctx);

        // Escape closes the innermost thing first.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.context_menu.is_some() {
                self.context_menu = None;
            } else if self.detail.is_some() {
                self.detail = None;
            } else if self.panel_open {
                self.close_panel();
                self.add_text.clear();
                self.search_hits.clear();
                self.local_hits.clear();
                self.search_err = None;
                self.search_query.clear();
                self.yahoo_for = None;
                self.search_picked = 0;
            }
        }
        // Keyboard shortcuts while the bar has focus.
        if !ctx.egui_wants_keyboard_input() {
            let ctrl = ctx.input(|i| i.modifiers.ctrl);
            if ctx.input(|i| i.key_pressed(egui::Key::Slash)) || (ctrl && ctx.input(|i| i.key_pressed(egui::Key::F))) {
                self.panel_open = true;
                self.focus_add = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                if let Some(s) = self.selected {
                    if s > 0 {
                        self.selected = Some(s - 1);
                    }
                } else if !self.entries.is_empty() {
                    self.selected = Some(0);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                if let Some(s) = self.selected {
                    if s + 1 < self.entries.len() {
                        self.selected = Some(s + 1);
                    }
                } else if !self.entries.is_empty() {
                    self.selected = Some(0);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && self.selected.is_some() {
                self.toggle_detail(self.selected.unwrap());
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) && self.selected.is_some() {
                self.confirm_remove = self.selected.map(|i| (i, self.now));
            }
            if ctrl {
                for n in 1..=9usize {
                    let key = match n {
                        1 => egui::Key::Num1,
                        2 => egui::Key::Num2,
                        3 => egui::Key::Num3,
                        4 => egui::Key::Num4,
                        5 => egui::Key::Num5,
                        6 => egui::Key::Num6,
                        7 => egui::Key::Num7,
                        8 => egui::Key::Num8,
                        9 => egui::Key::Num9,
                        _ => egui::Key::Num1,
                    };
                    if ctx.input(|i| i.key_pressed(key)) && n - 1 < self.entries.len() {
                        self.selected = Some(n - 1);
                    }
                }
            }
        }
        if self.debug_input && ctx.input(|i| i.pointer.any_pressed()) {
            let pos = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
            let name = self
                .control_at(pos)
                .map(|control| control.name.clone())
                .unwrap_or_else(|| "nothing".to_string());
            self.debug_line = Some(format!("click ({:.0}, {:.0}) -> {name}", pos.x, pos.y));
        }
        if self.panel_open && !self.search_hits.is_empty() {
            // Enter and the arrows walk the list; the text field keeps the rest.
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.pick(1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.pick(-1);
            }
        }
        self.keyboard_entry(ctx);
        let due = match self.last_attempt {
            Some(at) => now - at >= self.poll_wait(),
            None => true,
        };
        if (self.need_fetch || due) && !self.fetching {
            self.trigger_fetch(now);
        }
        // While hidden, drop the sockets after about a minute.
        if self.hidden {
            if let Some(since) = self.hidden_since
                && !self.sockets_stopped
                && now - since > 60.0
            {
                self.stream = None;
                self.stream_state = StreamState::Off {
                    reason: "hidden".to_string(),
                };
                self.binance_socket = None;
                self.binance_live = binance::State::Off;
                self.cw_socket = None;
                self.cw_live = cwlive::State::Off;
                self.sockets_stopped = true;
            }
        }
        self.ingest_stream(now);
        self.update_search(now);
        if let Some((_, at)) = self.confirm_remove
            && now - at > 4.0
        {
            self.confirm_remove = None;
        }
        self.ingest(now, self.now_unix);
        if !self.hidden || !self.sockets_stopped {
            self.ensure_cw_socket();
            self.ensure_binance_socket();
        }
        if !self.hidden || !self.sockets_stopped {
            self.ensure_stream();
        }
        let live = self.ingest_cw(now, self.now_unix);
        if self.ingest_binance(now, self.now_unix) || live {
            ctx.request_repaint();
            self.frame_requested = true;
        }
        // Top movers: rank every 30 s, fetch candles for the top 12.
        let backoff = self.movers_backoff;
        let due = self.movers_rx.is_none()
            && (self.movers_last_fetch == 0.0 || now - self.movers_last_fetch >= 30.0 + backoff);
        if due {
            self.movers_last_fetch = now;
            let (tx, rx) = std::sync::mpsc::channel();
            self.movers_rx = Some(rx);
            let tab = self.gainers_tab;
            let cw_user = self.cfg.cw_user.clone();
            let cw_key = self.cfg.cw_key.clone();
            let cw_config = self.cfg.cw_config.clone();
            std::thread::spawn(move || {
                use crate::model::Mover;
                let agent = ureq::agent();
                let now_unix = chrono::Local::now().timestamp();
                // Stocks: Webull gainers list first.
                let cw_connected = !cw_user.trim().is_empty()
                    && !cw_key.trim().is_empty()
                    && !cw_config.trim().is_empty();
                let mut list_source = String::from("Webull");
                let mut quote_source = String::from("Yahoo quotes");
                // ChartsWatcher saved toplist first: its rows are the gainers.
                let cw_rows = if cw_connected {
                    crate::cw::fetch_toplist(&agent, crate::cw::BASE, &cw_user, &cw_key, &cw_config).ok()
                } else {
                    None
                };
                let mut stock_items: Vec<Mover> = if let Some(rows) = cw_rows.as_ref().filter(|rows| !rows.is_empty()) {
                    list_source = String::from("ChartsWatcher");
                    quote_source = String::from("ChartsWatcher quotes");
                    let mut items: Vec<Mover> = Vec::new();
                    for row in rows {
                        if let Ok(quote) = crate::cw::quote_from_row(row, now_unix) {
                            if quote.price <= 0.0 {
                                continue;
                            }
                            let change_pct = row.pct.unwrap_or(quote.change_pct());
                            if change_pct <= 0.0 {
                                continue;
                            }
                            items.push(Mover {
                                symbol: quote.symbol.clone(),
                                name: if row.name.trim().is_empty() {
                                    quote.symbol.clone()
                                } else {
                                    row.name.trim().to_string()
                                },
                                price: quote.price,
                                change: quote.price - quote.previous_close,
                                change_pct,
                                candles: Vec::new(),
                            });
                        }
                    }
                    items.retain(|mover| mover.price > 0.0 && mover.change_pct > 0.0);
                    items.truncate(10);
                    items
                } else {
                    // Webull gainers list, quoted with ChartsWatcher when a symbol
                    // is in the saved toplist and Yahoo otherwise.
                    match crate::webull::fetch_gainers(&agent, crate::webull::BASE) {
                        Ok(rows) if !rows.is_empty() => {
                            let symbols: Vec<String> = rows.iter().map(|row| row.symbol.clone()).collect();
                            let toplist = cw_rows;
                            let yahoo_results = crate::yahoo::fetch_batch(&agent, &symbols, now_unix);
                            let mut items: Vec<Mover> = Vec::new();
                            let mut cw_used = false;
                            let mut yahoo_used = false;
                            for (row, (sym, res)) in rows.iter().zip(yahoo_results.into_iter()) {
                                // ChartsWatcher quotes, when the symbol is in the saved toplist.
                                if let Some(rows) = &toplist
                                    && let Some(cw_row) = crate::cw::row_for(rows, &sym)
                                    && let Ok(quote) = crate::cw::quote_from_row(cw_row, now_unix)
                                {
                                    cw_used = true;
                                    items.push(Mover {
                                        symbol: sym.clone(),
                                        name: if row.name.is_empty() { sym.clone() } else { row.name.clone() },
                                        price: quote.price,
                                        change: quote.price - quote.previous_close,
                                        change_pct: quote.change_pct(),
                                        candles: Vec::new(),
                                    });
                                    continue;
                                }
                                if let Ok(q) = res
                                    && q.price > 0.0
                                {
                                    yahoo_used = true;
                                    items.push(Mover {
                                        symbol: sym.clone(),
                                        name: if row.name.is_empty() {
                                            if q.name.is_empty() { sym.clone() } else { q.name.clone() }
                                        } else {
                                            row.name.clone()
                                        },
                                        price: q.price,
                                        change: q.price - q.previous_close,
                                        change_pct: q.change_pct(),
                                        candles: Vec::new(),
                                    });
                                }
                            }
                            quote_source = match (cw_used, yahoo_used) {
                                (true, true) => "ChartsWatcher + Yahoo quotes".to_string(),
                                (true, false) => "ChartsWatcher quotes".to_string(),
                                _ => "Yahoo quotes".to_string(),
                            };
                            items
                        }
                        Ok(_) => Vec::new(),
                        Err(_) => Vec::new(),
                    }
                };
                // Fallback to the existing Yahoo gainers list.
                if stock_items.is_empty() && list_source != "ChartsWatcher" {
                    list_source = String::from("Yahoo");
                    quote_source = String::from("Yahoo quotes");
                    let symbols: Vec<String> = MOVER_SYMBOLS.iter().map(|s| s.to_string()).collect();
                    let results = crate::yahoo::fetch_batch(&agent, &symbols, now_unix);
                    let mut items: Vec<Mover> = Vec::new();
                    for (sym, res) in results {
                        if let Ok(q) = res {
                            if q.price <= 0.0 {
                                continue;
                            }
                            items.push(Mover {
                                symbol: sym.clone(),
                                name: if q.name.is_empty() { sym.clone() } else { q.name.clone() },
                                price: q.price,
                                change: q.price - q.previous_close,
                                change_pct: q.change_pct(),
                                candles: Vec::new(),
                            });
                        }
                    }
                    crate::app::rank_movers(&mut items);
                    stock_items = items;
                }
                crate::app::rank_movers(&mut stock_items);
                let stock_source = if list_source == "ChartsWatcher" {
                    String::from("ChartsWatcher list")
                } else {
                    format!("{} list, {}", list_source, quote_source)
                };
                // Crypto: Binance 24h gainers.
                let mut crypto_items: Vec<Mover> =
                    match crate::binance::fetch_all_tickers(&agent, crate::binance::API) {
                        Ok(coins) => {
                            let gainers = crate::binance::top_gainers(&coins, 1_000_000.0);
                            if gainers.is_empty() {
                                // Fallback to the fixed coin list.
                                let binance_pairs: Vec<String> =
                                    crate::binance::PAIRS.iter().map(|(_, p)| p.to_string()).collect();
                                match crate::binance::fetch_tickers(&agent, crate::binance::API, &binance_pairs) {
                                    Ok(coins) => {
                                        let mut out = Vec::new();
                                        for coin in coins {
                                            if let Some(symbol) = crate::binance::coin(&coin.pair)
                                                && MOVER_CRYPTO.contains(&symbol)
                                                && coin.price > 0.0
                                                && coin.pct > 0.0
                                            {
                                                out.push(Mover {
                                                    symbol: symbol.to_string(),
                                                    name: symbol.to_string(),
                                                    price: coin.price,
                                                    change: coin.change,
                                                    change_pct: coin.pct,
                                                    candles: Vec::new(),
                                                });
                                            }
                                        }
                                        out.sort_by(|a, b| {
                                            b.change_pct.partial_cmp(&a.change_pct).unwrap_or(std::cmp::Ordering::Equal)
                                        });
                                        out.truncate(10);
                                        out
                                    }
                                    Err(_) => Vec::new(),
                                }
                            } else {
                                gainers
                                    .into_iter()
                                    .map(|coin| {
                                        let symbol = crate::binance::coin(&coin.pair)
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| coin.pair.clone());
                                        Mover {
                                            symbol,
                                            name: coin.pair.clone(),
                                            price: coin.price,
                                            change: coin.change,
                                            change_pct: coin.pct,
                                            candles: Vec::new(),
                                        }
                                    })
                                    .collect()
                            }
                        }
                        Err(_) => Vec::new(),
                    };
                let _ = tab;
                let ok = !stock_items.is_empty() || !crypto_items.is_empty();
                let _ = tx.send(if ok {
                    Ok((stock_items, crypto_items, stock_source))
                } else {
                    Err("no gainers".to_string())
                });
            });
        }
        // Collect finished mover fetch.
        if let Some(rx) = &self.movers_rx
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok((stock_items, crypto_items, source)) => {
                    let stock_ok = !stock_items.is_empty();
                    let crypto_ok = !crypto_items.is_empty();
                    if stock_ok {
                        self.top_movers = stock_items;
                        self.gainers_source = source;
                    }
                    if crypto_ok {
                        self.top_crypto = crypto_items;
                    }
                    self.movers_age = Some(std::time::Instant::now());
                    self.crypto_age = Some(std::time::Instant::now());
                    self.movers_updated = Some(chrono::Local::now());
                    self.movers_backoff = 0.0;
                }
                Err(_) => {
                    self.movers_backoff = crate::yahoo::next_backoff(self.movers_backoff);
                }
            }
            self.movers_rx = None;
        }

        if self.dump_state && now - self.dump_last >= 5.0 {
            self.dump_last = now;
            let mut lines = Vec::new();
            for e in &self.entries {
                let price = e
                    .quote
                    .as_ref()
                    .map(|q| q.price_str())
                    .unwrap_or_else(|| "--".to_string());
                let stale = self.is_stale(e);
                lines.push(format!("{} {} stale={}", e.symbol, price, stale));
            }
            lines.push("---movers---".to_string());
            for m in &self.top_movers {
                lines.push(format!("GAINER {} {:.2} {:+.2}%", m.symbol, m.price, m.change_pct));
            }
            if let Some(dir) = crate::config::dir() {
                let _ = std::fs::write(dir.join("state.txt"), lines.join("\n"));
            }
        }
    }

    /// Typing a symbol on the bar opens the panel with the field ready.
    fn keyboard_entry(&mut self, ctx: &Context) {
        if self.headless || self.panel_open || ctx.egui_wants_keyboard_input() {
            return;
        }
        let typed = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Text(text) => Some(text.clone()),
                _ => None,
            })
        });
        let Some(text) = typed else {
            return;
        };
        let clean: String = text.chars().filter(|c| c.is_ascii_graphic()).collect();
        if clean.is_empty() {
            return;
        }
        self.panel_open = true;
        self.panel_opened_at = self.now;
        self.focus_add = true;
        self.add_text = clean.to_uppercase();
        self.search_query.clear();
        self.search_due = None;
    }

    /// Height of the bar: one row, or two when the Full strip wrapped.
    pub fn bar_height(&self) -> f32 {
        crate::strip::ROW_H
    }

    pub fn stack_height(&self) -> f32 {
        stack_height_for(self.gainers_open)
    }

    fn resize_window(&mut self, ctx: &Context) {
        if self.headless {
            return;
        }
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1280.0, 800.0));
        let fit_width = self.bar_width.max(240.0);
        let bar_w = match self.cfg.width_mode {
            WidthMode::Full => monitor.x.max(320.0),
            WidthMode::Fit => fit_width,
        };
        let want_w = if self.panel_open {
            bar_w.max(PANEL_X * 2.0 + self.panel_w)
        } else {
            bar_w
        };
        let stack_h = self.stack_height();
        let want_h = if self.panel_open {
            stack_h + PANEL_GAP + self.panel_height()
        } else if self.detail.is_some() {
            let mut h = stack_h + PANEL_GAP + self.detail_height();
            if let Some(dr) = self.dropdown_rect {
                h = h.max(dr.max.y + 8.0);
            }
            h
        } else {
            let mut h = stack_h;
            if let Some(dr) = self.dropdown_rect {
                h = h.max(dr.max.y + 8.0);
            }
            h
        };
        let want = Vec2::new(want_w, want_h);
        if (want - self.requested_size).length() > 0.5 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
            self.requested_size = want;
        }
    }

    fn track_position(&mut self, ctx: &Context) {
        if self.headless {
            return;
        }
        let outer = ctx.input(|i| i.viewport().outer_rect);
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let scale = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
        if let (Some(rect), Some(size)) = (outer, monitor)
            && size.x > 0.0
        {
            let pos = (rect.min.x.round(), rect.min.y.round());
            if !pos.0.is_finite() || !pos.1.is_finite() {
                return;
            }
            let window = (rect.width().round(), rect.height().round());
            let snapped = crate::app::snap_position(pos, (size.x, size.y), window, 12.0);
            let key = crate::config::monitor_key((size.x, size.y), scale);
            let stored = self.cfg.positions.get(&key).map(|(x, y)| (x.round(), y.round()));
            if stored != Some(snapped) {
                self.cfg.remember_position(&key, snapped, (size.x, size.y));
                self.save_position = true;
                self.snapped_pending = Some(snapped);
            }
        }
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if self.save_position && !pointer_down {
            if let Some(snapped) = self.snapped_pending.take() {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(snapped.0, snapped.1)));
            }
            self.save_position = false;
            self.save();
        }
    }

    // ---------------------------------------------------------- input ----

    /// Remember one panel control, so a click can be traced to it.
    pub fn register(&mut self, name: impl Into<String>, rect: egui::Rect) {
        self.controls.push(Control {
            name: name.into(),
            rect,
            clickable: true,
        });
    }

    /// Same, for a text field or the panel background: it takes focus or keeps
    /// a click from falling through, and is not a command of its own.
    pub fn register_passive(&mut self, name: impl Into<String>, rect: egui::Rect) {
        self.controls.push(Control {
            name: name.into(),
            rect,
            clickable: false,
        });
    }

    /// Register a control and, when it answered a click, record it.
    pub fn track(&mut self, name: impl Into<String>, rect: egui::Rect, clicked: bool, ctx: &Context) {
        let name = name.into();
        self.register(name.clone(), rect);
        if clicked {
            let pos = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_else(|| rect.center());
            self.last_click = Some((name.clone(), pos));
            self.log(format!("click ({:.0}, {:.0}) -> {name}", pos.x, pos.y));
        }
    }

    /// The registered control under this point, topmost first.
    pub fn control_at(&self, pos: egui::Pos2) -> Option<&Control> {
        self.controls.iter().rev().find(|control| control.rect.contains(pos))
    }

    pub fn log(&mut self, line: impl Into<String>) {
        self.debug_log.push(line.into());
        if self.debug_log.len() > 40 {
            self.debug_log.remove(0);
        }
    }

    /// Draw the whole bar (and panel) into `ui`. Shared by the live window and
    /// the PNG renderer.
    pub fn draw_ui(&mut self, ui: &mut egui::Ui, ctx: &Context) {
        self.controls.clear();
        self.dropdown_rect = None;
        self.pulse.retain(|_, p| self.now - p.start < 0.6);
        // Use the window's real scale so text is not upscaled or blurred.
        if let Some(scale) = ctx.input(|i| i.viewport().native_pixels_per_point)
            && scale > 0.0
        {
            ctx.set_pixels_per_point(scale);
        }
        if self.detail.is_none() {
            self.detail_rect = None;
        }
        // Every paste event is taken here, so it goes to the field that has
        // focus exactly once, and a field never inserts it twice.
        let mut pasted = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|event| match event {
                egui::Event::Paste(text) => {
                    pasted.push(text.clone());
                    false
                }
                _ => true,
            });
        });
        if let Some(text) = pasted.pop() {
            self.paste_pending = Some(text);
        }
        self.bar(ui, ctx);
        if self.panel_open || self.render_panel {
            self.panel(ui, ctx);
        }
        // Apply the window clip region on Windows so empty areas pass clicks.
        #[cfg(windows)]
        {
            if self.hwnd.is_none() {
                use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
                let title: Vec<u16> = "Tickerbar\0".encode_utf16().collect();
                let hwnd = unsafe { FindWindowW(None, windows::core::PCWSTR(title.as_ptr())).unwrap_or_default() };
                if !hwnd.0.is_null() {
                    self.hwnd = Some(hwnd.0 as usize);
                }
            }
            let ppp = ctx.pixels_per_point();
            let mut bars = vec![self.bar_rect];
            if let Some(r) = self.bar2_rect {
                bars.push(r);
            }
            let rects = crate::app::collect_clip_rects(
                &bars,
                self.panel_rect,
                self.detail_rect,
                self.dropdown_rect,
                self.context_menu_rect,
            );
            // Also block rects (inside bar, but bar already covers them; keep union).
            let mut conv: Vec<(i32, i32, i32, i32)> = Vec::new();
            for r in &rects {
                let x1 = (r.min.x * ppp).round() as i32;
                let y1 = (r.min.y * ppp).round() as i32;
                let x2 = (r.max.x * ppp).round() as i32;
                let y2 = (r.max.y * ppp).round() as i32;
                conv.push((x1, y1, x2, y2));
            }
            if conv != self.clip_rects_prev {
                self.clip_rects_prev = conv.clone();
                if let Some(h) = self.hwnd {
                    let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                    crate::winhit::set_clip(hwnd, &conv);
                }
            }
            if self.check_clip && !self.clip_printed && !conv.is_empty() {
                self.clip_printed = true;
                eprintln!("clip rects: {:?}", conv);
            }
        }
    }
}

/// Collect the interactive rects for a frame into one list.
pub fn collect_clip_rects(
    bars: &[egui::Rect],
    panel: Option<egui::Rect>,
    detail: Option<egui::Rect>,
    dropdown: Option<egui::Rect>,
    context_menu: Option<egui::Rect>,
) -> Vec<egui::Rect> {
    let mut out: Vec<egui::Rect> = bars
        .iter()
        .copied()
        .filter(|r| r.width() > 0.0 && r.height() > 0.0)
        .collect();
    if let Some(r) = panel {
        out.push(r);
    }
    if let Some(r) = detail {
        out.push(r);
    }
    if let Some(r) = dropdown {
        out.push(r);
    }
    if let Some(r) = context_menu {
        out.push(r);
    }
    out
}

/// Resolve the display name for a symbol: prefer the cached name, fall back
/// to the symbol itself.
pub fn display_name<'a>(symbol: &'a str, name: Option<&'a str>) -> &'a str {
    match name {
        Some(n) if !n.is_empty() && n != symbol => n,
        _ => symbol,
    }
}

/// Pure hit test: is a point inside the union of the given rects?
pub fn point_in_rects(point: egui::Pos2, rects: &[egui::Rect]) -> bool {
    rects.iter().any(|r| r.contains(point))
}

/// Built-in rows first, then Yahoo's rows that are not already there.
fn merge(local: Vec<YahooHit>, extra: Vec<YahooHit>) -> Vec<YahooHit> {
    let mut out = local;
    for hit in extra {
        if !out.iter().any(|have| have.symbol.eq_ignore_ascii_case(&hit.symbol)) {
            out.push(hit);
        }
    }
    out.truncate(crate::find::LIMIT);
    out
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|i| i.time);
        self.now_unix = chrono::Local::now().timestamp();
        self.hover = None;
        self.frame_requested = false;
        self.frames_drawn += 1;
        self.tick(&ctx);
        self.draw_ui(ui, &ctx);
        self.resize_window(&ctx);
        self.track_position(&ctx);
        self.place_once(&ctx);

        if self.hidden {
            // A hidden window repaints nothing.
            return;
        }
        let moving = self.panel_open && self.now - self.panel_opened_at < theme::DUR_2;
        let pulsing = self.pulse.values().any(|p| self.now - p.start < theme::DUR_2);
        let spinning = self.spin_start.map(|s| self.now - s < theme::DUR_3).unwrap_or(false);
        if moving || pulsing || spinning {
            ctx.request_repaint_after(Duration::from_millis(16));
            self.frame_requested = true;
        } else {
            // Clock ticks once a second.
            ctx.request_repaint_after(Duration::from_millis(1000));
            self.frame_requested = true;
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    /// Closing the window (or Quit) must leave no icon behind.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(tray) = self.tray.take() {
            tray.remove();
        }
    }
}

/// Window height for the shown bars.
pub fn stack_height_for(gainers_open: bool) -> f32 {
    crate::strip::ROW_H * if gainers_open { 2.0 } else { 1.0 }
}

/// Rank movers highest percent first, drop zero-price rows, keep 12.
pub fn rank_movers(movers: &mut Vec<crate::model::Mover>) {
    movers.retain(|m| m.price > 0.0 && m.change_pct > 0.0);
    movers.sort_by(|a, b| {
        b.change_pct
            .partial_cmp(&a.change_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    movers.truncate(10);
}

/// Turn saved ChartsWatcher toplist rows into bar-2 gainers.
pub fn stock_gainers_from_chartswatcher(rows: &[crate::cw::CwRow]) -> Vec<crate::model::Mover> {
    crate::cw::movers_from_rows(rows)
}
/// Alias.
pub fn chartswatcher_gainers(rows: &[crate::cw::CwRow]) -> Vec<crate::model::Mover> {
    crate::cw::movers_from_rows(rows)
}
/// Alias.
pub fn gainers_from_chartswatcher(rows: &[crate::cw::CwRow]) -> Vec<crate::model::Mover> {
    crate::cw::movers_from_rows(rows)
}
/// Alias.
pub fn movers_from_chartswatcher(rows: &[crate::cw::CwRow]) -> Vec<crate::model::Mover> {
    crate::cw::movers_from_rows(rows)
}
