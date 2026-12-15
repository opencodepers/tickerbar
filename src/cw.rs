//! ChartsWatcher API v1: the user id and the API key travel as query
//! parameters, and one saved toplist gives one row of values per symbol.
//!
//! The key is a secret. No message here ever holds it: every string goes
//! through [`redact`] first, and a URL is only shown with [`REDACTED`].

use crate::config;
use crate::model::{MarketState, Quote};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const BASE: &str = "https://app.chartswatcher.com";
/// What the API key looks like in a message.
pub const REDACTED: &str = "\u{2022}\u{2022}\u{2022}\u{2022}";

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(crate::yahoo::USER_AGENT)
        .timeout(Duration::from_secs(8))
        .build()
}

/// `GET /data/v1/symbols?user_id=…&api_key=…`: the symbols the account can
/// see. This is the auth check, so `Test connection` calls it.
pub fn symbols_url(base: &str, user: &str, key: &str) -> String {
    format!(
        "{}/data/v1/symbols?user_id={}&api_key={}",
        base.trim_end_matches('/'),
        encode(user),
        encode(key)
    )
}

/// `GET /data/v1/lasttoplist?user_id=…&api_key=…&config_id=…`: the latest rows
/// of one saved toplist.
pub fn toplist_url(base: &str, user: &str, key: &str, config: &str) -> String {
    format!(
        "{}/data/v1/lasttoplist?user_id={}&api_key={}&config_id={}",
        base.trim_end_matches('/'),
        encode(user),
        encode(key),
        encode(config)
    )
}

/// A URL with the key hidden, for the screen or a log.
pub fn shown(url: &str, key: &str) -> String {
    redact(url, key)
}

pub(crate) fn encode(text: &str) -> String {
    let text = text.trim();
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Hide the key in any text that could reach the screen or a log.
pub fn redact(text: &str, key: &str) -> String {
    let key = key.trim();
    if key.is_empty() {
        text.to_string()
    } else {
        text.replace(key, REDACTED)
    }
}

/// One row of a toplist: the values the buyer's columns hold.
#[derive(Clone, Debug, PartialEq)]
pub struct CwRow {
    pub symbol: String,
    pub name: String,
    pub price: Option<f64>,
    pub change: Option<f64>,
    pub pct: Option<f64>,
}

/// A 401, a 403, a 404 and a 429 each get a plain line. Nothing else is guessed.
fn plain_error(code: u16, key: &str) -> String {
    let base = match code {
        401 => "ChartsWatcher said the user id or API key is wrong (401).".to_string(),
        403 => "ChartsWatcher said this plan has no API access (403).".to_string(),
        404 => "ChartsWatcher found no chart list with that id (404).".to_string(),
        429 => "ChartsWatcher asked us to slow down (429).".to_string(),
        _ => format!("ChartsWatcher answered HTTP {code}."),
    };
    redact(&base, key)
}

fn transport_error(err: &ureq::Transport, key: &str) -> String {
    let text = err.to_string();
    let line = if text.contains("timed out") || text.contains("timeout") {
        "ChartsWatcher did not answer in time.".to_string()
    } else {
        format!("network: {text}")
    };
    redact(&line, key)
}

/// GET one URL, with the key redacted from every error.
fn get(agent: &ureq::Agent, url: &str, key: &str) -> Result<String, String> {
    match agent.get(url).set("Accept", "application/json").call() {
        Ok(response) => response
            .into_string()
            .map_err(|e| redact(&format!("could not read the ChartsWatcher answer: {e}"), key)),
        Err(ureq::Error::Status(code, _)) => Err(plain_error(code, key)),
        Err(ureq::Error::Transport(err)) => Err(transport_error(&err, key)),
    }
}

/// The raw answer, with its status, for the one-time shape check. The key is
/// redacted in the body, so it can be printed safely.
pub fn raw(agent: &ureq::Agent, url: &str, key: &str) -> Result<(u16, String), String> {
    match agent.get(url).set("Accept", "application/json").call() {
        Ok(response) => {
            let status = response.status();
            let body = response.into_string().unwrap_or_default();
            Ok((status, redact(&body, key)))
        }
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            Ok((code, redact(&body, key)))
        }
        Err(ureq::Error::Transport(err)) => Err(transport_error(&err, key)),
    }
}

/// The auth check: the symbol list, and how many symbols it holds.
pub fn check(agent: &ureq::Agent, base: &str, user: &str, key: &str) -> Result<usize, String> {
    let body = get(agent, &symbols_url(base, user, key), key)?;
    parse_symbols(&body).map(|symbols| symbols.len())
}

/// The symbols the account can see.
pub fn fetch_symbols(agent: &ureq::Agent, base: &str, user: &str, key: &str) -> Result<Vec<String>, String> {
    let body = get(agent, &symbols_url(base, user, key), key)?;
    parse_symbols(&body)
}

/// The list may be a bare array, or an object that holds one: strings or
/// objects with a `symbol`.
pub fn parse_symbols(body: &str) -> Result<Vec<String>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "ChartsWatcher sent an unreadable symbol list.".to_string())?;
    let mut out = Vec::new();
    if let Some(items) = find_array(&value) {
        for item in items {
            let symbol = match item {
                Value::String(text) => text.trim().to_string(),
                Value::Object(map) => map
                    .get("symbol")
                    .or_else(|| map.get("ticker"))
                    .map(scalar_text)
                    .unwrap_or_default(),
                _ => String::new(),
            };
            if !symbol.is_empty() {
                out.push(symbol);
            }
        }
    }
    if out.is_empty() {
        return Err("ChartsWatcher sent an empty symbol list.".to_string());
    }
    Ok(out)
}

/// The first array in the document that holds data.
fn find_array(value: &Value) -> Option<Vec<&Value>> {
    match value {
        Value::Array(items) if !items.is_empty() => Some(items.iter().collect()),
        Value::Object(map) => map.values().find_map(find_array),
        _ => None,
    }
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// A number in a column value: `"338.65"`, `"+1.20"`, `"0.42%"`, `1.2e3`.
fn number_from(value: &Value) -> Option<f64> {
    let found = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text
            .trim()
            .trim_end_matches('%')
            .trim_start_matches('+')
            .replace([',', ' '], "")
            .parse::<f64>()
            .ok(),
        _ => None,
    };
    found.filter(|value| value.is_finite())
}

/// The latest rows of one saved toplist.
pub fn fetch_toplist(
    agent: &ureq::Agent,
    base: &str,
    user: &str,
    key: &str,
    config: &str,
) -> Result<Vec<CwRow>, String> {
    let body = get(agent, &toplist_url(base, user, key, config), key)?;
    // Log the raw JSON response once so its shape can be checked.
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::Relaxed)
        && let Some(dir) = config::dir()
    {
        let _ = std::fs::write(dir.join("gainers-raw.json"), &body);
    }
    parse_toplist(&body)
}

/// Read `{"config_id": "…", "rows": [{"symbol": "…", "columns": [...]}]}`.
/// A column is price or last, change, or pct or percent, by its `key`.
pub fn parse_toplist(body: &str) -> Result<Vec<CwRow>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "ChartsWatcher sent an unreadable chart-list answer.".to_string())?;
    let rows = value
        .get("rows")
        .and_then(Value::as_array)
        .or_else(|| match &value {
            Value::Array(items) => Some(items),
            _ => None,
        })
        .ok_or_else(|| "ChartsWatcher sent no chart-list rows.".to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let symbol = row
            .get("symbol")
            .or_else(|| row.get("ticker"))
            .map(scalar_text)
            .unwrap_or_default();
        if symbol.is_empty() {
            continue;
        }
        let mut name = row
            .get("name")
            .or_else(|| row.get("short_name"))
            .or_else(|| row.get("company"))
            .or_else(|| row.get("company_name"))
            .or_else(|| row.get("title"))
            .map(scalar_text)
            .unwrap_or_default();
        let mut found = CwRow {
            symbol,
            name: name.clone(),
            price: None,
            change: None,
            pct: None,
        };
        if let Some(columns) = row.get("columns").and_then(Value::as_array) {
            for column in columns {
                let key = column.get("key").map(scalar_text).unwrap_or_default().to_lowercase();
                // A name column carries text, not a number.
                if name.is_empty()
                    && (key.contains("name") || key.contains("title") || key.contains("company"))
                {
                    if let Some(Value::String(s)) = column.get("value") {
                        let text = s.trim();
                        if !text.is_empty() {
                            name = text.to_string();
                            found.name = name.clone();
                        }
                    }
                }
                let Some(number) = column.get("value").and_then(number_from) else {
                    continue;
                };
                if key.contains("prz") || key.contains("pct") || key.contains("percent") || key.contains("ratio") {
                    found.pct.get_or_insert(number);
                } else if key.contains("change") {
                    found.change.get_or_insert(number);
                } else if key.contains("price") || key.contains("last") {
                    found.price.get_or_insert(number);
                }
            }
        }
        if found.name.is_empty() {
            found.name = found.symbol.clone();
        }
        out.push(found);
    }
    if out.is_empty() {
        return Err("ChartsWatcher sent no chart-list rows.".to_string());
    }
    Ok(out)
}

/// Find one row by symbol, ignoring case.
pub fn row_for<'a>(rows: &'a [CwRow], symbol: &str) -> Option<&'a CwRow> {
    rows.iter().find(|row| row.symbol.eq_ignore_ascii_case(symbol))
}

/// One bar quote from one toplist row. A missing price or change column is a
/// plain line, and that symbol waits for Yahoo.
pub fn quote_from_row(row: &CwRow, now: i64) -> Result<Quote, String> {
    let symbol = row.symbol.trim().to_uppercase();
    let Some(price) = row.price.filter(|price| *price > 0.0) else {
        return Err(format!(
            "the chart list has no price for {symbol}: no column key with price or last."
        ));
    };
    let previous_close = if let Some(change) = row.change {
        price - change
    } else if let Some(pct) = row.pct {
        price / (1.0 + pct / 100.0)
    } else {
        return Err(format!("the chart list has no change or percent column for {symbol}."));
    };
    Ok(Quote {
        symbol: symbol.clone(),
        name: if row.name.trim().is_empty() {
            symbol.clone()
        } else {
            row.name.trim().to_string()
        },
        exchange: String::new(),
        currency: String::new(),
        price,
        previous_close,
        open: None,
        day_low: None,
        day_high: None,
        volume: None,
        market_state: MarketState::Open,
        quote_time: now,
        decimals: if price >= 1.0 { 2 } else { 4 },
        after: None,
        candles: Vec::new(),
    })
}

/// Turn saved toplist rows into bar-2 gainers. The list already is the ranking.
pub fn movers_from_rows(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    let now = chrono::Local::now().timestamp();
    let mut items = Vec::new();
    for row in rows {
        if let Ok(quote) = quote_from_row(row, now) {
            if quote.price <= 0.0 {
                continue;
            }
            let change_pct = row.pct.unwrap_or(quote.change_pct());
            if change_pct <= 0.0 {
                continue;
            }
            items.push(crate::model::Mover {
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
}

/// Alias.
pub fn gainers_from_rows(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    movers_from_rows(rows)
}
/// Alias.
pub fn top_gainers_from_rows(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    movers_from_rows(rows)
}
/// Alias.
pub fn movers_from_toplist(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    movers_from_rows(rows)
}
/// Alias.
pub fn gainers_from_toplist(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    movers_from_rows(rows)
}
/// Alias.
pub fn chartswatcher_gainers(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    movers_from_rows(rows)
}
/// Alias.
pub fn stock_gainers_from_chartswatcher(rows: &[CwRow]) -> Vec<crate::model::Mover> {
    movers_from_rows(rows)
}
