//! `%APPDATA%\Tickerbar\config.json`: the stock list and settings.

use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockCfg {
    pub symbol: String,
    #[serde(default)]
    pub name: String,
}

impl StockCfg {
    pub fn new(symbol: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            symbol: symbol.into(),
            name: name.into(),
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
        }
    }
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
        self.stocks.retain(|s| !s.symbol.trim().is_empty());
        for stock in &mut self.stocks {
            stock.symbol = stock.symbol.trim().to_uppercase();
        }
        if let Some((x, y)) = self.position
            && (!x.is_finite() || !y.is_finite() || x.abs() > 100_000.0 || y.abs() > 100_000.0)
        {
            self.position = None;
        }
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

fn dir() -> Option<PathBuf> {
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
