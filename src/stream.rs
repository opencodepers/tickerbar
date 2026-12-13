//! The live tick stream: a WebSocket to Yahoo's price server.
//!
//! The server accepts the socket, then sends nothing until it gets a subscribe
//! frame. After that it sends one base64 protobuf message per change, wrapped in
//! `{"type":"pricing","message":"…"}` when the URL carries `?version=2`.
//!
//! The socket runs on its own thread. A drop reconnects with backoff; three
//! failed connects in a row end the thread, and the app falls back to polling.

use crate::proto::{Pricing, decode_frame};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use tungstenite::Message;
use tungstenite::stream::MaybeTlsStream;

pub const URL: &str = "wss://streamer.finance.yahoo.com/?version=2";
pub const MAX_FAILED_CONNECTS: u32 = 3;

/// What the socket is doing, for the status line in the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamState {
    Connecting { attempt: u32 },
    Live,
    Retry { attempt: u32, reason: String },
    Off { reason: String },
}

impl StreamState {
    pub fn label(&self) -> String {
        match self {
            Self::Connecting { attempt } => format!("connecting (try {attempt})"),
            Self::Live => "live".to_string(),
            Self::Retry { attempt, reason } => format!("reconnecting after {reason} (try {attempt})"),
            Self::Off { reason } => format!("off: {reason}"),
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(self, Self::Live)
    }
}

pub enum StreamEvent {
    State(StreamState),
    Tick(Pricing),
}

/// A handle to the socket thread.
pub struct Stream {
    commands: Sender<Vec<String>>,
    pub events: Receiver<StreamEvent>,
}

impl Stream {
    pub fn spawn(symbols: Vec<String>) -> Self {
        let (cmd_tx, cmd_rx) = channel::<Vec<String>>();
        let (event_tx, event_rx) = channel::<StreamEvent>();
        std::thread::Builder::new()
            .name("tickerbar-stream".into())
            .spawn(move || run(symbols, cmd_rx, event_tx))
            .ok();
        Self {
            commands: cmd_tx,
            events: event_rx,
        }
    }

    /// Change the symbol list without dropping the socket.
    pub fn subscribe(&self, symbols: &[String]) {
        let _ = self.commands.send(symbols.to_vec());
    }
}

/// 1 s, 2 s, 4 s … capped at 8 s between reconnects.
pub fn reconnect_delay(failed: u32) -> Duration {
    let step = failed.clamp(1, 4) - 1;
    Duration::from_secs(1 << step)
}

fn run(mut symbols: Vec<String>, commands: Receiver<Vec<String>>, events: Sender<StreamEvent>) {
    let mut failed: u32 = 0;
    loop {
        let _ = events.send(StreamEvent::State(StreamState::Connecting { attempt: failed + 1 }));
        match session(&mut symbols, &commands, &events) {
            Outcome::Stopped => return,
            Outcome::Dropped(reason) => {
                failed = 0;
                let next = StreamState::Retry { attempt: 1, reason };
                if events.send(StreamEvent::State(next)).is_err() {
                    return;
                }
            }
            Outcome::Failed(reason) => {
                failed += 1;
                if failed >= MAX_FAILED_CONNECTS {
                    let state = StreamState::Off {
                        reason: format!("{reason} (after {failed} tries)"),
                    };
                    let _ = events.send(StreamEvent::State(state));
                    return;
                }
                let next = StreamState::Retry {
                    attempt: failed + 1,
                    reason,
                };
                let _ = events.send(StreamEvent::State(next));
            }
        }
        std::thread::sleep(reconnect_delay(failed.max(1)));
    }
}

enum Outcome {
    /// The app is gone: stop the thread.
    Stopped,
    /// The socket dropped after a live session.
    Dropped(String),
    /// The connect attempt itself failed.
    Failed(String),
}

fn session(symbols: &mut Vec<String>, commands: &Receiver<Vec<String>>, events: &Sender<StreamEvent>) -> Outcome {
    let mut socket = match tungstenite::client::connect(URL) {
        Ok((socket, _response)) => socket,
        Err(err) => return Outcome::Failed(connect_reason(&err)),
    };
    // A read timeout lets the loop pick up new subscribe commands.
    match socket.get_mut() {
        MaybeTlsStream::Plain(tcp) => {
            let _ = tcp.set_read_timeout(Some(Duration::from_millis(750)));
        }
        MaybeTlsStream::Rustls(stream) => {
            let _ = stream.sock.set_read_timeout(Some(Duration::from_millis(750)));
        }
        _ => {}
    }
    let _ = events.send(StreamEvent::State(StreamState::Live));
    if !send_subscribe(&mut socket, symbols) {
        return Outcome::Dropped("could not subscribe".to_string());
    }
    loop {
        while let Ok(next) = commands.try_recv() {
            *symbols = next;
            if !send_subscribe(&mut socket, symbols) {
                return Outcome::Dropped("could not subscribe".to_string());
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => handle(text.as_str(), events),
            Ok(Message::Binary(bytes)) => match std::str::from_utf8(&bytes) {
                Ok(text) => handle(text, events),
                Err(_) => {}
            },
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => return Outcome::Dropped("closed by the server".to_string()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(err))
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if events.send(StreamEvent::State(StreamState::Live)).is_err() {
                    return Outcome::Stopped;
                }
            }
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Outcome::Dropped("connection closed".to_string());
            }
            Err(err) => return Outcome::Dropped(err.to_string()),
        }
    }
}

fn send_subscribe(
    socket: &mut tungstenite::WebSocket<MaybeTlsStream<std::net::TcpStream>>,
    symbols: &[String],
) -> bool {
    if symbols.is_empty() {
        return true;
    }
    let list: Vec<String> = symbols.iter().map(|s| format!("\"{s}\"")).collect();
    let frame = format!("{{\"subscribe\":[{}]}}", list.join(","));
    socket.send(Message::text(frame)).is_ok()
}

fn handle(text: &str, events: &Sender<StreamEvent>) {
    match decode_frame(text) {
        Ok(pricing) => {
            let _ = events.send(StreamEvent::Tick(pricing));
        }
        Err(_) => {
            // Unknown frame shapes are dropped, never guessed at.
        }
    }
}

fn connect_reason(err: &tungstenite::Error) -> String {
    match err {
        tungstenite::Error::Url(_) => "bad stream URL".to_string(),
        tungstenite::Error::Io(err) => format!("network: {err}"),
        tungstenite::Error::Http(response) => format!("server answered {}", response.status()),
        other => other.to_string(),
    }
}
