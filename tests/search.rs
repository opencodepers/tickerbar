//! The search: the bundled list must answer at once, with no network at all.

use tickerbar::app::{App, Clipboard};
use tickerbar::config::{Config, Source};
use tickerbar::cw::CwConfig;

fn offline() -> App {
    let mut app = App::with_config(Config::default());
    app.net_search = false;
    app.panel_open = true;
    app
}

fn symbols(app: &App) -> Vec<String> {
    app.search_hits.iter().map(|hit| hit.symbol.clone()).collect()
}

/// Type one character at a time, the way the field does, and keep the clock.
fn type_text(app: &mut App, text: &str, start: f64, step: f64) -> f64 {
    let mut now = start;
    for ch in text.chars() {
        app.add_text.push(ch);
        now += step;
        app.now = now;
        app.update_search(now);
    }
    now
}

#[test]
fn tlsa_finds_tesla_with_the_network_off() {
    let mut app = offline();
    let began = 100.0;
    let now = type_text(&mut app, "tlsa", began, 0.05);
    assert!(now - began <= 0.3, "the test must stay inside 300 ms");
    let found = symbols(&app);
    assert_eq!(
        found.first().map(String::as_str),
        Some("TSLA"),
        "tlsa must find TSLA first: {found:?}"
    );
    let tesla = &app.search_hits[0];
    assert!(tesla.name.starts_with("Tesla"), "{}", tesla.name);
    assert!(!tesla.kind.is_empty(), "a built-in row carries a type mark");
    assert!(found.len() <= 8, "the panel shows the top 8 at most");
}

#[test]
fn the_builtin_list_answers_tsla_aapl_and_btc_usd() {
    for (typed, want) in [("tsla", "TSLA"), ("aapl", "AAPL"), ("btc-usd", "BTC-USD")] {
        let mut app = offline();
        app.add_text = typed.to_string();
        app.update_search(1.0);
        let found = symbols(&app);
        assert!(
            found.first().map(String::as_str) == Some(want),
            "{typed} must find {want} first, got {found:?}"
        );
    }
}

#[test]
fn a_name_prefix_finds_the_symbol() {
    let mut app = offline();
    app.add_text = "microso".to_string();
    app.update_search(1.0);
    assert!(
        symbols(&app).iter().any(|symbol| symbol == "MSFT"),
        "{:?}",
        symbols(&app)
    );
}

#[test]
fn a_junk_string_says_no_match() {
    let mut app = offline();
    app.add_text = "zzzqqq".to_string();
    app.now = 5.0;
    app.update_search(5.0);
    assert!(app.search_hits.is_empty());
    let note = app.search_note().expect("a note");
    assert!(note.contains("No match for"), "{note}");
    assert!(note.contains("zzzqqq"), "{note}");
}

#[test]
fn the_line_says_searching_for_two_seconds_at_most() {
    let mut app = offline();
    app.add_text = "zzzqqq".to_string();
    app.update_search(10.0);
    // A request is outstanding: the line may say Searching.
    app.yahoo_for = Some("zzzqqq".to_string());
    app.yahoo_sent_at = 10.0;
    app.now = 10.5;
    assert_eq!(app.search_note().as_deref(), Some("Searching"));
    app.now = 11.9;
    assert_eq!(app.search_note().as_deref(), Some("Searching"));
    // Two seconds after it went out, the line states the result.
    app.now = 12.1;
    let note = app.search_note().expect("a note");
    assert!(!note.contains("Searching"), "{note}");
    assert!(note.contains("No match for"), "{note}");
}

#[test]
fn a_yahoo_answer_adds_rows_after_the_builtin_ones() {
    let mut app = offline();
    app.add_text = "tlsa".to_string();
    app.update_search(1.0);
    app.search_query = "tlsa".to_string();
    app.apply_search(
        "tlsa".to_string(),
        Ok(vec![tickerbar::yahoo::Hit {
            symbol: "TSLA.L".to_string(),
            name: "Tesla Inc.".to_string(),
            exchange: "LSE".to_string(),
            kind: "equity".to_string(),
            why: None,
        }]),
    );
    let found = symbols(&app);
    assert_eq!(found.first().map(String::as_str), Some("TSLA"));
    assert!(found.contains(&"TSLA.L".to_string()), "{found:?}");
    assert!(found.len() <= 8, "{found:?}");
}

#[test]
fn an_answer_for_another_text_is_dropped() {
    let mut app = offline();
    app.add_text = "tlsa".to_string();
    app.update_search(1.0);
    let before = app.search_hits.len();
    app.apply_search(
        "aapl".to_string(),
        Ok(vec![tickerbar::yahoo::Hit {
            symbol: "AAPL".to_string(),
            name: "Apple Inc.".to_string(),
            exchange: "NASDAQ".to_string(),
            kind: "equity".to_string(),
            why: None,
        }]),
    );
    assert_eq!(app.search_hits.len(), before, "a stale answer must not land");
    assert!(app.yahoo_for.is_none() || app.yahoo_for.as_deref() != Some("aapl"));
}

/// A clipboard a test can fill in.
struct Stub(&'static str);

impl Clipboard for Stub {
    fn read(&self) -> Option<String> {
        Some(self.0.to_string())
    }
}

#[test]
fn the_paste_action_fills_the_token_from_the_clipboard() {
    let mut app = App::with_config(Config::default());
    app.clipboard = Box::new(Stub("  cwt_9f2ab7d4e1  "));
    app.paste_token();
    assert_eq!(app.cw_token, "cwt_9f2ab7d4e1");
}

#[test]
fn a_paste_event_goes_into_the_token_and_the_search_field() {
    let mut app = App::with_config(Config::default());
    // Ctrl+V with the token field focused: the event is taken, not inserted twice.
    app.paste_pending = Some("cwt_abcdef\n".to_string());
    app.paste_token();
    assert_eq!(app.cw_token, "cwt_abcdef");
    // A paste into the search field runs the search at once.
    app.clipboard = Box::new(Stub("tlsa"));
    let text = app.take_paste().expect("a paste");
    app.paste_search(&text);
    assert_eq!(app.add_text, "tlsa");
    assert_eq!(symbols(&app).first().map(String::as_str), Some("TSLA"));
}

#[test]
fn the_data_section_is_hidden_for_yahoo() {
    let mut app = App::with_config(Config::default());
    app.cfg.source = Source::Yahoo;
    let yahoo = app.data_height();
    let yahoo_panel = app.panel_height();
    app.cfg.source = Source::ChartsWatcher;
    app.cw_configs = vec![CwConfig {
        id: "cfg_1".to_string(),
        name: "Megacaps".to_string(),
    }];
    app.cw_config = "cfg_1".to_string();
    let charts = app.data_height();
    assert!(
        charts > yahoo,
        "ChartsWatcher adds the token and chart rows: {charts} vs {yahoo}"
    );
    assert!(app.panel_height() > yahoo_panel);
    // The dropdown shows the saved name, never the id.
    assert_eq!(app.picked_chart_label(), "Megacaps");
}
