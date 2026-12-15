# Mockup diff

Polish pass on the bar, the gainers strip and the switch.

- No drop shadows anywhere; the unused shadow helper was removed.
- Text positions snap to the pixel grid at the window scale, so text stays sharp at 125% and 150%.
- Every highlight and outline now uses `highlight_rect`: 6 points of horizontal padding, 1-point stroke outside, radius 6. This covers bar 1 items, bar 2 items, the switch, and the panel rows.
- Bar 2 fills all ten slots when there is room (tighter 3-point gaps and a 272-point right reserve); it shows fewer with a muted "no more gainers" label when space runs out, never scrolling or wrapping.
- Bar 2 hover now highlights the item; the switch keeps one outer border with the selected segment inset 2 points.
- The clock and Updated time keep their own slots; widths from 1200 to 2560 were checked for collisions, clipped labels, and switch overlap.
- Renders: after-1920-dark.png, after-1920-light.png, after-1440-dark.png, after-1440-light.png, and after-1920-dark-10gainers.png (ten fixed gainers, render harness only).
