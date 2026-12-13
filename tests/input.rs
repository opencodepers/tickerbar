//! Synthetic pointer clicks on every panel control.
//!
//! The window cannot be opened here, so the panel is drawn into an egui
//! context and the pointer events are fed in by hand. A control that does not
//! report `clicked()` for a press and release inside its own rect fails.

use tickerbar::app::{App, Clipboard};
use tickerbar::config::{Config, Source, StockCfg};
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
    // ChartsWatcher, so the token and chart rows are in the panel too.
    app.cfg.source = Source::ChartsWatcher;
    app.cfg.cw_token = "cwt_9f2ab7d4e1".to_string();
    app.cw_token = app.cfg.cw_token.clone();
    app.cw_configs = vec![
        tickerbar::cw::CwConfig {
            id: "cfg_1".to_string(),
            name: "Megacaps".to_string(),
        },
        tickerbar::cw::CwConfig {
            id: "cfg_2".to_string(),
            name: "Semis".to_string(),
        },
    ];
    app.cw_config = "cfg_1".to_string();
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
        "source:Yahoo",
        "show-token",
        "paste-token",
        "load-charts",
        "chart-pick",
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
fn a_search_note_never_stays_on_searching() {
    let mut app = panel_app();
    app.net_search = false;
    app.add_text = "zzzqqq".to_string();
    app.update_search(10.0);
    // No answer has come back yet: the line may say Searching.
    app.yahoo_for = Some("zzzqqq".to_string());
    app.yahoo_sent_at = 10.0;
    app.now = 10.9;
    assert_eq!(app.search_note().as_deref(), Some("Searching"));

    // Two seconds is the whole allowance.
    app.now = 12.1;
    let note = app.search_note().expect("a note");
    assert!(!note.contains("Searching"), "{note}");
    assert!(note.contains("No match for"), "{note}");
}

/// A clipboard a test can fill in.
struct Stub(&'static str);

impl Clipboard for Stub {
    fn read(&self) -> Option<String> {
        Some(self.0.to_string())
    }
}

#[test]
fn the_paste_control_fills_the_token_from_a_stub() {
    let ctx = egui::Context::default();
    let mut app = panel_app();
    app.clipboard = Box::new(Stub("cwt_from_clipboard"));
    app.cw_token.clear();
    frame(&ctx, &mut app, Vec::new());
    let centre = app
        .controls
        .iter()
        .find(|control| control.name == "paste-token")
        .map(|control| control.rect.center())
        .expect("the Paste control");
    click(&ctx, &mut app, centre);
    assert_eq!(app.cw_token, "cwt_from_clipboard");
    assert_eq!(
        app.last_click.as_ref().map(|(who, _)| who.as_str()),
        Some("paste-token")
    );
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

/// A clipboard that is empty, so a test can prove the paste event is the source.
struct Nothing;

impl Clipboard for Nothing {
    fn read(&self) -> Option<String> {
        None
    }
}

#[test]
fn a_paste_event_lands_in_the_search_field() {
    let ctx = egui::Context::default();
    let mut app = panel_app();
    app.clipboard = Box::new(Nothing);
    app.add_text.clear();
    app.search_hits.clear();
    // The field asks for focus on the first frame; the paste comes after that.
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, vec![Event::Paste("tlsa".to_string())]);
    assert_eq!(app.add_text, "tlsa");
    let first = app.search_hits.first().map(|hit| hit.symbol.as_str());
    assert_eq!(first, Some("TSLA"), "{:?}", app.search_hits.len());
}
