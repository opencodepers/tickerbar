//! Tickerbar: a thin always-on-top strip with live stock prices.

use std::time::{Duration, Instant};
use tickerbar::app::{App, BAR_H, DETAIL_H, PANEL_GAP};
use tickerbar::config::{Config, Theme};
use tickerbar::model::{Quote, fmt_local, fmt_local_time, fmt_price, fmt_volume};
use tickerbar::stream::{Stream, StreamEvent};
use tickerbar::{shot, yahoo};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first() {
        match first.as_str() {
            "--check" => {
                let Some(symbol) = args.get(1) else {
                    eprintln!("usage: tickerbar --check SYMBOL");
                    std::process::exit(2);
                };
                std::process::exit(check(symbol));
            }
            "--stream" => {
                let Some(list) = args.get(1) else {
                    eprintln!("usage: tickerbar --stream SYMBOL[,SYMBOL] [SECONDS]");
                    std::process::exit(2);
                };
                let symbols: Vec<String> = list
                    .split(',')
                    .map(|s| s.trim().to_uppercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                let secs = args.get(2).and_then(|s| s.parse::<f64>().ok()).unwrap_or(30.0);
                std::process::exit(stream_check(symbols, secs));
            }
            "--render-shot" => {
                let mut path: Option<String> = None;
                let mut panel = false;
                let mut light = false;
                let mut tooltip = false;
                let mut detail = false;
                for arg in &args[1..] {
                    match arg.as_str() {
                        "--panel" => panel = true,
                        "--light" => light = true,
                        "--tooltip" => tooltip = true,
                        "--detail" => detail = true,
                        other => path = Some(other.to_string()),
                    }
                }
                let Some(path) = path else {
                    eprintln!("usage: tickerbar --render-shot out.png [--panel] [--light]");
                    std::process::exit(2);
                };
                std::process::exit(render_shot(&path, panel, light, tooltip, detail));
            }
            "-h" | "--help" => usage(),
            other => {
                eprintln!("unknown argument: {other}");
                usage();
                std::process::exit(2);
            }
        }
        return;
    }
    run_window();
}

fn usage() {
    println!("Tickerbar");
    println!("  tickerbar                          show the bar");
    println!("  tickerbar --check SYMBOL           fetch one symbol and print what parsed");
    println!("  tickerbar --stream SYMBOLS [SECS]  listen for live ticks and print each one");
    println!("  tickerbar --render-shot FILE.png   draw the bar to a PNG (add --panel, --light, --tooltip, --detail)");
}

fn run_window() {
    hide_console();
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
    if cfg.position.is_some() {
        // A position saved on another screen is clamped into the stored one.
        let (x, y) = cfg.place(cfg.monitor.unwrap_or((1920.0, 1080.0)));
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

fn check(symbol: &str) -> i32 {
    let symbol = symbol.trim().to_uppercase();
    let agent = yahoo::agent();
    let now = chrono::Local::now().timestamp();
    match yahoo::fetch_quote(&agent, &symbol, now) {
        Ok(quote) => {
            print_quote(&quote);
            0
        }
        Err(err) => {
            println!("{symbol}: fetch failed: {err}");
            1
        }
    }
}

fn print_quote(q: &Quote) {
    let range = match (q.day_low, q.day_high) {
        (Some(low), Some(high)) => format!("{} – {}", fmt_price(low, q.decimals), fmt_price(high, q.decimals)),
        _ => "—".to_string(),
    };
    let rows = [
        ("source", "Yahoo Finance v8 chart, 1m/1d".to_string()),
        ("symbol", q.symbol.clone()),
        ("name", q.name.clone()),
        ("exchange", q.exchange.clone()),
        ("currency", q.currency.clone()),
        ("last price", format!("{} {}", q.price_str(), q.currency)),
        ("previous", fmt_price(q.previous_close, q.decimals)),
        ("change", format!("{} ({})", q.change_str(), q.pct_str())),
        ("day range", range),
        (
            "open",
            q.open
                .map(|v| fmt_price(v, q.decimals))
                .unwrap_or_else(|| "—".to_string()),
        ),
        ("volume", q.volume.map(fmt_volume).unwrap_or_else(|| "—".to_string())),
        ("market", q.market_state.label().to_string()),
        ("quote time", fmt_local(q.quote_time)),
        ("after-hours", q.after_str().unwrap_or_else(|| "none".to_string())),
        ("sparkline", format!("{} intraday closes", q.candles.len())),
    ];
    for (label, value) in rows {
        println!("{label:<13} {value}");
    }
}

/// Listen to the live socket and print each tick, with the time it arrived.
fn stream_check(symbols: Vec<String>, secs: f64) -> i32 {
    if symbols.is_empty() {
        eprintln!("no symbols given");
        return 2;
    }
    println!("stream {} for {:?}, {secs} s", tickerbar::stream::URL, symbols);
    let stream = Stream::spawn(symbols.clone());
    let start = Instant::now();
    let mut ticks = 0usize;
    let mut last_state = String::new();
    let mut reason = String::new();
    while start.elapsed().as_secs_f64() < secs {
        match stream.events.recv_timeout(Duration::from_millis(200)) {
            Ok(StreamEvent::State(state)) => {
                let label = state.label();
                if label != last_state {
                    println!("[{:7.1}s] stream {label}", start.elapsed().as_secs_f64());
                    last_state = label.clone();
                    reason = label;
                }
            }
            Ok(StreamEvent::Tick(tick)) => {
                ticks += 1;
                let digits = if tick.price >= 1.0 { 2 } else { 6 };
                let high = tick
                    .day_high
                    .map(|v| fmt_price(v, digits))
                    .unwrap_or_else(|| "—".into());
                let low = tick.day_low.map(|v| fmt_price(v, digits)).unwrap_or_else(|| "—".into());
                let volume = tick.volume.map(fmt_volume).unwrap_or_else(|| "—".into());
                println!(
                    "[{:7.1}s] {:<9} {} {}  {} {}  day {}–{}  vol {}  frame {}",
                    start.elapsed().as_secs_f64(),
                    tick.symbol,
                    fmt_price(tick.price, digits),
                    tick.currency,
                    tick.change
                        .map(tickerbar::model::fmt_change)
                        .unwrap_or_else(|| "—".into()),
                    tick.change_pct
                        .map(tickerbar::model::fmt_pct)
                        .unwrap_or_else(|| "—".into()),
                    low,
                    high,
                    volume,
                    fmt_local_time(tick.time_secs()),
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    println!("{ticks} ticks from {} in {secs} s ({reason})", symbols.join(","));
    if ticks > 0 { 0 } else { 2 }
}

fn render_shot(path: &str, panel: bool, light: bool, tooltip: bool, detail: bool) -> i32 {
    let mut cfg = Config::load();
    if light {
        cfg.theme = Theme::Light;
    }
    let mut app = App::with_config(cfg);

    // Real quotes, fetched now. If the network fails the bar shows that.
    let agent = yahoo::agent();
    let now = chrono::Local::now().timestamp();
    let results = yahoo::fetch_batch(&agent, &app.symbols(), now);
    app.apply_results(results, 0.0, Instant::now());

    if panel {
        app.panel_open = true;
        app.render_panel = true;
        app.add_text = "appl".to_string();
        app.search_for = "appl".to_string();
        match yahoo::search(&agent, "appl") {
            Ok(hits) => app.search_hits = hits,
            Err(err) => app.search_err = Some(err),
        }
    }

    // Let the real socket connect, so the screenshot shows the true stream state.
    app.ensure_stream();
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(5) {
        app.ingest_stream(0.0);
        if app.stream_state.is_live() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    app.headless = true;
    if tooltip {
        app.force_hover = Some(0);
    }
    if detail {
        app.detail = Some(0);
    }
    let height = if panel {
        BAR_H + PANEL_GAP + app.panel_height() + 10.0
    } else if detail {
        BAR_H + PANEL_GAP + DETAIL_H + 10.0
    } else if tooltip {
        BAR_H + app.tooltip_height() + 8.0
    } else {
        BAR_H
    };
    let width = 1440.0;
    match shot::render_png(&mut app, std::path::Path::new(path), width, height) {
        Ok(()) => {
            println!("wrote {path}");
            0
        }
        Err(err) => {
            eprintln!("could not render {path}: {err}");
            1
        }
    }
}

/// The bar needs no console. Hide the one Windows attaches to a console build.
#[cfg(windows)]
fn hide_console() {
    unsafe extern "system" {
        fn GetConsoleWindow() -> isize;
        fn ShowWindow(window: isize, command: i32) -> i32;
    }
    unsafe {
        let window = GetConsoleWindow();
        if window != 0 {
            ShowWindow(window, 0); // SW_HIDE
        }
    }
}

#[cfg(not(windows))]
fn hide_console() {}
