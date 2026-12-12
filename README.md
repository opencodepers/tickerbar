# Tickerbar

A thin, always-on-top strip for Windows 11 that shows live stock prices.
One native window, drawn with Rust and eframe/egui. No webview, no browser, no tray icon.

![The bar, dark theme](docs/bar-dark.png)

## What it is

A 30 px strip pinned to the top of the primary screen:

- a drag handle and a menu glyph on the left,
- one block per stock: symbol, last price, change and change per cent, plus the
  after-hours part in brackets when Yahoo has it,
- a divider, a refresh glyph that spins for 300 ms after a successful refresh,
  another divider, then `Local Time: DD/MM/YYYY HH:MM:SS`,
- a theme toggle and a close glyph on the right.

Hover a stock block for a card with the full name, exchange, day range, previous
close, open, volume, market state and the time of the last quote.

![Tooltip](docs/tooltip-dark.png)

The menu glyph opens a 420 px panel: the stock list with move and remove
buttons (remove asks for a second click), a search field that queries Yahoo as
you type, and the settings.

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

The project is about 2,900 lines of Rust (under 3,000), formatted with
`cargo fmt` (see `rustfmt.toml`). The Linux release build in this repository
finishes with zero warnings. A Windows `.exe` was not produced on the build
machine, because cross-linking needs `mingw-w64` (`x86_64-w64-mingw32-dlltool`),
which is not installed there; run `cargo build --release` on Windows to get it.

## Run

```
tickerbar
```

The bar starts at the top of the primary screen. Left-click the menu glyph to
open the panel. Drag the bar with the handle (or any empty part of the bar) to
move it. Esc, or a click anywhere else in the bar, closes the panel.

Two command line modes need no window:

```
tickerbar --check AAPL                  fetch one symbol and print what parsed
tickerbar --render-shot out.png         draw the bar to a PNG (no window)
tickerbar --render-shot out.png --panel --light --tooltip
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
  "position": [0, 0]
}
```

A broken or unreadable file is replaced by the defaults in memory; it never
panics and it never writes nonsense back.

## Live data, and what Yahoo gives

Two endpoints on `query1.finance.yahoo.com` are used, with a normal browser
User-Agent, one reused HTTP client and an 8 s timeout. All requests run on
background threads; the UI thread never waits for the network.

| Endpoint | Result on 2026-12-12 |
| --- | --- |
| `v8/finance/chart/{symbol}?interval=1m&range=1d` | works, 200, gives price, previous close, day high/low, volume, open, currency, trading periods |
| `v7/finance/quote?symbols=A,B,C` | **401 Unauthorized** ("User is unable to access this feature") |
| `v1/finance/search?q=text` | works, 200, returns symbols, names and exchanges |
| `wss://streamer.finance.yahoo.com` | WebSocket upgrade returns 101 without a key, but no ticks arrived |

The chart endpoint is the primary source. The v7 quote endpoint is tried as a
fallback and fails with 401 today, so the app reports the failure instead of
hiding it. Where the chart data has no extended-hours bars, no after-hours part
is shown: nothing is invented.

Limits worth knowing:

- **The API is unofficial.** It is not documented or supported for this use.
  Endpoints change or start answering 401 without notice, which is exactly what
  happened to `v7/quote`.
- **No extended-hours bars in today's responses.** The bar has an after-hours
  part and it is tested against a saved response, but Yahoo returned no
  post-market bars for the symbols tried, so live after-hours text did not
  appear during this build.
- **No streaming.** The streamer endpoint accepts the WebSocket handshake
  without a key but sent no messages during the test (the market was closed), so
  v1 keeps polling. There is no code for ticks, and no fake ticks.
- **Rate limits.** Polling every 1-2 s for a few symbols is fine; a large list
  at 1 s will get you throttled. The app backs off to 30 s when every symbol is
  closed.
- **Delayed data.** Yahoo may serve delayed quotes; the app shows the quote time
  in the tooltip instead of pretending the value is real time.
- **Market state** is derived from Yahoo's own trading periods
  (pre / regular / post) and the local clock.

## Tests

```
cargo test
```

21 unit tests cover:

- parsing a saved chart response (price, previous close, change, change per
  cent, currency, market state, volume, open),
- parsing the after-hours block from a saved response, and a response without it,
- the change strings `+1.23`, `-0.17`, `0.00` and the after-hours string
  `(After: -0.17 -2.72%)` exactly as in the reference bar,
- a failed fetch: the error state is set, the last good price is kept and marked
  stale, and no zero is written,
- a symbol that never loaded stays empty after a failure,
- the config round trip, and a missing or broken config falling back to the
  defaults,
- the poll interval following the market, add / move / remove of stocks,
  the price pulse, and the unauthorised quote response.

Fixtures live in `tests/data/`. `chart_aapl.json`, `chart_msft.json`,
`quote_unauthorized.json` and `search_appl.json` are saved API responses.
`chart_nxpl_after_hours.json` is a real NXPL response whose last three bars were
appended by hand, because Yahoo returned no extended-hours bars; the file says
so in its `_fixture_note` field.

## What is not built yet

- True tick streaming from `streamer.finance.yahoo.com` (see above).
- After-hours data from the quote endpoint (it is 401) or from a cookie/crumb
  handshake.
- Tray icon, startup on login, installer, code signing.
- Multi-monitor placement: the bar uses the primary monitor and remembers its
  last position, not per monitor.
- Charts, sparklines, alerts, portfolios, currency conversion.
- The Windows executable has not been run on Windows from this machine. The
  code path that makes the window always-on-top, click-through-free and
  transparent is standard eframe, but it is untested here.

## Licences

Inter and JetBrains Mono are bundled under the SIL Open Font License 1.1; the
licence texts are in `assets/`.
