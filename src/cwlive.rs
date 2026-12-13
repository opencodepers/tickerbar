//! The ChartsWatcher v1 WebSocket: one toplist subscription and its live rows.
//!
//! The URI holds the API key, so it is treated as a secret: every line here
//! goes through [`crate::cw::redact`] before it is stored, and nothing in this
//! module has a `Debug` that could show the key.
//!
//! The socket has its own thread, like the Yahoo stream. It waits for
//! `ToplistConfirm` (which carries `column_desc`), then reads `ToplistUpdate`
//! rows. `KeepAlive` is ignored. An `Error` message, a close or a socket error
//! reports `Polling` and reconnects with backoff, then subscribes again.

use serde::Deserialize;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::Message;
use tungstenite::stream::MaybeTlsStream;

/// Where the socket lives. The path is fixed by the vendor's v1 document.
pub const HOST: &str = "wss://app.chartswatcher.com";
const PATH: &str = "/api/v1/websocket";
const READ_TIMEOUT: Duration = Duration::from_millis(750);
const CONFIRM_WAIT: Duration = Duration::from_secs(10);

/// The socket URI. It holds the key: show it only through [`crate::cw::shown`].
pub fn url(base: &str, user: &str, key: &str) -> String {
    format!(
        "{}{}?user_id={}&api_key={}",
        base.trim_end_matches('/'),
        PATH,
        crate::cw::encode(user),
        crate::cw::encode(key)
    )
}

/// The one message the client sends.
pub fn subscribe_json(config: &str) -> String {
    format!(
        "{{\"@type\":\"Toplist\",\"config_id\":{},\"action\":\"subscribe\"}}",
        serde_json::to_string(config).unwrap_or_else(|_| "\"\"".to_string())
    )
}

/// The vendor's messages, tagged by `@type`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "@type")]
pub enum Msg {
    KeepAlive,
    ToplistConfirm {
        #[serde(default)]
        success: Option<bool>,
        #[serde(default)]
        config_id: Option<String>,
        #[serde(default)]
        column_desc: Option<Vec<ColumnDesc>>,
    },
    ToplistUpdate {
        #[serde(default)]
        config_id: Option<String>,
        #[serde(default)]
        rows: Vec<Row>,
    },
    Error {
        #[serde(default)]
        code: Option<i64>,
        #[serde(default)]
        msg: Option<String>,
    },
    #[serde(other)]
    Other,
}

/// One column of a toplist: its id, and the human name that says what it is.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ColumnDesc {
    #[serde(default)]
    pub position: Option<i64>,
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub width: Option<f64>,
}

/// One toplist row: a symbol and its columns.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Row {
    pub symbol: String,
    #[serde(default)]
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Column {
    pub key: String,
    #[serde(default)]
    pub value: Value,
}

/// The three column ids the bar needs, found by the column's name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    pub price: Option<String>,
    pub change: Option<String>,
    pub pct: Option<String>,
}

impl Columns {
    /// "Price ($)" and "Last" are prices, "Change" is the change, and anything
    /// with a `%` is the per cent.
    pub fn from_desc(desc: &[ColumnDesc]) -> Self {
        let mut out = Self::default();
        for column in desc {
            let name = column.name.to_lowercase();
            if out.pct.is_none() && name.contains('%') {
                out.pct = Some(column.key.clone());
            } else if out.change.is_none() && name.contains("change") {
                out.change = Some(column.key.clone());
            } else if out.price.is_none() && (name.contains("price") || name.contains("last")) {
                out.price = Some(column.key.clone());
            }
        }
        out
    }

    /// Read the values this row holds in those columns.
    pub fn values(&self, row: &Row) -> RowValues {
        let mut out = RowValues {
            symbol: row.symbol.clone(),
            ..RowValues::default()
        };
        for column in &row.columns {
            let Some(number) = number(&column.value) else {
                continue;
            };
            if Some(&column.key) == self.price.as_ref() {
                out.price = Some(number);
            } else if Some(&column.key) == self.change.as_ref() {
                out.change = Some(number);
            } else if Some(&column.key) == self.pct.as_ref() {
                out.pct = Some(number);
            }
        }
        out
    }

    /// A plain line naming the columns the bar could not find.
    pub fn missing(&self) -> Option<String> {
        let mut missing = Vec::new();
        if self.price.is_none() {
            missing.push("price");
        }
        if self.change.is_none() {
            missing.push("change");
        }
        if self.pct.is_none() {
            missing.push("percent");
        }
        (!missing.is_empty()).then(|| format!("the chart list has no {} column.", missing.join(" or ")))
    }
}

/// The values of one row, as the bar shows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowValues {
    pub symbol: String,
    pub price: Option<f64>,
    pub change: Option<f64>,
    pub pct: Option<f64>,
}

/// Text values arrive as `"0.11 $"`, `"+1,234.00"` or `"-2.31%"`.
pub fn number(value: &Value) -> Option<f64> {
    let text = match value {
        Value::Number(number) => return number.as_f64(),
        Value::String(text) => text,
        _ => return None,
    };
    let clean: String = text
        .chars()
        .filter(|c| !matches!(c, '$' | '\u{20ac}' | '\u{00a3}' | '\u{00a5}' | '%' | '+' | ','))
        .filter(|c| !c.is_whitespace())
        .collect();
    clean.parse::<f64>().ok().filter(|number| number.is_finite())
}

/// What the socket is doing, for the word in the Data row.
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

    /// The short word: `Live`, `Polling`, `Connecting`, or `Off`.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Live => "Live",
            Self::Polling { .. } => "Polling",
            Self::Connecting => "Connecting",
            Self::Off => "Off",
        }
    }
}

pub enum Event {
    State(State),
    Columns(Columns),
    Row(RowValues),
    Error { code: i64, msg: String },
}

/// A handle to the socket thread. Dropping it stops the thread.
pub struct Ticker {
    stop: Arc<AtomicBool>,
    pub events: Receiver<Event>,
    lines: Arc<Mutex<Vec<String>>>,
}

impl std::fmt::Debug for Ticker {
    /// Never the URI, never the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ticker { thread: running }")
    }
}

impl Ticker {
    pub fn connect(base: &str, user: &str, key: &str, config: &str) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (events, rx) = channel();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let job = Job {
            base: base.to_string(),
            user: user.to_string(),
            key: key.to_string(),
            config: config.to_string(),
            stop: Arc::clone(&stop),
            events,
            lines: Arc::clone(&lines),
        };
        std::thread::Builder::new()
            .name("tickerbar-cw-socket".into())
            .spawn(move || run(job))
            .ok();
        Self {
            stop,
            events: rx,
            lines,
        }
    }

    /// The text lines the socket produced, already redacted.
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().map(|lines| lines.clone()).unwrap_or_default()
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// 1, 2, 4, 8, 16, then 30 s.
pub fn backoff(failed: u32) -> Duration {
    let step = failed.max(1).min(6);
    Duration::from_secs((1u64 << (step - 1)).min(30))
}

struct Job {
    base: String,
    user: String,
    key: String,
    config: String,
    stop: Arc<AtomicBool>,
    events: Sender<Event>,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Job {
    fn note(&self, line: impl AsRef<str>) {
        let line = crate::cw::redact(line.as_ref(), &self.key);
        if let Ok(mut lines) = self.lines.lock() {
            lines.push(line);
            if lines.len() > 40 {
                lines.remove(0);
            }
        }
    }

    fn send(&self, event: Event) -> bool {
        self.events.send(event).is_ok()
    }

    fn state(&self, state: State) -> bool {
        self.send(Event::State(state))
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

fn run(job: Job) {
    let mut failed = 0u32;
    while !job.stopped() {
        let _ = job.state(State::Connecting);
        let reason = match session(&job) {
            Outcome::Stopped => return,
            Outcome::Closed(reason) => reason,
        };
        let _ = job.state(State::Polling { reason: reason.clone() });
        failed += 1;
        // Each connect drops the previous socket: there is only ever one.
        let delay = backoff(failed);
        job.note(format!(
            "socket closed: {reason}; reconnecting in {} s",
            delay.as_secs()
        ));
        let until = Instant::now() + delay;
        while Instant::now() < until {
            if job.stopped() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

enum Outcome {
    /// The app is gone: stop the thread.
    Stopped,
    /// Anything else: report `Polling` and reconnect.
    Closed(String),
}

fn session(job: &Job) -> Outcome {
    let target = url(&job.base, &job.user, &job.key);
    let mut socket = match tungstenite::client::connect(&target) {
        Ok((socket, _response)) => socket,
        Err(err) => {
            let reason = connect_reason(&err, &job.key);
            job.note(format!("connect failed: {reason}"));
            return Outcome::Closed(reason);
        }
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
    if socket.send(Message::text(subscribe_json(&job.config))).is_err() {
        return Outcome::Closed("could not subscribe".to_string());
    }
    job.note(format!("subscribed to chart list {}", job.config));

    // Nothing is used until the confirm names the columns.
    let mut columns = Columns::default();
    let deadline = Instant::now() + CONFIRM_WAIT;
    let mut confirmed = false;
    while !confirmed {
        if job.stopped() {
            return Outcome::Stopped;
        }
        if Instant::now() > deadline {
            return Outcome::Closed("no toplist confirmation".to_string());
        }
        match socket.read() {
            Ok(Message::Text(text)) => match Msg::parse(text.as_str()) {
                Some(Msg::ToplistConfirm {
                    success, column_desc, ..
                }) => {
                    if success == Some(false) {
                        job.note("the chart list was refused");
                        return Outcome::Closed("the chart list was refused".to_string());
                    }
                    columns = Columns::from_desc(&column_desc.unwrap_or_default());
                    if let Some(missing) = columns.missing() {
                        job.note(missing);
                    }
                    if !job.send(Event::Columns(columns.clone())) {
                        return Outcome::Stopped;
                    }
                    if !job.state(State::Live) {
                        return Outcome::Stopped;
                    }
                    confirmed = true;
                }
                Some(Msg::Error { code, msg }) => {
                    return error_out(job, code.unwrap_or(0), msg);
                }
                Some(Msg::KeepAlive) | Some(Msg::Other) | None => {}
                Some(Msg::ToplistUpdate { .. }) => {}
            },
            Ok(Message::Binary(bytes)) => match std::str::from_utf8(&bytes) {
                Ok(text) => {
                    if let Some(Msg::Error { code, msg }) = Msg::parse(text) {
                        return error_out(job, code.unwrap_or(0), msg);
                    }
                }
                Err(_) => {}
            },
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => return Outcome::Closed("closed by the server".to_string()),
            Ok(_) => {}
            Err(timed_out) if is_timeout(&timed_out) => {}
            Err(err) => return Outcome::Closed(read_reason(&err, &job.key)),
        }
    }

    loop {
        if job.stopped() {
            return Outcome::Stopped;
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Some(outcome) = handle(&job, &columns, text.as_str()) {
                    return outcome;
                }
            }
            Ok(Message::Binary(bytes)) => {
                if let Ok(text) = std::str::from_utf8(&bytes)
                    && let Some(outcome) = handle(&job, &columns, text)
                {
                    return outcome;
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => return Outcome::Closed("closed by the server".to_string()),
            Ok(_) => {}
            Err(timed_out) if is_timeout(&timed_out) => {}
            Err(err) => return Outcome::Closed(read_reason(&err, &job.key)),
        }
    }
}

/// One live frame. `Some` means the session ends.
fn handle(job: &Job, columns: &Columns, text: &str) -> Option<Outcome> {
    match Msg::parse(text) {
        Some(Msg::ToplistUpdate { rows, .. }) => {
            for row in rows {
                let values = columns.values(&row);
                if values.price.is_some() && !job.send(Event::Row(values)) {
                    return Some(Outcome::Stopped);
                }
            }
            None
        }
        Some(Msg::Error { code, msg }) => Some(error_out(job, code.unwrap_or(0), msg)),
        // KeepAlive and anything unknown change nothing.
        Some(Msg::KeepAlive) | Some(Msg::Other) | Some(Msg::ToplistConfirm { .. }) | None => None,
    }
}

fn error_out(job: &Job, code: i64, msg: Option<String>) -> Outcome {
    let msg = msg.unwrap_or_else(|| "no message".to_string());
    let msg = crate::cw::redact(&msg, &job.key);
    job.note(format!("socket error {code}: {msg}"));
    let _ = job.send(Event::Error { code, msg: msg.clone() });
    Outcome::Closed(format!("socket error {code}: {msg}"))
}

fn is_timeout(err: &tungstenite::Error) -> bool {
    matches!(
        err,
        tungstenite::Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)
    )
}

fn connect_reason(err: &tungstenite::Error, key: &str) -> String {
    let line = match err {
        tungstenite::Error::Url(_) => "bad socket URL".to_string(),
        tungstenite::Error::Io(io) => format!("network: {io}"),
        tungstenite::Error::Http(response) => format!("server answered {}", response.status()),
        tungstenite::Error::HttpFormat(_) => "bad socket URL".to_string(),
        other => format!("{other}"),
    };
    crate::cw::redact(&line, key)
}

fn read_reason(err: &tungstenite::Error, key: &str) -> String {
    let line = match err {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => "connection closed".to_string(),
        other => format!("socket: {other}"),
    };
    crate::cw::redact(&line, key)
}

impl Msg {
    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}
