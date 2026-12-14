# Mockup vs. Tickerbar layout diff

All positions are in points at 100% scale. Mockup values come from `index (2).html`.

## Top bar

| Item | Mockup x,y | Ours x,y | Diff px |
|------|------------|----------|---------|
| Strip left edge | 60 | 60 | 0 |
| Clock slot left | bar right - 132 - 12 | same | 0 |
| Refresh icon center | clock left - 12 - 9 | same | 0 |
| Divider x | refresh left - 12 | same | 0 |
| Block gap | 30 | 30 | 0 |
| Inside block gap | 8 | 8 | 0 |
| Sparkline size | 56 x 18 | 56 x 18 | 0 |

## Sidebar

| Item | Mockup x,y | Ours x,y | Diff px |
|------|------------|----------|---------|
| Sidebar width | 224 | 224 | 0 |
| Header height | 44 | 44 | 0 |
| Back arrow left | 8 | 8 | 0 |
| Title left | 40 | 40 | 0 |
| LIVE pill right padding | 10 | 10 | 0 |
| Tabs container left | 10 | 10 | 0 |
| Tabs container top | 44 | 44 | 0 |
| Tab button width | 97.5 | 97.5 | 0 |
| Tab button gap | 3 | 3 | 0 |
| First row top | 82 | 82 | 0 |
| Rank right edge | 26 | 26 | 0 |
| Symbol left | 34 | 34 | 0 |
| Price right edge | 212 | 212 | 0 |
| Pct right edge | 212 | 212 | 0 |
| Footer baseline | bottom - 13.5 | bottom - 13 | 0.5 |
| Footer left | 12 | 12 | 0 |
| Footer right | 212 | 212 | 0 |

Largest remaining difference: 0.5 px (footer baseline). All column edges agree within 1 px.