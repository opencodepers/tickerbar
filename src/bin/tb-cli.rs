//! Text commands for Tickerbar: `tb-cli --check`, `--stream` and `--render-shot`.
//!
//! These live in a console binary of their own, because `tickerbar.exe` is built
//! as a Windows GUI program and has no console to print to.

use std::time::{Duration, Instant};
use tickerbar::app::{App, PANEL_GAP, PANEL_W};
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
        "--cw-symbols" => std::process::exit(cw_symbols()),
        "--cw-toplist" => {
            let Some(config) = args.get(1) else {
                eprintln!("usage: tb-cli --cw-toplist CONFIG_ID");
                std::process::exit(2);
            };
            std::process::exit(cw_toplist(config));
        }
        "--gainers" => {
            let config = args.get(1).cloned().unwrap_or_default();
            std::process::exit(gainers(&config));
        }
        "--render-shot" => {
            let mut path: Option<String> = None;
            let mut panel = false;
            let mut light = false;
            let mut debug = false;
            let mut fit = false;
            let mut detail = false;
            let mut after = false;
            let mut alerts: usize = 0;
            let mut width = PANEL_W;
            let mut canvas = 1440.0f32;
            let mut height: Option<f32> = None;
            let mut stocks: Option<Vec<String>> = None;
            let mut fake_gainers = false;
            let mut skip = false;
            let mut size = None;
            let mut scale = 2.0f32;
            for arg in &args[1..] {
                if skip {
                    skip = false;
                    continue;
                }
                match arg.as_str() {
                    "--width" | "--panel-width" | "--canvas" | "--height" | "--symbols" | "--scale" | "--alerts" => {
                        skip = true
                    }
                    "--panel" => panel = true,
                    "--light" => light = true,
                    "--debug-input" => debug = true,
                    "--fit" => fit = true,
                    "--detail" => detail = true,
                    "--after" => after = true,
                    "--fake-gainers" => fake_gainers = true,
                    other => path = Some(other.to_string()),
                }
            }
            let mut iter = args.iter();
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--width" | "--panel-width" => {
                        size = iter.next().and_then(|value| value.parse::<f32>().ok());
                    }
                    "--canvas" => {
                        canvas = iter
                            .next()
                            .and_then(|value| value.parse::<f32>().ok())
                            .unwrap_or(1440.0);
                    }
                    "--height" => {
                        height = iter.next().and_then(|value| value.parse::<f32>().ok());
                    }
                    "--fit" => {
                        fit = true;
                    }
                    "--symbols" => {
                        stocks = iter.next().map(|list| {
                            list.split(',')
                                .map(|symbol| symbol.trim().to_uppercase())
                                .filter(|symbol| !symbol.is_empty())
                                .collect()
                        });
                    }
                    "--scale" => {
                        scale = iter.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(2.0);
                    }
                    "--alerts" => {
                        alerts = iter.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                    }
                    "--detail" => {
                        detail = true;
                    }
                    "--after" => {
                        after = true;
                    }
                    "--fake-gainers" => {
                        fake_gainers = true;
                    }
                    _ => {}
                }
            }
            if let Some(size) = size {
                width = size;
            }
            let Some(path) = path else {
                eprintln!(
                    "usage: tb-cli --render-shot out.png [--panel] [--light] [--debug-input] [--width N] [--canvas N] [--symbols A,B]"
                );
                std::process::exit(2);
            };
            std::process::exit(render_shot(
                &path, panel, light, debug, fit, detail, after, alerts, width, canvas, height, stocks, scale, fake_gainers,
            ));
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
    println!("  tb-cli --cw-symbols             check the user id and key: print the symbol list");
    println!("  tb-cli --cw-toplist ID          print one saved chart-list answer once");
    println!("  tb-cli --render-shot FILE.png   draw the bar to a PNG (add --panel, --light)");
    println!("     --canvas 900 --symbols AAPL,MSFT draw the bar at that width with these symbols");
    println!("The bar itself is tickerbar.exe, or `cargo run --bin tickerbar`.");
}

/// The saved user id and API key, or a plain line. Nothing echoes the key.
fn credentials() -> Option<(String, String)> {
    let cfg = Config::load();
    if cfg.cw_user.trim().is_empty() || cfg.cw_key.trim().is_empty() {
        println!("No ChartsWatcher user id or API key in the config. Paste them in the panel first.");
        return None;
    }
    Some((cfg.cw_user, cfg.cw_key))
}

/// The auth check: `GET /data/v1/symbols`.
fn cw_symbols() -> i32 {
    let Some((user, key)) = credentials() else {
        println!(
            "GET {}/data/v1/symbols?user_id=<UserID>&api_key={}",
            cw::BASE,
            cw::REDACTED
        );
        return 2;
    };
    let agent = cw::agent();
    let url = cw::symbols_url(cw::BASE, &user, &key);
    println!("GET {}", cw::shown(&url, &key));
    match cw::raw(&agent, &url, &key) {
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

/// One saved chart list, printed once so the column keys are known.
fn cw_toplist(config: &str) -> i32 {
    let Some((user, key)) = credentials() else { return 2 };
    let agent = cw::agent();
    let url = cw::toplist_url(cw::BASE, &user, &key, config);
    println!("GET {}", cw::shown(&url, &key));
    match cw::raw(&agent, &url, &key) {
        Ok((status, body)) => {
            println!("HTTP {status}\n{body}");
            match cw::parse_toplist(&body) {
                Ok(rows) => {
                    for row in rows {
                        println!(
                            "row {} price {:?} change {:?} pct {:?}",
                            row.symbol, row.price, row.change, row.pct
                        );
                    }
                    0
                }
                Err(err) => {
                    println!("parse failed: {err}");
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

fn render_shot(
    path: &str,
    panel: bool,
    light: bool,
    debug: bool,
    fit: bool,
    detail: bool,
    after: bool,
    alerts: usize,
    panel_w: f32,
    canvas: f32,
    height_override: Option<f32>,
    stocks: Option<Vec<String>>,
    scale: f32,
    fake_gainers: bool,
) -> i32 {
    let mut cfg = Config::load();
    if light {
        cfg.theme = Theme::Light;
    }
    if fit {
        cfg.width_mode = tickerbar::config::WidthMode::Fit;
    }
    if let Some(stocks) = stocks {
        cfg.stocks = stocks
            .into_iter()
            .map(|symbol| tickerbar::config::StockCfg::new(symbol, String::new()))
            .collect();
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

    if after {
        if let Some(entry) = app.entries.get_mut(0) {
            if let Some(q) = entry.quote.as_mut() {
                q.after = Some(tickerbar::model::AfterHours {
                    price: q.price + 0.5,
                    change: 0.5,
                    change_pct: 0.5 / q.price * 100.0,
                    session: tickerbar::model::Session::Post,
                });
                q.market_state = tickerbar::model::MarketState::After;
            }
        }
    }

    if alerts > 0 {
        if let Some(entry) = app.entries.get(0) {
            let symbol = entry.symbol.clone();
            for i in 0..alerts {
                app.cfg
                    .stocks
                    .iter_mut()
                    .find(|s| s.symbol.eq_ignore_ascii_case(&symbol))
                    .map(|s| {
                        s.alerts.push(tickerbar::config::AlertCfg {
                            direction: tickerbar::config::AlertDirection::Above,
                            price: 100.0 + i as f64,
                            state: tickerbar::config::AlertState::Armed,
                        })
                    });
            }
        }
    }

    if detail {
        if !app.entries.is_empty() {
            app.detail = Some(0);
        }
    }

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
        app.cw_user = "1001".to_string();
        app.put_key("cw-key-9f2ab7d4e1");
        app.cw_config = "cfg_1".to_string();
        app.set_source(Source::ChartsWatcher);
        app.cw_test = Some("Saved. The user id, key and chart list are set.".to_string());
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
    // Populate the gainers so the shot shows them.
    let ctx = tickerbar::egui::Context::default();
    tickerbar::theme::install(&ctx);
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(6) {
        app.now = began.elapsed().as_secs_f64();
        app.tick(&ctx);
        if !app.top_movers.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if fake_gainers {
        use tickerbar::model::Mover;
        let mut movers = Vec::new();
        for i in 0..10 {
            movers.push(Mover {
                symbol: format!("G{:02}", i + 1),
                name: format!("Gainer {}", i + 1),
                price: 100.0 + i as f64 * 3.25,
                change: 1.0 + i as f64 * 0.25,
                change_pct: 5.0 - i as f64 * 0.35,
                candles: Vec::new(),
            });
        }
        app.top_movers = movers;
        app.top_crypto = app.top_movers.clone();
        app.gainers_source = "Fake list, fake quotes".to_string();
        app.movers_updated = Some(chrono::Local::now());
        app.movers_age = Some(std::time::Instant::now());
    }
    app.headless = true;
    // A Full strip may wrap when it is drawn, so ask for its rows first.
    let _ = shot::bar_rows(&mut app, canvas);
    let height = if let Some(h) = height_override {
        h
    } else if panel {
        app.bar_height() + PANEL_GAP + app.panel_height() + 10.0
    } else {
        app.stack_height()
    };
    match shot::render_png(&mut app, std::path::Path::new(path), canvas, height, scale) {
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

fn gainers(config_arg: &str) -> i32 {
    let cfg = Config::load();
    let config = if config_arg.trim().is_empty() {
        cfg.cw_config.clone()
    } else {
        config_arg.to_string()
    };
    let Some((user, key)) = credentials() else {
        println!("No ChartsWatcher key set; the app falls back to the fixed symbol list.");
        return 0;
    };
    if config.trim().is_empty() {
        println!("No toplist config id set; pass one or save it in the panel.");
        return 2;
    }
    let agent = cw::agent();
    let url = cw::toplist_url(cw::BASE, &user, &key, &config);
    println!("GET {}", cw::shown(&url, &key));
    match cw::raw(&agent, &url, &key) {
        Ok((status, body)) => {
            println!("HTTP {status}\n{body}");
            match cw::parse_toplist(&body) {
                Ok(rows) => {
                    for row in rows {
                        println!(
                            "row {} price {:?} change {:?} pct {:?}",
                            row.symbol, row.price, row.change, row.pct
                        );
                    }
                    0
                }
                Err(err) => {
                    println!("parse failed: {err}");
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
