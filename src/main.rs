//! Tickerbar: a thin always-on-top strip with live stock prices.
//!
//! This binary is the window only. The text commands live in `tb-cli`, so this
//! one can be a pure Windows GUI program with no console attached.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::sync::Arc;
use tickerbar::app::{App, BAR_H};
use tickerbar::config::Config;
use tickerbar::icon;

fn main() {
    // `--debug-input` draws the last click and the control that took it at the
    // bottom of the panel. It is off unless this flag is given.
    let debug_input = std::env::args().any(|arg| arg == "--debug-input");
    let dump_state = std::env::args().any(|arg| arg == "--dump-state");
    let check_clip = std::env::args().any(|arg| arg == "--check-clip");
    let cfg = Config::load();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Tickerbar")
        .with_inner_size([1280.0, BAR_H])
        .with_min_inner_size([240.0, BAR_H])
        .with_decorations(false)
        .with_has_shadow(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_taskbar(false)
        .with_window_level(eframe::egui::WindowLevel::AlwaysOnTop);
    if let Some((width, height, rgba)) = icon::load() {
        viewport = viewport.with_icon(Arc::new(eframe::egui::IconData { rgba, width, height }));
    }
    // Start where the bar was left. The app moves it once it knows which
    // monitor it landed on.
    if let Some((x, y)) = cfg.position {
        viewport = viewport.with_position(eframe::egui::pos2(x, y));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let build = move |cc: &eframe::CreationContext<'_>| {
        let mut app = App::new(cc);
        app.debug_input = debug_input;
        app.dump_state = dump_state;
        app.check_clip = check_clip;
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    if let Err(err) = eframe::run_native("Tickerbar", options, Box::new(build)) {
        eprintln!("Tickerbar could not start: {err}");
        std::process::exit(1);
    }
}
