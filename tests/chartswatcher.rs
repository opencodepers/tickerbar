//! ChartsWatcher tests: a local fake server, no key, no real network.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tickerbar::cw;
use tickerbar::model::{MarketState, Quote};
use tickerbar::worker::{self, Feed, FeedCfg};

const KEY: &str = "sk-secret-123";
const USER: &str = "u-1";

struct Fake {
    base: String,
    seen: Receiver<String>,
}

/// A tiny HTTP server: one request per connection, a canned answer, then close.
fn fake(reply: impl Fn(&str) -> (u16, String) + Send + Sync + 'static, delay: Duration) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (tx, seen) = channel();
    let reply = Arc::new(reply);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
            let mut buf = [0u8; 8192];
            let read = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..read]).to_string();
            let _ = tx.send(request.clone());
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
            let (status, body) = reply(&request);
            let response = format!(
                "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    Fake {
        base: format!("http://{addr}"),
        seen,
    }
}

fn canned(symbol: &str) -> Quote {
    Quote {
        symbol: symbol.to_string(),
        name: "Canned Inc.".to_string(),
        exchange: "TEST".to_string(),
        currency: "USD".to_string(),
        price: 55.5,
        previous_close: 54.0,
        open: Some(54.5),
        day_low: Some(53.0),
        day_high: Some(56.0),
        volume: Some(1000),
        market_state: MarketState::Open,
        quote_time: 0,
        decimals: 2,
        after: None,
        candles: Vec::new(),
    }
}

fn feed(base: &str) -> FeedCfg {
    FeedCfg {
        feed: Feed::ChartsWatcher,
        base: base.to_string(),
        binance: tickerbar::binance::API.to_string(),
        user: USER.to_string(),
        key: KEY.to_string(),
        config: "abc".to_string(),
    }
}

/// The v1 answer for one chart list: AAPL has price, change and percent,
/// MSFT has a price but no change.
fn toplist_body() -> String {
    r##"{"config_id":"abc","rows":[
        {"symbol":"AAPL","color":"#123456","columns":[
            {"key":"price","value":"338.65","color":"#fff","text_color":"#000"},
            {"key":"day_change","value":"+1.20","color":"#fff","text_color":"#000"},
            {"key":"change_pct","value":"0.36%","color":"#fff","text_color":"#000"}]},
        {"symbol":"MSFT","columns":[{"key":"last","value":"410.10"}]}
    ]}"##
        .to_string()
}

fn one_symbol(server: &Fake, symbol: &str) -> worker::QuoteResult {
    worker::fetch_symbol_with(&cw::agent(), &feed(&server.base), symbol, 0, |_, symbol, _| {
        Ok(canned(symbol))
    })
}

fn status_error(code: u16) -> String {
    let server = fake(move |_| (code, r#"{"error":"nope"}"#.to_string()), Duration::ZERO);
    one_symbol(&server, "AAPL").fallback.expect("a fallback reason")
}

#[test]
fn a_good_answer_fills_a_price_from_a_row_column() {
    let server = fake(
        |request| {
            if request.contains("/data/v1/lasttoplist") {
                (200, toplist_body())
            } else {
                (200, r#"{"symbols":["AAPL","MSFT"]}"#.to_string())
            }
        },
        Duration::ZERO,
    );
    let symbols = vec!["AAPL".to_string(), "MSFT".to_string(), "NVDA".to_string()];
    let results = worker::fetch_batch_with(&cw::agent(), &feed(&server.base), &symbols, 0, |_, symbol, _| {
        Ok(canned(symbol))
    });
    assert_eq!(results.len(), 3);

    let aapl = &results[0];
    assert_eq!(aapl.feed, Feed::ChartsWatcher, "the toplist answered");
    let quote = aapl.result.clone().expect("the AAPL quote");
    assert_eq!(quote.symbol, "AAPL");
    assert_eq!(quote.price, 338.65);
    assert_eq!(quote.previous_close, 337.45);
    assert!(aapl.fallback.is_none());

    // No change column: a plain line, and Yahoo answers.
    let msft = &results[1];
    assert_eq!(msft.feed, Feed::Yahoo);
    let reason = msft.fallback.clone().expect("a reason");
    assert!(reason.contains("change"), "{reason}");
    assert_eq!(msft.result.as_ref().map(|q| q.price), Ok(55.5));

    // No row for the symbol: a plain line, and Yahoo answers.
    let nvda = &results[2];
    assert_eq!(nvda.feed, Feed::Yahoo);
    assert!(nvda.fallback.clone().expect("a reason").contains("no row"));

    // The exact request: the v1 path, and the auth in the query string.
    let request = server.seen.recv().expect("the toplist request");
    let line = request.lines().next().unwrap_or_default();
    assert!(line.starts_with("GET /data/v1/lasttoplist?"), "{line}");
    assert!(line.contains(&format!("user_id={USER}")), "{line}");
    assert!(line.contains(&format!("api_key={KEY}")), "{line}");
    assert!(line.contains("config_id=abc"), "{line}");
    assert!(!request.to_lowercase().contains("authorization:"), "{request}");
}

#[test]
fn the_symbols_call_checks_the_user_id_and_key() {
    let server = fake(
        |_| (200, r#"{"symbols":["AAPL","MSFT","NVDA"]}"#.to_string()),
        Duration::ZERO,
    );
    let count = cw::check(&cw::agent(), &server.base, USER, KEY).expect("the auth check");
    assert_eq!(count, 3);
    let request = server.seen.recv().expect("the symbols request");
    let line = request.lines().next().unwrap_or_default();
    assert!(line.starts_with("GET /data/v1/symbols?"), "{line}");
    assert!(line.contains("user_id=u-1"), "{line}");
    assert!(line.contains("api_key=sk-secret-123"), "{line}");
    let symbols = cw::fetch_symbols(&cw::agent(), &server.base, USER, KEY).expect("the list");
    assert_eq!(symbols, vec!["AAPL", "MSFT", "NVDA"]);
}

#[test]
fn a_bad_user_id_or_key_is_a_plain_line() {
    let err = status_error(401);
    assert!(err.contains("401"), "{err}");
    assert!(err.to_lowercase().contains("user id"), "{err}");
}

#[test]
fn a_plan_without_api_access_is_a_plain_line() {
    let err = status_error(403);
    assert!(err.contains("403"), "{err}");
    assert!(err.to_lowercase().contains("plan"), "{err}");
}

#[test]
fn a_slow_answer_falls_back_to_yahoo_and_says_so() {
    // The server reads the request and never answers in time.
    let server = fake(|_| (200, "{}".to_string()), Duration::from_secs(2));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_millis(300)).build();
    let result = worker::fetch_symbol_with(&agent, &feed(&server.base), "AAPL", 0, |_, symbol, _| {
        Ok(canned(symbol))
    });
    assert_eq!(result.feed, Feed::Yahoo, "Yahoo answered instead");
    let quote = result.result.expect("the Yahoo quote");
    assert_eq!(quote.price, 55.5);
    let reason = result.fallback.expect("a reason for the fallback");
    assert!(
        reason.to_lowercase().contains("time") || reason.contains("ChartsWatcher"),
        "{reason}"
    );
    assert!(!reason.contains(KEY));
}

#[test]
fn the_key_never_appears_in_a_message() {
    for code in [401, 403, 404, 429, 500] {
        let err = status_error(code);
        assert!(!err.contains(KEY), "{err}");
    }
    // Even a body that echoes the key is cleaned.
    let server = fake(
        move |_| (401, format!(r#"{{"detail":"bad key {KEY}"}}"#)),
        Duration::ZERO,
    );
    let err = cw::fetch_toplist(&cw::agent(), &server.base, USER, KEY, "abc").expect_err("an error");
    assert!(!err.contains(KEY), "{err}");
    assert_eq!(cw::redact("x sk-secret-123 y", KEY), "x •••• y");
    let url = cw::toplist_url(cw::BASE, USER, KEY, "abc");
    assert!(!cw::shown(&url, KEY).contains(KEY));
}

#[test]
#[test]
fn parse_real_chartswatcher_toplist_rows() {
    let body = std::fs::read_to_string("docs/checks/gainers-raw.json").unwrap();
    let rows = cw::parse_toplist(&body).unwrap();
    assert!(rows.len() > 10, "{}", rows.len());
    assert!(rows.iter().all(|row| row.pct.is_some()));
    assert!(rows.iter().all(|row| row.price.unwrap_or(0.0) > 0.0));
}

fn a_yahoo_source_never_calls_chartswatcher() {
    let server = fake(|_| (200, "{}".to_string()), Duration::ZERO);
    let mut cfg = feed(&server.base);
    cfg.feed = Feed::Yahoo;
    let result = worker::fetch_symbol_with(&cw::agent(), &cfg, "AAPL", 0, |_, symbol, _| Ok(canned(symbol)));
    assert_eq!(result.feed, Feed::Yahoo);
    assert!(result.fallback.is_none());
    assert!(server.seen.try_recv().is_err(), "no request must go out");
}
