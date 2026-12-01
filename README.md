<!-- markdownlint-disable MD033 MD041 -->
<p align="center">
  <img src="data/icons/hicolor/scalable/apps/io.github.iongion.Castrel.svg" width="128" height="128" alt="">
</p>

<h1 align="center">Castrel</h1>

<p align="center">Record your screen, a window or an area, with sound and a camera, or broadcast it live.<br>
A screencast recorder for GNOME on Wayland, made with Rust, GTK 4 and libadwaita.</p>

<p align="center">
  <a href="https://iongion.github.io/castrel/">Website</a> ·
  <a href="https://iongion.github.io/castrel/install/">Install</a> ·
  <a href="https://iongion.github.io/castrel/help/">User Guide</a> ·
  <a href="https://iongion.github.io/castrel/faq/">FAQ</a> ·
  <a href="https://github.com/iongion/castrel/issues">Issues</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="website/src/static/img/screencast-dark.png">
  <img src="website/src/static/img/screencast-light.png" alt="Castrel's Screencast page: Screen, Window or Area, the sound devices and Start Recording">
</picture>

## What it does

- **Screen, window or area**: a monitor through the system dialog, a window you click (or pick from a list), or an area
  that stays above every window and moves between monitors.
- **Sound**: every PipeWire microphone and output, with level meters; mixed, or one track per device.
- **Video**: MP4 or MKV with H.264, H.265 or AV1. Hardware encoders first (NVENC, VA-API, Quick Sync, Vulkan Video,
  V4L2), then x264 or OpenH264; each is tested at start and only working ones are offered.
- **Capture**: countdown bubble above every window, extra delay, pause and resume, Stop while paused.
- **Camera window**: frameless, recorded with the screen; rectangle, circle or ellipse, mirror, size, zoom.
- **Broadcast** live over RTMP or SRT: reconnects on a lost link, lowers the bitrate on a slow one, and can record
  while broadcasting; stream keys stay in the system keyring.
- **Screenshots** of the Screen, a Window or an Area, in any format GdkPixbuf writes, saved or copied to the clipboard;
  and a region drawn across every monitor from the status icon, marked up with arrows, boxes, text, numbered markers
  and pixelation before it is copied or saved.
- **Feedback**: toasts, notifications while hidden, a status icon with the recording controls, keyboard shortcuts, and a
  live log.

## Install

Castrel needs GNOME 50 or newer (libadwaita 1.9). No release is published yet: the release workflow attaches a Flatpak
bundle, `.deb`, `.rpm` and an Arch package to [GitHub Releases](https://github.com/iongion/castrel/releases). Until
then, build from source.

| Where | How |
| --- | --- |
| Any distribution | Flatpak on the GNOME 50 runtime from Flathub |
| Fedora 44+ | `.rpm` |
| Ubuntu 26.04+, Debian testing/unstable | `.deb` |
| Arch Linux | [`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD) |
| openSUSE Tumbleweed | build from source |

Runtime packages per distribution: [install guide](https://iongion.github.io/castrel/install/).

## Build

Rust 1.92 or newer, clang, and the development files of libadwaita, GTK 4, GStreamer and PipeWire. On Ubuntu 26.04:

```sh
sudo apt install build-essential pkg-config libadwaita-1-dev libgtk-4-dev libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev libpipewire-0.3-dev libclang-dev gstreamer1.0-pipewire gstreamer1.0-gtk4 gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly xwayland
make run                 # or: cargo run -p castrel
```

`make help` lists every task: `make check` runs the gates CI runs (formatting, clippy, tests, desktop and AppStream
validation, the website), `make install` installs through Meson as GNOME apps do (`PREFIX=/usr/local`), `make
flatpak` builds the Flatpak, `make test-integration` streams into a local MediaMTX (Docker or Podman) and checks what
arrived, `make website-dev` previews the website with live reload. Plain cargo works on its own too. Other
distributions and the package builds: [build guide](https://iongion.github.io/castrel/build/).

## Repository

- [`crates/castrel`](crates/castrel): the GTK app. [`crates/castrel-core`](crates/castrel-core): toolkit-free logic
  (area geometry, formats, encoders, pipelines).
- [`data`](data): desktop entry, AppStream metadata, icon. [`packaging`](packaging): Flatpak manifest, PKGBUILD.
  [`support`](support): scripts the Makefile runs (end-to-end tests, the Arch build).
- [`website`](website): the site at [iongion.github.io/castrel](https://iongion.github.io/castrel/) (Eleventy).
- [`docs`](docs): what Castrel does and how each part works, the C4 views, and the guidelines;
  [`AGENTS.md`](AGENTS.md) lists them all.

## License

GPL-3.0-or-later: see [LICENSE](LICENSE). Reused material and its authors: [CREDITS.md](CREDITS.md).
