# Roadmap

What Tickerbar does today, what is next, and what it will not do.

The order is not a promise. Each line lands only when it works and there is a
check that proves it.

## Now

- Fix faults Skyray finds on his own screen. Look, not trust.
- Keep the bar cheap: about 0.3% of one core idle, memory flat over hours.
- One build for Windows that starts with no config, adds a symbol, and shows a
  live price within two seconds.

## Next

- A small installer, so the exe does not sit in Downloads.
- Alerts that survive the app being closed, using a Windows scheduled task.
- A watchlist file import and export, in a plain text format.
- Prices for European and Asian exchanges on the same bar as US ones.
- A second row of blocks when the first one is full, instead of a roll.

## Later

- A log of the day's moves for a symbol, kept in the config folder.
- Colour rules per symbol, so a user can mark their own positions.
- Keyboard-only use from start to finish.
- A portable build that writes nothing outside its own folder.

## Not planned

- Trading. Tickerbar shows prices and never places an order.
- An account, a cloud, or a subscription. It is a local tool with an MIT licence.
- Scraping a site that forbids it. Sources are the public Yahoo endpoints,
  Binance, and the user's own ChartsWatcher plan.

## Two-bar layout (done)

- Two stacked bars replace the old sidebar.
- Gainers from ChartsWatcher toplist or fixed symbol list, crypto from Binance.
- Marquee scroll, drag, wheel, edge fades.
