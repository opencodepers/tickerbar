//! Tickerbar: a thin always-on-top strip with live stock prices.

/// The drawing library, re-exported so the tests can feed pointer events.
pub use eframe::egui;

pub mod app;
pub mod binance;
pub mod config;
pub mod cw;
pub mod cwlive;
pub mod find;
pub mod icon;
pub mod model;
pub mod proto;
pub mod shot;
pub mod stream;
pub mod strip;
pub mod suggest;
pub mod theme;
pub mod tray;
pub mod ui;
pub mod universe;
#[cfg(windows)]
pub mod winhit;
pub mod worker;
pub mod webull;
pub mod yahoo;
