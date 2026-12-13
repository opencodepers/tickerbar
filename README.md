# Tickerbar

A thin, always-on-top bar for Windows that shows live stock prices. One native
window, drawn with Rust and eframe/egui (no webview, no browser). It shows a
block per symbol with the price, the change, a small intraday sparkline and the
local time; a click on a block opens a larger card, the menu glyph opens the
settings panel.

![The bar](docs/bar-dark.png)

**Windows only today.** The window code is standard eframe, but the build and
the run below were done on Linux; the bar has not been run on Windows yet.

## Build

Needs a stable Rust toolchain (built with 1.100.1).

```
cargo build --release
```

The result is one file: `target\release\tickerbar.exe`. The fonts are bundled in
`assets/` and `Cargo.lock` is committed, so a clean clone builds as it is.

## Checks

```
cargo fmt --check
cargo test                    # 37 tests
cargo build --release         # finishes with no warnings
```

Three modes need no window:

```
tickerbar --check AAPL                  fetch one symbol and print what parsed
tickerbar --stream BTC-USD 20           print live ticks for 20 seconds
tickerbar --render-shot out.png         draw the bar to a PNG
```

## Config

`%APPDATA%\Tickerbar\config.json`, written on every change. It holds the symbol
list, the poll interval, the theme, the after-hours switch, the width mode, the
last position and the monitor size.

## Data

- **Poll:** `https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?interval=1m&range=1d`
  gives the price, previous close, day high/low, open, volume, currency and the
  1-minute candles. Main source and fallback. 2 s while a symbol trades, 30 s
  when the market is shut; HTTP 429 waits 4, 8, 16 then 30 seconds.
- **Live stream:** `wss://streamer.finance.yahoo.com/?version=2`. After a
  `{"subscribe":[...]}` frame it sends base64 protobuf `PricingData` messages,
  decoded by hand in `src/proto.rs`. Reconnects with a 1, 2, 4, 8 s backoff and
  gives up after 3 failed connects.

Both are unofficial Yahoo endpoints and can change without notice. The app
never invents a value: a failed fetch keeps the last price and marks it stale.

## Limits

- No after-hours values: the quote endpoint answers 401 and the chart has no
  extended-hours bars.
- No equity ticks while the market is shut. Crypto streams all day.
- No tray icon (eframe has none and winit cannot make one).
- No per-monitor positions: one position and one monitor size are remembered.
- No installer and no code signing.
- Not yet run on Windows.

## Licence

MIT, see `LICENSE`. Inter and JetBrains Mono are bundled under the SIL Open Font
License 1.1; their licence texts are in `assets/`.
