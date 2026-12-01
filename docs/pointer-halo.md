# Pointer halo

Highlight Pointer draws a ring around the pointer into Screen and Area recordings and broadcasts on GNOME. Code:
`cursor.rs` (pointer source), `castrel-core/src/halo.rs` (the ring), `controller/recording.rs` (`halo_connector`,
`halo_hook`).

## How

- The recorded stream stays `embedded`: mutter paints the real cursor (shape, scale) and pointer motion makes frames.
- A second mutter stream of the same monitor in cursor mode `metadata` is read by Castrel's own PipeWire consumer
  (pipewire-rs, safe Rust, its own thread). It reads `SPA_META_Cursor` on **every** buffer, cursor-only ones included,
  and requeues them unmapped. That gives live positions even on a still screen.
- `overlaycomposition name=halo` sits right after the first `videoconvert`, before `videorate` and every crop, where
  coordinates are full-stream pixels like mutter's. Its `draw` signal places one pre-rendered premultiplied ring at
  `(x − r, y − r)`.
- The ring: diameter 70, opacity 60 %, a clear hole of 20 that keeps the arrow untinted; scaled by the monitor scale;
  three colours. Built once per colour or size.

## Rules

- No position, no ring for that frame: pointer on another monitor, a stalled side stream, a hidden cursor. Never freeze
  the ring at an old spot.
- When the side stream can not start (no mutter, a portal-only desktop), record without a halo and log why.
- Never take positions from `pipewiresrc`'s cursor region meta (stale on still screens: it drops cursor-only buffers)
  or from `XQueryPointer` (stale over Wayland windows).
- Window recordings and window broadcasts get no halo.

## In broadcasts

- A broadcast line has the same `overlaycomposition name=halo` right after its `videoconvert`, before the frame rate,
  crop and scale; the pointer source starts once per broadcast.
- The halo hook is applied to every run, so a redial keeps the ring.
- With Record While Broadcasting the recording draws it, and the broadcast takes its frames with the ring in.

## Traps

- mutter fixates the DMA-BUF modifier and sends it back as a one-value choice: offer the node's own modifier list
  (read from its EnumFormat), never the implicit modifier alone (NVIDIA refuses it and the stream falls back to shared
  memory).
- gnome-shell's CPU per sample swings with whatever changes on screen: compare streams only in the same run.

## Checking it

- `cargo run --example halo_smoke -- <connector> <seconds> [<fps> [<mp4>]]`: positions per second, cursor-only
  buffers, gnome-shell's CPU with and without the side stream; with `<mp4>` a recording with the halo.
- `cargo run --example halo_look -- <png> [<scale> [<colour>]]`: the ring over a test pattern.
