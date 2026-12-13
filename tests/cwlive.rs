//! The ChartsWatcher socket tests: a local `tokio_tungstenite` fake server.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tickerbar::app::App;
use tickerbar::config::{Config, Source, StockCfg};
use tickerbar::cwlive::{self, Columns, Event, State};
use tokio_tungstenite::tungstenite::Message as WsMessage;

const KEY: &str = "sk-live-secret-9";

/// A fake server: it takes one connection, reads the subscribe frame, sends
/// the scripted lines, then holds the socket open.
fn fake(script: impl Fn(&str) -> Vec<String> + Send + 'static) -> (String, Receiver<String>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            use futures_util::{SinkExt, StreamExt};
            let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
                return;
            };
            let Some(Ok(WsMessage::Text(text))) = socket.next().await else {
                return;
            };
            let _ = tx.send(text.to_string());
            for line in script(&text) {
                if socket.send(WsMessage::text(line)).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // Keep the socket open: a closed one would reconnect to nobody.
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
    });
    (format!("ws://{addr}"), rx)
}

/// The vendor's confirm, with real column names.
fn confirm() -> String {
    r#"{"@type":"ToplistConfirm","success":true,"action":"subscribe","config_id":"cfg-42",
        "column_desc":[
          {"position":0,"key":"SymbolColumn","name":"Symbol","width":8.67},
          {"position":1,"key":"PriceNOOPTION","name":"Price ($)","width":9.5},
          {"position":2,"key":"ChangeNOOPTION","name":"Change","width":8.0},
          {"position":3,"key":"ChangePct","name":"Change %","width":8.0}]}"#
        .replace('\n', " ")
}

fn update(price: &str, change: &str, pct: &str) -> String {
    format!(
        r##"{{"@type":"ToplistUpdate","config_id":"cfg-42","rows":[{{"color":"#fff","symbol":"AAPL","columns":[
            {{"key":"SymbolColumn","value":"AAPL"}},
            {{"key":"PriceNOOPTION","value":"{price}"}},
            {{"key":"ChangeNOOPTION","value":"{change}"}},
            {{"key":"ChangePct","value":"{pct}"}}]}}]}}"##
    )
    .replace('\n', " ")
}

fn next(ticker: &cwlive::Ticker, what: &str) -> Event {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Ok(event) = ticker.events.recv_timeout(Duration::from_millis(100)) {
            return event;
        }
    }
    panic!("no {what} event");
}

fn columns_of(ticker: &cwlive::Ticker) -> Columns {
    loop {
        match next(ticker, "columns") {
            Event::Columns(columns) => return columns,
            Event::State(_) => {}
            Event::Row(_) | Event::Error { .. } => {}
        }
    }
}

#[test]
fn a_subscribe_sends_the_exact_json() {
    let (base, seen) = fake(|_| vec![]);
    let ticker = cwlive::Ticker::connect(&base, "u-1", KEY, "cfg-42");
    let text = seen.recv_timeout(Duration::from_secs(5)).expect("the subscribe frame");
    assert_eq!(text, r#"{"@type":"Toplist","config_id":"cfg-42","action":"subscribe"}"#);
    drop(ticker);
}

#[test]
fn a_confirm_fills_the_price_map() {
    let (base, _seen) = fake(|_| vec![confirm()]);
    let ticker = cwlive::Ticker::connect(&base, "u-1", KEY, "cfg-42");
    let columns = columns_of(&ticker);
    assert_eq!(columns.price.as_deref(), Some("PriceNOOPTION"));
    assert_eq!(columns.change.as_deref(), Some("ChangeNOOPTION"));
    assert_eq!(columns.pct.as_deref(), Some("ChangePct"));
    assert!(columns.missing().is_none());
}

#[test]
fn an_update_puts_the_price_and_change_into_the_bar() {
    let (base, _seen) = fake(|_| vec![confirm(), update("100.11 $", "+1.00", "+1.01%")]);
    let ticker = cwlive::Ticker::connect(&base, "u-1", KEY, "cfg-42");
    let _ = columns_of(&ticker);
    let row = loop {
        match next(&ticker, "row") {
            Event::Row(row) => break row,
            Event::State(_) | Event::Columns(_) | Event::Error { .. } => {}
        }
    };
    assert_eq!(row.symbol, "AAPL");
    assert_eq!(row.price, Some(100.11));
    assert_eq!(row.change, Some(1.0));
    assert_eq!(row.pct, Some(1.01));

    let mut cfg = Config::default();
    cfg.source = Source::ChartsWatcher;
    cfg.stocks = vec![StockCfg::new("AAPL", "Apple Inc.")];
    let mut app = App::with_config(cfg);
    app.apply_cw_row(&row, 1.0, 1_700_000_000);
    let quote = app.entries[0].quote.as_ref().expect("the LIVE price");
    assert_eq!(quote.price, 100.11);
    assert!((quote.previous_close - 99.11).abs() < 1e-9);
    assert!((quote.change() - 1.0).abs() < 1e-6);
}

#[test]
fn a_toplist_value_with_currency_and_commas_parses() {
    let systems = [
        ("0.11 $", 0.11),
        ("+1,234.00", 1234.0),
        ("-2.31%", -2.31),
        (" 338.65 ", 338.65),
    ];
    for (text, want) in systems {
        let value = serde_json::Value::String(text.to_string());
        assert_eq!(cwlive::number(&value), Some(want), "{text}");
    }
}

#[test]
fn a_keep_alive_changes_nothing() {
    let alive = r#"{"@type":"KeepAlive"}"#.to_string();
    let (base, _seen) = fake(move |_| vec![confirm(), alive.clone()]);
    let ticker = cwlive::Ticker::connect(&base, "u-1", KEY, "cfg-42");
    let _ = columns_of(&ticker);
    // Two seconds of reading: no row, no error, and the state stays Live.
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if let Ok(event) = ticker.events.recv_timeout(Duration::from_millis(100)) {
            match event {
                Event::State(State::Live) => {}
                Event::State(other) => panic!("KeepAlive changed the state to {other:?}"),
                Event::Row(_) => panic!("KeepAlive must not make a row"),
                Event::Error { .. } => panic!("KeepAlive must not be an error"),
                Event::Columns(_) => {}
            }
        }
    }
}

#[test]
fn an_error_switches_to_polling() {
    let error = r#"{"@type":"Error","code":400,"msg":"invalid message format"}"#.to_string();
    let (base, _seen) = fake(move |_| vec![confirm(), error.clone()]);
    let ticker = cwlive::Ticker::connect(&base, "u-1", KEY, "cfg-42");
    let mut saw_error = false;
    let mut saw_polling = false;
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until && !(saw_error && saw_polling) {
        let Ok(event) = ticker.events.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        match event {
            Event::Error { code, msg } => {
                assert_eq!(code, 400);
                assert_eq!(msg, "invalid message format");
                saw_error = true;
            }
            Event::State(State::Polling { .. }) => saw_polling = true,
            _ => {}
        }
    }
    assert!(saw_error, "the error line was not reported");
    assert!(saw_polling, "the state did not fall back to Polling");
}

#[test]
fn the_key_never_appears_in_any_log_string() {
    // A port with no listener: the connect fails and the thread logs why.
    let dead = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = dead.local_addr().expect("addr").port();
    drop(dead);
    let ticker = cwlive::Ticker::connect(&format!("ws://127.0.0.1:{port}"), "u-1", KEY, "cfg-42");
    let until = Instant::now() + Duration::from_secs(8);
    let mut lines = ticker.lines();
    while lines.is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
        lines = ticker.lines();
    }
    assert!(!lines.is_empty(), "the failed connect wrote no line");
    for line in &lines {
        assert!(!line.contains(KEY), "{line}");
    }
    assert!(!format!("{ticker:?}").contains(KEY));
    assert!(!format!("{:?}", cwlive::url(cwlive::HOST, "u-1", KEY)).is_empty());

    // An echoing server must not get the key onto the screen either.
    let whisper = format!(r#"{{"@type":"Error","code":500,"msg":"bad {KEY}"}}"#);
    let (base, _seen) = fake(move |_| vec![confirm(), whisper.clone()]);
    let ticker = cwlive::Ticker::connect(&base, "u-1", KEY, "cfg-42");
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        if let Ok(Event::Error { msg, .. }) = ticker.events.recv_timeout(Duration::from_millis(100)) {
            assert!(!msg.contains(KEY), "{msg}");
            break;
        }
    }
    for line in ticker.lines() {
        assert!(!line.contains(KEY), "{line}");
    }
}
