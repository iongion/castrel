# Capture

Every source ends as a PipeWire node that `pipewiresrc` reads. GNOME's compositor (mutter) gives most of them
directly; the ScreenCast portal covers the rest and every other desktop. Code: `portal.rs`, `mutter.rs`,
`controller/capture.rs`.

## Where each source comes from

| Source | GNOME | Elsewhere |
| --- | --- | --- |
| Screen | ScreenCast portal, monitor restore token (no dialog once chosen; Choose Another Monitor forgets it) | Portal |
| Window, Click a Window | mutter `RecordWindow` with no window id: the focused window | — |
| Window, Choose From List | Portal, `types = WINDOW`, no restore token | Portal |
| Window, Same Window as Last Time | Portal with the saved window token (silent while that window exists) | Portal |
| Area | mutter `RecordMonitor` of the monitor that holds the area, cropped in the pipeline; portal if mutter refuses | KDE Plasma 6: the portal picks the area ("Screen or Area") |

Screenshots take one frame of the same sources, chosen on the Screenshot page (`pipeline::Snapshot`: the capture, the
window cut-out or the area crop, `pngenc snapshot=true`; `recorder::grab`, 5 s at most).

## mutter's ScreenCast API

- `org.gnome.Mutter.ScreenCast` takes calls from any process on the session bus; GNOME's own portal uses it.
- `RecordMonitor(connector)` streams any monitor with no dialog, so the area can sit on any monitor.
- `RecordWindow({})` with no `window-id` records the window that has focus. Click a Window: the user clicks the target
  (title bar), it takes focus, Castrel's window loses `is-active`, then Castrel calls `RecordWindow`.
- Subscribe to `PipeWireStreamAdded` before `Start` (it fires during `Start`); read the node with
  `pipewiresrc path=<node>` on the session's PipeWire socket.
- One mutter session carries a stream from pick to recording: an id-less call can not aim at the same window twice.
- The API is private: Castrel checks it answers and falls back to the portal when it does not. The Flatpak reaches it
  through `--talk-name=org.gnome.Mutter.ScreenCast` and PipeWire's socket; without them it has only the portal.
- GNOME Shell shows its recording indicator for every mutter session, as for the portal.

## The ScreenCast portal

- `SelectSources`: types, cursor mode, `persist_mode = 2`, an optional restore token; nothing else can pre-select.
- A window token restores silently while the window exists, so Window mode never sends it unless the user picked Same
  Window as Last Time.
- Tokens are tied to the app id the portal sees ([desktop integration](desktop.md)); a token from another id gives a
  dialog again.

## Window streams

- mutter sends monitor-sized frames with the window at the top left and its size in a crop meta, which changes when
  the window is resized.
- `videocrop name=windowcrop` follows the meta frame by frame; the first frame's size goes into
  `capsfilter name=windowsize` before anything is encoded, with square pixels, so the file has the window's size and
  later resizes are scaled into it (`recorder::follow_window_crop`).

## Still screens

- mutter sends a frame only when the screen changes. `pipewiresrc keepalive-time=1000 resend-last=true` (as GNOME
  Shell's recorder does) keeps still stretches in the file.
- A still screen gives no first frame: the recording page says so, and a recording with no frame is deleted with an
  alert.
- Broadcasts use the frame period as the keepalive, so `videorate` never holds a frame back.

## Pointer

- Recorded streams use cursor mode `embedded`: mutter paints the real cursor, and pointer motion makes frames.
- Hidden when Show Pointer is off. The halo uses a second stream ([pointer halo](pointer-halo.md)).
