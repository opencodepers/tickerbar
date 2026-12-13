//! `%APPDATA%\Tickerbar\config.json`: the stock list and settings.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidthMode {
    Full,
    Fit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    #[default]
    Yahoo,
    ChartsWatcher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertDirection {
    Above,
    Below,
}

impl Default for AlertDirection {
    fn default() -> Self {
        Self::Above
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertState {
    Armed,
    Fired,
}

impl Default for AlertState {
    fn default() -> Self {
        Self::Armed
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AlertCfg {
    pub direction: AlertDirection,
    pub price: f64,
    #[serde(default)]
    pub state: AlertState,
}

impl Default for AlertCfg {
    fn default() -> Self {
        Self {
            direction: AlertDirection::Above,
            price: 0.0,
            state: AlertState::Armed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockCfg {
    pub symbol: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub alerts: Vec<AlertCfg>,
}

impl StockCfg {
    pub fn new(symbol: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            symbol: symbol.into(),
            name: name.into(),
            alerts: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub stocks: Vec<StockCfg>,
    pub poll_secs: u64,
    pub theme: Theme,
    pub show_after_hours: bool,
    pub width_mode: WidthMode,
    pub position: Option<(f32, f32)>,
    /// Size of the monitor the bar sat on, so a restored position can be checked.
    #[serde(default)]
    pub monitor: Option<(f32, f32)>,
    /// One position per monitor, keyed by size and scale (see [`monitor_key`]).
    /// The two fields above stay for files written by older versions.
    #[serde(default)]
    pub positions: BTreeMap<String, (f32, f32)>,
    /// Which feed answers the quotes.
    #[serde(default)]
    pub source: Source,
    /// The ChartsWatcher user id. Kept here, as the user typed it.
    #[serde(default)]
    pub cw_user: String,
    /// The ChartsWatcher API key. Kept here only, and only ever sent in the
    /// query string of a v1 call.
    #[serde(default, alias = "cw_token")]
    pub cw_key: String,
    /// The saved stock-info configuration id.
    #[serde(default)]
    pub cw_config: String,
    /// Keep the bar above other windows.
    #[serde(default = "default_pin_on_top")]
    pub pin_on_top: bool,
    /// Which facts each symbol shows, in order.
    #[serde(default = "default_fields", alias = "display_fields", alias = "visible_fields")]
    pub fields: Vec<String>,
    /// Show the top-movers sidebar.
    #[serde(default = "default_pin_on_top")]
    pub sidebar_open: bool,
    /// Width of the sidebar in pixels.
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            stocks: vec![
                StockCfg::new("AAPL", "Apple Inc."),
                StockCfg::new("MSFT", "Microsoft Corporation"),
                StockCfg::new("NVDA", "NVIDIA Corporation"),
            ],
            poll_secs: 2,
            theme: Theme::Dark,
            show_after_hours: true,
            width_mode: WidthMode::Full,
            position: None,
            monitor: None,
            positions: BTreeMap::new(),
            source: Source::Yahoo,
            cw_user: String::new(),
            cw_key: String::new(),
            cw_config: String::new(),
            pin_on_top: true,
            fields: default_fields(),
            sidebar_open: true,
            sidebar_width: 170.0,
        }
    }
}

/// Key for one monitor: its size in points and its scale, e.g. `1920x1080@1.00`.
/// egui does not give a monitor name, so size and scale have to do.
pub fn monitor_key(size: (f32, f32), scale: f32) -> String {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    format!("{:.0}x{:.0}@{scale:.2}", size.0, size.1)
}

/// Keep a position on the screen it belongs to.
fn clamp_position(pos: (f32, f32), size: (f32, f32)) -> (f32, f32) {
    let x = if pos.0.is_finite() { pos.0 } else { 0.0 };
    let y = if pos.1.is_finite() { pos.1 } else { 0.0 };
    (
        x.clamp(0.0, (size.0 - 80.0).max(0.0)),
        y.clamp(0.0, (size.1 - 30.0).max(0.0)),
    )
}

pub const POLL_CHOICES: [u64; 5] = [1, 2, 5, 10, 30];

impl Config {
    pub fn path() -> Option<PathBuf> {
        dir().map(|d| d.join("config.json"))
    }

    /// Read the config. A missing or broken file gives the defaults, never a panic.
    pub fn load() -> Self {
        match Self::path() {
            Some(path) => Self::load_from(&path),
            None => Self::default(),
        }
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_json(&text)
    }

    pub fn from_json(text: &str) -> Self {
        let mut cfg: Self = serde_json::from_str(text).unwrap_or_default();
        cfg.sanitise();
        cfg
    }

    /// Keep values in a range the app can render.
    pub fn sanitise(&mut self) {
        if !POLL_CHOICES.contains(&self.poll_secs) {
            self.poll_secs = 2;
        }
        self.cw_user = self.cw_user.trim().to_string();
        self.cw_key = self.cw_key.trim().to_string();
        self.cw_config = self.cw_config.trim().to_string();
        self.stocks.retain(|s| !s.symbol.trim().is_empty());
        for stock in &mut self.stocks {
            stock.symbol = stock.symbol.trim().to_uppercase();
        }
        if let Some((x, y)) = self.position
            && (!x.is_finite() || !y.is_finite() || x.abs() > 100_000.0 || y.abs() > 100_000.0)
        {
            self.position = None;
        }
        if let Some((w, h)) = self.monitor
            && (!w.is_finite() || !h.is_finite() || w < 320.0 || h < 200.0 || w > 100_000.0 || h > 100_000.0)
        {
            self.monitor = None;
        }
        self.positions
            .retain(|_, (x, y)| x.is_finite() && y.is_finite() && x.abs() < 100_000.0 && y.abs() < 100_000.0);
        // A file from an older version has one position and the monitor it sat
        // on. Keep it as that monitor's entry, so nothing is lost.
        if self.positions.is_empty()
            && let (Some(pos), Some(size)) = (self.position, self.monitor)
        {
            let key = monitor_key(size, 1.0);
            self.positions.insert(key, pos);
        }
    }

    /// Where the bar goes for this monitor: its own entry, or the last known
    /// position clamped into this screen when that monitor is gone.
    pub fn restore_position(&self, key: &str, size: (f32, f32)) -> (f32, f32) {
        match self.positions.get(key) {
            Some(pos) => clamp_position(*pos, size),
            None => clamp_position(self.position.unwrap_or((0.0, 0.0)), size),
        }
    }

    /// Remember where the bar is on this monitor.
    pub fn remember_position(&mut self, key: &str, pos: (f32, f32), size: (f32, f32)) {
        if !pos.0.is_finite() || !pos.1.is_finite() {
            return;
        }
        self.positions.insert(key.to_string(), pos);
        self.position = Some(pos);
        self.monitor = Some(size);
    }

    /// Clamp a restored position into the current monitor, so a bar saved on a
    /// screen that is gone does not land off-screen.
    pub fn place(&self, monitor: (f32, f32)) -> (f32, f32) {
        clamp_position(self.position.unwrap_or((0.0, 0.0)), monitor)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Write on every change. Failures are silent: the app keeps working in memory.
    pub fn save(&self) -> bool {
        let Some(path) = Self::path() else {
            return false;
        };
        Self::save_to(&path, self)
    }

    pub fn save_to(path: &Path, cfg: &Config) -> bool {
        if let Some(dir) = path.parent()
            && std::fs::create_dir_all(dir).is_err()
        {
            return false;
        }
        std::fs::write(path, cfg.to_json()).is_ok()
    }
}

fn default_pin_on_top() -> bool {
    true
}

pub fn default_fields() -> Vec<String> {
    vec!["symbol".to_string(), "price".to_string()]
}

fn default_sidebar_width() -> f32 {
    170.0
}

pub fn dir() -> Option<PathBuf> {
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return Some(PathBuf::from(appdata).join("Tickerbar"));
    }
    // Non-Windows fallback, so the tool still runs (and tests) on other systems.
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(PathBuf::from(home).join(".config").join("tickerbar"));
    }
    None
}
