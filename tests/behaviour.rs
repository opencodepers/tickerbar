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
    fn extended_prices_carry_an_am_or_pm_marker() {
        let after = AfterHours {
            price: 6.08,
            change: -0.17,
            change_pct: -2.72,
            session: Session::Post,
        };
        assert_eq!(fmt_after(&after, 2), "PM 6.08");

        let up = AfterHours {
            price: 10.12,
            change: 0.12,
            change_pct: 1.02,
            session: Session::Post,
        };
        assert_eq!(fmt_after(&up, 2), "PM 10.12");

        let early = AfterHours {
            price: 341.29,
            change: 2.64,
            change_pct: 0.78,
            session: Session::Pre,
        };
        assert_eq!(fmt_after(&early, 2), "AM 341.29");

        let flat = AfterHours {
            price: 10.0,
            change: 0.0,
            change_pct: 0.0,
            session: Session::Post,
        };
        assert_eq!(fmt_after(&flat, 2), "PM 10.00");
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
    use tickerbar::model::{MarketState, fmt_price};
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
        let text = quote.after_str().expect("after-hours text");
        assert!(text.starts_with("PM "), "{text}");
        assert!(text.contains(&fmt_price(5.905, quote.decimals)), "{text}");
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

    /// One fetch result for the current feed.
    pub fn qr(symbol: &str, result: Result<Quote, String>) -> tickerbar::worker::QuoteResult {
        tickerbar::worker::QuoteResult {
            symbol: symbol.to_string(),
            result,
            feed: tickerbar::worker::Feed::Yahoo,
            fallback: None,
        }
    }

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
            candles: vec![price as f32 - 1.0, price as f32],
        }
    }

    #[test]
    fn failed_fetch_keeps_the_last_price_and_marks_it_stale() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("AAPL", "")];
        let mut app = App::with_config(cfg);
        app.now = 10.0;

        let good = sample("AAPL", 338.65);
        app.apply_results(vec![qr("AAPL", Ok(good))], 10.0, Instant::now());
        assert_eq!(app.entries[0].quote.as_ref().map(|q| q.price), Some(338.65));
        assert!(app.status.is_none());
        assert!(!app.is_stale(&app.entries[0]));

        // A later failed request: old price stays, nothing is zeroed, value is stale.
        app.apply_results(
            vec![qr("AAPL", Err("HTTP 500: server error".into()))],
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
        app.entries[0].last_ok = Some(Instant::now() - Duration::from_secs(90));
        assert!(app.is_stale(&app.entries[0]));
    }

    #[test]
    fn a_failure_without_any_previous_quote_stays_empty() {
        let mut cfg = Config::default();
        cfg.stocks = vec![StockCfg::new("ZZZZ", "")];
        let mut app = App::with_config(cfg);
        app.apply_results(
            vec![qr("ZZZZ", Err("Yahoo: no data found".into()))],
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
        app.apply_results(vec![qr("AAPL", Ok(quote))], 1.0, Instant::now());
        assert_eq!(app.effective_poll(), 2.0);

        let mut closed = sample("AAPL", 10.0);
        closed.market_state = MarketState::Closed;
        app.apply_results(vec![qr("AAPL", Ok(closed))], 2.0, Instant::now());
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
            why: None,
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
        app.apply_results(vec![qr("AAPL", Ok(sample("AAPL", 10.0)))], 1.0, Instant::now());
        assert!(app.pulse.is_empty(), "first load does not pulse");
        app.apply_results(vec![qr("AAPL", Ok(sample("AAPL", 10.0)))], 2.0, Instant::now());
        assert!(app.pulse.is_empty(), "same price does not pulse");
        app.apply_results(vec![qr("AAPL", Ok(sample("AAPL", 11.0)))], 3.0, Instant::now());
        assert!(app.pulse.contains_key("AAPL"));
    }
}

mod proto_tests {
    use tickerbar::proto::{base64_decode, base64_encode, decode_frame, parse_pricing};

    /// Real frames captured from wss://streamer.finance.yahoo.com/?version=2.
    const ETH: &str = include_str!("data/stream_eth.json");
    const BTC: &str = include_str!("data/stream_btc.json");

    #[test]
    fn eth_frame_decodes_to_the_values_yahoo_sent() {
        let tick = decode_frame(ETH).expect("ETH frame");
        assert_eq!(tick.symbol, "ETH-USD");
        assert!((tick.price - 1477.43).abs() < 0.02, "{}", tick.price);
        assert_eq!(tick.currency, "USD");
        assert_eq!(tick.exchange, "CCC");
        assert!((tick.change.unwrap() - 14.23).abs() < 0.02);
        assert!((tick.change_pct.unwrap() - 0.97).abs() < 0.02);
        assert!((tick.day_high.unwrap() - 1493.28).abs() < 0.02);
        assert!((tick.day_low.unwrap() - 1457.51).abs() < 0.02);
        // Zigzag: the raw varint is twice the volume.
        assert_eq!(tick.volume, Some(5_489_911_808));
        assert_eq!(tick.time_secs(), 1_797_160_766);
        assert!((tick.previous_close().unwrap() - 1463.20).abs() < 0.02);
    }

    #[test]
    fn btc_frame_decodes_without_the_json_envelope() {
        // Read the payload out of the envelope through JSON, so a file checked
        // out with CRLF line endings reads the same as one with LF.
        let envelope: serde_json::Value = serde_json::from_str(BTC).expect("envelope");
        let bare = envelope["message"].as_str().expect("message field");
        let tick = decode_frame(bare).expect("BTC frame");
        assert_eq!(tick.symbol, "BTC-USD");
        assert!((tick.price - 47725.62).abs() < 0.02, "{}", tick.price);
        assert_eq!(tick.volume, Some(15_213_881_344));
        assert!((tick.day_high.unwrap() - 48631.35).abs() < 0.02);
        assert!((tick.day_low.unwrap() - 47595.43).abs() < 0.02);
        assert!((tick.change.unwrap() - 79.54).abs() < 0.02);
    }

    #[test]
    fn a_frame_without_a_price_is_rejected() {
        // Field 1 = "AAPL", nothing else.
        assert!(parse_pricing(b"\x0a\x04AAPL").is_err());
        // No symbol at all.
        assert!(parse_pricing(b"\x15\x00\x00\x80\x3f").is_err());
        assert!(parse_pricing(b"").is_err());
    }

    #[test]
    fn base64_round_trips_and_rejects_junk() {
        let all: Vec<u8> = (0..=255u8).collect();
        assert_eq!(base64_decode(&base64_encode(&all)).unwrap(), all);
        assert_eq!(base64_decode("AAEC").unwrap(), vec![0, 1, 2]);
        assert_eq!(base64_decode("AA==").unwrap(), vec![0]);
        assert!(base64_decode("***").is_err());
        assert!(decode_frame("{\"type\":\"pong\"}").is_err());
        assert!(decode_frame("{\"type\":\"pricing\"}").is_err());
        assert!(decode_frame("not base64 at all").is_err());
    }
}

mod stream_tests {
    use tickerbar::stream::{MAX_FAILED_CONNECTS, StreamState, reconnect_delay};

    #[test]
    fn reconnect_backoff_doubles_and_stops_eight_seconds() {
        assert_eq!(reconnect_delay(1).as_secs(), 1);
        assert_eq!(reconnect_delay(2).as_secs(), 2);
        assert_eq!(reconnect_delay(3).as_secs(), 4);
        assert_eq!(reconnect_delay(4).as_secs(), 8);
        assert_eq!(reconnect_delay(9).as_secs(), 8);
        assert_eq!(MAX_FAILED_CONNECTS, 3);
    }

    #[test]
    fn states_read_as_plain_english() {
        assert_eq!(StreamState::Live.label(), "live");
        assert!(
            StreamState::Off {
                reason: "network: refused".into()
            }
            .label()
            .starts_with("off: network")
        );
        assert!(StreamState::Connecting { attempt: 2 }.label().contains("2"));
    }
}

mod live_data_tests {
    use tickerbar::app::App;
    use tickerbar::config::Config;
    use tickerbar::proto::Pricing;

    fn pricing(symbol: &str, price: f64, change: f64) -> Pricing {
        Pricing {
            symbol: symbol.to_string(),
            price,
            time_ms: 1_700_000_000_000,
            currency: "USD".to_string(),
            exchange: "NMS".to_string(),
            hours_code: Some(1),
            kind_code: Some(1),
            change: Some(change),
            change_pct: Some(change / (price - change) * 100.0),
            day_high: Some(price + 1.0),
            day_low: Some(price - 1.0),
            volume: Some(1_000),
            last_size: None,
            price_hint: None,
            short_name: Some(symbol.to_string()),
        }
    }

    #[test]
    fn a_tick_before_the_first_poll_keeps_a_real_previous_close() {
        let mut app = App::with_config(Config::default());
        app.apply_tick(pricing("AAPL", 200.0, 2.5), 1.0);
        let quote = app
            .entries
            .iter()
            .find(|e| e.symbol == "AAPL")
            .and_then(|e| e.quote.as_ref())
            .expect("quote from a tick");
        assert_eq!(quote.price, 200.0);
        assert!((quote.previous_close - 197.5).abs() < 1e-9);
        assert_eq!(quote.day_high, Some(201.0));
        assert_eq!(app.stream_ticks, 1);
        assert_eq!(app.stream_last, Some(("AAPL".to_string(), 1_700_000_000)));
    }

    #[test]
    fn a_tick_for_an_unknown_symbol_is_ignored() {
        let mut app = App::with_config(Config::default());
        app.apply_tick(pricing("ZZZZ", 10.0, 0.1), 1.0);
        assert_eq!(app.stream_ticks, 0);
    }

    #[test]
    fn typed_symbols_are_recognised_but_words_are_not() {
        assert!(App::looks_like_symbol("AAPL"));
        assert!(App::looks_like_symbol("lloy.l"));
        assert!(App::looks_like_symbol("BTC-USD"));
        assert!(App::looks_like_symbol("^FTSE"));
        assert!(!App::looks_like_symbol(""));
        assert!(!App::looks_like_symbol("too long for a ticker"));
    }

    #[test]
    fn a_rate_limit_holds_the_next_poll_off() {
        let mut app = App::with_config(Config::default());
        app.now = 5.0;
        app.rate_limit_until = Some(15.0);
        assert_eq!(app.poll_wait(), 10.0);
        app.rate_limit_until = None;
        assert_eq!(app.poll_wait(), 2.0);
    }

    #[test]
    fn a_429_sets_backoff_4_then_8_then_16_then_30() {
        let mut app = App::with_config(Config::default());
        for (i, expected) in [4.0, 8.0, 16.0, 30.0, 30.0].iter().enumerate() {
            app.now = i as f64;
            let failed = vec![crate::app_tests::qr(
                "AAPL",
                Err("HTTP 429: Too Many Requests".to_string()),
            )];
            app.apply_results(failed, i as f64, std::time::Instant::now());
            assert_eq!(app.rate_backoff, *expected);
        }
        assert_eq!(tickerbar::yahoo::next_backoff(0.0), 4.0);
        assert!(tickerbar::yahoo::is_rate_limited("HTTP 429: slow down"));
        assert!(!tickerbar::yahoo::is_rate_limited("HTTP 500: boom"));
    }
}

mod extended_hours_tests {
    use tickerbar::model::{MarketState, Session};
    use tickerbar::yahoo::parse_chart;

    /// A real AAPL response with `includePrePost=true`: 231 pre-market bars,
    /// 390 regular bars and 138 after-hours bars.
    const AAPL: &str = include_str!("data/chart_aapl_prepost.json");

    #[test]
    fn the_after_hours_price_comes_from_the_post_bars() {
        // 16:20 New York: the regular session is over, the post one is on.
        let quote = parse_chart(AAPL, 1_797_030_000).expect("AAPL chart");
        // The regular close stays as it is.
        assert_eq!(quote.price, 338.65);
        assert_eq!(quote.previous_close, 341.43);
        let after = quote.after.as_ref().expect("an after-hours price");
        assert_eq!(after.session, Session::Post);
        assert!((after.price - 339.46).abs() < 0.02, "{}", after.price);
        assert!((after.change - (339.46 - 338.65)).abs() < 0.02);
        assert_eq!(quote.after_str().as_deref(), Some("PM 339.46"));
    }

    #[test]
    fn the_sparkline_keeps_the_regular_session_only() {
        let quote = parse_chart(AAPL, 1_797_030_000).expect("AAPL chart");
        assert_eq!(quote.candles.len(), 390, "pre and post bars must not get in");
    }

    #[test]
    fn the_extended_price_is_hidden_while_the_market_is_open() {
        let mut quote = parse_chart(AAPL, 1_797_030_000).expect("AAPL chart");
        quote.market_state = MarketState::Open;
        assert!(quote.after.is_some());
        assert_eq!(quote.after_str(), None);
    }

    #[test]
    fn a_session_with_only_pre_bars_reports_am() {
        // Two pre bars and two regular bars, no post bars.
        let body = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"TEST","regularMarketPrice":100.0,
            "chartPreviousClose":98.0,"regularMarketTime":1700000000,"priceHint":2,
            "currentTradingPeriod":{"pre":{"start":90,"end":100},"regular":{"start":100,"end":200},"post":{"start":200,"end":300}}},
            "timestamp":[95,99,100,150],
            "indicators":{"quote":[{"open":[99.0,99.0,99.0,100.0],"close":[99.2,99.4,99.5,100.0]}]}}]}}"#;
        let quote = parse_chart(body, 50).expect("chart");
        let after = quote.after.as_ref().expect("a pre-market price");
        assert_eq!(after.session, Session::Pre);
        assert!((after.price - 99.4).abs() < 1e-9);
        assert_eq!(quote.after_str().as_deref(), Some("AM 99.40"));
    }
}

mod chart_tests {
    use tickerbar::yahoo::{chart_url, parse_chart};

    const AAPL: &str = include_str!("data/chart_aapl.json");

    #[test]
    fn the_chart_gives_intraday_closes_for_the_sparkline() {
        let quote = parse_chart(AAPL, 1_797_020_001).expect("AAPL chart");
        assert!(quote.candles.len() > 100, "{}", quote.candles.len());
        let last = *quote.candles.last().unwrap() as f64;
        assert!(
            (last - quote.price).abs() / quote.price < 0.01,
            "{last} vs {}",
            quote.price
        );
        assert!(quote.candles.iter().all(|c| c.is_finite() && *c > 0.0));
    }

    #[test]
    fn tickers_with_a_suffix_or_a_futures_caret_are_encoded() {
        assert_eq!(
            chart_url("LLOY.L"),
            "https://query1.finance.yahoo.com/v8/finance/chart/LLOY.L?interval=1m&range=1d&includePrePost=true"
        );
        // Yahoo takes the caret literally, so it is left as it is.
        assert!(chart_url("^FTSE").contains("^FTSE"));
        assert!(chart_url("BTC-USD").contains("BTC-USD"));
    }
}

mod config_monitor_tests {
    use tickerbar::config::Config;

    #[test]
    fn the_monitor_size_survives_a_round_trip() {
        let mut cfg = Config::default();
        cfg.monitor = Some((1920.0, 1080.0));
        cfg.position = Some((100.0, 0.0));
        let back = Config::from_json(&cfg.to_json());
        assert_eq!(back.monitor, Some((1920.0, 1080.0)));
        assert_eq!(back.position, Some((100.0, 0.0)));
    }

    #[test]
    fn a_bad_monitor_size_is_dropped() {
        let cfg = Config::from_json(r#"{"monitor": [0.0, 0.0]}"#);
        assert_eq!(cfg.monitor, None);
    }

    #[test]
    fn a_saved_position_is_clamped_into_the_monitor() {
        let mut cfg = Config::default();
        cfg.position = Some((5000.0, 4000.0));
        assert_eq!(cfg.place((1920.0, 1080.0)), (1840.0, 1050.0));
        cfg.position = Some((-40.0, -10.0));
        assert_eq!(cfg.place((1920.0, 1080.0)), (0.0, 0.0));
    }

    /// Two fake screens: a laptop panel and a wide one beside it.
    const LAPTOP: ((f32, f32), f32) = ((1920.0, 1080.0), 1.0);
    const WIDE: ((f32, f32), f32) = ((3440.0, 1440.0), 1.25);

    fn key(monitor: ((f32, f32), f32)) -> String {
        tickerbar::config::monitor_key(monitor.0, monitor.1)
    }

    #[test]
    fn each_monitor_keeps_its_own_spot() {
        let mut cfg = Config::default();
        cfg.remember_position(&key(LAPTOP), (12.0, 0.0), LAPTOP.0);
        cfg.remember_position(&key(WIDE), (2600.0, 200.0), WIDE.0);
        assert_eq!(cfg.restore_position(&key(LAPTOP), LAPTOP.0), (12.0, 0.0));
        assert_eq!(cfg.restore_position(&key(WIDE), WIDE.0), (2600.0, 200.0));
        assert_eq!(cfg.positions.len(), 2);
        // Two screens with the same size but a different scale are not the same.
        assert_ne!(key(LAPTOP), tickerbar::config::monitor_key(LAPTOP.0, 1.5));
        let back = Config::from_json(&cfg.to_json());
        assert_eq!(back.restore_position(&key(WIDE), WIDE.0), (2600.0, 200.0));
    }

    #[test]
    fn a_monitor_that_is_gone_falls_back_without_leaving_the_screen() {
        let mut cfg = Config::default();
        cfg.remember_position(&key(WIDE), (2600.0, 200.0), WIDE.0);
        // The wide screen is unplugged; the laptop must still show the bar.
        let laptop = cfg.restore_position(&key(LAPTOP), LAPTOP.0);
        assert_eq!(laptop, (LAPTOP.0.0 - 80.0, 200.0));
        assert!(laptop.0 <= LAPTOP.0.0 - 80.0 && laptop.1 <= LAPTOP.0.1 - 30.0);
        // Nothing saved at all: the top-left corner.
        let empty = Config::default();
        assert_eq!(empty.restore_position(&key(LAPTOP), LAPTOP.0), (0.0, 0.0));
    }

    #[test]
    fn an_older_config_moves_its_one_position_to_a_monitor_entry() {
        let old = r#"{"position": [40, 10], "monitor": [2560, 1440]}"#;
        let cfg = Config::from_json(old);
        assert_eq!(cfg.positions.len(), 1);
        assert_eq!(cfg.restore_position("2560x1440@1.00", (2560.0, 1440.0)), (40.0, 10.0));
        assert_eq!(cfg.position, Some((40.0, 10.0)));
    }
}

mod search_tests {
    use tickerbar::app::App;
    use tickerbar::config::Config;
    use tickerbar::suggest::{self, CLOSE_MATCH};
    use tickerbar::yahoo::{Hit, parse_search};

    fn hit(symbol: &str) -> Hit {
        Hit {
            symbol: symbol.to_string(),
            name: "Test".to_string(),
            exchange: String::new(),
            kind: "equity".to_string(),
            why: None,
        }
    }

    #[test]
    fn a_near_miss_still_finds_the_symbol() {
        let aapl = suggest::fuzzy("aple", &[], 8);
        assert_eq!(aapl.first().map(|h| h.symbol.as_str()), Some("AAPL"));
        assert_eq!(aapl[0].why.as_deref(), Some(CLOSE_MATCH));

        let bitcoin = suggest::fuzzy("bitcoin", &[], 8);
        assert_eq!(bitcoin.first().map(|h| h.symbol.as_str()), Some("BTC-USD"));

        let btc = suggest::fuzzy("btc", &[], 8);
        assert_eq!(btc.first().map(|h| h.symbol.as_str()), Some("BTC-USD"));

        let ftse = suggest::fuzzy("ftse", &[], 8);
        assert_eq!(ftse.first().map(|h| h.symbol.as_str()), Some("^FTSE"));

        // A symbol that is already in the list is not offered twice.
        let skip = vec!["AAPL".to_string()];
        assert!(suggest::fuzzy("aple", &skip, 8).iter().all(|h| h.symbol != "AAPL"));
    }

    #[test]
    fn crypto_quotes_survive_the_search_filter() {
        let body = include_str!("data/search_btc.json");
        let hits = parse_search(body).expect("btc search");
        assert_eq!(hits.first().map(|h| h.symbol.as_str()), Some("BTC-USD"));
        assert!(hits[0].kind.eq_ignore_ascii_case("Cryptocurrency"), "{}", hits[0].kind);
        assert!(hits.iter().all(|hit| hit.why.is_none()));
    }

    #[test]
    fn the_arrow_keys_move_the_marker_and_enter_adds_that_row() {
        let mut app = App::with_config(Config::default());
        app.panel_open = true;
        app.search_hits = vec![hit("LLOY.L"), hit("AZN.L")];
        assert_eq!(app.search_picked, 0);
        app.pick(1);
        assert_eq!(app.search_picked, 1);
        assert!(app.add_picked());
        assert!(app.entries.iter().any(|entry| entry.symbol == "AZN.L"));
        assert!(!app.entries.iter().any(|entry| entry.symbol == "LLOY.L"));
        // The marker wraps at both ends.
        app.search_hits = vec![hit("A"), hit("B")];
        app.search_picked = 0;
        app.pick(1);
        app.pick(1);
        assert_eq!(app.search_picked, 0);
        app.pick(-1);
        assert_eq!(app.search_picked, 1);
    }

    #[test]
    fn an_empty_answer_says_what_to_type_instead() {
        let mut app = App::with_config(Config::default());
        app.add_text = "aapxxx".to_string();
        app.search_query = "aapxxx".to_string();
        app.apply_search("aapxxx".to_string(), Ok(Vec::new()));
        assert!(app.search_hits.is_empty());
        let note = app.search_note().expect("a note");
        assert!(note.contains("No match for"), "{note}");
        assert!(note.contains("did you mean AAPL"), "{note}");
    }

    #[test]
    fn a_failed_search_keeps_the_rows_and_records_the_reason() {
        let mut app = App::with_config(Config::default());
        app.add_text = "aapl".to_string();
        app.search_query = "aapl".to_string();
        app.search_hits = vec![hit("AAPL")];
        app.apply_search("aapl".to_string(), Err("HTTP 429: too many requests".to_string()));
        assert_eq!(app.search_hits.len(), 1, "the last rows must stay");
        let reason = app.search_err.clone().expect("the reason");
        assert!(reason.contains("HTTP 429"), "{reason}");
    }
}
