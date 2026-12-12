//! Background workers: one HTTP client per thread, never the UI thread.

use crate::model::Quote;
use crate::yahoo::{self, Hit};
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct QuoteMsg {
    pub seq: u64,
    pub results: Vec<(String, Result<Quote, String>)>,
}

pub struct SearchMsg {
    pub seq: u64,
    pub query: String,
    pub result: Result<Vec<Hit>, String>,
}

/// Owns two threads: quotes (serialised) and symbol search.
pub struct Fetcher {
    requests: Sender<(u64, Vec<String>)>,
    pub results: Receiver<QuoteMsg>,
    searches: Sender<(u64, String)>,
    pub searches_rx: Receiver<SearchMsg>,
}

impl Fetcher {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = channel::<(u64, Vec<String>)>();
        let (res_tx, res_rx) = channel::<QuoteMsg>();
        let (search_tx, search_rx) = channel::<(u64, String)>();
        let (search_res_tx, search_res_rx) = channel::<SearchMsg>();

        std::thread::Builder::new()
            .name("tickerbar-quotes".into())
            .spawn(move || {
                let agent = yahoo::agent();
                while let Ok((seq, symbols)) = req_rx.recv() {
                    let now = chrono::Local::now().timestamp();
                    let results = yahoo::fetch_batch(&agent, &symbols, now);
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
                    let result = yahoo::search(&agent, &query);
                    if search_res_tx.send(SearchMsg { seq, query, result }).is_err() {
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
        }
    }

    pub fn request(&self, seq: u64, symbols: Vec<String>) {
        let _ = self.requests.send((seq, symbols));
    }

    pub fn search(&self, seq: u64, query: String) {
        let _ = self.searches.send((seq, query));
    }
}
