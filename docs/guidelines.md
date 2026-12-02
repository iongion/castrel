# Guidelines

How to work on Castrel: code, interface, GStreamer, settings, tests, docs. Where a GNOME project's practice and a
personal habit differ, follow the GNOME practice.

## Code shape

No duplicates, no huge files: both are settled as the code is written, never left for a cleanup.

- **Written once.** A helper lives in the module that owns its kind and every caller uses it: page scaffolding in
  `widgets.rs` (`group`, `settings_column`, `Stages`, `LiveStatus`, `pill_bar`, `spinner_page`, `testing_pill`,
  `spin_row_with_reset`, `on_escape`), the Encoder row in `pages/encoder_row.rs`, a running pipeline and its counters in
  `pipeline_run.rs`, windows above every window in `xwayland.rs` (`bubble_window`), line parts in `castrel-core`
  (`pipeline::capture_parts`, `rate_parts`, `window_parts`), the examples' start-up in `examples/common/`. Search the
  owner before writing one; a second copy found moves into the owner.
- **Signals hold a weak reference** through `glib::clone!(#[weak] …)`, or `widgets::while_alive` for a one-call
  handler, never a hand-written `downgrade`/`upgrade` pair.
- **Checked.** `make duplicates` (jscpd over Rust and the website's scripts, imports skipped) after a change that adds
  code: the report in `temp/duplicates/` shows no clone of what was written. On demand, not a gate.
- **No Rust file over 700 lines** (blank lines and tests count; comments and `use` do not; `make code-shape`, part of
  `make check`). Split by responsibility before a change takes a file past it: child modules holding `impl` blocks
  (`controller/{capture,recording,broadcasting,snapshot}.rs`, `pages/broadcast/saved.rs`), `pub(super)` where the
  parent or a sibling calls in, `use super::*;` at the top; tests in `x/tests.rs`.
- **A move is a move.** Moved code is unchanged (visibility aside), the old copy goes in the same change, and the
  moved lines are compared with the old file: nothing lost, changed or doubled.
- A child module must not share a name with a crate module it imports (`pages/broadcast/saved.rs`, not `settings.rs`).
- `castrel-core` stays free of GTK and GStreamer: pure functions over text and numbers, unit-tested. The app crate stays
  thin.

## Lints and formatting

- `make lint`: clippy (`all`, warnings as errors), markdownlint (`.markdownlint.json`), cspell (`cspell.json`: add a
  real new word there, fix a typo).
- rustfmt at 120 columns (`make format`); `.editorconfig` for every editor.
- `unsafe_code` is forbidden everywhere.

## Interface

- libadwaita widgets as they are; GNOME HIG wording and layout ([interface](interface.md)). Every new screen,
  temporary ones included, uses stock widgets, whole-row click targets and property rows.
- Never hard-code fonts, sizes or colours: style classes (`title-1`, `heading`, `dimmed`, `numeric`, `osd`) and CSS
  variables; custom drawing reads the style manager (the area frame's fixed osd colours are the one exception,
  [interface](interface.md)).
- `adw::SpinRow` is numeric by default and drops text with letters: use `widgets::spin_row` for values with units.
- Windows above every window never get the keyboard: put key handling in the main window.
- Castrel's own symbolic icons are filled paths only: GTK 4.22 draws a symbolic icon's fills and drops its strokes, so
  a stroked outline shows solid or empty.

## GStreamer

- Lines are text built in `castrel-core`; elements the app reaches by name are named there (`halo`, `feed`,
  `broadcastenc`, `broadcastout`, `feedsrc`, `windowcrop`, `windowsize`).
- Never block the UI: stop by end of stream with a deadline on the bus watch; take a pipeline down off the UI thread
  when its sink can hang.
- Raw queues may leak; encoded queues are bounded by time and never drop.
- A tee does not isolate its branches: a branch's flow error stops the source. Outputs that may fail independently get
  their own pipeline (`feed.rs`).
- Encoders are tested in child processes; property names an element lacks are dropped from its line.
- Check an element's properties and caps with `gst-inspect-1.0` before writing them into a line.

## Settings

- Keep every key in `castrel.ini` when a widget changes: existing files must keep working. New settings get new keys.
- Secrets go to the keyring, never the INI file or the log.

## Tests

- **Unit** (`make test-unit`): `cargo test`; `castrel-core` covers every line builder, judge and conversion.
- **Smoke examples** (real line builders and the app's runners, no UI):
  - `record_smoke -- <dir>`: every installed encoder and muxer (`make test-smoke`).
  - `window_crop_smoke -- <dir>`: a window stream with a crop meta and a resize comes out at the window's size.
  - `camera_overlay_smoke -- <seconds> <test W H | screen CONNECTOR | area CONNECTOR X Y W H | window>`
    `[--record FILE] [--broadcast RTMP_URL]`: a green test tile at the default size and position.
    `window` captures the focused window and Area coordinates are stream pixels. Give both outputs to test
    Record While Broadcasting. `--camera GST_LINE` takes a camera source ending in raw video, `--no-camera`
    gives a baseline, `--placement EDGE ALONG SIZE` selects a position and width in percent, `--audio SERIAL`
    adds a PipeWire input, and `--encoder ELEMENT` selects the encoder. `--shape SHAPE` selects the tile's shape
    and `--frame-effects` adds a border, shadow and ring. `--background blur|cutout|#RRGGBB|FILE` applies
    a background effect to the camera.
  - `camera_look -- [rectangle | rounded | circle | ellipse]`: the live Camera Layout with a test camera and every
    frame effect on.
  - `portal_smoke -- <seconds> "<line after pipewiresrc>" [<wait ms> [<extra props>]]`: the monitor through the
    portal (restored token); it renews `portalRestoreTokenMonitor`, so a running copy of the app shows one share
    dialog afterwards.
  - `monitor_smoke -- <connector> <seconds> "<line after pipewiresrc>"`: one monitor straight from mutter.
  - `broadcast_smoke -- <seconds> <url> [--monitor <connector>] [--key K] [--passphrase P] [--streamid S] [--encoder E]
    [--kbps N] [--dynamic] [--record <mp4>] [--halo]`: a broadcast through the app's own `broadcast::Session` (link
    judging, reconnects, dynamic bitrate), its live view printed; exits 1 when the link did not hold.
  - `snapshot_smoke -- <connector> <dir>`: a Screen and an Area screenshot from mutter, their PNG sizes checked.
  - `halo_smoke`, `halo_look`, `area_look`, `region_look`: [pointer halo](pointer-halo.md), [overlays](overlays.md).
- **Integration** (`make test-integration`): MediaMTX in containers (`compose.yml`, Docker, or Podman when Docker is
  missing or `CONTAINER=podman`; Podman's compose needs `systemctl --user enable --now podman.socket` once; loopback
  ports RTMP 19355, SRT 19890, API 19997, every stream recorded in `temp/e2e/recordings`): RTMP with the halo read back
  from the recording, SRT, styled camera pixels on both outputs, and Record While Broadcasting with a receiver restart.
  `make e2e-dynamic`: dynamic bitrate
  under a policed link (`make e2e-throttle RATE=2mbit`, `make e2e-unthrottle`); Docker or rootful Podman only, since
  rootless Podman's port proxy absorbs the limit. `make e2e-up`, `make e2e-down`, `make e2e-logs`.
- **By hand**: every user-visible feature is tried in the running app on GNOME at 200 % (and KDE where it applies).
  Drive it without clicks: `gdbus call --session --dest io.github.iongion.Castrel --object-path
  /io/github/iongion/Castrel/window/1 --method org.gtk.Actions.Activate record '[]' '{}'` starts, and again stops.

## Gates

| After a change to | Run |
| --- | --- |
| anything | `make check` (formatting, lints, file size, unit tests, desktop and AppStream validation, the website) |
| broadcasts or recordings | `make test-integration` |
| dynamic bitrate | `make e2e-dynamic` |
| `meson.build`, the manifest | `make flatpak` |
| packaging | the package's `make` target, then an install in a fresh container of its distro |
| the toolchain or `rust-version` | all of them (`cargo check` passing proves nothing about clippy) |

Then `make play` restarts the development copy and its log (`temp/castrel-run.log`) is read once.

## Docs

- Docs describe Castrel as it is: what it does, how, and why, in [docs/](.). No plans, no history of earlier
  designs, no decision records; a change updates the doc it touches in the same commit.
- Terse: headings say what a part does, one line per item, links over copies.
- Every claim on the website and in the README comes from the code.
- Working notes go to the git-ignored `temp/`.

## Commits

- Commit messages describe the change; no tool or AI attribution.
- Nothing is pushed until the maintainer has tried it.
