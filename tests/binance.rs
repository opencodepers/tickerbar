//! Binance tests: a local REST fake and a local miniTicker socket, no network.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tickerbar::app::App;
use tickerbar::binance;
use tickerbar::config::{Config, StockCfg};
use tickerbar::model::{MarketState, Quote};
use tickerbar::worker::{self, Feed, FeedCfg};
use tokio_tungstenite::tungstenite::Message as WsMessage;

/// A tiny HTTP server: one request, a canned answer, then close.
fn http(reply: impl Fn(&str) -> (u16, String) + Send + Sync + 'static) -> (String, Receiver<String>) {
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
            let (status, body) = reply(&request);
            let response = format!(
                "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}"), seen)
}

/// A fake miniTicker socket: one connection, then the scripted frames. The
/// client sends nothing, so the frames follow the handshake at once.
fn socket(script: impl Fn() -> Vec<String> + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            use futures_util::SinkExt;
            let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                return;
            };
            for line in script() {
                if ws.send(WsMessage::text(line)).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
    });
    format!("ws://{addr}")
}

fn canned(symbol: &str) -> Quote {
    Quote {
        symbol: symbol.to_string(),
        name: "Canned Inc.".to_string(),
        exchange: "TEST".to_string(),
        currency: "USD".to_string(),
        price: 55.5,
        previous_close: 54.0,
        open: None,
        day_low: None,
        day_high: None,
        volume: None,
        market_state: MarketState::Open,
        quote_time: 0,
        decimals: 2,
        after: None,
        candles: Vec::new(),
    }
}

fn feed(binance_base: &str) -> FeedCfg {
    FeedCfg {
        feed: Feed::Yahoo,
        base: "https://app.chartswatcher.com".to_string(),
        binance: binance_base.to_string(),
        user: String::new(),
        key: String::new(),
        config: String::new(),
    }
}

fn mini_ticker(price: &str, open: &str) -> String {
    format!(
        r#"{{"stream":"btcusdt@miniTicker","data":{{"e":"24hrMiniTicker","s":"BTCUSDT","c":"{price}","o":"{open}"}}}}"#
    )
}

#[test]
fn a_mini_ticker_event_sets_the_price_change_and_pct() {
    let url = binance::stream_url(binance::STREAMS, &["BTCUSDT".to_string(), "SOLUSDT".to_string()]);
    assert_eq!(
        url,
        "wss://stream.binance.com:9443/stream?streams=btcusdt@miniTicker/solusdt@miniTicker"
    );
    let payload = mini_ticker("101.5", "100.0");
    let base = socket(move || vec![payload.clone()]);
    let ticker = binance::Socket::connect_at(&base, vec!["BTCUSDT".to_string()]);

    let until = Instant::now() + Duration::from_secs(5);
    let mut tick = None;
    while Instant::now() < until && tick.is_none() {
        if let Ok(binance::Event::Tick(found)) = ticker.events.recv_timeout(Duration::from_millis(100)) {
            tick = Some(found);
        }
    }
    let tick = tick.expect("the miniTicker event");
    assert_eq!(tick.pair, "BTCUSDT");
    assert!((tick.price - 101.5).abs() < 1e-9);
    assert!((tick.change - 1.5).abs() < 1e-9);
    assert!((tick.pct - 1.5).abs() < 1e-9);

    let mut cfg = Config::default();
    cfg.stocks = vec![StockCfg::new("BTC-USD", "Bitcoin USD")];
    let mut app = App::with_config(cfg);
    app.apply_binance_tick(&tick, 1.0, 1_700_000_000);
    let quote = app.entries[0].quote.as_ref().expect("the live coin price");
    assert_eq!(quote.price, 101.5);
    assert!((quote.previous_close - 100.0).abs() < 1e-9);
}

#[test]
fn a_rest_answer_fills_a_coin_with_no_socket_event() {
    let body = r#"[{"symbol":"BTCUSDT","lastPrice":"101.50","priceChange":"1.50","priceChangePercent":"1.50","prevClosePrice":"100.00"}]"#;
    let (base, seen) = http(move |_| (200, body.to_string()));
    let results = worker::fetch_batch_with(
        &binance::agent(),
        &feed(&base),
        &["BTC-USD".to_string()],
        0,
        |_, symbol, _| Err(format!("Yahoo must not answer {symbol}")),
    );
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].feed, Feed::Binance);
    let quote = results[0].result.clone().expect("the Binance quote");
    assert_eq!(quote.symbol, "BTC-USD");
    assert_eq!(quote.price, 101.5);
    assert_eq!(quote.previous_close, 100.0);

    let request = seen.recv().expect("the ticker request");
    let line = request.lines().next().unwrap_or_default();
    assert!(line.starts_with("GET /api/v3/ticker/24hr?symbols="), "{line}");
    assert!(line.contains("%5B%22BTCUSDT%22%5D"), "{line}");
}

#[test]
fn a_coin_missing_from_binance_falls_through_to_yahoo() {
    let (base, _seen) = http(move |_| (200, "[]".to_string()));
    let results = worker::fetch_batch_with(
        &binance::agent(),
        &feed(&base),
        &["SOL-USD".to_string()],
        0,
        |_, symbol, _| Ok(canned(symbol)),
    );
    assert_eq!(results[0].feed, Feed::Yahoo);
    assert_eq!(results[0].result.as_ref().map(|q| q.price), Ok(55.5));
}

#[test]
fn a_stock_never_asks_binance() {
    let (base, seen) = http(move |_| (200, "[]".to_string()));
    let results = worker::fetch_batch_with(
        &binance::agent(),
        &feed(&base),
        &["AAPL".to_string()],
        0,
        |_, symbol, _| Ok(canned(symbol)),
    );
    assert_eq!(results[0].feed, Feed::Yahoo);
    assert!(seen.try_recv().is_err(), "no Binance request for a stock");
}

#[test]
fn the_data_row_says_binance_when_the_coin_socket_is_live() {
    assert_eq!(binance::State::Live.word(), "Binance");
    assert_eq!(binance::State::Connecting.word(), "Connecting");
    assert_eq!(binance::State::Off.word(), "off");
}

#[test]
fn the_pair_map_covers_every_crypto_symbol_in_the_list() {
    let mut missing = Vec::new();
    for mark in tickerbar::universe::SYMBOLS.iter().filter(|mark| mark.kind == "crypto") {
        if binance::pair(mark.ticker).is_none() {
            missing.push(mark.ticker);
        }
    }
    assert!(missing.is_empty(), "these coins have no Binance pair: {missing:?}");

    for (symbol, pair) in [
        ("BTC-USD", "BTCUSDT"),
        ("ETH-USD", "ETHUSDT"),
        ("SOL-USD", "SOLUSDT"),
        ("XRP-USD", "XRPUSDT"),
        ("DOGE-USD", "DOGEUSDT"),
        ("ADA-USD", "ADAUSDT"),
        ("AVAX-USD", "AVAXUSDT"),
        ("LINK-USD", "LINKUSDT"),
        ("LTC-USD", "LTCUSDT"),
        ("BCH-USD", "BCHUSDT"),
        ("DOT-USD", "DOTUSDT"),
        ("TON-USD", "TONUSDT"),
        ("SUI-USD", "SUIUSDT"),
        ("TRX-USD", "TRXUSDT"),
        ("SHIB-USD", "SHIBUSDT"),
        ("BNB-USD", "BNBUSDT"),
        ("NEAR-USD", "NEARUSDT"),
        ("APT-USD", "APTUSDT"),
        ("ARB-USD", "ARBUSDT"),
        ("OP-USD", "OPUSDT"),
        ("INJ-USD", "INJUSDT"),
        ("TIA-USD", "TIAUSDT"),
    ] {
        assert_eq!(binance::pair(symbol), Some(pair), "{symbol}");
        assert_eq!(binance::coin(pair), Some(symbol), "{pair}");
    }
}
