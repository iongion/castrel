# Castrel

Screencast recorder and live broadcaster for GNOME on Wayland, in Rust with GTK 4 and libadwaita. Instructions for
anyone working on it, people and coding agents alike.

## Docs

| Document | What it covers |
| --- | --- |
| [docs/features.md](docs/features.md) | What Castrel does, page by page, and what it does not do yet |
| [docs/architecture.md](docs/architecture.md) | The C4 views: context, containers, components, a recording and a broadcast |
| [docs/interface.md](docs/interface.md) | The libadwaita layout, rows, running pages, feedback, wording, keyboard |
| [docs/capture.md](docs/capture.md) | Screen, Window and Area sources: mutter, the ScreenCast portal, window streams |
| [docs/overlays.md](docs/overlays.md) | The area frame, countdown and pick card above every window (XWayland) |
| [docs/recording.md](docs/recording.md) | Formats, encoders hardware first, the recording line, stop, sound, camera |
| [docs/pointer-halo.md](docs/pointer-halo.md) | The ring around the pointer: a metadata side stream and `overlaycomposition` |
| [docs/broadcast.md](docs/broadcast.md) | RTMP and SRT: the line, reconnects, dynamic bitrate, Record While Broadcasting, secrets |
| [docs/desktop.md](docs/desktop.md) | App id, portals, global shortcuts, keyring, status icon, settings, log, translations |
| [docs/building.md](docs/building.md) | Floor, cargo, Meson, Flatpak, `.deb`, `.rpm`, Arch, CI, release, website |
| [docs/guidelines.md](docs/guidelines.md) | Code shape, lints, interface and GStreamer rules, settings, tests, gates, docs, commits |

User guide: [the website](https://iongion.github.io/castrel/help/) (sources in `website/src`).

## Start

- `make help` lists every task. `make run` builds and starts Castrel; `make play` restarts the development copy.
- `make check` before every commit; the other gates by change: [guidelines](docs/guidelines.md#gates).

## Rules

- Follow [docs/guidelines.md](docs/guidelines.md): code shape (no duplicates, no Rust file over 700 lines, a move
  is a move), lints, GNOME HIG, GStreamer rules, tests.
- Floor: Rust 1.92, libadwaita 1.9 (GNOME 50). Upgrade rather than support older distros.
- Keep every `castrel.ini` key working when widgets change; secrets only in the keyring.
- Every claim on the website and in the README comes from the code.
- Docs describe Castrel as it is: update the doc a change touches in the same commit; no plans, no decision records,
  no history.
- Defaults: MP4, H.264, AAC; Adwaita symbolic icons.
- Commit messages describe the change, with no tool or AI attribution. Nothing is pushed until the maintainer has
  tried it.
- Working notes and analysis go to the git-ignored `temp/`.
