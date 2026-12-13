//! Yahoo stream frames: a base64 protobuf `PricingData` message, decoded by hand.
//!
//! Field numbers below are the ones seen in frames taken from
//! `wss://streamer.finance.yahoo.com/?version=2` on 13/12/2026 (crypto, which
//! streams when the share market is shut). Each name was checked against a
//! frame: `price` moves tick by tick, `change` and `change_pct` move with it,
//! `day_high`/`day_low` only move at a new extreme.

/// One decoded pricing message.
#[derive(Clone, Debug, PartialEq)]
pub struct Pricing {
    pub symbol: String,
    pub price: f64,
    /// Unix milliseconds, as sent.
    pub time_ms: i64,
    pub currency: String,
    pub exchange: String,
    /// Raw enum from field 6 (41 for crypto). Its meaning is not documented.
    pub hours_code: Option<u8>,
    /// Raw enum from field 7 (1 for crypto).
    pub kind_code: Option<u64>,
    pub change: Option<f64>,
    pub change_pct: Option<f64>,
    pub day_high: Option<f64>,
    pub day_low: Option<f64>,
    pub volume: Option<u64>,
    pub last_size: Option<u64>,
    pub price_hint: Option<u64>,
    pub short_name: Option<String>,
}

impl Pricing {
    pub fn time_secs(&self) -> i64 {
        self.time_ms / 1000
    }

    /// Previous close implied by the tick: price minus the change.
    pub fn previous_close(&self) -> Option<f64> {
        let change = self.change?;
        let previous = self.price - change;
        (previous > 0.0).then_some(previous)
    }
}

/// Accept either a bare base64 payload or the `{"type":"pricing","message":"…"}`
/// envelope that `/?version=2` sends.
pub fn decode_frame(text: &str) -> Result<Pricing, String> {
    let trimmed = text.trim();
    let payload = if trimmed.starts_with('{') {
        let value: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|_| "stream sent a bad JSON envelope".to_string())?;
        match value.get("type").and_then(serde_json::Value::as_str) {
            Some("pricing") => value
                .get("message")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "stream envelope has no message".to_string())?
                .to_string(),
            Some(other) => return Err(format!("stream sent a {other} message")),
            None => return Err("stream envelope has no type".to_string()),
        }
    } else {
        trimmed.to_string()
    };
    parse_pricing(&base64_decode(&payload)?)
}

/// Decode one protobuf `PricingData` message.
pub fn parse_pricing(bytes: &[u8]) -> Result<Pricing, String> {
    let mut out = Pricing {
        symbol: String::new(),
        price: 0.0,
        time_ms: 0,
        currency: String::new(),
        exchange: String::new(),
        hours_code: None,
        kind_code: None,
        change: None,
        change_pct: None,
        day_high: None,
        day_low: None,
        volume: None,
        last_size: None,
        price_hint: None,
        short_name: None,
    };
    let mut i = 0usize;
    while i < bytes.len() {
        let (key, next) = varint(bytes, i)?;
        i = next;
        let field = key >> 3;
        let wire = key & 7;
        match wire {
            0 => {
                let (value, next) = varint(bytes, i)?;
                i = next;
                // The 64-bit fields are zigzag (sint64): the raw varint is twice
                // the value. A frame's time halved lands on the clock, and its
                // volume halved matches the chart endpoint's volume. Left as
                // seen, both would be exactly double.
                match field {
                    3 => out.time_ms = zigzag(value),
                    6 => out.hours_code = Some(value as u8),
                    7 => out.kind_code = Some(value),
                    9 | 22 => out.volume = Some(zigzag(value).max(0) as u64),
                    13 => out.last_size = Some(zigzag(value).max(0) as u64),
                    14 => out.price_hint = Some(zigzag(value).max(0) as u64),
                    _ => {}
                }
            }
            2 => {
                let (len, next) = varint(bytes, i)?;
                i = next;
                let end = i.checked_add(len as usize).ok_or("stream frame length overflow")?;
                if end > bytes.len() {
                    return Err("stream frame ends early".to_string());
                }
                let raw = &bytes[i..end];
                i = end;
                let text = std::str::from_utf8(raw).ok();
                match (field, text) {
                    (1, Some(text)) => out.symbol = text.to_string(),
                    (4, Some(text)) => out.currency = text.to_string(),
                    (5, Some(text)) => out.exchange = text.to_string(),
                    (30, Some(text)) => out.short_name = Some(text.to_string()),
                    _ => {}
                }
            }
            5 => {
                if i + 4 > bytes.len() {
                    return Err("stream frame ends early".to_string());
                }
                let value = f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as f64;
                i += 4;
                match field {
                    2 => out.price = value,
                    8 => out.change_pct = Some(value),
                    10 => out.day_high = Some(value),
                    11 => out.day_low = Some(value),
                    12 => out.change = Some(value),
                    _ => {}
                }
            }
            1 => i = i.checked_add(8).ok_or("stream frame overflow")?,
            _ => return Err(format!("stream frame uses an unknown wire type {wire}")),
        }
    }
    if out.symbol.is_empty() {
        return Err("stream frame has no symbol".to_string());
    }
    if !(out.price > 0.0) {
        return Err(format!("stream frame for {} has no usable price", out.symbol));
    }
    if out.change_pct == Some(0.0) && out.change.is_none() {
        out.change_pct = None;
    }
    Ok(out)
}

/// Undo protobuf zigzag encoding.
fn zigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

fn varint(bytes: &[u8], mut i: usize) -> Result<(u64, usize), String> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(i).ok_or("stream frame ends inside a number")?;
        i += 1;
        value |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Ok((value, i));
        }
        shift += 7;
        if shift > 63 {
            return Err("stream frame has a bad number".to_string());
        }
    }
}

/// Standard base64 with padding. No dependency needed for this.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let mut block = [0u8; 4];
    let mut count = 0usize;
    let mut padding = 0usize;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                padding += 1;
                continue;
            }
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err("stream sent a bad base64 character".to_string()),
        };
        block[count] = value;
        count += 1;
        if count == 4 {
            out.push((block[0] << 2) | (block[1] >> 4));
            out.push((block[1] << 4) | (block[2] >> 2));
            out.push((block[2] << 6) | block[3]);
            count = 0;
        }
    }
    // A final short block still carries bytes; padding bytes are dropped.
    match count {
        0 => {}
        2 => out.push((block[0] << 2) | (block[1] >> 4)),
        3 => {
            out.push((block[0] << 2) | (block[1] >> 4));
            out.push((block[1] << 4) | (block[2] >> 2));
        }
        _ => return Err("stream sent a bad base64 length".to_string()),
    }
    let _ = padding;
    Ok(out)
}

/// Round-trip helper for tests: encode bytes so frames can be built by hand.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
