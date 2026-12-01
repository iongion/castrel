# Windows above every window

The area frame, the countdown bubble and the window pick card must stay above every window, on every monitor, while
Castrel's own window is hidden. Code: `xwayland.rs` (`xwayland_display`, `make_override_redirect`,
`bubble_window`), `area_window.rs`, `countdown.rs`, `pick_card.rs`.

## How

- GNOME gives Wayland clients no keep-above and no layer-shell. mutter keeps XWayland override-redirect windows above
  every managed window, Wayland ones included, and honours their X input shape.
- So each overlay is a transparent override-redirect window on the XWayland display (opened from the Wayland process,
  with Castrel's styles): the area overlay one window sized to all monitors, the bubbles one window centred on their
  monitor.
- Click-through: the area overlay's input shape covers only the handles, the frame and the toolbar.
- The area moves freely, resizes within its monitor and settles into the monitor holding its centre on drop; its
  stream coordinates come from the Wayland monitor with the same connector.
- Physical pixels = logical × the surface scale, each edge rounded.

## Traps

- GTK clamps a toplevel to the monitor work area while sizing it: a `compute-size` handler connected after GTK's sets
  the full size.
- An override-redirect window gets no frame-drawn replies: frame sync is off on it, so GDK does not wait for them.
- On Wayland, GDK sends a new input region only with its next frame: ask for one after setting it.
- mutter never focuses override-redirect windows: they never get the keyboard. Escape and the arrow nudge run in the
  main window.
- They stay under GNOME Shell's top bar, as every window does.

## Without XWayland

- The area overlay is a Wayland fullscreen window on one monitor (overlay coordinates = monitor coordinates); a
  clicked window can cover it.
- The countdown is a plain undecorated window (Escape cancels there); Click a Window falls back to the portal list.

## Region screenshot

- Not an XWayland overlay: one undecorated Wayland window per monitor, `fullscreen_on_monitor`, over that monitor's
  frame grabbed first (mutter `RecordMonitor`), so it has the keyboard (Escape, Enter) and the clipboard, and covers
  the top bar.
- It draws the frozen frame at the monitor's scale, dimmed except the region; the frame, handles, size pill and osd
  toolbar come from `frame_look.rs`, shared with the area overlay; the toolbar is Copy and Save as one linked pill, then
  Cancel.
- Marks (`castrel_core::annotate`, drawn by `region_marks.rs`) sit inside the region; Copy and Save render the region
  and its marks with the window's GSK renderer at stream scale, through the same drawing code, so the file matches
  the overlay. Pixelate draws the frozen frame shrunk to one pixel per block, scaled back up nearest-neighbour.
- One region over all monitors: a new one on a monitor clears the others. The crop is the region × that monitor's
  stream scale (frame width ÷ logical width).

## Off-screen look

- `cargo run --example area_look -- [idle | record | countdown] [<png> [light | dark]]` shows the area or the bubble
  in a plain window, and with a path saves the website's pictures.
- `cargo run --example region_look -- [<png> [light | dark]]` draws the region overlay with marks over the Screencast
  page's picture (`make screenshots` runs it after taking that page).
