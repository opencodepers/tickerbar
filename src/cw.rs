//! ChartsWatcher API v2: one saved "stock info" configuration renders a quote.
//!
//! The token is a secret. It travels in the `Authorization` header only. No
//! error text here ever holds it: every message goes through [`redact`] first.

use crate::model::{MarketState, Quote};
use serde_json::Value;
use std::time::Duration;

pub const BASE: &str = "https://app.chartswatcher.com";
/// What a token looks like in a message.
pub const REDACTED: &str = "\u{2022}\u{2022}\u{2022}\u{2022}";

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(crate::yahoo::USER_AGENT)
        .timeout(Duration::from_secs(8))
        .build()
}

/// `GET /api/v2/stock-infos?page=0&size=50`: the user's saved configs.
pub fn configs_url(base: &str) -> String {
    format!("{}/api/v2/stock-infos?page=0&size=50", base.trim_end_matches('/'))
}

/// `GET /api/v2/stock-infos/{id}/data/{symbol}`: the cheap quote call.
pub fn data_url(base: &str, config: &str, symbol: &str) -> String {
    format!(
        "{}/api/v2/stock-infos/{}/data/{}",
        base.trim_end_matches('/'),
        encode(config),
        encode(symbol)
    )
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// One saved configuration: the id the data call needs, and its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CwConfig {
    pub id: String,
    pub name: String,
}

/// Hide the token in any text that could reach the screen or a log.
pub fn redact(text: &str, token: &str) -> String {
    let token = token.trim();
    if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, REDACTED)
    }
}

/// A 401, a 403 and a 404 each get a plain line. Nothing else is guessed.
fn plain_error(code: u16, body: &str) -> String {
    let detail = problem_detail(body);
    let base = match code {
        401 => "ChartsWatcher refused the token (401). Check the token.".to_string(),
        403 => "ChartsWatcher refused the token's scope (403). The token needs config:read.".to_string(),
        404 => "ChartsWatcher found nothing for that id or symbol (404).".to_string(),
        429 => "ChartsWatcher asked us to slow down (429).".to_string(),
        _ => format!("ChartsWatcher answered HTTP {code}."),
    };
    match detail {
        Some(detail) => format!("{base} {detail}"),
        None => base,
    }
}

/// The `detail` or `title` of an `application/problem+json` body, if there is one.
fn problem_detail(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    value
        .get("detail")
        .or_else(|| value.get("title"))
        .and_then(Value::as_str)
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn get(agent: &ureq::Agent, url: &str, token: &str) -> Result<String, String> {
    let bearer = format!("Bearer {}", token.trim());
    match agent
        .get(url)
        .set("Authorization", &bearer)
        .set("Accept", "application/json")
        .call()
    {
        Ok(response) => response
            .into_string()
            .map_err(|e| redact(&format!("could not read the ChartsWatcher answer: {e}"), token)),
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            Err(redact(&plain_error(code, &body), token))
        }
        Err(ureq::Error::Transport(err)) => Err(redact(&transport_error(&err), token)),
    }
}

/// The raw answer, with its status, for the one-time shape check. The token
/// is redacted in the body, so it can be printed safely.
pub fn raw(agent: &ureq::Agent, url: &str, token: &str) -> Result<(u16, String), String> {
    let bearer = format!("Bearer {}", token.trim());
    match agent
        .get(url)
        .set("Authorization", &bearer)
        .set("Accept", "application/json")
        .call()
    {
        Ok(response) => {
            let status = response.status();
            let body = response.into_string().unwrap_or_default();
            Ok((status, redact(&body, token)))
        }
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            Ok((code, redact(&body, token)))
        }
        Err(ureq::Error::Transport(err)) => Err(redact(&transport_error(&err), token)),
    }
}

fn transport_error(err: &ureq::Transport) -> String {
    let text = err.to_string();
    if text.contains("timed out") || text.contains("timeout") {
        "ChartsWatcher did not answer in time.".to_string()
    } else {
        format!("network: {text}")
    }
}

/// Fetch the saved configurations. The caller caches the result.
pub fn fetch_configs(agent: &ureq::Agent, base: &str, token: &str) -> Result<Vec<CwConfig>, String> {
    let body = get(agent, &configs_url(base), token)?;
    parse_configs(&body)
}

/// Fetch one quote through a saved configuration.
pub fn fetch_quote(
    agent: &ureq::Agent,
    base: &str,
    token: &str,
    config: &str,
    symbol: &str,
    now: i64,
) -> Result<Quote, String> {
    let body = get(agent, &data_url(base, config, symbol), token)?;
    let _ = now;
    parse_data(&body, symbol)
}

/// The list may be a bare array or a page with `content` or `items`.
pub fn parse_configs(body: &str) -> Result<Vec<CwConfig>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "ChartsWatcher sent an unreadable config list.".to_string())?;
    let items = arrays_of_objects(&value)
        .into_iter()
        .find(|items| items.iter().any(|item| item.get("id").is_some()))
        .ok_or_else(|| "ChartsWatcher sent no config list.".to_string())?;
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").map(scalar_text) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let name = item
            .get("name")
            .or_else(|| item.get("label"))
            .or_else(|| item.get("title"))
            .map(scalar_text)
            .unwrap_or_else(|| id.clone());
        out.push(CwConfig { id, name });
    }
    if out.is_empty() {
        return Err("ChartsWatcher sent no saved configs.".to_string());
    }
    Ok(out)
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// Every array in the document, shallowest first.
fn arrays_of_objects(value: &Value) -> Vec<Vec<&Value>> {
    let mut out = Vec::new();
    collect(value, 0, &mut out);
    out
}

fn collect<'a>(value: &'a Value, depth: usize, out: &mut Vec<Vec<&'a Value>>) {
    if depth > 4 {
        return;
    }
    match value {
        Value::Array(items) => {
            if items.iter().any(Value::is_object) {
                out.push(items.iter().collect());
            }
            for item in items {
                collect(item, depth + 1, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect(item, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// Objects in the document, shallowest first, so a nested `last` cannot win
/// over the top-level one.
fn objects(value: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    fn walk<'a>(value: &'a Value, depth: usize, out: &mut Vec<&'a Value>) {
        if depth > 4 {
            return;
        }
        match value {
            Value::Object(map) => {
                out.push(value);
                for item in map.values() {
                    walk(item, depth + 1, out);
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk(item, depth + 1, out);
                }
            }
            _ => {}
        }
    }
    walk(value, 0, &mut out);
    out
}

const PRICE_KEYS: &[&str] = &[
    "price",
    "last",
    "lastprice",
    "last_price",
    "regularmarketprice",
    "close",
    "value",
];
const PREVIOUS_KEYS: &[&str] = &[
    "previousclose",
    "previous_close",
    "prevclose",
    "prev_close",
    "closeprevious",
    "previousclosevalue",
];
const OPEN_KEYS: &[&str] = &["open", "regularmarketopen", "openprice"];
const HIGH_KEYS: &[&str] = &["high", "dayhigh", "regularmarketdayhigh", "highprice"];
const LOW_KEYS: &[&str] = &["low", "daylow", "regularmarketdaylow", "lowprice"];
const VOLUME_KEYS: &[&str] = &["volume", "totalvolume", "regularmarketvolume"];
const TIME_KEYS: &[&str] = &["time", "timestamp", "lasttime", "updatedat", "updatetime", "lastupdate"];
const SYMBOL_KEYS: &[&str] = &["symbol", "ticker", "code"];
const CURRENCY_KEYS: &[&str] = &["currency", "currencycode", "currencysymbol"];
const DECIMALS_KEYS: &[&str] = &["decimals", "pricedecimals", "precision"];
const CHANGE_KEYS: &[&str] = &["change", "changevalue", "pricchange"];

/// The first number for any of `keys`, looking at the shallowest objects first.
fn number(value: &Value, keys: &[&str]) -> Option<f64> {
    let found = objects(value);
    let wanted = |name: &str| keys.iter().any(|key| name.eq_ignore_ascii_case(key));
    for object in &found {
        let Some(map) = object.as_object() else {
            continue;
        };
        for (name, item) in map {
            if !wanted(name) {
                continue;
            }
            let number = match item {
                Value::Number(number) => number.as_f64(),
                Value::String(text) => text.parse::<f64>().ok(),
                _ => None,
            };
            if let Some(number) = number
                && number.is_finite()
            {
                return Some(number);
            }
        }
    }
    None
}

fn text(value: &Value, keys: &[&str]) -> Option<String> {
    let found = objects(value);
    let wanted = |name: &str| keys.iter().any(|key| name.eq_ignore_ascii_case(key));
    for object in &found {
        let Some(map) = object.as_object() else {
            continue;
        };
        for (name, item) in map {
            if !wanted(name) {
                continue;
            }
            if let Value::String(text) = item
                && !text.trim().is_empty()
            {
                return Some(text.trim().to_string());
            }
        }
    }
    None
}

/// Parse one data answer. The schema does not fix the shape, so the parser
/// looks for the usual names at any depth and reports what it could not find.
pub fn parse_data(body: &str, symbol: &str) -> Result<Quote, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "ChartsWatcher sent unreadable quote data.".to_string())?;
    let price = number(&value, PRICE_KEYS)
        .filter(|price| *price > 0.0)
        .ok_or_else(|| "ChartsWatcher sent no price.".to_string())?;
    let previous_close = match number(&value, PREVIOUS_KEYS) {
        Some(previous) => previous,
        None => {
            let change =
                number(&value, CHANGE_KEYS).ok_or_else(|| "ChartsWatcher sent no previous close.".to_string())?;
            price - change
        }
    };
    let time = number(&value, TIME_KEYS).map(|time| {
        if time > 1e11 {
            (time / 1000.0) as i64
        } else if time > 1e8 {
            time as i64
        } else {
            0
        }
    });
    let decimals = number(&value, DECIMALS_KEYS)
        .map(|d| d as usize)
        .unwrap_or(2)
        .clamp(2, 4);
    let market_state = match text(&value, &["marketstate"]).as_deref() {
        Some(state) if state.eq_ignore_ascii_case("pre") => MarketState::Pre,
        Some(state) if state.eq_ignore_ascii_case("post") => MarketState::After,
        Some(state) if state.eq_ignore_ascii_case("closed") => MarketState::Closed,
        _ => MarketState::Open,
    };
    Ok(Quote {
        symbol: text(&value, SYMBOL_KEYS).unwrap_or_else(|| symbol.trim().to_uppercase()),
        name: text(&value, &["name", "shortname", "longname", "description"])
            .unwrap_or_else(|| symbol.trim().to_uppercase()),
        exchange: text(&value, &["exchange", "exchangeName", "market"]).unwrap_or_default(),
        currency: text(&value, CURRENCY_KEYS).unwrap_or_default(),
        price,
        previous_close,
        open: number(&value, OPEN_KEYS),
        day_low: number(&value, LOW_KEYS),
        day_high: number(&value, HIGH_KEYS),
        volume: number(&value, VOLUME_KEYS).map(|v| v.max(0.0) as u64),
        market_state,
        quote_time: time.unwrap_or(0),
        decimals,
        after: None,
        candles: Vec::new(),
    })
}
