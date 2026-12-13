# Tickerbar

A thin, always-on-top strip for Windows 11 that shows live stock prices.
One native window, drawn with Rust and eframe/egui. No webview, no browser.

![The bar, dark theme](docs/bar-dark.png)

## What it is

A 30 px strip pinned to the top of the primary screen:

- a drag handle and a menu glyph on the left,
- one block per stock: symbol, last price, change and change per cent, the
  after-hours part in brackets when Yahoo has it, and a small intraday
  sparkline drawn from the 1-minute closes,
- a divider, a refresh glyph that spins for 300 ms after a successful refresh,
  another divider, then `Local Time: DD/MM/YYYY HH:MM:SS`,
- a theme toggle and a close glyph on the right.

Hover a block for a card with the full name, exchange, day range, previous
close, open, volume, market state and the time of the last quote.

![Tooltip](docs/tooltip-dark.png)

Click a block to pin a larger card under it: a big sparkline, day range, open,
previous close, volume, exchange, the last quote time and the stream state. Esc
or a click on another block closes it.

![Detail card](docs/detail-dark.png)

The menu glyph opens a 420 px panel: the stock list with move and remove
buttons (remove asks for a second click), a search field that queries Yahoo as
you type, and the settings. Typing a letter or digit while the bar has focus
opens the panel with that text already in the field. Enter adds the first search
hit, or the typed symbol itself when the search has no hit. The footer has two
lines: the last poll, and whether live ticks arrive.

![Panel, dark theme](docs/panel-dark.png)

![Panel, light theme](docs/panel-light.png)

The look follows the Meridian design system: Inter for text, JetBrains Mono for
numbers and the clock, dark by default, a light theme built in, and its colour,
radius, duration and type tokens. Both fonts are bundled in the executable, so
nothing depends on the system fonts.

## Build

Needs a stable Rust toolchain (built and tested with 1.100.1) and nothing else.

```
cargo build --release
```

The result is one file: `target\release\tickerbar.exe`. Dependencies come from
crates.io; the fonts are already in `assets/`.

The source is about 3,970 lines of Rust, formatted with `cargo fmt` (see
`rustfmt.toml`). The added stream decoder, detail card and sparkline took the
count past the 3,000 lines of the first version. The Linux release build in
this repository finishes with zero warnings. A Windows `.exe` was not produced
on the build machine, because cross-linking needs `mingw-w64`
(`x86_64-w64-mingw32-dlltool`), which is not installed there; run
`cargo build --release` on Windows to get it.

## Run

```
tickerbar
```

The bar starts at the top of the primary screen. Left-click the menu glyph to
open the panel. Drag the bar with the handle (or any empty part of the bar) to
move it. Esc, or a click anywhere else in the bar, closes the panel.

Command line modes need no window:

```
tickerbar --check AAPL                  fetch one symbol and print what parsed
tickerbar --stream BTC-USD 20           listen to the live socket and print each tick
tickerbar --render-shot out.png         draw the bar to a PNG (no window)
tickerbar --render-shot out.png --panel --light --tooltip --detail
```

`--render-shot` uses egui's own layout and tessellation, then a small software
rasteriser in `src/shot.rs` (no GPU, no display needed) and writes RGBA PNG.

## Config

`%APPDATA%\Tickerbar\config.json`, written on every change and read at start.
If the file is missing, the app starts with AAPL, MSFT and NVDA.

```json
{
  "stocks": [{ "symbol": "AAPL", "name": "Apple Inc." }],
  "poll_secs": 2,
  "theme": "dark",
  "show_after_hours": true,
  "width_mode": "full",
  "position": [0, 0],
  "monitor": [2560, 1440]
}
```

`position` is where the bar was last left; `monitor` is the size of the screen it
sat on, so a position saved on a screen that is gone is clamped back into view.
A broken or unreadable file is replaced by the defaults in memory; it never
panics and it never writes nonsense back.

## Live data, and what Yahoo gives

Two sources, one HTTP client with the browser User-Agent and an 8 s timeout. All
work runs on background threads; the UI thread never waits for the network.

### The tick stream (works)

`wss://streamer.finance.yahoo.com/?version=2` answers `101 Switching Protocols`
without a key or a cookie. It then stays silent until the client sends a
subscribe frame:

```json
{"subscribe":["AAPL","MSFT","NVDA"]}
```

After that it sends one message per price change: a JSON envelope
`{"type":"pricing","message":"<base64>"}` whose payload is a protobuf
`PricingData` message. `src/proto.rs` decodes it by hand (base64 and the
protobuf wire format, no dependency). The field numbers were read from real
frames:

| Field | Wire type | Meaning | Checked against |
| --- | --- | --- | --- |
| 1 | string | symbol, e.g. `BTC-USD` | every frame |
| 2 | float32 | last price | moves tick by tick |
| 3 | zigzag varint | time, Unix milliseconds | halved, it lands on the clock |
| 4 | string | currency, e.g. `USD` | every frame |
| 5 | string | exchange, e.g. `CCC` | every frame |
| 6 | varint | raw enum (41 for crypto) | not documented |
| 7 | varint | raw enum (1 for crypto) | not documented |
| 8 | float32 | change per cent | moves with the price |
| 9 | zigzag varint | day volume | halved, it matches the chart volume |
| 10 | float32 | day high | only moves at a new high |
| 11 | float32 | day low | only moves at a new low |
| 12 | float32 | change | is price minus previous close |

The 64-bit fields are zigzag encoded (`sint64`), although the usual published
schema calls them `int64`. The raw varint of a frame's time is exactly twice the
clock, and its volume is exactly twice the `v8/chart` volume (15.8B became
15.2B after halving and the chart said 15.8B). So the decoder halves them.

A tick for a stock with no poll yet still has a real previous close: price minus
change. Fields 13 (`lastSize`) and 14 (`priceHint`) follow the documented schema
but did not appear in the crypto frames, so they are decoded only if present.

The socket reconnects after a drop with a 1 s, 2 s, 4 s, 8 s backoff, and the
thread stops after **3 failed connects in a row**. Polling then carries the bar
on its own, and the panel says so.

### The chart poll (works, and is the fallback)

`v8/finance/chart/{symbol}?interval=1m&range=1d` gives `regularMarketPrice`,
`chartPreviousClose`/`previousClose`, day high and low, volume, open, currency,
the trading periods and the 1-minute candles used for the sparklines.

| Endpoint | Result on 2026-12-13 |
| --- | --- |
| `v8/finance/chart/{symbol}?interval=1m&range=1d` | works, 200 |
| `v7/finance/quote?symbols=A,B,C` | **401 Unauthorized** ("User is unable to access this feature") |
| `v1/finance/search?q=text` | works, 200 |
| `wss://streamer.finance.yahoo.com/?version=2` | works: 101, then ticks after the subscribe frame |

Symbols with a suffix or a caret work as they are: `LLOY.L` (GBp), `AZN.L`,
`^FTSE` (GBP), `BTC-USD` (USD). The app shows the currency that the response
gives, not a fixed USD.

Timing: 2 s while any symbol trades, 30 s when every symbol is closed, and the
setting can pick 1, 2, 5, 10 or 30 s. A `429` stops the round at once (the rest
of the symbols are skipped rather than hammered), and the next poll waits 4 s,
then 8, 16 and 30 s, until a fetch succeeds.

Limits worth knowing:

- **The API is unofficial.** It is not documented or supported for this use.
  Endpoints change or start answering 401 without notice, which is what happened
  to `v7/quote`.
- **No equity ticks while the market is shut.** The stream sends nothing for
  AAPL, MSFT or NVDA on a Saturday; it does stream `BTC-USD` and `ETH-USD` all
  day. Live proof in this repository is from those two symbols.
- **No extended-hours bars in today's chart responses**, so live after-hours
  text did not appear during this build. It is tested against a saved response.
- **Delayed data.** Yahoo may serve delayed quotes; the card shows the quote
  time instead of pretending the value is real time.

## Tests

```
cargo test
```

37 tests cover:

- decoding two real stream frames (ETH-USD and BTC-USD) into symbol, price,
  currency, exchange, change, change per cent, day high/low, volume and time,
  with the envelope and without it, and the zigzag halving of time and volume,
- a frame with no price, a frame with no symbol, and junk base64 being rejected,
- base64 round trip over all 256 byte values,
- the reconnect delays (1, 2, 4, 8 s) and the 3-connect limit,
- a tick before the first poll (previous close = price minus change), and a tick
  for a symbol that is not in the list,
- a `429` giving 4, 8, 16, 30 s of backoff, and the poll wait honouring it,
- typed symbols (`LLOY.L`, `BTC-USD`, `^FTSE`) versus words,
- the chart sparkline candles, and ticker encoding with a suffix or a caret,
- parsing a saved chart response, the after-hours block, the changed strings
  `+1.23` / `-0.17` / `0.00` and `(After: -0.17 -2.72%)`,
- a failed fetch keeping the last price and marking it stale, with no zero,
- the config round trip, a bad config falling back to the defaults, the monitor
  size round trip and the clamped position.

Fixtures live in `tests/data/`. `chart_aapl.json`, `chart_msft.json`,
`quote_unauthorized.json`, `search_appl.json`, `stream_eth.json` and
`stream_btc.json` are saved API responses. `chart_nxpl_after_hours.json` is a
real NXPL response whose last three bars were appended by hand, because Yahoo
returned no extended-hours bars; the file says so in its `_fixture_note` field.

## What is not built yet

- A tray icon. eframe 0.38 has no tray support and winit cannot make one; it
  needs a Windows-only crate such as `tray-icon` plus its own message loop, so
  it was left out rather than half-built.
- After-hours data from the quote endpoint (it is 401) or from a cookie/crumb
  handshake.
- Per-monitor positions: the bar remembers one position and the monitor size it
  was on, not a position for each screen.
- Startup on login, installer, code signing, alerts, portfolios, currency
  conversion.
- The Windows executable has not been run on Windows from this machine. The
  code path that makes the window always-on-top and transparent is standard
  eframe, but it is untested here.

## Licences

Inter and JetBrains Mono are bundled under the SIL Open Font License 1.1; the
licence texts are in `assets/`.
