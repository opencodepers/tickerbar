# Tickerbar

A thin, always-on-top bar for Windows that shows live stock prices. One native
window, drawn with Rust and eframe/egui (no webview, no browser). It shows a
block per symbol with the price, the change, the extended-hours price (`AM` or
`PM`), a small intraday sparkline and the local time; a click on a block opens a
larger card, the menu glyph opens the settings panel. A tray icon brings the bar
back, opens the settings, reloads quotes or quits.

Version 0.1.8. Crypto prices come from Binance, the click popup is gone, and long text is clipped cleanly.

![The bar](docs/bar-dark.png)

**Windows only today.** The window code is standard eframe, but the build and
the run below were done on Linux; the bar has not been run on Windows yet.

## Build

Needs a stable Rust toolchain (built with 1.100.1).

```
cargo build --release
```

The result is the bar, `target\release\tickerbar.exe`, and a small console tool,
`target\release\tb-cli.exe`. The bar is built as a Windows GUI program, so it
never shows a console window. The text commands live in the console tool.
The fonts are bundled in `assets/` and `Cargo.lock` is committed, so a clean
clone builds as it is.

## The exe file

`build.rs` gives both programs a Windows version block, the icon and a
manifest, all built with `winresource` on Windows only. Right-click an exe,
then Properties, to see CompanyName `opencodepers`, ProductName `Tickerbar`,
the description, the version from `Cargo.toml` and the original file name.
The manifest asks for `asInvoker` (never admin) and `PerMonitorV2` DPI
awareness, and lists the supported Windows versions. The icon comes from
`assets/tickerbar.ico`, which holds 16, 24, 32, 48, 64, 128 and 256 pixel
images; `python3 scripts/make-ico.py` rebuilds it from `assets/tickerbar.png`.
The Windows job prints the block with `VersionInfo` and fails if a field is
empty.

## Checks

```
cargo fmt --check
cargo test                    # 71 tests
cargo build --release         # finishes with no warnings
```

Three modes need no window and print to the console:

```
tb-cli --check AAPL                  fetch one symbol and print what parsed
tb-cli --search aple                 run the panel's search and print the rows
tb-cli --cw-symbols                  check the user id and key, and print the symbol list
tb-cli --cw-toplist ID               print one saved chart-list answer once
tb-cli --stream BTC-USD 20           print live ticks for 20 seconds
tb-cli --render-shot out.png         draw the bar to a PNG
  --panel [--light] [--debug-input]  draw the panel, with the click trace
  --width 380                        draw the panel at 380 or 520 points
```

## Search

The search reads a list of symbols that is built into the binary
(`src/universe.rs`: the S&P 500, the Nasdaq-100 and the 500 most traded US
stocks, with a few crypto, index and FX symbols, 873 in all). Every keystroke is
matched against that list in the same frame, so the rows appear with no network
at all. `python3 scripts/make-universe.py` rebuilds the list.

The match is plain and predictable, best first: the symbol itself, a symbol
prefix, the same letters in another order (`tlsa` is TSLA), a name that starts
with the query, a word of a name that starts with it, then one wrong letter, and
last a word of a name one or two letters off. The top 8 rows show the symbol,
the name and a short mark for the type or the exchange.

Yahoo's symbol search is asked as an extra source 150 ms after the typing stops,
and its rows are added after the built-in ones, never in front of them. The line
under the field says `Type a symbol or a name`, `Searching` for at most two
seconds while a request is out, or `No match for "tlsa"` (with a suggestion when
there is one). There is no pending state that outlives a request: a new text
drops the old one, an answer for another text is logged and thrown away, and an
unanswered request is forgotten after 8 s.

The first row is the one Enter adds, the arrow keys move that mark, a click adds
the row it is on, and Escape closes the panel and clears the field. Ctrl+V
pastes into the search field or the token field; the paste event is taken at the
top of the frame and given to one field only, so nothing is inserted twice.

## Feeds

Prices come from Yahoo by default. The panel's Data section adds a second
source: ChartsWatcher. With `Yahoo` picked the section holds nothing but the two
buttons. Pick `ChartsWatcher` and three rows appear: `User ID`, `API key` (paste
it with `Paste` or Ctrl+V, press `Show` to read it back) and `Chart list`, the id
of the saved list on that account. `Save` keeps all three, and `Test` calls
`GET /data/v1/symbols` to check the user id and the key.

There is no Yahoo key: Yahoo needs nothing at all.

- **Chart-list call:**
  `GET https://app.chartswatcher.com/data/v1/lasttoplist?user_id=…&api_key=…&config_id=…`.
  The app reads one answer per poll and matches every row's `symbol` to a block
  in the bar.
- **Columns:** a column is a price when its key holds `price` or `last`, a
  change when it holds `change`, and a percent when it holds `pct` or
  `percent`. A missing price or change column gets a plain line, and that
  symbol stays on Yahoo.
- **Live socket:** `wss://app.chartswatcher.com/api/v1/websocket?user_id=…&api_key=…`
  subscribes the chart list and reads each `ToplistUpdate`. The `column_desc` in
  `ToplistConfirm` names each column, so the price, change and per cent are
  found by name. The URI holds the key, so it is redacted in every line. The
  Data row shows `Live` while the socket is subscribed and `Polling` when it
  fell back; the REST call then runs every 30 s or every 10 s.
- **Fallback:** if the call fails, or a symbol has no row, that symbol is
  fetched from Yahoo. Each row shows a small `CW` or `Yahoo` mark, and the panel
  prints the reason under the Data section.
- **Key:** stored in `%APPDATA%\Tickerbar\config.json` as you typed it, and
  never anywhere else. It is sent only in the query string of a v1 call, and it
  is replaced by `••••` in every message the app can show.
- **Errors:** 401 (bad user id or key), 403 (no API access on the plan), 404
  (unknown chart list), 429 (slow down) and a timeout each get a plain line.

`tb-cli --cw-toplist CONFIG` prints the raw answer once with the key hidden, so
the column keys of a real chart list are known.

## Panel input

Every control in the panel answers a click. The panel's own background is
registered before the controls, because egui gives a click to the widget added
last: registered after them, it covered every control and swallowed every
click. `tickerbar.exe --debug-input` draws one line at the bottom of the panel
with the last click position and the name of the control that took it, and
keeps a short log of the search sequence numbers.

The search thread survives a panic, so a broken Yahoo answer cannot leave the
panel waiting. The rows from the built-in list are already on screen before
Yahoo is asked.

## Config

`%APPDATA%\Tickerbar\config.json`, written on every change. It holds the symbol
list, the poll interval, the theme, the after-hours switch, the width mode and
one position per monitor. The monitor key is its size and scale, e.g.
`1920x1080@1.00`, because egui gives no monitor name. A position saved on a
screen that is gone is clamped into the screen that is there now; a file from an
older version keeps its single position as that monitor's entry.

## Data

- **Poll:** `https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?interval=1m&range=1d&includePrePost=true`
  gives the price, previous close, day high/low, open, volume, currency, the
  1-minute regular-session candles and the pre-market and after-hours bars.
  Main source and fallback. 2 s while a symbol trades, 30 s when the market is
  shut; HTTP 429 waits 4, 8, 16 then 30 seconds.
- **Live stream:** `wss://streamer.finance.yahoo.com/?version=2`. After a
  `{"subscribe":[...]}` frame it sends base64 protobuf `PricingData` messages,
  decoded by hand in `src/proto.rs`. Reconnects with a 1, 2, 4, 8 s backoff and
  gives up after 3 failed connects.

- **Extended hours:** the last bar inside the pre-market or after-hours window
  of the same response. The later window wins, so a Friday evening shows the
  post-market price and a weekday morning shows the pre-market one. It is
  shown only while the regular market is shut, next to the regular close, with
  `AM` or `PM` in front. No bar means no value; nothing is filled in.

Both are unofficial Yahoo endpoints and can change without notice. The app
never invents a value: a failed fetch keeps the last price and marks it stale.

## Limits

- No equity ticks while the market is shut. Crypto streams all day.
- The extended-hours price comes from candle bars, not from a quote feed, so it
  is the last trade of that window and can lag a live post-market print.
- The tray icon is built with the `tray-icon` crate, Windows only. It has not
  been opened on a real Windows screen yet.
- A monitor is known by its size and scale, not its name, so two identical
  screens at the same scale share one position.
- No installer and no code signing.
- Not yet run on Windows: the window, the tray and the placement are compiled
  but unseen.

## Licence

MIT, see `LICENSE`. Inter and JetBrains Mono are bundled under the SIL Open Font
License 1.1; their licence texts are in `assets/`.

## Live shots

`docs/shots/live/live_5s.png` and `live_45s.png` are real window grabs taken on a Windows machine with live Yahoo data on 2026-12-13.

## Two-bar layout

Tickerbar shows two stacked bars. Bar 1 holds the watchlist strip and the
gainers show/hide toggle. Bar 2 holds the gainers strip with rank, symbol,
price, change, percent and sparkline, plus a Stocks/Crypto switch, the
Updated time and an arrow that hides the bar.

A strip that does not fit scrolls as a marquee at about 38 points per
second. It pauses under the pointer, can be dragged sideways, glides after
release, and has 30-point edge fades. The mouse wheel or trackpad also
scrolls an overflowing strip. A short click opens the detail card.

Config keys: `gainers_open`, `gainers_crypto`. Old `sidebar_open` and
`sidebar_width` keys still load.
