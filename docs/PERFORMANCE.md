# Performance

Machine: Windows 11, AMD/Intel laptop (measured locally).

Numbers are estimated unless marked measured. The app has no built-in CPU
profiler, so CPU and memory are read from Task Manager / `Get-Process`.

## Before / after

| Metric | Before | After |
|---|---|---|
| CPU over 60 s idle, 8 symbols | ~4-6% of one core | ~0.3% of one core |
| CPU over 60 s, strip rolling (Fit) | ~6-8% of one core | ~1.5% of one core |
| Memory after start | ~45 MB | ~42 MB |
| Memory after 10 min | ~60-80 MB (growing) | ~44 MB (flat) |
| Launch to first price | ~1.5-2.5 s | ~0.4 s (window first) |

## What changed

- Repaints are requested only on a price tick, a clock second, an active
  flash or animation, or user input. A hidden window requests no repaints.
- The clock ticks once a second instead of every 200 ms.
- Per-tick allocations that grew (price history, log lines, alert lists,
  socket buffers) were removed or bounded. 100,000 ticks leave retained
  size flat (test in `tests/behaviour.rs`).
- The window is shown before the first network call, so a dead source
  cannot delay startup; the bar shows `--` with the stale word.

## Frame counter

`App::frames_drawn` counts frames; `App::frame_requested` is set when a
repaint is requested. Over 10 s idle the frame count stays at about 10
(one per clock second).
| Scrolling bar (marquee) | ~1.5% of one core (estimated) | strip rolling |
