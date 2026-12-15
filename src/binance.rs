//! Binance: the coins the bar can hold, their 24 h REST answer and one
//! miniTicker stream for all of them.
//!
//! A Yahoo-style coin symbol is mapped to a Binance pair (`BTC-USD` ->
//! `BTCUSDT`). The socket carries every pair in one connection; the REST call
//! is the cold start, and the fallback when the socket is not live.

use crate::model::{MarketState, Quote};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tungstenite::Message;
use tungstenite::stream::MaybeTlsStream;

pub const API: &str = "https://api.binance.com";
pub const STREAMS: &str = "wss://stream.binance.com:9443";
const READ_TIMEOUT: Duration = Duration::from_millis(750);

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(crate::yahoo::USER_AGENT)
        .timeout(Duration::from_secs(8))
        .build()
}

/// Yahoo-style coin symbol -> Binance pair. BNB has no Yahoo quote, so the bar
/// takes it from Binance alone.
pub const PAIRS: &[(&str, &str)] = &[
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
];

pub fn pair(symbol: &str) -> Option<&'static str> {
    let symbol = symbol.trim().to_uppercase();
    PAIRS.iter().find(|(coin, _)| *coin == symbol).map(|(_, pair)| *pair)
}

/// The bar symbol for a pair, as `BTC-USD`.
pub fn coin(pair: &str) -> Option<&'static str> {
    PAIRS
        .iter()
        .find(|(_, name)| name.eq_ignore_ascii_case(pair.trim()))
        .map(|(coin, _)| *coin)
}

/// Every pair for the coins in this list, in order and without repeats.
pub fn pairs_for(symbols: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for symbol in symbols {
        if let Some(pair) = pair(symbol) {
            let pair = pair.to_string();
            if !out.contains(&pair) {
                out.push(pair);
            }
        }
    }
    out
}

/// `wss://stream.binance.com:9443/stream?streams=btcusdt@miniTicker/solusdt@miniTicker`.
pub fn stream_url(base: &str, pairs: &[String]) -> String {
    let list: Vec<String> = pairs
        .iter()
        .map(|pair| format!("{}@miniTicker", pair.to_lowercase()))
        .collect();
    format!("{}/stream?streams={}", base.trim_end_matches('/'), list.join("/"))
}

/// `GET /api/v3/ticker/24hr?symbols=["BTCUSDT","SOLUSDT"]`, JSON encoded.
pub fn ticker_url(base: &str, pairs: &[String]) -> String {
    let json: Vec<String> = pairs.iter().map(|pair| format!("\"{pair}\"")).collect();
    format!(
        "{}/api/v3/ticker/24hr?symbols={}",
        base.trim_end_matches('/'),
        crate::cw::encode(&format!("[{}]", json.join(",")))
    )
}

/// One REST ticker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coin {
    pub pair: String,
    pub price: f64,
    pub change: f64,
    pub pct: f64,
    pub previous_close: Option<f64>,
    pub quote_volume: Option<f64>,
}

impl Coin {
    /// The bar's quote for this coin. The change sets the previous close.
    pub fn quote(&self, now: i64) -> Option<Quote> {
        if !(self.price > 0.0) {
            return None;
        }
        let symbol = coin(&self.pair)
            .map(|s| s.to_string())
            .unwrap_or_else(|| self.pair.clone());
        let previous_close = self
            .previous_close
            .filter(|close| *close > 0.0)
            .unwrap_or(self.price - self.change);
        Some(Quote {
            symbol: symbol.clone(),
            name: symbol,
            exchange: "Binance".to_string(),
            currency: "USD".to_string(),
            price: self.price,
            previous_close: if previous_close > 0.0 {
                previous_close
            } else {
                self.price
            },
            open: None,
            day_low: None,
            day_high: None,
            volume: None,
            market_state: MarketState::Open,
            quote_time: now,
            decimals: decimals_for(self.price),
            after: None,
            candles: Vec::new(),
        })
    }
}

/// Coins need more decimals than shares: SHIB trades near 0.00001.
pub fn decimals_for(price: f64) -> usize {
    if price >= 1.0 {
        2
    } else if price >= 0.01 {
        4
    } else if price >= 0.0001 {
        6
    } else {
        8
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|number| number.is_finite())
}

/// `GET /api/v3/ticker/24hr` for a list of pairs.
pub fn fetch_tickers(agent: &ureq::Agent, base: &str, pairs: &[String]) -> Result<Vec<Coin>, String> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let url = ticker_url(base, pairs);
    match agent.get(&url).set("Accept", "application/json").call() {
        Ok(response) => {
            let body = response
                .into_string()
                .map_err(|e| format!("could not read the Binance answer: {e}"))?;
            parse_tickers(&body)
        }
        Err(ureq::Error::Status(code, _)) => Err(match code {
            429 => "Binance asked us to slow down (429).".to_string(),
            418 => "Binance stopped answering (418).".to_string(),
            _ => format!("Binance answered HTTP {code}."),
        }),
        Err(ureq::Error::Transport(err)) => {
            let text = err.to_string();
            if text.contains("timed out") || text.contains("timeout") {
                Err("Binance did not answer in time.".to_string())
            } else {
                Err(format!("network: {text}"))
            }
        }
    }
}

/// A bare array of tickers. A missing field is a missing value, never a guess.
pub fn parse_tickers(body: &str) -> Result<Vec<Coin>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "Binance sent an unreadable ticker answer.".to_string())?;
    let items = value
        .as_array()
        .or_else(|| value.get("data").and_then(Value::as_array))
        .ok_or_else(|| "Binance sent no ticker rows.".to_string())?;
    let mut out = Vec::new();
    for item in items {
        let Some(pair) = item
            .get("symbol")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_uppercase())
        else {
            continue;
        };
        let Some(price) = item.get("lastPrice").and_then(number) else {
            continue;
        };
        let change = item.get("priceChange").and_then(number).unwrap_or(0.0);
        let pct = item.get("priceChangePercent").and_then(number).unwrap_or_else(|| {
            if price - change > 0.0 {
                change / (price - change) * 100.0
            } else {
                0.0
            }
        });
        out.push(Coin {
            pair,
            price,
            change,
            pct,
            previous_close: item.get("prevClosePrice").and_then(number),
            quote_volume: item.get("quoteVolume").and_then(number),
        });
    }
    if out.is_empty() {
        return Err("Binance sent no ticker rows.".to_string());
    }
    Ok(out)
}

/// `GET /api/v3/ticker/24hr` for every symbol.
pub fn fetch_all_tickers(agent: &ureq::Agent, base: &str) -> Result<Vec<Coin>, String> {
    let url = format!("{}/api/v3/ticker/24hr", base.trim_end_matches('/'));
    match agent.get(&url).set("Accept", "application/json").call() {
        Ok(response) => {
            let body = response
                .into_string()
                .map_err(|e| format!("could not read the Binance answer: {e}"))?;
            parse_tickers(&body)
        }
        Err(ureq::Error::Status(code, _)) => Err(match code {
            429 => "Binance asked us to slow down (429).".to_string(),
            418 => "Binance stopped answering (418).".to_string(),
            _ => format!("Binance answered HTTP {code}."),
        }),
        Err(ureq::Error::Transport(err)) => {
            let text = err.to_string();
            if text.contains("timed out") || text.contains("timeout") {
                Err("Binance did not answer in time.".to_string())
            } else {
                Err(format!("network: {text}"))
            }
        }
    }
}

/// Top crypto gainers: positive percent, enough quote volume, sorted high to low.
pub fn top_gainers(coins: &[Coin], min_quote_volume: f64) -> Vec<Coin> {
    let mut out: Vec<Coin> = coins
        .iter()
        .filter(|c| c.price > 0.0 && c.pct > 0.0)
        .filter(|c| c.quote_volume.unwrap_or(0.0) >= min_quote_volume)
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        b.pct
            .partial_cmp(&a.pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.truncate(10);
    out
}

/// Parse a recorded Binance 24hr answer and return the top gainers.
pub fn gainers_from_body(body: &str, min_quote_volume: f64) -> Result<Vec<Coin>, String> {
    let coins = parse_tickers(body)?;
    Ok(top_gainers(&coins, min_quote_volume))
}

/// Aliases for tests and callers.
pub fn parse_gainers(body: &str, min_quote_volume: f64) -> Result<Vec<Coin>, String> {
    gainers_from_body(body, min_quote_volume)
}
pub fn crypto_gainers(body: &str, min_quote_volume: f64) -> Result<Vec<Coin>, String> {
    gainers_from_body(body, min_quote_volume)
}

/// One miniTicker event: `c` is the last price, `o` the open, so the change and
/// the per cent follow from them.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamTick {
    pub pair: String,
    pub price: f64,
    pub change: f64,
    pub pct: f64,
}

pub fn parse_stream(text: &str) -> Option<StreamTick> {
    #[derive(Deserialize)]
    struct Data {
        s: String,
        c: String,
        o: String,
    }
    #[derive(Deserialize)]
    struct Envelope {
        data: Data,
    }
    let envelope: Envelope = serde_json::from_str(text).ok()?;
    let price = envelope.data.c.parse::<f64>().ok()?;
    let open = envelope.data.o.parse::<f64>().ok()?;
    if !(price > 0.0) || !(open > 0.0) {
        return None;
    }
    let change = price - open;
    Some(StreamTick {
        pair: envelope.data.s,
        price,
        change,
        pct: change / open * 100.0,
    })
}

/// What the coin socket is doing, for the Crypto line.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Off,
    Connecting,
    Live,
    Polling {
        reason: String,
    },
}

impl State {
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Live)
    }

    pub fn word(&self) -> &'static str {
        match self {
            Self::Live => "Binance",
            Self::Connecting => "Connecting",
            _ => "off",
        }
    }
}

pub enum Event {
    State(State),
    Tick(StreamTick),
}

/// A handle to the coin socket thread. Dropping it stops the thread.
pub struct Socket {
    stop: Arc<AtomicBool>,
    pub events: Receiver<Event>,
}

impl std::fmt::Debug for Socket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Socket { thread: running }")
    }
}

impl Socket {
    /// One socket for every pair in the list.
    pub fn connect(pairs: Vec<String>) -> Self {
        Self::connect_at(STREAMS, pairs)
    }

    /// Same, against another host, so a test can run a local fake.
    pub fn connect_at(base: &str, pairs: Vec<String>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (events, rx) = channel();
        let job_stop = Arc::clone(&stop);
        let base = base.to_string();
        std::thread::Builder::new()
            .name("tickerbar-binance".into())
            .spawn(move || run(&base, pairs, job_stop, events))
            .ok();
        Self { stop, events: rx }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// 1, 2, 4, 8, 16, then 30 s: the same steps as the ChartsWatcher socket.
pub fn backoff(failed: u32) -> Duration {
    let step = failed.max(1).min(6);
    Duration::from_secs((1u64 << (step - 1)).min(30))
}

fn run(base: &str, pairs: Vec<String>, stop: Arc<AtomicBool>, events: Sender<Event>) {
    let mut failed = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let _ = events.send(Event::State(State::Connecting));
        match session(base, &pairs, &stop, &events) {
            Outcome::Stopped => return,
            Outcome::Closed(reason) => {
                let _ = events.send(Event::State(State::Polling { reason }));
            }
        }
        failed += 1;
        let until = Instant::now() + backoff(failed);
        while Instant::now() < until {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

enum Outcome {
    Stopped,
    Closed(String),
}

fn session(base: &str, pairs: &[String], stop: &AtomicBool, events: &Sender<Event>) -> Outcome {
    if pairs.is_empty() {
        return Outcome::Closed("no coins".to_string());
    }
    let mut socket = match tungstenite::client::connect(&stream_url(base, pairs)) {
        Ok((socket, _response)) => socket,
        Err(err) => return Outcome::Closed(err.to_string()),
    };
    match socket.get_mut() {
        MaybeTlsStream::Plain(tcp) => {
            let _ = tcp.set_read_timeout(Some(READ_TIMEOUT));
        }
        MaybeTlsStream::Rustls(stream) => {
            let _ = stream.sock.set_read_timeout(Some(READ_TIMEOUT));
        }
        _ => {}
    }
    if events.send(Event::State(State::Live)).is_err() {
        return Outcome::Stopped;
    }
    loop {
        if stop.load(Ordering::Relaxed) {
            return Outcome::Stopped;
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Some(tick) = parse_stream(text.as_str())
                    && events.send(Event::Tick(tick)).is_err()
                {
                    return Outcome::Stopped;
                }
            }
            Ok(Message::Binary(bytes)) => {
                if let Ok(text) = std::str::from_utf8(&bytes)
                    && let Some(tick) = parse_stream(text)
                    && events.send(Event::Tick(tick)).is_err()
                {
                    return Outcome::Stopped;
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => return Outcome::Closed("closed by the server".to_string()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(io))
                if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Outcome::Closed("connection closed".to_string());
            }
            Err(err) => return Outcome::Closed(err.to_string()),
        }
    }
}
