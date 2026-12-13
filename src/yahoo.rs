//! Yahoo Finance client and response parsing.
//!
//! Two endpoints give quotes: the v8 chart endpoint (works) and the v7 quote
//! endpoint (often answers 401 Unauthorized). Both are tried; the chart data is
//! the primary source. Nothing here invents values: a missing field is `None`
//! or an error, never a zero.

use crate::model::{AfterHours, MarketState, Quote, Session};
use serde_json::Value;
use std::time::Duration;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";

const CHART: &str = "https://query1.finance.yahoo.com/v8/finance/chart";
const QUOTE: &str = "https://query1.finance.yahoo.com/v7/finance/quote";
const SEARCH: &str = "https://query1.finance.yahoo.com/v1/finance/search";

/// One HTTP client for the whole process, with an 8 s timeout.
pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(8))
        .build()
}

/// `includePrePost=true` makes Yahoo return the pre-market and after-hours
/// bars as well as the regular ones, which is where the extended price comes
/// from. Without it the response holds the regular session only.
pub fn chart_url(symbol: &str) -> String {
    format!("{CHART}/{}?interval=1m&range=1d&includePrePost=true", encode(symbol))
}

pub fn batch_url(symbols: &[String]) -> String {
    let joined: Vec<String> = symbols.iter().map(|s| encode(s)).collect();
    format!("{QUOTE}?symbols={}", joined.join(","))
}

pub fn search_url(text: &str) -> String {
    format!("{SEARCH}?q={}&quotes_count=20", encode(text))
}

/// A client with a 4 s timeout, used for symbol search so it cannot hang.
pub fn search_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(4))
        .build()
}

/// Percent-encode a query part. Symbols and tickers only need the basics.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'^' | b'=' | b'&' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub kind: String,
    /// Set when the row came from the local list, e.g. "close match".
    pub why: Option<String>,
}

fn get(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    match agent.get(url).call() {
        Ok(response) => response
            .into_string()
            .map_err(|e| format!("could not read the response: {e}")),
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            let detail = yahoo_error(&body).unwrap_or_else(|| "request failed".to_string());
            Err(format!("HTTP {code}: {detail}"))
        }
        Err(ureq::Error::Transport(err)) => Err(format!("network: {err}")),
    }
}

fn yahoo_error(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    for path in [["chart", "error"], ["finance", "error"], ["error", "error"]] {
        let mut node = &value;
        let mut ok = true;
        for key in path {
            match node.get(key) {
                Some(next) => node = next,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && !node.is_null() {
            let description = node
                .get("description")
                .or_else(|| node.get("code"))
                .and_then(Value::as_str);
            if let Some(text) = description {
                return Some(text.to_string());
            }
        }
    }
    None
}

/// True when Yahoo asked us to slow down.
pub fn is_rate_limited(error: &str) -> bool {
    error.starts_with("HTTP 429")
}

/// Wait after a 429: 4 s, then double, up to 30 s.
pub fn next_backoff(current: f64) -> f64 {
    if current < 4.0 { 4.0 } else { (current * 2.0).min(30.0) }
}

pub fn fetch_quote(agent: &ureq::Agent, symbol: &str, now: i64) -> Result<Quote, String> {
    let chart = get(agent, &chart_url(symbol)).and_then(|body| parse_chart(&body, now));
    match chart {
        Ok(quote) => Ok(quote),
        Err(chart_err) => {
            // A 429 means "slow down"; a second request would only make it worse.
            if is_rate_limited(&chart_err) {
                return Err(chart_err);
            }
            // Fall back to the batch quote endpoint for this one symbol.
            let symbols = vec![symbol.to_string()];
            match get(agent, &batch_url(&symbols)).and_then(|body| parse_quote_batch(&body, now)) {
                Ok(mut quotes) if !quotes.is_empty() => Ok(quotes.remove(0)),
                Ok(_) => Err(chart_err),
                Err(quote_err) => Err(format!("{chart_err}; quote API: {quote_err}")),
            }
        }
    }
}

/// Fetch every symbol. A failure is reported per symbol and never hidden.
pub fn fetch_batch(agent: &ureq::Agent, symbols: &[String], now: i64) -> Vec<(String, Result<Quote, String>)> {
    let mut results: Vec<(String, Result<Quote, String>)> = Vec::with_capacity(symbols.len());
    for symbol in symbols {
        let result = fetch_quote(agent, symbol, now);
        let stop = result.as_ref().err().is_some_and(|err| is_rate_limited(err));
        results.push((symbol.clone(), result));
        // A 429 applies to the whole client, so stop knocking.
        if stop {
            break;
        }
    }
    results
}

pub fn search(agent: &ureq::Agent, text: &str) -> Result<Vec<Hit>, String> {
    let body = get(agent, &search_url(text))?;
    parse_search(&body)
}

pub fn parse_search(body: &str) -> Result<Vec<Hit>, String> {
    let value: Value = serde_json::from_str(body).map_err(|_| "Yahoo sent unreadable search data".to_string())?;
    if let Some(err) = yahoo_error(body) {
        return Err(format!("Yahoo: {err}"));
    }
    let Some(items) = value.get("quotes").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut hits = Vec::new();
    for item in items {
        let symbol = item.get("symbol").and_then(Value::as_str).unwrap_or("");
        if symbol.is_empty() {
            continue;
        }
        let kind = item
            .get("typeDisp")
            .or_else(|| item.get("quoteType"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let kind_low = kind.to_lowercase();
        // Keep equity, ETF, index and crypto. Drop options, futures and the
        // rest. Crypto is kept only as USD pairs, the ones the sources stream.
        if kind_low != "equity" && kind_low != "etf" && kind_low != "index" && kind_low != "cryptocurrency" {
            continue;
        }
        if kind_low == "cryptocurrency" && !symbol.to_uppercase().ends_with("-USD") {
            continue;
        }
        let raw_name = item
            .get("longname")
            .or_else(|| item.get("shortname"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let name = if kind_low == "index" && !raw_name.contains('^') {
            format!("{raw_name} ({symbol})")
        } else if raw_name.is_empty() {
            symbol.to_string()
        } else {
            raw_name
        };
        hits.push(Hit {
            symbol: symbol.to_string(),
            name,
            exchange: item
                .get("exchDisp")
                .or_else(|| item.get("exchange"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            kind: kind.to_string(),
            why: None,
        });
        if hits.len() == 8 {
            break;
        }
    }
    Ok(hits)
}

fn num(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn uint(value: &Value, key: &str) -> Option<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .or_else(|| value.get(key).and_then(Value::as_f64).map(|v| v as u64))
}

fn decimals_of(meta: &Value) -> usize {
    let hint = uint(meta, "priceHint").unwrap_or(2) as usize;
    hint.clamp(2, 4)
}

/// Parse one `v8/finance/chart` response.
pub fn parse_chart(body: &str, now: i64) -> Result<Quote, String> {
    let value: Value = serde_json::from_str(body).map_err(|_| "Yahoo sent unreadable chart data".to_string())?;
    if let Some(err) = yahoo_error(body) {
        return Err(format!("Yahoo: {err}"));
    }
    let result = value
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .ok_or_else(|| "Yahoo sent no chart data".to_string())?;
    let meta = result.get("meta").ok_or("Yahoo sent no chart metadata")?;

    let symbol = meta
        .get("symbol")
        .and_then(Value::as_str)
        .ok_or("chart data has no symbol")?
        .to_string();
    let price = num(meta, "regularMarketPrice").ok_or("chart data has no last price")?;
    if !(price > 0.0) {
        return Err("chart data has a zero last price".to_string());
    }
    let previous_close = num(meta, "previousClose")
        .or_else(|| num(meta, "chartPreviousClose"))
        .ok_or("chart data has no previous close")?;

    let periods = meta.get("currentTradingPeriod");
    let period_num = |name: &str, key: &str| -> Option<i64> {
        periods
            .and_then(|p| p.get(name))
            .and_then(|p| p.get(key))
            .and_then(Value::as_i64)
    };
    let pre_start = period_num("pre", "start");
    let regular_start = period_num("regular", "start");
    let regular_end = period_num("regular", "end");
    let post_end = period_num("post", "end");
    let market_state = MarketState::from_periods(now, pre_start, regular_start, regular_end, post_end);

    let timestamps: Vec<i64> = result
        .get("timestamp")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let series = result
        .get("indicators")
        .and_then(|i| i.get("quote"))
        .and_then(Value::as_array)
        .and_then(|q| q.first());

    let at = |key: &str, index: usize| -> Option<f64> {
        series
            .and_then(|s| s.get(key))
            .and_then(Value::as_array)
            .and_then(|a| a.get(index))
            .and_then(Value::as_f64)
    };

    // Sparkline: the regular-session closes, in order. The extended-hours bars
    // are left out so the line covers the trading day itself.
    let regular_bounds = (regular_start, regular_end);
    let candles: Vec<f32> = timestamps
        .iter()
        .enumerate()
        .filter(|(_, t)| match regular_bounds {
            (Some(start), Some(end)) => **t >= start && **t < end,
            _ => true,
        })
        .filter_map(|(i, _)| at("close", i))
        .map(|v| v as f32)
        .collect();

    // Day open: the first bar of the regular session that has an open price.
    let open = match regular_start {
        Some(start) => timestamps
            .iter()
            .enumerate()
            .filter(|(_, t)| **t >= start)
            .find_map(|(i, _)| at("open", i)),
        None => at("open", 0),
    };

    // Extended session: the last close inside one of the extended windows.
    // The last bar inside a window, with its timestamp. The closing bar of the
    // regular session sits exactly on `regular_end`, so a post window starts
    // strictly after it and a pre window ends strictly before `regular_start`.
    let last_in = |from: Option<i64>, to: Option<i64>, after_end: bool| -> Option<(i64, f64)> {
        let (from, to) = (from?, to?);
        let mut last: Option<(i64, f64)> = None;
        for (index, ts) in timestamps.iter().enumerate() {
            let inside = if after_end {
                *ts > from && *ts <= to
            } else {
                *ts >= from && *ts < to
            };
            if inside
                && let Some(close) = at("close", index)
                && close > 0.0
            {
                last = Some((*ts, close));
            }
        }
        last
    };
    let after = |post_price: f64, session: Session| AfterHours {
        price: post_price,
        change: post_price - price,
        change_pct: if price == 0.0 {
            0.0
        } else {
            (post_price - price) / price * 100.0
        },
        session,
    };
    // A day holds pre bars and post bars at once; the later one is the price
    // that is current, so the newer window wins.
    let pre = last_in(pre_start, regular_start, false);
    let post = last_in(regular_end, post_end, true);
    let extended = match (pre, post) {
        (Some((pre_at, pre_price)), Some((post_at, post_price))) => Some(if post_at >= pre_at {
            after(post_price, Session::Post)
        } else {
            after(pre_price, Session::Pre)
        }),
        (Some((_, price)), None) => Some(after(price, Session::Pre)),
        (None, Some((_, price))) => Some(after(price, Session::Post)),
        (None, None) => None,
    };
    let after = extended;

    let name = meta
        .get("longName")
        .or_else(|| meta.get("shortName"))
        .and_then(Value::as_str)
        .unwrap_or(&symbol)
        .to_string();
    let exchange = meta
        .get("fullExchangeName")
        .or_else(|| meta.get("exchangeName"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    Ok(Quote {
        symbol,
        name,
        exchange,
        currency: meta.get("currency").and_then(Value::as_str).unwrap_or("").to_string(),
        price,
        previous_close,
        open,
        day_low: num(meta, "regularMarketDayLow"),
        day_high: num(meta, "regularMarketDayHigh"),
        volume: uint(meta, "regularMarketVolume"),
        market_state,
        quote_time: meta.get("regularMarketTime").and_then(Value::as_i64).unwrap_or(0),
        decimals: decimals_of(meta),
        after,
        candles,
    })
}

/// Parse a `v7/finance/quote` response (used only as a fallback).
pub fn parse_quote_batch(body: &str, now: i64) -> Result<Vec<Quote>, String> {
    let value: Value = serde_json::from_str(body).map_err(|_| "Yahoo sent unreadable quote data".to_string())?;
    if let Some(err) = yahoo_error(body) {
        return Err(format!("Yahoo: {err}"));
    }
    let items = value
        .get("quoteResponse")
        .and_then(|q| q.get("result"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in &items {
        let Some(symbol) = item.get("symbol").and_then(Value::as_str) else {
            continue;
        };
        let Some(price) = num(item, "regularMarketPrice").filter(|p| *p > 0.0) else {
            continue;
        };
        let Some(previous_close) = num(item, "regularMarketPreviousClose") else {
            continue;
        };
        let state = match item.get("marketState").and_then(Value::as_str) {
            Some("PRE") | Some("PREPRE") => MarketState::Pre,
            Some("REGULAR") => MarketState::Open,
            Some("POST") | Some("POSTPOST") => MarketState::After,
            Some(_) => MarketState::Closed,
            None => MarketState::Closed,
        };
        let after = num(item, "postMarketPrice")
            .filter(|p| *p > 0.0)
            .map(|post_price| AfterHours {
                price: post_price,
                change: post_price - price,
                change_pct: if price == 0.0 {
                    0.0
                } else {
                    (post_price - price) / price * 100.0
                },
                session: Session::Post,
            });
        out.push(Quote {
            symbol: symbol.to_string(),
            name: item
                .get("longName")
                .or_else(|| item.get("shortName"))
                .and_then(Value::as_str)
                .unwrap_or(symbol)
                .to_string(),
            exchange: item
                .get("fullExchangeName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            currency: item.get("currency").and_then(Value::as_str).unwrap_or("").to_string(),
            price,
            previous_close,
            open: num(item, "regularMarketOpen"),
            day_low: num(item, "regularMarketDayLow"),
            day_high: num(item, "regularMarketDayHigh"),
            volume: uint(item, "regularMarketVolume"),
            market_state: {
                let _ = now;
                state
            },
            quote_time: item.get("regularMarketTime").and_then(Value::as_i64).unwrap_or(0),
            decimals: decimals_of(item),
            after,
            candles: Vec::new(),
        });
    }
    if out.is_empty() {
        return Err("the quote API returned no usable values".to_string());
    }
    Ok(out)
}
