# Building and packages

One Makefile runs every task (`make help`); cargo builds for development, Meson builds as GNOME apps do, and each
package format has its own path. CI and the release call the same targets.

## Floor

- Rust 1.92 (gtk4 0.11, gdk4 0.11 and glib 0.22 require it), libadwaita 1.9 (`v1_9`, GNOME 50), GTK 4.14 features,
  GStreamer 1.24, libpipewire 0.3, clang for bindgen.
- Castrel moves up with GNOME rather than supporting older distros. That floor means Fedora 44+, Ubuntu 26.04+,
  Debian testing/unstable, Arch, openSUSE Tumbleweed; Flatpak everywhere else.
- `unsafe_code = "forbid"` in every crate, examples included.

## Layout

- Cargo workspace: `crates/castrel-core` (toolkit-free logic with unit tests: line builders, encoders, formats, area
  geometry, halo, shortcuts, link judging) and `crates/castrel` (the GTK app, its examples).
- `data/`: desktop entry, AppStream metadata, icon. `packaging/`: Flatpak manifest, PKGBUILD. `support/`: scripts the
  Makefile runs. `website/`: the site.

## cargo

- `make build`, `make run`, `make test-unit`; plain `cargo build`, `cargo run -p castrel` and `cargo test` work on
  their own.
- Development builds optimize the camera's pixel processing and inference so background effects can keep up
  with the webcam.
- `make play` restarts the development copy (`temp/play/castrel`); `make desktop-entry` installs its desktop entry,
  which the portal registry needs ([desktop integration](desktop.md)), and its icons in `~/.local/share/icons`.

## Meson

- `meson.build`, `crates/meson.build`, `data/meson.build`, as GNOME's Rust apps do: Meson checks the floor's libraries,
  a custom target runs `cargo build … && cp` into the build directory, and the install adds the desktop entry,
  metainfo, icon and credits.
- `meson test` runs `cargo test` and the desktop and AppStream validators.
- `make setup`, `make compile`, `make meson-test`, `make install` (`PREFIX=/usr/local`), `make uninstall`.
- The version is in `Cargo.toml` and `meson.build`; `make qa` fails when they differ.

## Flatpak

- `org.gnome.Platform//50`, built with Meson, crates vendored from `cargo-sources.json` (`make flatpak-sources` after
  a `Cargo.lock` change), offline as on Flathub. `make flatpak` builds and installs it; `make flatpak-bundle` makes a
  `.flatpak`.
- The runtime has `pipewiresrc`, `gtk4paintablesink` and the VA plugin; `x264enc` comes with its codecs-extra
  extension; there is no `openh264enc`.
- Permissions: Wayland and X11 (the overlays are XWayland windows), all devices (GPU encoders, cameras), the PipeWire
  socket, Videos and Pictures, `org.gnome.Mutter.ScreenCast` (Area, Click a Window, the halo), the status notifier.
- The build reads the working tree: a half-written change breaks it.

## Native packages

| Package | Built with | Built on | Notes |
| --- | --- | --- | --- |
| `.deb` | cargo-deb (`make deb`) | Ubuntu 26.04 | depends on libadwaita ≥ 1.9 and the GStreamer plugin packages; x264 and libav recommended |
| `.rpm` | cargo-generate-rpm (`make rpm`) | Fedora 44 | x264 comes from RPM Fusion; SRT is in `gstreamer1-plugins-bad-free-extras` (recommended) |
| Arch | `packaging/arch/PKGBUILD` in an `archlinux` container (`make arch`, `support/package-arch.sh`) | Arch | builds `git archive HEAD`: committed work only |

- `make prepare-packaging` installs cargo-deb and cargo-generate-rpm at the versions the release uses.
- The PKGBUILD turns makepkg's link-time optimisation off: it makes the PipeWire crates' C shims GCC LTO objects,
  which the lld linker rustc uses can not read.
- Each package installs cleanly in a fresh container of its distro, every library resolved.

## CI and release

- `ci.yml`: fmt, clippy, the 700-line rule and tests in a Fedora 44 container with Rust 1.92 and stable; QA,
  markdownlint, spelling and the website in a second job. Every step is a Makefile target.
- `release.yml`: on a version tag (`1.0.1`, no prefix), builds the Flatpak bundle, `.deb`, `.rpm` and Arch package for
  x86_64 and aarch64 (natively, on GitHub's arm64 runners; Arch Linux ARM's image for the aarch64 Arch package) and
  attaches them to a draft release with their `SHA256SUMS` (`make checksums`). By hand (`workflow_dispatch`) it only
  builds.
- `pages.yml`: the website to GitHub Pages when a release is published, or by hand; the `github-pages` environment
  must allow version tags, `*.*.*` (Settings › Environments), since a release runs on its tag.

## Website

- Eleventy, sources in `website/src`, served at `https://iongion.github.io/castrel/`; help pages at
  `/help/<page>/`, which the app's help buttons open.
- `make website-dev` previews it at `http://localhost:8088/castrel/` with live reload; `make website-check` builds it
  and checks every link.
- `make screenshots` retakes the page pictures (light and dark) from the real app on a virtual X server, with its own
  D-Bus session, empty keyring, throwaway home and a PipeWire of its own with neutral devices (Microphone, Speakers,
  Camera; no V4L2 or libcamera plugin), so no personal setting, secret, path or device shows
  (`support/screenshots.sh`); `area_look` makes the overlay pictures and `region_look` the region screenshot with
  marks, over the Screencast page's picture ([overlays](overlays.md)).
- Every claim on the website and in the README comes from the code.
