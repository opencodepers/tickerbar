//! A small local list of common symbols, used when Yahoo's search gives
//! nothing close, or misses an obvious near miss like `aple` for AAPL.
//!
//! Matching is a plain edit distance of one or two characters against the
//! symbol, its parts, the company name and each word of it.

use crate::yahoo::Hit;

pub struct Candidate {
    pub symbol: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
}

/// A short list of symbols people type first. Not a market: anything else
/// still comes from Yahoo.
pub const TABLE: &[Candidate] = &[
    Candidate {
        symbol: "AAPL",
        name: "Apple Inc.",
        kind: "equity",
    },
    Candidate {
        symbol: "MSFT",
        name: "Microsoft Corporation",
        kind: "equity",
    },
    Candidate {
        symbol: "NVDA",
        name: "NVIDIA Corporation",
        kind: "equity",
    },
    Candidate {
        symbol: "GOOGL",
        name: "Alphabet Inc.",
        kind: "equity",
    },
    Candidate {
        symbol: "AMZN",
        name: "Amazon.com Inc.",
        kind: "equity",
    },
    Candidate {
        symbol: "META",
        name: "Meta Platforms Inc.",
        kind: "equity",
    },
    Candidate {
        symbol: "TSLA",
        name: "Tesla Inc.",
        kind: "equity",
    },
    Candidate {
        symbol: "AMD",
        name: "Advanced Micro Devices",
        kind: "equity",
    },
    Candidate {
        symbol: "INTC",
        name: "Intel Corporation",
        kind: "equity",
    },
    Candidate {
        symbol: "NFLX",
        name: "Netflix Inc.",
        kind: "equity",
    },
    Candidate {
        symbol: "BTC-USD",
        name: "Bitcoin USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "ETH-USD",
        name: "Ethereum USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "SOL-USD",
        name: "Solana USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "DOGE-USD",
        name: "Dogecoin USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "BNB-USD",
        name: "BNB USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "TON-USD",
        name: "Toncoin USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "SUI-USD",
        name: "Sui USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "TRX-USD",
        name: "TRON USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "NEAR-USD",
        name: "NEAR Protocol USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "APT-USD",
        name: "Aptos USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "ARB-USD",
        name: "Arbitrum USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "OP-USD",
        name: "Optimism USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "INJ-USD",
        name: "Injective USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "TIA-USD",
        name: "Celestia USD",
        kind: "crypto",
    },
    Candidate {
        symbol: "LLOY.L",
        name: "Lloyds Banking Group plc",
        kind: "equity",
    },
    Candidate {
        symbol: "AZN.L",
        name: "AstraZeneca PLC",
        kind: "equity",
    },
    Candidate {
        symbol: "SHEL.L",
        name: "Shell plc",
        kind: "equity",
    },
    Candidate {
        symbol: "HSBA.L",
        name: "HSBC Holdings plc",
        kind: "equity",
    },
    Candidate {
        symbol: "VOD.L",
        name: "Vodafone Group plc",
        kind: "equity",
    },
    Candidate {
        symbol: "BARC.L",
        name: "Barclays plc",
        kind: "equity",
    },
    Candidate {
        symbol: "^FTSE",
        name: "FTSE 100",
        kind: "index",
    },
    Candidate {
        symbol: "^GSPC",
        name: "S&P 500",
        kind: "index",
    },
    Candidate {
        symbol: "^DJI",
        name: "Dow Jones Industrial Average",
        kind: "index",
    },
    Candidate {
        symbol: "^IXIC",
        name: "NASDAQ Composite",
        kind: "index",
    },
    Candidate {
        symbol: "EURUSD=X",
        name: "EUR/USD",
        kind: "currency",
    },
    Candidate {
        symbol: "GBPUSD=X",
        name: "GBP/USD",
        kind: "currency",
    },
    Candidate {
        symbol: "USDJPY=X",
        name: "USD/JPY",
        kind: "currency",
    },
];

/// The text the bar shows on a fuzzy row.
pub const CLOSE_MATCH: &str = "close match";

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_lowercase())
        .collect()
}

/// Levenshtein distance with two rows, small strings only.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j] + cost).min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// Compare the query with one token. Short words are only allowed a single
/// edit, so `aple` cannot be dragged onto `plc` or `inc`.
fn token_score(query: &str, token: &str, symbol: bool) -> Option<usize> {
    if token == query {
        return Some(0);
    }
    if token.starts_with(query) {
        return Some(1);
    }
    let edits = distance(query, token);
    // A short query is not allowed two edits: `btc` must not drift onto `intc`.
    let long_query = query.chars().count() >= 4;
    let close = if symbol {
        (token.chars().count() >= 4 && edits <= 2 && long_query) || (token.chars().count() >= 3 && edits <= 1)
    } else {
        (token.chars().count() >= 5 && edits <= 2 && long_query) || (token.chars().count() >= 4 && edits == 1)
    };
    close.then_some(edits)
}

/// How close the query is to one candidate, if it is close at all.
fn score(query: &str, candidate: &Candidate) -> Option<usize> {
    let query = query.trim().to_lowercase();
    if query.chars().count() < 2 {
        return None;
    }
    let symbol = candidate.symbol.to_lowercase();
    let mut best: Option<usize> = None;
    let mut keep = |next: Option<usize>| {
        if let Some(next) = next {
            best = Some(best.map_or(next, |best: usize| best.min(next)));
        }
    };
    keep(token_score(&query, &symbol.replace(['-', '.', '=', '^'], ""), true));
    for part in words(&symbol) {
        keep(token_score(&query, &part, true));
    }
    for part in words(candidate.name) {
        keep(token_score(&query, &part, false));
    }
    best.filter(|score| *score <= 2)
}

/// Local matches for `query`, closest first, at most `limit`, without symbols in `skip`.
pub fn fuzzy(query: &str, skip: &[String], limit: usize) -> Vec<Hit> {
    let mut scored: Vec<(usize, &Candidate)> = TABLE
        .iter()
        .filter(|candidate| !skip.iter().any(|symbol| symbol.eq_ignore_ascii_case(candidate.symbol)))
        .filter_map(|candidate| score(query, candidate).map(|score| (score, candidate)))
        .collect();
    scored.sort_by_key(|(score, candidate)| (*score, candidate.symbol));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, candidate)| {
            let name = if candidate.kind == "index" && !candidate.name.contains('^') {
                format!("{} ({})", candidate.name, candidate.symbol)
            } else {
                candidate.name.to_string()
            };
            Hit {
                symbol: candidate.symbol.to_string(),
                name,
                exchange: String::new(),
                kind: candidate.kind.to_string(),
                why: Some(CLOSE_MATCH.to_string()),
            }
        })
        .collect()
}

/// The nearest symbol regardless of the cutoff, for a "did you mean" line.
pub fn nearest_few(query: &str, n: usize) -> Vec<&'static str> {
    let query = query.trim().to_lowercase();
    if query.chars().count() < 2 {
        return Vec::new();
    }
    let mut scored: Vec<(usize, &'static str)> = TABLE
        .iter()
        .map(|c| {
            let symbol = c.symbol.to_lowercase();
            let mut score = distance(&query, &symbol.replace(['-', '.', '=', '^'], ""));
            for part in words(&symbol).into_iter().chain(words(c.name)) {
                score = score.min(distance(&query, &part));
            }
            (score, c.symbol)
        })
        .collect();
    scored.sort_by_key(|(s, sym)| (*s, *sym));
    scored
        .into_iter()
        .take(n)
        .filter(|(s, _)| *s <= 4)
        .map(|(_, sym)| sym)
        .collect()
}

pub fn nearest(query: &str) -> Option<&'static str> {
    let query = query.trim().to_lowercase();
    if query.chars().count() < 2 {
        return None;
    }
    let mut best: Option<(usize, &'static str)> = None;
    for candidate in TABLE {
        let symbol = candidate.symbol.to_lowercase();
        let mut score = distance(&query, &symbol.replace(['-', '.', '=', '^'], ""));
        for part in words(&symbol).into_iter().chain(words(candidate.name)) {
            score = score.min(distance(&query, &part));
        }
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, candidate.symbol));
        }
    }
    best.filter(|(score, _)| *score <= 4).map(|(_, symbol)| symbol)
}
