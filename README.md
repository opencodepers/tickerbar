# Tickerbar

A thin, always-on-top bar for Windows that shows live stock prices. One native
window, drawn with Rust and eframe/egui (no webview, no browser). It shows a
block per symbol with the price, the change, the extended-hours price (`AM` or
`PM`), a small intraday sparkline and the local time; a click on a block opens a
larger card, the menu glyph opens the settings panel. A tray icon brings the bar
back, opens the settings, reloads quotes or quits.

Version 0.1.5.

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
cargo test                    # 59 tests
cargo build --release         # finishes with no warnings
```

Three modes need no window and print to the console:

```
tb-cli --check AAPL                  fetch one symbol and print what parsed
tb-cli --search aple                 run the panel's search and print the rows
tb-cli --cw-configs                  list the ChartsWatcher configs (token from the config)
tb-cli --cw-data ID AAPL             print the raw ChartsWatcher data answer once
tb-cli --stream BTC-USD 20           print live ticks for 20 seconds
tb-cli --render-shot out.png         draw the bar to a PNG
  --panel [--light] [--debug-input]  draw the panel, with the click trace
```

## Search

Typing in the panel's field asks Yahoo's search endpoint; every hit is a row
under the field, with the symbol, the name and the exchange. The first row is
the one Enter adds, the arrow keys move that mark, a click adds the row it is
on, and Escape closes the panel and clears the field. A plain line says what is
happening: `Type a symbol or a name`, `Looking…`, or
`No match for "aapxxx", did you mean AAPL?`. A failed request keeps the rows
that are already there and prints the reason in that line.

Yahoo is not always close enough, so a short local list in `src/suggest.rs`
(`AAPL`, `MSFT`, `NVDA`, `BTC-USD`, `ETH-USD`, `LLOY.L`, `AZN.L`, `^FTSE`,
`^GSPC`, `EURUSD=X` and about twenty more) is matched by edit distance of one
or two characters against the symbol, its parts and the words of the name.
Those rows are added after Yahoo's and marked `close match`. So `btc` and
`bitcoin` reach `BTC-USD`, `ftse` reaches `^FTSE`, and `aple` offers AAPL even
though Yahoo answers with APLE. Short words and short queries get one edit at
most, so `btc` does not drift onto `intc`.

## Feeds

Prices come from Yahoo by default. The panel's Data section adds a second
source: ChartsWatcher. Pick `ChartsWatcher`, paste the API token from
ChartsWatcher's API settings page (it needs the `config:read` scope), press
`List` to choose one saved stock-info configuration, then `Save`.

- **Quote call:** `GET https://app.chartswatcher.com/api/v2/stock-infos/{id}/data/{symbol}`
  with `Authorization: Bearer <token>`. `GET /api/v2/stock-infos?page=0&size=50`
  fills the config list, which is kept in memory and not fetched on a poll.
- **Fallback:** if the ChartsWatcher call fails, that symbol is fetched from
  Yahoo. Each row shows a small `CW` or `Yahoo` mark, and the panel prints the
  reason under the Data section.
- **Token:** stored in `%APPDATA%\Tickerbar\config.json` as you typed it, and
  never anywhere else. It is sent only in the request header, and it is
  replaced by `••••` in every message the app can show.
- **Errors:** 401 (bad token), 403 (token scope), 404 (unknown id or symbol)
  and a timeout each get a plain line.

The data answer is not in the OpenAPI document, so the app finds the usual
field names (`price`, `previousClose`, `open`, `dayHigh`, `dayLow`, `volume`,
`time`) at any depth. `tb-cli --cw-data ID SYMBOL` prints the raw answer once
with the token hidden, to check the shape against a real one.

## Panel input

Every control in the panel answers a click. The panel's own background is
registered before the controls, because egui gives a click to the widget added
last: registered after them, it covered every control and swallowed every
click. `tickerbar.exe --debug-input` draws one line at the bottom of the panel
with the last click position and the name of the control that took it, and
keeps a short log of the search sequence numbers.

A search has a hard 8 s deadline. If the answer does not come back, the panel
stops saying `Looking…` and says the search timed out. The search thread also
survives a panic, so a broken answer cannot leave the panel waiting.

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
