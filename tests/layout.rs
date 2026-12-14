//! Layout measurements derived from content rather than constants.

#[test]
fn card_height_from_row_count() {
    let short = tickerbar::ui::detail_height_for(4);
    let tall = tickerbar::ui::detail_height_for(12);
    assert!(tall > short, "tall card {tall} should exceed short card {short}");
}

#[test]
fn panel_height_from_content() {
    let small = tickerbar::ui::panel_height_for(1, 0, false, 0.0, false);
    let big = tickerbar::ui::panel_height_for(8, 6, true, 200.0, true);
    assert!(big > small, "big panel {big} should exceed small panel {small}");
}

#[test]
fn bar_item_columns_match_mockup() {
    assert_eq!(tickerbar::ui::BAR_ITEM_GAP, 8.0);
    assert_eq!(tickerbar::ui::BAR_SPARK_W, 56.0);
    assert_eq!(tickerbar::ui::BAR_SPARK_H, 18.0);
}

#[test]
fn sidebar_columns_match_mockup() {
    assert_eq!(tickerbar::ui::SIDEBAR_W, 224.0);
    assert_eq!(tickerbar::ui::SIDEBAR_HEADER_H, 44.0);
    assert_eq!(tickerbar::ui::SIDEBAR_ROW_RANK_W, 14.0);
    assert_eq!(tickerbar::ui::SIDEBAR_ROW_GAP, 8.0);
    assert_eq!(tickerbar::ui::SIDEBAR_ROW_SYM_X, 34.0);
}

#[test]
fn header_row_height_from_ascent() {
    let h1 = tickerbar::ui::header_row_height(10.0, 8.0);
    assert!(h1 >= 10.0 + 8.0);
    // 150% scale.
    let h2 = tickerbar::ui::header_row_height(15.0, 12.0);
    assert!(h2 >= 15.0 + 12.0);
}
