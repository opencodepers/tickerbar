//! Quote data model, change formatting and market-state logic.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarketState {
    Pre,
    Open,
    After,
    Closed,
}

impl MarketState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pre => "pre-market",
            Self::Open => "open",
            Self::After => "after-hours",
            Self::Closed => "closed",
        }
    }

    /// True while quotes can still move.
    pub fn is_live(self) -> bool {
        !matches!(self, Self::Closed)
    }

    /// Derive the state from Yahoo's own trading periods.
    pub fn from_periods(
        now: i64,
        pre_start: Option<i64>,
        regular_start: Option<i64>,
        regular_end: Option<i64>,
        post_end: Option<i64>,
    ) -> Self {
        if let (Some(start), Some(end)) = (regular_start, regular_end)
            && now >= start
            && now < end
        {
            return Self::Open;
        }
        if let Some(end) = post_end
            && let Some(rs) = regular_end
            && now >= rs
            && now < end
        {
            return Self::After;
        }
        if let (Some(start), Some(rs)) = (pre_start, regular_start)
            && now >= start
            && now < rs
        {
            return Self::Pre;
        }
        Self::Closed
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AfterHours {
    pub price: f64,
    pub change: f64,
    pub change_pct: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub currency: String,
    pub price: f64,
    pub previous_close: f64,
    pub open: Option<f64>,
    pub day_low: Option<f64>,
    pub day_high: Option<f64>,
    pub volume: Option<u64>,
    pub market_state: MarketState,
    /// Unix seconds of the last regular-market quote.
    pub quote_time: i64,
    /// How many decimals Yahoo suggests for this symbol.
    pub decimals: usize,
    pub after: Option<AfterHours>,
    /// Intraday closes for the sparkline, oldest first. Empty when the stream
    /// or a fallback supplied the price but no candles.
    pub candles: Vec<f32>,
}

impl Quote {
    pub fn change(&self) -> f64 {
        self.price - self.previous_close
    }

    pub fn change_pct(&self) -> f64 {
        if self.previous_close == 0.0 {
            0.0
        } else {
            self.change() / self.previous_close * 100.0
        }
    }

    pub fn price_str(&self) -> String {
        fmt_price(self.price, self.decimals)
    }

    pub fn change_str(&self) -> String {
        fmt_change(self.change())
    }

    pub fn pct_str(&self) -> String {
        fmt_pct(self.change_pct())
    }

    /// The after-hours part exactly as in the reference bar: `(After: -0.17 -2.72%)`.
    pub fn after_str(&self) -> Option<String> {
        self.after.as_ref().map(fmt_after)
    }
}

/// "+1.23", "-0.17", "0.00". Never prints "-0.00".
pub fn fmt_change(change: f64) -> String {
    let rounded = (change * 100.0).round() / 100.0;
    if rounded.abs() < 0.005 {
        "0.00".to_string()
    } else if rounded > 0.0 {
        format!("+{rounded:.2}")
    } else {
        format!("{rounded:.2}")
    }
}

/// "+1.02%", "-2.72%", "0.00%".
pub fn fmt_pct(pct: f64) -> String {
    let rounded = (pct * 100.0).round() / 100.0;
    if rounded.abs() < 0.005 {
        "0.00%".to_string()
    } else if rounded > 0.0 {
        format!("+{rounded:.2}%")
    } else {
        format!("{rounded:.2}%")
    }
}

/// "(After: -0.17 -2.72%)"
pub fn fmt_after(after: &AfterHours) -> String {
    format!("(After: {} {})", fmt_change(after.change), fmt_pct(after.change_pct))
}

pub fn fmt_price(price: f64, decimals: usize) -> String {
    format!("{price:.decimals$}", decimals = decimals.clamp(0, 6))
}

/// Compact volume for the tooltip: 850, 40.7K, 40.7M, 1.2B.
pub fn fmt_volume(volume: u64) -> String {
    let v = volume as f64;
    if v >= 1e9 {
        format!("{:.1}B", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.1}K", v / 1e3)
    } else {
        format!("{volume}")
    }
}

/// Local time as DD/MM/YYYY HH:MM:SS.
pub fn fmt_local(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(ts, 0).single() {
        Some(t) => t.format("%d/%m/%Y %H:%M:%S").to_string(),
        None => "--/--/---- --:--:--".to_string(),
    }
}

pub fn fmt_local_now() -> String {
    chrono::Local::now().format("%d/%m/%Y %H:%M:%S").to_string()
}

/// Clock time only, HH:MM:SS, in local time.
pub fn fmt_local_time(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(ts, 0).single() {
        Some(t) => t.format("%H:%M:%S").to_string(),
        None => "--:--:--".to_string(),
    }
}
