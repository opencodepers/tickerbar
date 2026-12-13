//! The built-in symbol search: prefix and fuzzy matching over the bundled
//! list, so a typed symbol answers with no network at all.

use crate::suggest::distance;
use crate::universe::SYMBOLS;
use crate::yahoo::Hit;

/// How many rows the panel shows.
pub const LIMIT: usize = 8;

/// What the right-hand mark says for a built-in row.
pub fn mark(kind: &str) -> &str {
    match kind {
        "etf" => "ETF",
        "crypto" => "crypto",
        "index" => "index",
        "fx" => "FX",
        _ => "stock",
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_lowercase())
        .collect()
}

fn letters(text: &str) -> Vec<char> {
    let mut chars: Vec<char> = text.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    chars.sort_unstable();
    chars
}

/// Rank one row: lower is better. `None` means it is not a match.
pub fn rank(query: &str, ticker: &str, name: &str) -> Option<u32> {
    let query = query.to_lowercase();
    let ticker_low = ticker.to_lowercase();
    let name_low = name.to_lowercase();
    let length = ticker_low.len() as u32;
    if ticker_low == query {
        return Some(0);
    }
    if ticker_low.starts_with(&query) {
        return Some(10 + length);
    }
    // The same letters in another order: `tlsa` is TSLA.
    if letters(&ticker_low) == letters(&query) {
        // The one that keeps the first letter is the better guess.
        let same_start = ticker_low.chars().next() == query.chars().next();
        return Some(20 + length + if same_start { 0 } else { 6 });
    }
    if name_low.starts_with(&query) {
        return Some(30 + length);
    }
    if words(name).iter().any(|word| word.starts_with(&query)) {
        return Some(40 + length);
    }
    // One wrong letter, or one letter more or less, still finds the symbol.
    let edits = distance(&query, &ticker_low);
    let gap = (query.chars().count() as i32 - ticker_low.chars().count() as i32).unsigned_abs();
    if edits == 1 && gap <= 1 {
        return Some(60 + length);
    }
    // Two edits only for a long query of the same length: a real typo.
    if edits == 2 && gap == 0 && query.chars().count() >= 5 {
        return Some(80 + length);
    }
    if words(&name_low).iter().any(|word| {
        let edits = distance(&query, word);
        edits <= if word.chars().count() >= 5 { 2 } else { 1 }
    }) {
        return Some(95 + length);
    }
    None
}

/// The best built-in rows for a query, best first.
pub fn search(query: &str, limit: usize) -> Vec<Hit> {
    let query = query.trim();
    if query.chars().count() < 2 {
        return Vec::new();
    }
    let mut found: Vec<(u32, &'static str, &'static str, &'static str)> = SYMBOLS
        .iter()
        .filter_map(|entry| {
            rank(query, entry.ticker, entry.name).map(|rank| (rank, entry.ticker, entry.name, entry.kind))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)));
    found
        .into_iter()
        .take(limit)
        .map(|(_, ticker, name, kind)| {
            let name = if kind == "index" && !name.contains('^') {
                format!("{name} ({ticker})")
            } else {
                name.to_string()
            };
            Hit {
                symbol: ticker.to_string(),
                name,
                exchange: String::new(),
                kind: kind.to_string(),
                why: None,
            }
        })
        .collect()
}

/// Search a list of added symbols (symbol, name) with the same ranking.
pub fn search_entries(query: &str, added: &[(String, String)], limit: usize) -> Vec<Hit> {
    let query = query.trim();
    if query.chars().count() < 2 {
        return Vec::new();
    }
    let mut found: Vec<(u32, String, String)> = added
        .iter()
        .filter_map(|(ticker, name)| rank(query, ticker, name).map(|r| (r, ticker.clone(), name.clone())))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    found
        .into_iter()
        .take(limit)
        .map(|(_, ticker, name)| Hit {
            symbol: ticker,
            name,
            exchange: String::new(),
            kind: String::new(),
            why: None,
        })
        .collect()
}
