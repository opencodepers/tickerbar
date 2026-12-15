use tickerbar::binance;
use tickerbar::cw;
use tickerbar::model::Mover;
use tickerbar::webull;

#[test]
fn parse_binance_tickers_from_saved_response() {
    let body = std::fs::read_to_string("tests/data/binance_ticker.json").unwrap();
    let coins = tickerbar::binance::parse_tickers(&body).unwrap();
    assert!(!coins.is_empty());
    for c in &coins {
        assert!(c.price > 0.0);
    }
}

#[test]
fn crypto_gainers_sort_and_filter() {
    let body = std::fs::read_to_string("tests/data/binance_24hr.json").unwrap();
    let gainers = binance::gainers_from_body(&body, 1_000_000.0).unwrap();
    // dust (low volume) and negative dropped
    assert!(gainers.iter().all(|c| c.pct > 0.0));
    assert!(gainers.iter().all(|c| c.quote_volume.unwrap_or(0.0) >= 1_000_000.0));
    for w in gainers.windows(2) {
        assert!(w[0].pct >= w[1].pct);
    }
    assert!(gainers.len() <= 10);
    // top pct among qualifying is first
    assert_eq!(gainers[0].pair, "AAAUSDT");
}

#[test]
fn ranking_drops_zero_price_and_caps_at_ten() {
    let mut movers: Vec<Mover> = (0..15)
        .map(|i| Mover {
            symbol: format!("S{i}"),
            name: format!("S{i}"),
            price: if i == 3 { 0.0 } else { 10.0 },
            change: 1.0,
            change_pct: i as f64,
            candles: Vec::new(),
        })
        .collect();
    movers[13].change_pct = movers[12].change_pct;
    tickerbar::app::rank_movers(&mut movers);
    assert_eq!(movers.len(), 10);
    assert!(movers.iter().all(|m| m.price > 0.0));
    for w in movers.windows(2) {
        assert!(w[0].change_pct >= w[1].change_pct);
    }
}

#[test]
#[test]
fn parse_webull_gainers_from_saved_response() {
    let body = std::fs::read_to_string("tests/data/webull_gainers.json").unwrap();
    let rows = webull::parse_gainers(&body).unwrap();
    assert!(!rows.is_empty());
    assert_eq!(rows[0].symbol, "NWGL");
    assert!(!rows[0].name.is_empty());
}

#[test]
fn parse_webull_gainers_alias_works() {
    let body = std::fs::read_to_string("tests/data/webull_gainers.json").unwrap();
    let rows = webull::gainers_from_body(&body).unwrap();
    assert_eq!(rows.len(), webull::parse(&body).unwrap().len());
}

fn backoff_grows_on_rate_limit() {
    assert_eq!(tickerbar::yahoo::next_backoff(0.0), 4.0);
    assert_eq!(tickerbar::yahoo::next_backoff(4.0), 8.0);
    assert_eq!(tickerbar::yahoo::next_backoff(30.0), 30.0);
}

#[test]
fn chartswatcher_toplist_reaches_bar2() {
    let body = std::fs::read_to_string("docs/checks/gainers-raw.json").unwrap();
    let rows = cw::parse_toplist(&body).unwrap();
    let gainers = cw::movers_from_rows(&rows);
    assert!(!gainers.is_empty());
    assert_eq!(gainers[0].symbol, "NWGL");
    assert_eq!(gainers[0].price, 8.85);
    assert!(gainers[0].change_pct > 300.0);
    assert_eq!(gainers[0].name, "NWGL");
}

#[test]
fn empty_chartswatcher_list_falls_back() {
    let rows: Vec<cw::CwRow> = Vec::new();
    let gainers = cw::movers_from_rows(&rows);
    assert!(gainers.is_empty());
}
