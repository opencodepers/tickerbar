//! Webull's public US gainers ranking. The page itself calls one JSON
//! endpoint; we call that endpoint directly and read the ticker symbols and
//! names from its `data` array. No HTML scraping.

use serde_json::Value;
use std::time::Duration;

/// Where the ranking endpoint lives.
pub const BASE: &str = "https://quotes-gw.webullfintech.com";
/// Alias, so callers that use the Binance-style name find it.
pub const API: &str = BASE;
/// US region id used by the Webull quote pages.
pub const REGION_US: i64 = 6;
/// The endpoint the quote/us/gainers page calls for its rows.
pub const URL: &str = "https://quotes-gw.webullfintech.com/api/wlas/ranking/v9/rise?regionId=6";

/// One row of the gainers ranking: the symbol and the company name.
#[derive(Clone, Debug, PartialEq)]
pub struct WebullGainer {
    pub symbol: String,
    pub name: String,
}

/// Alias for callers that expect a generic row name.
pub type Row = WebullGainer;
/// Alias for callers that expect a gainer name.
pub type Gainer = WebullGainer;

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(crate::yahoo::USER_AGENT)
        .timeout(Duration::from_secs(8))
        .build()
}

pub fn gainers_url(base: &str, region: i64) -> String {
    format!(
        "{}/api/wlas/ranking/v9/rise?regionId={}",
        base.trim_end_matches('/'),
        region
    )
}

pub fn url() -> String {
    URL.to_string()
}

/// GET the ranking. The answer is JSON; nothing here parses it.
pub fn fetch_gainers(agent: &ureq::Agent, base: &str) -> Result<Vec<WebullGainer>, String> {
    let url = gainers_url(base, REGION_US);
    match agent.get(&url).set("Accept", "application/json").call() {
        Ok(response) => {
            let body = response
                .into_string()
                .map_err(|e| format!("could not read the Webull answer: {e}"))?;
            parse_gainers(&body)
        }
        Err(ureq::Error::Status(code, _)) => Err(format!("Webull answered HTTP {code}.")),
        Err(ureq::Error::Transport(err)) => {
            let text = err.to_string();
            if text.contains("timed out") || text.contains("timeout") {
                Err("Webull did not answer in time.".to_string())
            } else {
                Err(format!("network: {text}"))
            }
        }
    }
}

/// Parse the ranking JSON into symbols and names, in page order.
pub fn parse_gainers(body: &str) -> Result<Vec<WebullGainer>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| "Webull sent an unreadable gainers answer.".to_string())?;
    let items = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .or_else(|| value.get("items").and_then(Value::as_array))
        .or_else(|| value.get("result").and_then(Value::as_array))
        .or_else(|| value.get("rows").and_then(Value::as_array))
        .ok_or_else(|| "Webull sent no gainers rows.".to_string())?;
    let mut out = Vec::new();
    for item in items {
        let ticker = item.get("ticker").unwrap_or(item);
        let symbol = ticker
            .get("symbol")
            .or_else(|| item.get("symbol"))
            .or_else(|| item.get("tickerSymbol"))
            .map(scalar_text)
            .unwrap_or_default();
        if symbol.is_empty() {
            continue;
        }
        let name = ticker
            .get("name")
            .or_else(|| item.get("name"))
            .or_else(|| item.get("companyName"))
            .map(scalar_text)
            .unwrap_or_default();
        out.push(WebullGainer {
            symbol: symbol.to_uppercase(),
            name: if name.is_empty() { symbol.clone() } else { name },
        });
    }
    if out.is_empty() {
        return Err("Webull sent no gainers rows.".to_string());
    }
    Ok(out)
}

/// Aliases for tests and callers.
pub fn gainers_from_body(body: &str) -> Result<Vec<WebullGainer>, String> {
    parse_gainers(body)
}
pub fn parse(body: &str) -> Result<Vec<WebullGainer>, String> {
    parse_gainers(body)
}
pub fn parse_list(body: &str) -> Result<Vec<WebullGainer>, String> {
    parse_gainers(body)
}
pub fn webull_gainers(body: &str) -> Result<Vec<WebullGainer>, String> {
    parse_gainers(body)
}
pub fn list(body: &str) -> Result<Vec<WebullGainer>, String> {
    parse_gainers(body)
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}
