//! Background workers: one HTTP client per thread, never the UI thread.

use crate::cw::{self, CwConfig};
use crate::model::Quote;
use crate::yahoo::{self, Hit};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Which feed gave the price on a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Yahoo,
    ChartsWatcher,
}

impl Feed {
    /// The small mark the panel shows for this feed.
    pub fn mark(self) -> &'static str {
        match self {
            Feed::Yahoo => "Yahoo",
            Feed::ChartsWatcher => "CW",
        }
    }
}

/// How a request should be made. `token` is a secret and stays in memory and
/// in the request header only.
#[derive(Clone, Debug)]
pub struct FeedCfg {
    pub feed: Feed,
    pub base: String,
    pub token: String,
    pub config: String,
}

impl Default for FeedCfg {
    fn default() -> Self {
        Self {
            feed: Feed::Yahoo,
            base: cw::BASE.to_string(),
            token: String::new(),
            config: String::new(),
        }
    }
}

/// True when the ChartsWatcher feed is usable: chosen, with a token and a config.
impl FeedCfg {
    pub fn uses_cw(&self) -> bool {
        self.feed == Feed::ChartsWatcher && !self.token.trim().is_empty() && !self.config.trim().is_empty()
    }
}

pub struct QuoteResult {
    pub symbol: String,
    pub result: Result<Quote, String>,
    pub feed: Feed,
    /// Set when ChartsWatcher was tried and Yahoo answered instead.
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

pub struct ConfigsMsg {
    pub seq: u64,
    pub result: Result<Vec<CwConfig>, String>,
}

/// One symbol: ChartsWatcher when it is chosen and set up, Yahoo on any
/// failure and whenever Yahoo is the source. The feed that answered is kept
/// with the result, so a row can show it.
pub fn fetch_symbol(agent: &ureq::Agent, cfg: &FeedCfg, symbol: &str, now: i64) -> QuoteResult {
    fetch_symbol_with(agent, cfg, symbol, now, |agent, symbol, now| {
        yahoo::fetch_quote(agent, symbol, now)
    })
}

/// Same, with the Yahoo fetch handed in, so a test can run without the network.
pub fn fetch_symbol_with<F>(agent: &ureq::Agent, cfg: &FeedCfg, symbol: &str, now: i64, yahoo: F) -> QuoteResult
where
    F: Fn(&ureq::Agent, &str, i64) -> Result<Quote, String>,
{
    if cfg.uses_cw() {
        match cw::fetch_quote(agent, &cfg.base, &cfg.token, &cfg.config, symbol, now) {
            Ok(quote) => {
                return QuoteResult {
                    symbol: symbol.to_string(),
                    result: Ok(quote),
                    feed: Feed::ChartsWatcher,
                    fallback: None,
                };
            }
            Err(err) => {
                // Fall through to Yahoo, and keep the reason for the panel.
                return QuoteResult {
                    symbol: symbol.to_string(),
                    result: yahoo(agent, symbol, now),
                    feed: Feed::Yahoo,
                    fallback: Some(err),
                };
            }
        }
    }
    QuoteResult {
        symbol: symbol.to_string(),
        result: yahoo(agent, symbol, now),
        feed: Feed::Yahoo,
        fallback: None,
    }
}

/// Owns three threads: quotes (serialised), symbol search and the config list.
pub struct Fetcher {
    requests: Sender<(u64, Vec<String>, FeedCfg)>,
    pub results: Receiver<QuoteMsg>,
    searches: Sender<(u64, String)>,
    pub searches_rx: Receiver<SearchMsg>,
    configs: Sender<(u64, FeedCfg)>,
    pub configs_rx: Receiver<ConfigsMsg>,
}

impl Fetcher {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = channel::<(u64, Vec<String>, FeedCfg)>();
        let (res_tx, res_rx) = channel::<QuoteMsg>();
        let (search_tx, search_rx) = channel::<(u64, String)>();
        let (search_res_tx, search_res_rx) = channel::<SearchMsg>();
        let (configs_tx, configs_rx) = channel::<(u64, FeedCfg)>();
        let (configs_res_tx, configs_res_rx) = channel::<ConfigsMsg>();

        std::thread::Builder::new()
            .name("tickerbar-quotes".into())
            .spawn(move || {
                let agent = cw::agent();
                while let Ok((seq, symbols, cfg)) = req_rx.recv() {
                    let now = chrono::Local::now().timestamp();
                    let mut results = Vec::with_capacity(symbols.len());
                    for symbol in &symbols {
                        let result = fetch_symbol(&agent, &cfg, symbol, now);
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
                let agent = yahoo::agent();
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
            .name("tickerbar-configs".into())
            .spawn(move || {
                let agent = cw::agent();
                while let Ok((seq, cfg)) = configs_rx.recv() {
                    let result = cw::fetch_configs(&agent, &cfg.base, &cfg.token);
                    if configs_res_tx.send(ConfigsMsg { seq, result }).is_err() {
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
            configs: configs_tx,
            configs_rx: configs_res_rx,
        }
    }

    pub fn request(&self, seq: u64, symbols: Vec<String>, cfg: FeedCfg) {
        let _ = self.requests.send((seq, symbols, cfg));
    }

    pub fn search(&self, seq: u64, query: String) {
        let _ = self.searches.send((seq, query));
    }

    pub fn configs(&self, seq: u64, cfg: FeedCfg) {
        let _ = self.configs.send((seq, cfg));
    }
}
