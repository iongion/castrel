---
layout: layouts/page.njk
title: FAQ and Troubleshooting
active: faq
eyebrow: Questions
lead: Answers to what you are most likely to run into. If yours is not here, open an issue with the log attached.
permalink: /faq/
---

## Recording

<h3 id="still-screen">The page says "Waiting for the screen to change"</h3>

GNOME sends a new picture only when something on the screen changes, so a still screen gives no first frame. Move the
pointer or change anything on the screen and the recording starts. Once it runs, still stretches keep their length in
the video.

<h3 id="nothing-recorded">"Nothing Was Recorded" after I stopped</h3>

Nothing on the screen changed during the whole recording, so there was no picture to save. Castrel deletes the empty
file. Move the pointer while recording.

<h3 id="no-encoder">Start Recording is greyed out, or says "No working video encoder"</h3>

Castrel tests every installed video encoder when it starts and offers only those that finish a test encode. While the
test runs, the button reads **Testing Encoders…**. If none works, open **Details** on the banner (or Formats and Encoders
on the Screencast page) to see why each one failed, then install the x264 (GStreamer ugly plugins) or OpenH264
(GStreamer bad plugins) encoder and start Castrel again. See [Install](/install/#pieces).

<h3 id="encoder">Which encoder does Castrel use?</h3>

The first that passed the test, in this order: NVIDIA NVENC, VA-API, Intel Quick Sync, Vulkan Video, V4L2, then
software. The Encoder row shows the one Automatic picked; choose another there to pin it. The [Log](/help/log/) lists
every test result.

<h3 id="failed">"Recording Failed"</h3>

The alert gives GStreamer's reason, and the part recorded so far is kept. The [log](/help/log/) has the full pipeline;
attach it to an issue.

<h3 id="dialog">The share dialog comes every time</h3>

For Screen, Castrel keeps the system's restore token, so the dialog only comes back when the token is no longer valid
or after **Choose Another Monitor** on the Monitor row.
For windows, **Choose From a List** always asks on purpose; **Same Window as Last Time** reuses the window you picked
last, and **Click a Window** needs no dialog on GNOME.

<h3 id="another-monitor">"Area Is on Another Monitor"</h3>

Outside GNOME (or when mutter's screen cast service is not available) the area is recorded through the system dialog,
which must share the monitor that holds the area. Share that monitor, or move the area there, and press **Try Again**.

## The area overlay

<h3 id="xwayland">The area stays on one monitor, or windows cover it</h3>

The overlay, the countdown bubble and the window pick card are XWayland windows, which GNOME keeps above every other
window and lets span all monitors. Without XWayland, the overlay falls back to one fullscreen window on one monitor, and
other windows can cover it. Install XWayland (`xwayland`, `xorg-x11-server-Xwayland` or `xorg-xwayland`).

<h3 id="arrow-keys">The arrow keys do not move the area</h3>

The overlay never takes the keyboard, so Castrel's window passes the arrow keys on: press a handle, then use the arrow
keys while Castrel's window has the keyboard. A click in Castrel's window hands the arrow keys back to it.

<h3 id="new-monitor">I plugged in a monitor and the area cannot reach it</h3>

The overlay reads the monitor layout when it is created. Start Castrel again so it reads the new layout.

## Camera and screenshots

<h3 id="no-camera">"No Camera Found"</h3>

The camera list is read when Castrel starts. Connect the camera, then start Castrel again.

<h3 id="camera-twice">The same camera is listed twice</h3>

A camera can be offered both through PipeWire and through V4L2 or libcamera; the label names the provider.

<h3 id="screenshot-folder">Where did my screenshot go?</h3>

In Pictures/Screenshots (or Pictures when there is no such folder), as `Castrel-<date>_<time>.<format>`.
The Screenshot page's **Screenshots Folder** row opens it.

## Desktop and system

<h3 id="kde">Does Castrel work on KDE Plasma or X11?</h3>

Castrel is built for GNOME on Wayland. On KDE Plasma 6 the screen and window recording use the system dialog, which
can also share an area (**Screen or Area**); this has not been tested on KDE yet. X11 sessions are not a target yet.

<h3 id="gnome-50">Why does it need GNOME 50?</h3>

Castrel uses libadwaita 1.9, which came with GNOME 50. On older distributions, use the [Flatpak](/install/#flatpak).

<h3 id="status-icon">I do not see the status icon</h3>

GNOME shows status icons only with an extension such as AppIndicator support (Ubuntu ships it). The icon also needs
**Show Status Icon** on the General page.

<h3 id="settings">Where are my settings and logs? How do I reset them?</h3>

`~/.config/castrel/castrel.ini` and `~/.config/castrel/log/` (the Flatpak: under
`~/.var/app/io.github.iongion.Castrel/config/castrel/`). To start over, turn on **Reset All Settings at Next Start**
on the General page and start Castrel again.

<h3 id="translations">Some labels are in English in my language</h3>

The translation catalogs cover the older texts; newer labels have no translation in many languages yet.
