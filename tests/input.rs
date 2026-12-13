//! Synthetic pointer clicks on every panel control.
//!
//! The window cannot be opened here, so the panel is drawn into an egui
//! context and the pointer events are fed in by hand. A control that does not
//! report `clicked()` for a press and release inside its own rect fails.

use tickerbar::app::App;
use tickerbar::config::{Config, StockCfg};
use tickerbar::egui::{self, Event, Modifiers, PointerButton, Rect, pos2, vec2};

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(980.0, 980.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        app.draw_ui(ui, &ctx);
    });
    // No renderer here: drop the font textures instead of leaking them.
    output.textures_delta.clear();
}

/// Press and release at one point, spread over three frames so egui has the
/// widget rects of the last pass when the press arrives.
fn click(ctx: &egui::Context, app: &mut App, pos: egui::Pos2) {
    app.last_click = None;
    frame(ctx, app, vec![Event::PointerMoved(pos)]);
    frame(
        ctx,
        app,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    frame(
        ctx,
        app,
        vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
}

fn panel_app() -> App {
    let mut cfg = Config::default();
    cfg.stocks = vec![
        StockCfg::new("AAPL", "Apple Inc."),
        StockCfg::new("MSFT", "Microsoft Corporation"),
        StockCfg::new("NVDA", "NVIDIA Corporation"),
    ];
    let mut app = App::with_config(cfg);
    app.headless = true;
    app.panel_open = true;
    app.render_panel = true;
    // A couple of hit rows, so the row controls exist too.
    app.search_hits = vec![
        tickerbar::yahoo::Hit {
            symbol: "TSLA".to_string(),
            name: "Tesla Inc.".to_string(),
            exchange: "NASDAQ".to_string(),
            kind: "equity".to_string(),
            why: None,
        },
        tickerbar::yahoo::Hit {
            symbol: "AMD".to_string(),
            name: "Advanced Micro Devices".to_string(),
            exchange: "NASDAQ".to_string(),
            kind: "equity".to_string(),
            why: None,
        },
    ];
    app
}

#[test]
fn every_panel_control_answers_a_click() {
    let ctx = egui::Context::default();
    let mut app = panel_app();
    frame(&ctx, &mut app, Vec::new());

    let names: Vec<String> = app
        .controls
        .iter()
        .filter(|control| control.clickable)
        .map(|control| control.name.clone())
        .collect();
    assert!(names.len() >= 14, "expected the panel controls, found {names:?}");
    for expected in [
        "poll:5s",
        "width:Fit",
        "theme:Light",
        "after-hours",
        "check-now",
        "source:ChartsWatcher",
        "show-token",
        "list-configs",
        "test",
        "save",
        "row1-up",
        "row0-remove",
        "hit:TSLA",
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "{expected} is missing from {names:?}"
        );
    }

    let hits = app.search_hits.clone();
    for name in names {
        // Lay the panel out again: one click can move the controls below it,
        // and adding a symbol clears the hit rows.
        app.search_hits = hits.clone();
        frame(&ctx, &mut app, Vec::new());
        let Some(centre) = app
            .controls
            .iter()
            .find(|control| control.name == name)
            .map(|control| control.rect.center())
        else {
            panic!("{name} disappeared from the panel");
        };
        click(&ctx, &mut app, centre);
        let answered = app.last_click.as_ref().map(|(who, _)| who.clone());
        assert_eq!(
            answered.as_deref(),
            Some(name.as_str()),
            "{name} did not report a click at {centre:?}"
        );
    }
}

#[test]
fn a_search_that_never_answers_times_out() {
    let mut app = panel_app();
    app.add_text = "BTC-USD".to_string();
    // A search is in flight and no answer has come back.
    app.search_for = "BTC-USD".to_string();
    app.search_looking = true;
    app.search_sent_at = Some(10.0);
    app.now = 17.0;
    app.check_search_deadline(17.0);
    assert!(app.search_looking, "7 s is inside the deadline");
    assert!(app.search_note().expect("a note").contains("Looking"));

    app.now = 18.0;
    app.check_search_deadline(18.0);
    assert!(!app.search_looking, "8 s must end the wait");
    let note = app.search_note().expect("a note");
    assert!(!note.contains("Looking"), "{note}");
    assert!(note.contains("timed out"), "{note}");
    assert!(note.contains("BTC-USD"), "{note}");
}

#[test]
fn a_click_on_the_panel_background_is_not_a_control() {
    let ctx = egui::Context::default();
    let mut app = panel_app();
    frame(&ctx, &mut app, Vec::new());
    // The very bottom of the panel is below every control.
    let panel = app
        .controls
        .iter()
        .find(|control| control.name == "panel")
        .map(|control| control.rect)
        .expect("the panel rect");
    click(&ctx, &mut app, pos2(panel.right() - 3.0, panel.bottom() - 2.0));
    assert!(
        app.last_click.is_none(),
        "the panel background must not answer a command: {:?}",
        app.last_click
    );
}
