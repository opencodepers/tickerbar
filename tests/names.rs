//! Company names in the sidebar rows.

use tickerbar::app::display_name;

#[test]
fn no_name_shows_symbol_only() {
    assert_eq!(display_name("AAPL", None), "AAPL");
    assert_eq!(display_name("AAPL", Some("")), "AAPL");
    assert_eq!(display_name("AAPL", Some("AAPL")), "AAPL");
}

#[test]
fn name_used_when_present() {
    assert_eq!(display_name("AAPL", Some("Apple Inc.")), "Apple Inc.");
}
