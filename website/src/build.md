---
layout: layouts/page.njk
title: Build from Source
active: build
eyebrow: For contributors and early users
lead: Castrel is a Cargo workspace. You need Rust 1.92 or newer and the development files of libadwaita 1.9, GTK 4 and GStreamer.
permalink: /build/
---

<h2 id="deps">Build dependencies</h2>

<h3 id="fedora">Fedora 44 or newer</h3>

```sh
sudo dnf install gcc pkgconf-pkg-config libadwaita-devel gtk4-devel gstreamer1-devel \
  gstreamer1-plugins-base-devel pipewire-devel clang-devel rust cargo
```

<h3 id="ubuntu">Ubuntu 26.04 or newer, Debian testing or unstable</h3>

```sh
sudo apt install build-essential pkg-config libadwaita-1-dev libgtk-4-dev libgstreamer1.0-dev \
  libgstreamer-plugins-base1.0-dev libpipewire-0.3-dev libclang-dev rustc cargo
```

<h3 id="arch">Arch Linux</h3>

```sh
sudo pacman -S --needed base-devel libadwaita gtk4 gstreamer gst-plugins-base-libs pipewire clang rust
```

<h3 id="opensuse">openSUSE Tumbleweed</h3>

```sh
sudo zypper install gcc pkgconf-pkg-config libadwaita-devel gtk4-devel gstreamer-devel \
  gstreamer-plugins-base-devel pipewire-devel clang-devel rust cargo
```

Add the [runtime packages](/install/#native) too: the PipeWire and GTK 4 GStreamer plugins and at least one H.264
encoder. A distribution's `rustc` that is older than 1.92 can be replaced with [rustup](https://rustup.rs/).

<h2 id="run">Build and run</h2>

```sh
git clone {{ site.repo }}.git
cd castrel
make run
```

`make help` lists every task; plain `cargo build --release -p castrel` works too. To install Castrel with its
desktop entry, metadata and icon, through Meson as GNOME apps build:

```sh
make install PREFIX=$HOME/.local
```

`make install` takes `PREFIX` (default `/usr/local`) and honours `DESTDIR`; `make uninstall` removes it again.

The desktop entry is what the desktop's portals know Castrel by: without it the
[global shortcuts](/help/general/#global-shortcuts) stay off.

<h2 id="checks">Checks</h2>

The same checks CI runs: formatting, clippy with warnings as errors, the tests, the desktop entry and AppStream
validators, and this website's build and links.

```sh
make check
```

`make test-integration` streams over RTMP and SRT into a local MediaMTX (Docker or Podman) and checks on the receiving
side that both tracks arrived and the recording reads back; `make e2e-dynamic` limits the link to show the bitrate
stepping down and back up.

<h2 id="packages">Packages</h2>

{% boxed %}
{% row "Flatpak", "<code>make flatpak</code> builds and installs it for your user, <code>make flatpak-bundle</code> writes a single file (needs org.gnome.Sdk//50 and the rust-stable and llvm21 extensions from Flathub; the crates come vendored from <code>cargo-sources.json</code>, regenerated with <code>make flatpak-sources</code> after a change to <code>Cargo.lock</code>)." %}
{% row "Debian and Ubuntu", "<code>make prepare-packaging</code> once, then <code>make deb</code>." %}
{% row "Fedora", "<code>make prepare-packaging</code> once, then <code>make rpm</code>." %}
{% row "Arch Linux", "<code>makepkg -si</code> in <code>packaging/arch</code>, or <code>make arch</code> in an archlinux container." %}
{% endboxed %}

<h2 id="website">This website</h2>

```sh
make website-dev     # http://localhost:8088/castrel/, reloads on every change
make website         # into website/dist
make website-check   # build and check the internal links
```
