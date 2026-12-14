#[test]
fn old_config_keys_still_load() {
    let json = r#"{"sidebar_open": false, "sidebar_width": 300.0}"#;
    let cfg = tickerbar::config::Config::from_json(json);
    assert!(!cfg.gainers_open);
    assert!(!cfg.gainers_crypto);
}
