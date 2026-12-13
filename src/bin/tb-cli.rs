//! Text commands for Tickerbar: `tb-cli --check`, `--stream` and `--render-shot`.
//!
//! These live in a console binary of their own, because `tickerbar.exe` is built
//! as a Windows GUI program and has no console to print to.

use std::time::{Duration, Instant};
use tickerbar::app::{App, BAR_H, DETAIL_H, PANEL_GAP, PANEL_W};
use tickerbar::config::{Config, Source, Theme};
use tickerbar::model::{Quote, fmt_local, fmt_local_time, fmt_price, fmt_volume};
use tickerbar::stream::{Stream, StreamEvent};
use tickerbar::{cw, shot, worker, yahoo};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(first) = args.first() else {
        usage();
        std::process::exit(2);
    };
    match first.as_str() {
        "--check" => {
            let Some(symbol) = args.get(1) else {
                eprintln!("usage: tb-cli --check SYMBOL");
                std::process::exit(2);
            };
            std::process::exit(check(symbol));
        }
        "--stream" => {
            let Some(list) = args.get(1) else {
                eprintln!("usage: tb-cli --stream SYMBOL[,SYMBOL] [SECONDS]");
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
        "--search" => {
            let Some(text) = args.get(1) else {
                eprintln!("usage: tb-cli --search TEXT");
                std::process::exit(2);
            };
            std::process::exit(search(text));
        }
        "--cw-configs" => std::process::exit(cw_configs()),
        "--cw-data" => {
            let (Some(config), Some(symbol)) = (args.get(1), args.get(2)) else {
                eprintln!("usage: tb-cli --cw-data CONFIG_ID SYMBOL");
                std::process::exit(2);
            };
            std::process::exit(cw_data(config, symbol));
        }
        "--render-shot" => {
            let mut path: Option<String> = None;
            let mut panel = false;
            let mut light = false;
            let mut tooltip = false;
            let mut detail = false;
            let mut debug = false;
            let mut width = PANEL_W;
            let mut skip = false;
            let mut size = None;
            for arg in &args[1..] {
                if skip {
                    skip = false;
                    continue;
                }
                match arg.as_str() {
                    "--width" | "--panel-width" => skip = true,
                    "--panel" => panel = true,
                    "--light" => light = true,
                    "--tooltip" => tooltip = true,
                    "--detail" => detail = true,
                    "--debug-input" => debug = true,
                    other => path = Some(other.to_string()),
                }
            }
            let mut iter = args.iter();
            while let Some(arg) = iter.next() {
                if arg == "--width" || arg == "--panel-width" {
                    size = iter.next().and_then(|value| value.parse::<f32>().ok());
                }
            }
            if let Some(size) = size {
                width = size;
            }
            let Some(path) = path else {
                eprintln!(
                    "usage: tb-cli --render-shot out.png [--panel] [--light] [--tooltip] [--detail] [--debug-input] [--width N]"
                );
                std::process::exit(2);
            };
            std::process::exit(render_shot(&path, panel, light, tooltip, detail, debug, width));
        }
        "-h" | "--help" => usage(),
        other => {
            eprintln!("unknown argument: {other}");
            usage();
            std::process::exit(2);
        }
    }
}

fn usage() {
    println!("Tickerbar command line");
    println!("  tb-cli --check SYMBOL           fetch one symbol and print what parsed");
    println!("  tb-cli --stream SYMBOLS [SECS]  listen for live ticks and print each one");
    println!("  tb-cli --search TEXT            run the panel's search and print the rows");
    println!("  tb-cli --cw-configs             list the ChartsWatcher configs from the saved token");
    println!("  tb-cli --cw-data ID SYMBOL      print the raw ChartsWatcher data answer once");
    println!("  tb-cli --render-shot FILE.png   draw the bar to a PNG (add --panel, --light, --tooltip, --detail)");
    println!("The bar itself is tickerbar.exe, or `cargo run --bin tickerbar`.");
}

/// The saved ChartsWatcher token, or a plain line. Nothing echoes the token.
fn cw_token() -> Option<String> {
    let token = Config::load().cw_token;
    if token.trim().is_empty() {
        println!("No ChartsWatcher token in the config. Paste it in the panel first.");
        return None;
    }
    Some(token)
}

fn cw_configs() -> i32 {
    let Some(token) = cw_token() else { return 2 };
    let agent = cw::agent();
    let url = cw::configs_url(cw::BASE);
    println!("GET {url}");
    println!("Authorization: Bearer {}", cw::REDACTED);
    match cw::raw(&agent, &url, &token) {
        Ok((status, body)) => {
            println!("HTTP {status}\n{body}");
            if status == 200 { 0 } else { 1 }
        }
        Err(err) => {
            println!("{err}");
            1
        }
    }
}

fn cw_data(config: &str, symbol: &str) -> i32 {
    let Some(token) = cw_token() else { return 2 };
    let agent = cw::agent();
    let url = cw::data_url(cw::BASE, config, symbol);
    println!("GET {url}");
    println!("Authorization: Bearer {}", cw::REDACTED);
    match cw::raw(&agent, &url, &token) {
        Ok((status, body)) => {
            println!("HTTP {status}\n{body}");
            match cw::parse_data(&body, symbol) {
                Ok(quote) => {
                    println!(
                        "\nparsed: {} {} {} %{}",
                        quote.symbol,
                        quote.price_str(),
                        quote.name,
                        quote.pct_str()
                    );
                    0
                }
                Err(err) => {
                    println!("\nparse failed: {err}");
                    1
                }
            }
        }
        Err(err) => {
            println!("{err}");
            1
        }
    }
}

/// The panel's search: Yahoo first, then the local near-miss list.
fn search(text: &str) -> i32 {
    let agent = yahoo::agent();
    let mut hits = match yahoo::search(&agent, text) {
        Ok(hits) => hits,
        Err(err) => {
            // The panel keeps old rows and shows this line; here it is the end.
            println!("search failed: {err}");
            return 1;
        }
    };
    let seen: Vec<String> = hits.iter().map(|hit| hit.symbol.clone()).collect();
    let room = 8usize.saturating_sub(hits.len());
    hits.extend(tickerbar::suggest::fuzzy(text, &seen, room));
    if hits.is_empty() {
        match tickerbar::suggest::nearest(text) {
            Some(symbol) => println!("No match for \u{201c}{text}\u{201d}, did you mean {symbol}?"),
            None => println!("No match for \u{201c}{text}\u{201d}"),
        }
        return 2;
    }
    for (index, hit) in hits.iter().enumerate() {
        let tag = hit
            .why
            .as_ref()
            .map(|why| format!("  [{why}]"))
            .unwrap_or_else(|| format!("  {}", hit.exchange));
        println!(
            "{}{:<10} {:<34}{}",
            if index == 0 { "> " } else { "  " },
            hit.symbol,
            hit.name,
            tag
        );
    }
    0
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
        ("source", "Yahoo Finance v8 chart, 1m/1d, pre and post".to_string()),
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
        ("extended", q.after_str().unwrap_or_else(|| "none".to_string())),
        ("sparkline", format!("{} regular-session closes", q.candles.len())),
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

fn render_shot(path: &str, panel: bool, light: bool, tooltip: bool, detail: bool, debug: bool, panel_w: f32) -> i32 {
    let mut cfg = Config::load();
    if light {
        cfg.theme = Theme::Light;
    }
    let mut app = App::with_config(cfg);

    // Real quotes, fetched now. If the network fails the bar shows that.
    let agent = yahoo::agent();
    let now = chrono::Local::now().timestamp();
    let results: Vec<worker::QuoteResult> = yahoo::fetch_batch(&agent, &app.symbols(), now)
        .into_iter()
        .map(|(symbol, result)| worker::QuoteResult {
            symbol,
            result,
            feed: worker::Feed::Yahoo,
            fallback: None,
        })
        .collect();
    app.apply_results(results, 0.0, Instant::now());

    if debug {
        app.debug_input = true;
        app.debug_line = Some("click (214, 498) -> theme:Light".to_string());
    }
    if panel {
        app.panel_open = true;
        app.render_panel = true;
        app.panel_w = panel_w;
        // The built-in list answers at once, so the shot needs no search call.
        app.net_search = false;
        app.add_text = "tlsa".to_string();
        app.update_search(0.0);
        // ChartsWatcher rows, so the whole Data section is in the picture.
        app.put_token("cwt_9f2ab7d4e1");
        app.cw_configs = vec![
            cw::CwConfig {
                id: "cfg_1".to_string(),
                name: "Megacaps".to_string(),
            },
            cw::CwConfig {
                id: "cfg_2".to_string(),
                name: "Semis".to_string(),
            },
        ];
        app.cw_config = "cfg_1".to_string();
        app.set_source(Source::ChartsWatcher);
        app.cw_test = Some("Token saved".to_string());
        // The bar is drawn at its normal width; the panel keeps the width asked for.
        app.cfg.width_mode = tickerbar::config::WidthMode::Fit;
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
    // The canvas is the bar's normal width; the panel keeps the width asked for.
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
