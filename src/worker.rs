//! Background workers: one HTTP client per thread, never the UI thread.

use crate::binance;
use crate::cw::{self, CwRow};
use crate::model::Quote;
use crate::yahoo::{self, Hit};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Which feed gave the price on a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Yahoo,
    ChartsWatcher,
    Binance,
}

impl Feed {
    /// The small mark the panel shows for this feed.
    pub fn mark(self) -> &'static str {
        match self {
            Feed::Yahoo => "Yahoo",
            Feed::ChartsWatcher => "CW",
            Feed::Binance => "BIN",
        }
    }
}

/// How a request should be made. `key` is a secret: it stays in memory and in
/// the query string of a v1 call, and nothing prints it.
#[derive(Clone, Debug)]
pub struct FeedCfg {
    pub feed: Feed,
    pub base: String,
    pub binance: String,
    pub user: String,
    pub key: String,
    pub config: String,
}

impl Default for FeedCfg {
    fn default() -> Self {
        Self {
            feed: Feed::Yahoo,
            base: cw::BASE.to_string(),
            binance: binance::API.to_string(),
            user: String::new(),
            key: String::new(),
            config: String::new(),
        }
    }
}

/// True when the ChartsWatcher feed is usable: chosen, with a user id, a key
/// and a chart list.
impl FeedCfg {
    pub fn uses_cw(&self) -> bool {
        self.feed == Feed::ChartsWatcher
            && !self.user.trim().is_empty()
            && !self.key.trim().is_empty()
            && !self.config.trim().is_empty()
    }
}

pub struct QuoteResult {
    pub symbol: String,
    pub result: Result<Quote, String>,
    pub feed: Feed,
    /// Set when one feed was tried and another answered instead.
    pub fallback: Option<String>,
}

pub struct QuoteMsg {
    pub seq: u64,
    pub results: Vec<QuoteResult>,
}

pub struct SearchMsg {
    pub seq: u64,
    pub query: String,
    pub result: Result<Vec<Hit>, String>,
}

/// The answer to the auth check: how many symbols the account can see.
pub struct CheckMsg {
    pub seq: u64,
    pub result: Result<usize, String>,
}

fn yahoo_row(symbol: &str, result: Result<Quote, String>, fallback: Option<String>) -> QuoteResult {
    QuoteResult {
        symbol: symbol.to_string(),
        result,
        feed: Feed::Yahoo,
        fallback,
    }
}

/// A ChartsWatcher row as a result. A row with no usable change is a plain
/// error, and the caller asks Yahoo.
fn cw_row(symbol: &str, row: &CwRow, now: i64) -> Result<QuoteResult, String> {
    let quote = cw::quote_from_row(row, now)?;
    Ok(QuoteResult {
        symbol: symbol.to_string(),
        result: Ok(quote),
        feed: Feed::ChartsWatcher,
        fallback: None,
    })
}

/// Every symbol in one batch. A coin asks Binance first (one REST call for all
/// of them), then Yahoo, then ChartsWatcher. A share keeps the old order:
/// ChartsWatcher when it is set up, else Yahoo.
pub fn fetch_batch(agent: &ureq::Agent, cfg: &FeedCfg, symbols: &[String], now: i64) -> Vec<QuoteResult> {
    fetch_batch_with(agent, cfg, symbols, now, |agent, symbol, now| {
        yahoo::fetch_quote(agent, symbol, now)
    })
}

/// Same, with the Yahoo fetch handed in, so a test can run without the network.
pub fn fetch_batch_with<F>(
    agent: &ureq::Agent,
    cfg: &FeedCfg,
    symbols: &[String],
    now: i64,
    yahoo: F,
) -> Vec<QuoteResult>
where
    F: Fn(&ureq::Agent, &str, i64) -> Result<Quote, String>,
{
    let toplist = if cfg.uses_cw() {
        Some(cw::fetch_toplist(agent, &cfg.base, &cfg.user, &cfg.key, &cfg.config))
    } else {
        None
    };
    let pairs = binance::pairs_for(symbols);
    let coins = if pairs.is_empty() {
        Vec::new()
    } else {
        binance::fetch_tickers(agent, &cfg.binance, &pairs).unwrap_or_default()
    };

    symbols
        .iter()
        .map(|symbol| {
            if let Some(pair) = binance::pair(symbol) {
                if let Some(coin) = coins.iter().find(|coin| coin.pair == pair)
                    && let Some(quote) = coin.quote(now)
                {
                    return QuoteResult {
                        symbol: symbol.clone(),
                        result: Ok(quote),
                        feed: Feed::Binance,
                        fallback: None,
                    };
                }
                // No Binance answer: Yahoo, and ChartsWatcher last.
                return match yahoo(agent, symbol, now) {
                    Ok(quote) => yahoo_row(symbol, Ok(quote), Some(format!("Binance had nothing for {symbol}."))),
                    Err(err) => match &toplist {
                        Some(Ok(rows)) => row_for(rows, symbol)
                            .and_then(|row| cw_row(symbol, row, now).ok())
                            .unwrap_or_else(|| yahoo_row(symbol, Err(err), None)),
                        _ => yahoo_row(symbol, Err(err), None),
                    },
                };
            }
            match &toplist {
                Some(Ok(rows)) => match row_for(rows, symbol) {
                    Some(row) => match cw_row(symbol, row, now) {
                        Ok(result) => result,
                        Err(err) => yahoo_row(symbol, yahoo(agent, symbol, now), Some(err)),
                    },
                    None => yahoo_row(
                        symbol,
                        yahoo(agent, symbol, now),
                        Some(format!("ChartsWatcher has no row for {symbol}.")),
                    ),
                },
                Some(Err(err)) => yahoo_row(symbol, yahoo(agent, symbol, now), Some(err.clone())),
                None => yahoo_row(symbol, yahoo(agent, symbol, now), None),
            }
        })
        .collect()
}

fn row_for<'a>(rows: &'a [CwRow], symbol: &str) -> Option<&'a CwRow> {
    rows.iter().find(|row| row.symbol.eq_ignore_ascii_case(symbol))
}

/// One symbol: ChartsWatcher when it is chosen and set up, Yahoo on any
/// failure and whenever Yahoo is the source.
pub fn fetch_symbol(agent: &ureq::Agent, cfg: &FeedCfg, symbol: &str, now: i64) -> QuoteResult {
    let mut results = fetch_batch(agent, cfg, &[symbol.to_string()], now);
    results
        .pop()
        .unwrap_or_else(|| yahoo_row(symbol, Err("no result".to_string()), None))
}

/// Same, with the Yahoo fetch handed in, so a test can run without the network.
pub fn fetch_symbol_with<F>(agent: &ureq::Agent, cfg: &FeedCfg, symbol: &str, now: i64, yahoo: F) -> QuoteResult
where
    F: Fn(&ureq::Agent, &str, i64) -> Result<Quote, String>,
{
    let mut results = fetch_batch_with(agent, cfg, &[symbol.to_string()], now, yahoo);
    results
        .pop()
        .unwrap_or_else(|| yahoo_row(symbol, Err("no result".to_string()), None))
}

/// Owns three threads: quotes (serialised), symbol search and the auth check.
pub struct Fetcher {
    requests: Sender<(u64, Vec<String>, FeedCfg)>,
    pub results: Receiver<QuoteMsg>,
    searches: Sender<(u64, String)>,
    pub searches_rx: Receiver<SearchMsg>,
    checks: Sender<(u64, FeedCfg)>,
    pub checks_rx: Receiver<CheckMsg>,
}

impl Fetcher {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = channel::<(u64, Vec<String>, FeedCfg)>();
        let (res_tx, res_rx) = channel::<QuoteMsg>();
        let (search_tx, search_rx) = channel::<(u64, String)>();
        let (search_res_tx, search_res_rx) = channel::<SearchMsg>();
        let (check_tx, check_rx) = channel::<(u64, FeedCfg)>();
        let (check_res_tx, check_res_rx) = channel::<CheckMsg>();

        std::thread::Builder::new()
            .name("tickerbar-quotes".into())
            .spawn(move || {
                let agent = cw::agent();
                while let Ok((seq, symbols, cfg)) = req_rx.recv() {
                    let now = chrono::Local::now().timestamp();
                    let mut results = Vec::with_capacity(symbols.len());
                    for result in fetch_batch(&agent, &cfg, &symbols, now) {
                        let stop = result
                            .result
                            .as_ref()
                            .err()
                            .is_some_and(|err| yahoo::is_rate_limited(err));
                        results.push(result);
                        if stop {
                            break;
                        }
                    }
                    if res_tx.send(QuoteMsg { seq, results }).is_err() {
                        break;
                    }
                }
            })
            .ok();

        std::thread::Builder::new()
            .name("tickerbar-search".into())
            .spawn(move || {
                let agent = yahoo::search_agent();
                while let Ok((seq, query)) = search_rx.recv() {
                    // A panic must not kill the thread and leave the panel on
                    // "Looking\u{2026}" for ever: the answer always goes back.
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| yahoo::search(&agent, &query)))
                            .unwrap_or_else(|_| Err("the search worker stopped while looking".to_string()));
                    if search_res_tx.send(SearchMsg { seq, query, result }).is_err() {
                        break;
                    }
                }
            })
            .ok();

        std::thread::Builder::new()
            .name("tickerbar-check".into())
            .spawn(move || {
                let agent = cw::agent();
                while let Ok((seq, cfg)) = check_rx.recv() {
                    let result = cw::check(&agent, &cfg.base, &cfg.user, &cfg.key);
                    if check_res_tx.send(CheckMsg { seq, result }).is_err() {
                        break;
                    }
                }
            })
            .ok();

        Self {
            requests: req_tx,
            results: res_rx,
            searches: search_tx,
            searches_rx: search_res_rx,
            checks: check_tx,
            checks_rx: check_res_rx,
        }
    }

    pub fn request(&self, seq: u64, symbols: Vec<String>, cfg: FeedCfg) {
        let _ = self.requests.send((seq, symbols, cfg));
    }

    pub fn search(&self, seq: u64, query: String) {
        let _ = self.searches.send((seq, query));
    }

    pub fn check(&self, seq: u64, cfg: FeedCfg) {
        let _ = self.checks.send((seq, cfg));
    }
}
