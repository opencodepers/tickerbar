//! ChartsWatcher tests: a local fake server, no key, no real network.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tickerbar::cw;
use tickerbar::model::{MarketState, Quote};
use tickerbar::worker::{self, Feed, FeedCfg};

const TOKEN: &str = "sk-secret-123";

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

fn status_error(code: u16) -> String {
    let server = fake(
        move |_| {
            (
                code,
                r#"{"type":"urn:chartswatcher:api:v2:error","title":"Nope","status":401}"#.to_string(),
            )
        },
        Duration::ZERO,
    );
    cw::fetch_quote(&cw::agent(), &server.base, TOKEN, "abc", "AAPL", 0).expect_err("an error")
}

fn feed(base: &str) -> FeedCfg {
    FeedCfg {
        feed: Feed::ChartsWatcher,
        base: base.to_string(),
        token: TOKEN.to_string(),
        config: "abc".to_string(),
    }
}

#[test]
fn a_good_answer_gives_the_quote_and_the_config_list() {
    let server = fake(
        |request| {
            if request.contains("/api/v2/stock-infos/abc/data/AAPL") {
                (
                    200,
                    r#"{"symbol":"AAPL","name":"Apple Inc.","price":191.25,"previousClose":190.0,"open":190.5,"dayHigh":192.0,"dayLow":189.4,"volume":1234,"currency":"USD","time":1797020000}"#.to_string(),
                )
            } else {
                (200, r#"{"content":[{"id":"abc","name":"Daily AAPL"}]}"#.to_string())
            }
        },
        Duration::ZERO,
    );
    let agent = cw::agent();
    let configs = cw::fetch_configs(&agent, &server.base, TOKEN).expect("configs");
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].id, "abc");
    assert_eq!(configs[0].name, "Daily AAPL");

    let quote = cw::fetch_quote(&agent, &server.base, TOKEN, "abc", "AAPL", 0).expect("quote");
    assert_eq!(quote.symbol, "AAPL");
    assert_eq!(quote.price, 191.25);
    assert_eq!(quote.previous_close, 190.0);
    assert_eq!(quote.day_high, Some(192.0));
    assert_eq!(quote.volume, Some(1234));
    assert_eq!(quote.quote_time, 1_797_020_000);

    // The exact request: path and bearer header.
    let list = server.seen.recv().expect("the list request");
    assert!(list.starts_with("GET /api/v2/stock-infos?page=0&size=50 "), "{list}");
    assert!(list.to_lowercase().contains("authorization: bearer sk-secret-123"));
    let data = server.seen.recv().expect("the data request");
    assert!(data.starts_with("GET /api/v2/stock-infos/abc/data/AAPL "), "{data}");
}

#[test]
fn a_bad_token_is_a_plain_line() {
    let err = status_error(401);
    assert!(err.contains("401"), "{err}");
    assert!(err.to_lowercase().contains("token"), "{err}");
}

#[test]
fn a_wrong_scope_is_a_plain_line() {
    let err = status_error(403);
    assert!(err.contains("403"), "{err}");
    assert!(err.contains("config:read"), "{err}");
}

#[test]
fn an_unknown_symbol_or_config_is_a_plain_line() {
    let err = status_error(404);
    assert!(err.contains("404"), "{err}");
    assert!(err.contains("id or symbol"), "{err}");
}

#[test]
fn a_timeout_falls_back_to_yahoo_and_says_so() {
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
    assert!(!reason.contains(TOKEN));
}

#[test]
fn the_token_never_appears_in_a_message() {
    for code in [401, 403, 404, 500] {
        let err = status_error(code);
        assert!(!err.contains(TOKEN), "{err}");
    }
    // Even a body that echoes the token is cleaned.
    let server = fake(
        move |_| (401, format!(r#"{{"detail":"bad token {TOKEN}"}}"#)),
        Duration::ZERO,
    );
    let err = cw::fetch_quote(&cw::agent(), &server.base, TOKEN, "abc", "AAPL", 0).expect_err("an error");
    assert!(!err.contains(TOKEN), "{err}");
    assert!(err.contains(cw::REDACTED), "{err}");
    assert_eq!(cw::redact("x sk-secret-123 y", TOKEN), "x •••• y");
}

#[test]
fn a_yahoo_source_never_calls_chartswatcher() {
    let server = fake(|_| (200, "{}".to_string()), Duration::ZERO);
    let mut cfg = feed(&server.base);
    cfg.feed = Feed::Yahoo;
    let result = worker::fetch_symbol_with(&cw::agent(), &cfg, "AAPL", 0, |_, symbol, _| Ok(canned(symbol)));
    assert_eq!(result.feed, Feed::Yahoo);
    assert!(result.fallback.is_none());
    assert!(server.seen.try_recv().is_err(), "no request must go out");
}
