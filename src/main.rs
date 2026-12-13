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
        .with_always_on_top();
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
    if let Err(err) = eframe::run_native("Tickerbar", options, Box::new(|cc| Ok(Box::new(App::new(cc))))) {
        eprintln!("Tickerbar could not start: {err}");
        std::process::exit(1);
    }
}
