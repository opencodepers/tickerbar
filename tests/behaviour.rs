//! Behaviour tests: parsing saved Yahoo responses, config files and the
//! fetch/error state machine. The fixtures in `tests/data/` are real API
//! responses, except where the fixture says otherwise.

mod model_tests {
    use tickerbar::model::*;

    #[test]
    fn change_formatting() {
        assert_eq!(fmt_change(1.234), "+1.23");
        assert_eq!(fmt_change(1.23), "+1.23");
        assert_eq!(fmt_change(-0.17), "-0.17");
        assert_eq!(fmt_change(0.0), "0.00");
        assert_eq!(fmt_change(-0.0), "0.00");
        assert_eq!(fmt_change(0.004), "0.00");
        assert_eq!(fmt_pct(1.02), "+1.02%");
        assert_eq!(fmt_pct(-2.72), "-2.72%");
        assert_eq!(fmt_pct(0.0), "0.00%");
    }

    #[test]
    fn after_hours_string_matches_the_reference_bar() {
        let after = AfterHours {
            price: 6.08,
            change: -0.17,
            change_pct: -2.72,
        };
        assert_eq!(fmt_after(&after), "(After: -0.17 -2.72%)");

        let up = AfterHours {
            price: 10.12,
            change: 0.12,
            change_pct: 1.02,
        };
        assert_eq!(fmt_after(&up), "(After: +0.12 +1.02%)");

        let flat = AfterHours {
            price: 10.0,
            change: 0.0,
            change_pct: 0.0,
        };
        assert_eq!(fmt_after(&flat), "(After: 0.00 0.00%)");
    }

    #[test]
    fn volume_and_price_formatting() {
        assert_eq!(fmt_volume(850), "850");
        assert_eq!(fmt_volume(40_734_396), "40.7M");
        assert_eq!(fmt_volume(1_500_000_000), "1.5B");
        assert_eq!(fmt_price(6.075, 2), "6.08");
        assert_eq!(fmt_price(3.5, 3), "3.500");
    }

    #[test]
    fn local_time_is_a_date_then_a_clock() {
        let text = fmt_local(1_797_020_001);
        assert_eq!(text.len(), 19, "{text}");
        assert_eq!(text.as_bytes()[2], b'/');
        assert_eq!(text.as_bytes()[10], b' ');
    }
}

mod config_tests {
    use tickerbar::config::*;

    #[test]
    fn config_round_trips_through_a_file() {
        let dir = std::env::temp_dir().join(format!("tickerbar-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("TSLA", "Tesla, Inc."), StockCfg::new("AMD", "")];
        cfg.poll_secs = 10;
        cfg.theme = Theme::Light;
        cfg.show_after_hours = false;
        cfg.width_mode = WidthMode::Fit;
        cfg.position = Some((0.0, 12.0));

        assert!(Config::save_to(&path, &cfg), "config write failed");
        let back = Config::load_from(&path);
        assert_eq!(back, cfg);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bad_config_falls_back_to_defaults() {
        for bad in [
            "",
            "{",
            "null",
            r#"{"stocks": "not a list", "poll_secs": 2}"#,
            r#"{"poll_secs": 7, "theme": "purple"}"#,
        ] {
            let cfg = Config::from_json(bad);
            assert_eq!(cfg.stocks.len(), 3, "defaults after bad input {bad:?}");
            assert_eq!(cfg.poll_secs, 2, "poll reset after bad input {bad:?}");
            assert_eq!(cfg.theme, Theme::Dark);
        }
    }

    #[test]
    fn missing_file_uses_default_stocks() {
        let path = std::env::temp_dir().join("tickerbar-does-not-exist/config.json");
        let cfg = Config::load_from(&path);
        let symbols: Vec<&str> = cfg.stocks.iter().map(|s| s.symbol.as_str()).collect();
        assert_eq!(symbols, ["AAPL", "MSFT", "NVDA"]);
    }

    #[test]
    fn unknown_poll_interval_is_reset() {
        let cfg = Config::from_json(r#"{"poll_secs": 3}"#);
        assert_eq!(cfg.poll_secs, 2);
    }
}

mod yahoo_tests {
    use tickerbar::model::MarketState;
    use tickerbar::yahoo::*;

    const AAPL: &str = include_str!("data/chart_aapl.json");
    const MSFT: &str = include_str!("data/chart_msft.json");
    const NXPL_AFTER: &str = include_str!("data/chart_nxpl_after_hours.json");
    const V7_UNAUTHORIZED: &str = include_str!("data/quote_unauthorized.json");

    // 2026-12-11, mid regular session (US Eastern afternoon).
    const OPEN_NOW: i64 = 1_797_020_000;

    #[test]
    fn parses_price_previous_close_and_change() {
        let quote = parse_chart(AAPL, OPEN_NOW).expect("AAPL should parse");
        assert_eq!(quote.symbol, "AAPL");
        assert_eq!(quote.currency, "USD");
        assert_eq!(quote.price, 338.65);
        assert_eq!(quote.previous_close, 341.43);
        assert!((quote.change() - -2.78).abs() < 0.005, "change {}", quote.change());
        assert!(
            (quote.change_pct() - -0.8142).abs() < 0.01,
            "pct {}",
            quote.change_pct()
        );
        assert_eq!(quote.change_str(), "-2.78");
        assert_eq!(quote.pct_str(), "-0.81%");
        assert_eq!(quote.market_state, MarketState::Open);
        assert_eq!(quote.name, "Apple Inc.");
        assert_eq!(quote.exchange, "NasdaqGS");
        assert_eq!(quote.volume, Some(40_734_396));
        assert_eq!(quote.open, Some(341.1300048828125));
        assert!(quote.after.is_none(), "this response has no after-hours block");
    }

    #[test]
    fn parses_a_second_symbol() {
        let quote = parse_chart(MSFT, OPEN_NOW).expect("MSFT should parse");
        assert_eq!(quote.price, 439.91);
        assert_eq!(quote.previous_close, 441.6);
        assert!((quote.change() - -1.69).abs() < 0.005);
        assert_eq!(quote.market_state, MarketState::Open);
        assert_eq!(quote.decimals, 2);
    }

    #[test]
    fn parses_the_after_hours_block() {
        let quote = parse_chart(NXPL_AFTER, 1_797_024_000).expect("NXPL should parse");
        assert_eq!(quote.price, 6.075);
        assert_eq!(quote.previous_close, 6.3864);
        let after = quote.after.clone().expect("after-hours block expected");
        assert!((after.price - 5.905).abs() < 1e-9);
        assert!((after.change - -0.17).abs() < 1e-9);
        assert!((after.change_pct - -2.798).abs() < 0.01);
        assert_eq!(quote.after_str().as_deref(), Some("(After: -0.17 -2.80%)"));
        assert_eq!(quote.market_state, MarketState::After);
    }

    #[test]
    fn market_state_follows_the_session_clock() {
        // 07:00 New York (pre), 11:00 (open), 17:00 (after), 03:00 next day (closed).
        let (pre, reg_start, reg_end, post_end) = (
            Some(1_797_000_000),
            Some(1_797_011_400),
            Some(1_797_034_800),
            Some(1_797_049_200),
        );
        assert_eq!(
            MarketState::from_periods(1_797_005_000, pre, reg_start, reg_end, post_end),
            MarketState::Pre
        );
        assert_eq!(
            MarketState::from_periods(1_797_020_000, pre, reg_start, reg_end, post_end),
            MarketState::Open
        );
        assert_eq!(
            MarketState::from_periods(1_797_040_000, pre, reg_start, reg_end, post_end),
            MarketState::After
        );
        assert_eq!(
            MarketState::from_periods(1_797_060_000, pre, reg_start, reg_end, post_end),
            MarketState::Closed
        );
    }

    #[test]
    fn an_unauthorized_quote_response_becomes_an_error() {
        let err = parse_quote_batch(V7_UNAUTHORIZED, OPEN_NOW).unwrap_err();
        let lower = err.to_lowercase();
        assert!(
            lower.contains("unauthor") || lower.contains("access this feature"),
            "got {err}"
        );
    }

    #[test]
    fn a_delisted_symbol_becomes_an_error() {
        let body = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#;
        let err = parse_chart(body, OPEN_NOW).unwrap_err();
        assert!(err.contains("No data found"), "got {err}");
    }

    #[test]
    fn a_symbol_without_prices_is_an_error() {
        let body = r#"{"chart":{"result":[{"meta":{"symbol":"X"},"timestamp":[]}]}}"#;
        assert!(parse_chart(body, OPEN_NOW).is_err());
    }

    #[test]
    fn search_results_are_parsed_and_capped() {
        let body = include_str!("data/search_appl.json");
        let hits = parse_search(body).expect("search should parse");
        assert!(!hits.is_empty());
        assert!(hits.len() <= 8);
        assert_eq!(hits[0].symbol, "AAPL");
        assert_eq!(hits[0].exchange, "NASDAQ");
    }
}

mod app_tests {
    use std::time::{Duration, Instant};
    use tickerbar::app::*;
    use tickerbar::config::{Config, StockCfg};
    use tickerbar::model::{MarketState, Quote};
    use tickerbar::yahoo::Hit;

    fn sample(symbol: &str, price: f64) -> Quote {
        Quote {
            symbol: symbol.to_string(),
            name: "Sample".into(),
            exchange: "NasdaqGS".into(),
            currency: "USD".into(),
            price,
            previous_close: price - 1.0,
            open: Some(price),
            day_low: Some(price - 2.0),
            day_high: Some(price + 2.0),
            volume: Some(1_000),
            market_state: MarketState::Open,
            quote_time: 1_797_020_000,
            decimals: 2,
            after: None,
        }
    }

    #[test]
    fn failed_fetch_keeps_the_last_price_and_marks_it_stale() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("AAPL", "")];
        let mut app = App::with_config(cfg);
        app.now = 10.0;

        let good = sample("AAPL", 338.65);
        app.apply_results(vec![("AAPL".into(), Ok(good))], 10.0, Instant::now());
        assert_eq!(app.entries[0].quote.as_ref().map(|q| q.price), Some(338.65));
        assert!(app.status.is_none());
        assert!(!app.is_stale(&app.entries[0]));

        // A later failed request: old price stays, nothing is zeroed, value is stale.
        app.apply_results(
            vec![("AAPL".into(), Err("HTTP 500: server error".into()))],
            12.0,
            Instant::now(),
        );
        let entry = &app.entries[0];
        let quote = entry.quote.as_ref().expect("last good price kept");
        assert_eq!(quote.price, 338.65);
        assert_ne!(quote.price, 0.0);
        assert_eq!(entry.error.as_deref(), Some("HTTP 500: server error"));
        assert!(app.status.is_some());
        assert_eq!(entry.last_ok_unix, Some(1_797_020_000));

        // Pretend the last success is older than three polls.
        app.entries[0].last_ok = Some(Instant::now() - Duration::from_secs(30));
        assert!(app.is_stale(&app.entries[0]));
    }

    #[test]
    fn a_failure_without_any_previous_quote_stays_empty() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("ZZZZ", "")];
        let mut app = App::with_config(cfg);
        app.apply_results(
            vec![("ZZZZ".into(), Err("Yahoo: no data found".into()))],
            1.0,
            Instant::now(),
        );
        assert!(app.entries[0].quote.is_none(), "no invented price");
        assert_eq!(app.entries[0].error.as_deref(), Some("Yahoo: no data found"));
    }

    #[test]
    fn poll_interval_follows_the_market() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("AAPL", "")];
        cfg.poll_secs = 2;
        let mut app = App::with_config(cfg);
        let mut quote = sample("AAPL", 10.0);
        quote.market_state = MarketState::Open;
        app.apply_results(vec![("AAPL".into(), Ok(quote))], 1.0, Instant::now());
        assert_eq!(app.effective_poll(), 2.0);

        let mut closed = sample("AAPL", 10.0);
        closed.market_state = MarketState::Closed;
        app.apply_results(vec![("AAPL".into(), Ok(closed))], 2.0, Instant::now());
        assert_eq!(app.effective_poll(), 30.0);
    }

    #[test]
    fn adding_and_moving_stocks_updates_the_config() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("AAPL", ""), StockCfg::new("MSFT", "")];
        let mut app = App::with_config(cfg);
        app.add_hit(&Hit {
            symbol: "tsla".into(),
            name: "Tesla, Inc.".into(),
            exchange: "NASDAQ".into(),
            kind: "Equity".into(),
        });
        assert_eq!(app.symbols(), ["AAPL", "MSFT", "TSLA"]);
        app.move_stock(2, true);
        assert_eq!(app.symbols(), ["AAPL", "TSLA", "MSFT"]);
        assert_eq!(app.cfg.stocks[1].symbol, "TSLA");
        app.remove(0);
        assert_eq!(app.symbols(), ["TSLA", "MSFT"]);
        assert_eq!(app.cfg.stocks[0].symbol, "TSLA");
    }

    #[test]
    fn price_changes_raise_a_pulse_only_when_the_value_moves() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("AAPL", "")];
        let mut app = App::with_config(cfg);
        app.apply_results(vec![("AAPL".into(), Ok(sample("AAPL", 10.0)))], 1.0, Instant::now());
        assert!(app.pulse.is_empty(), "first load does not pulse");
        app.apply_results(vec![("AAPL".into(), Ok(sample("AAPL", 10.0)))], 2.0, Instant::now());
        assert!(app.pulse.is_empty(), "same price does not pulse");
        app.apply_results(vec![("AAPL".into(), Ok(sample("AAPL", 11.0)))], 3.0, Instant::now());
        assert!(app.pulse.contains_key("AAPL"));
    }
}
