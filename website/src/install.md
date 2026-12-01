---
layout: layouts/page.njk
title: Install
active: install
eyebrow: Get Castrel
lead: Castrel needs GNOME 50 or newer (libadwaita 1.9). Flatpak works on any distribution; native packages target the releases that ship GNOME 50 libraries.
permalink: /install/
---

<div class="callout">

Every release on [GitHub Releases]({{ site.releases }}) has a Flatpak bundle, `.deb` and `.rpm` packages and an Arch
package (x86_64), with a `SHA256SUMS` file: [download](/#download) one, then check it with
`sha256sum -c --ignore-missing SHA256SUMS` in the folder holding both. Or [build Castrel from source](/build/). The
runtime packages below are what Castrel needs either way.

</div>

<h2 id="flatpak">Flatpak (any distribution)</h2>

The Flatpak runs on the GNOME 50 runtime from Flathub, which already has the PipeWire and GTK 4 GStreamer plugins,
VA-API, and x264 through its codecs extension.

```sh
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user ./castrel-{{ site.version }}-x86_64.flatpak
flatpak run io.github.iongion.Castrel
```

The bundle comes from the release page. Its settings live in `~/.var/app/io.github.iongion.Castrel/config/castrel/`.
The Flatpak asks for X11 (the area overlay), PipeWire, your Videos and Pictures folders, devices (GPU encoders and
cameras), and mutter's screen cast service: inside the sandbox, Area records without the share dialog, the pointer
halo is drawn, and NVIDIA's encoder works once Flatpak has the driver extension matching your NVIDIA driver
(`flatpak update` installs it).

<h2 id="native">Distributions with GNOME 50 libraries</h2>

| Distribution | libadwaita | Package |
| --- | --- | --- |
| Fedora 44, 45 | 1.9, 1.10 | `.rpm` |
| Ubuntu 26.04 LTS, 26.10 | 1.9, 1.10 | `.deb` |
| Debian testing (forky), unstable (sid) | 1.10 | `.deb` |
| Arch Linux | 1.10 | `PKGBUILD` |
| openSUSE Tumbleweed | 1.10 | build from source |

Older releases (Debian 13, Ubuntu 24.04 to 25.10, Fedora 43, openSUSE Leap) ship an older libadwaita: use the
Flatpak there.

<h3 id="fedora">Fedora</h3>

```sh
sudo dnf install libadwaita gtk4 pipewire-gstreamer gstreamer1-plugin-gtk4 \
  gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugin-openh264 \
  gstreamer1-plugin-libav xorg-x11-server-Xwayland
sudo dnf install ./castrel-{{ site.version }}-1.x86_64.rpm
```

OpenH264 comes from the `fedora-cisco-openh264` repository, enabled by default. For x264, add
[RPM Fusion](https://rpmfusion.org/) and install `gstreamer1-plugins-ugly`.

<h3 id="ubuntu">Ubuntu and Debian</h3>

```sh
sudo apt install libadwaita-1-0 gstreamer1.0-pipewire gstreamer1.0-gtk4 \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly \
  gstreamer1.0-libav xwayland
sudo apt install ./castrel_{{ site.version }}-1_amd64.deb
```

On Ubuntu, `gstreamer1.0-plugins-bad` and `-ugly` (OpenH264 and x264) are in the universe component.

<h3 id="arch">Arch Linux</h3>

```sh
sudo pacman -S --needed libadwaita gtk4 gst-plugin-pipewire gst-plugin-gtk4 \
  gst-plugins-good gst-plugins-bad gst-plugins-ugly gst-libav gst-plugin-va xorg-xwayland
git clone {{ site.repo }}.git && cd castrel/packaging/arch && makepkg -si
```

The `PKGBUILD` builds the tagged release named by its `pkgver`.

<h3 id="opensuse">openSUSE Tumbleweed</h3>

```sh
sudo zypper install libadwaita-1-0 libgtk-4-1 gstreamer-plugin-pipewire gstreamer-plugins-rs \
  gstreamer-plugins-good gstreamer-plugins-bad xwayland
```

Then [build from source](/build/#opensuse). `gstreamer-plugins-rs` holds the GTK 4 sink. x264 is in Packman's
`gstreamer-plugins-ugly-codecs`, and the real OpenH264 library comes from `codecs.opensuse.org`.

<h2 id="pieces">What each piece is for</h2>

{% boxed %}
{% row "libadwaita 1.9, GTK 4", "The interface." %}
{% row "PipeWire GStreamer plugin", "pipewiresrc: the screen, window and sound streams." %}
{% row "GTK 4 GStreamer plugin", "gtk4paintablesink: the camera window and its preview." %}
{% row "GStreamer good plugins", "MP4 and MKV muxers, cropping, sound levels." %}
{% row "GStreamer bad plugins", "H.264 parsing, OpenH264, VA-API and NVENC encoders." %}
{% row "GStreamer ugly plugins", "x264, the software H.264 encoder.", "Optional" %}
{% row "GStreamer libav", "avenc_aac for AAC sound.", "Optional" %}
{% row "XWayland", "The area overlay, the countdown bubble and the window pick card above every window.", "Recommended" %}
{% endboxed %}

Castrel tests every encoder at start; [Formats and Encoders](/help/screencast/#output) shows what works on your
system.
