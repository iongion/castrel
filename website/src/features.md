---
layout: layouts/page.njk
title: Features
active: features
eyebrow: What Castrel does
lead: Everything below is in the app today. Each section links to the user guide page that explains its settings.
permalink: /features/
---

<h2 id="sources">Record the screen, a window or an area</h2>

Pick the source with the Screen, Window and Area buttons at the top of the Screencast page
(<kbd>Ctrl</kbd>+<kbd>1</kbd>, <kbd>2</kbd>, <kbd>3</kbd>).

{% boxed %}
{% row "Screen", "A whole monitor, chosen in the system's share dialog. The choice is remembered, so the next recording starts without asking." %}
{% row "Window: Click a Window", "A card at the top of the screen asks you to click the window, then Record. On GNOME the window is recorded through mutter, without the share dialog." %}
{% row "Window: Choose From a List", "The system's share dialog lists the windows." %}
{% row "Window: Same Window as Last Time", "Records the window you last picked from the list, without asking again." %}
{% row "Area", "A frame you drag and resize on the screen. It stays above every window, moves to any monitor, and the arrow keys nudge it by one pixel. On GNOME the monitor holding it is recorded through mutter, with no dialog." %}
{% endboxed %}

On KDE Plasma 6 the system dialog can share an area itself, so the first button becomes Screen or Area and the Area
button goes away.

{% shot "area-idle", "The area overlay: frame, handles, size, and a toolbar with Record, Reset the Area and Close the Area", 1200, 800 %}

More in the guide: [Screencast](/help/screencast/).

<h2 id="sound">Sound from every device</h2>

{% boxed %}
{% row "Every PipeWire device", "Microphones and outputs appear as rows as they are plugged in and go away when they are removed. A switch turns each one on." %}
{% row "Level meters", "A device's meter moves while it is on, so you can check the sound before recording." %}
{% row "Audio Codec", "AAC (the default, with the first installed of fdkaacenc, avenc_aac, voaacenc and faac) or Opus." %}
{% row "Separate Tracks", "One track per sound device instead of one mixed track." %}
{% endboxed %}

<h2 id="video">Video that plays everywhere</h2>

{% boxed %}
{% row "Format", "MP4 (the default) or MKV, whichever muxers your GStreamer has." %}
{% row "Video Codec", "H.264 (the default), H.265 and AV1, each offered only when one of its encoders works." %}
{% row "Encoder", "Automatic takes the best encoder that passed the test; you can pick a specific one." %}
{% row "Quality", "1 to 51, lower is sharper with larger files.", "23" %}
{% row "Frame Rate", "10 to 60 frames per second.", "25 fps" %}
{% endboxed %}

At start, Castrel tries each installed encoder with a short test encode, using the exact settings it would record with,
and offers only those that pass. The order, best first:

| Codec | Hardware | Software |
| --- | --- | --- |
| H.264 | NVIDIA NVENC, VA-API, Intel Quick Sync, Vulkan Video, V4L2 | x264, OpenH264 |
| H.265 | NVIDIA NVENC, VA-API, Intel Quick Sync, Vulkan Video, V4L2 | x265 |
| AV1 | NVIDIA NVENC, VA-API, Intel Quick Sync | SVT-AV1, rav1e, aom |

The Formats and Encoders dialog lists every encoder with its test result. Recording stops cleanly: the file is
finished in the background, and a stop never freezes the window.

<h2 id="capture">Countdown, delay and pause</h2>

{% boxed %}
{% row "Show Pointer", "Records the mouse pointer.", "On" %}
{% row "Countdown", "0 to 30 seconds, in a bubble above every window (on the area's monitor, else on Castrel's), with a Cancel button.", "Off" %}
{% row "Extra Delay", "0 to 3 seconds after the countdown, before the first frame.", "1 s" %}
{% row "Hide Window While Recording", "Minimizes Castrel when the recording starts.", "Off" %}
{% row "Pause and Resume", "The round button next to Stop Recording, or Ctrl+K. Stop works while paused too." %}
{% endboxed %}

While recording, the Screencast page shows the time, the file size and the free space left.

<h2 id="broadcast">Live broadcasting</h2>

{% shot "broadcast", "The Broadcast page: destination, video and audio, Start Broadcasting" %}

{% boxed %}
{% row "RTMP and SRT", "Stream the Screencast page's source and sound devices to a service or your own server: FLV over RTMP or RTMPS, MPEG-TS over SRT with passphrase and stream ID." %}
{% row "Built for live delivery", "H.264 at a constant bitrate without B-frames, a keyframe every 2 s, AAC at 48 kHz; frames are dropped before the encoder when it falls behind, never after it." %}
{% row "Lower Bitrate on a Slow Connection", "The bitrate steps down while the network falls behind and back up once it recovers." %}
{% row "Reconnects", "A dropped connection is redialled after 2 s, waiting longer each time, up to 20 times." %}
{% row "Record While Broadcasting", "Save the same picture and sound as a recording; it keeps going while the connection drops and comes back." %}
{% row "Secrets in the keyring", "The stream key, passphrase and stream ID live in the system keyring and never appear in the log." %}
{% endboxed %}

More in the guide: [Broadcast](/help/broadcast/).

<h2 id="camera">Presenter camera</h2>

**In Recordings** adds the camera to Screen, Window and Area recordings and broadcasts.
Drag and resize the tile in **Camera Layout**, or use the Position and Size rows.
**Show Camera** opens the presenter mirror and supplies the layout's live preview.

{% boxed %}
{% row "Camera, Format, Resolution", "Every camera GStreamer finds, with its formats and sizes; the choice is kept per camera." %}
{% row "Shape", "Rectangle, rounded rectangle, circle or ellipse." %}
{% row "Frame effects", "Border, shadow and a ring in the system accent color.", "Off" %}
{% row "Background", "Blur, solid color, still image or cutout for the mirror, layout and captures. Runs locally on the CPU.", "Off" %}
{% row "Mirror", "Horizontally, vertically or both." %}
{% row "Size", "10 to 50 percent of the recorded frame width.", "25 %" %}
{% row "Zoom", "1.0× to 4.0×.", "1.0×" %}
{% endboxed %}

Drag the presenter mirror’s picture to move it, or drag an edge or corner to resize it with its aspect ratio
locked. <kbd>Esc</kbd> closes it.

{% shot "camera-look", "The Camera page with frame and background effects" %}

<h2 id="screenshots">Screenshots</h2>

Take Screenshot, in the sidebar header, on the Screenshot page or with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>,
takes the Screen, a Window or an Area, chosen on the Screenshot page as on the Screencast page.

{% boxed %}
{% row "Screen, Window, Area", "What the picture shows: a monitor, one window (cut to its edges), or the area frame on the screen." %}
{% row "Delay", "0.0 to 3.0 seconds before the screenshot.", "0.4 s" %}
{% row "Hide Window", "Keeps Castrel out of the screenshot." %}
{% row "Show Pointer", "Puts the mouse pointer in the picture.", "Off" %}
{% row "Format", "Every image type your system's GdkPixbuf can write, such as PNG (the default), JPEG, WebP, AVIF or TIFF." %}
{% row "Notification", "Notifies when a screenshot is saved while Castrel is hidden.", "On" %}
{% endboxed %}

The picture is saved as `Castrel-<date and time>.<format>` in Pictures/Screenshots (or Pictures). On the area's
toolbar, the copy button beside Take Screenshot puts it on the clipboard instead.

<h3 id="region">A region, marked up</h3>

**Screenshot of a Region**, in the status icon's menu, freezes every monitor and dims it. Drag the region with the area
frame's handles, then draw on it: Pen, Line, Arrow, Rectangle, Ellipse, Text, Pixelate and numbered Counter markers,
in eight colours and three widths, with Undo and Redo. **Copy** puts it on the clipboard, **Save** writes it in the
Screenshot page's folder and format.

<figure class="shot plain"><img src="/img/region-dark.png" alt="A region drawn over Castrel's Screencast page with a red box, numbered markers, a yellow arrow and a note, and the toolbar of drawing tools, Copy and Save under it" loading="lazy"><figcaption>A region with marks, before Copy or Save</figcaption></figure>

<h2 id="feedback">Toasts, notifications and a status icon</h2>

- A toast says when a recording, a screenshot or the page images are saved, with a button that shows the file.
- While Castrel is hidden or minimized, a desktop notification does instead, with Open and Show in Folder.
- When something fails, a dialog says what happened; a failed recording keeps the part recorded so far.
- Closing Castrel while recording asks first, then stops and saves the recording.
- The status icon, where the desktop shows one, has Start, Pause or Resume and Stop Recording, Take Screenshot,
  Screenshot of a Region, Show or Hide Camera, Show Castrel and Quit. GNOME needs an extension for status icons, such as AppIndicator support.

<h2 id="log">A live log</h2>

Each run writes one log file in `~/.config/castrel/log`: versions, the session, the folders, which formats and encoders
work, and every recording's pipeline. The Log page shows it as it grows, with Open Log Folder and Copy Log in its
header, and About Castrel attaches it as troubleshooting information.

{% shot "log", "The Log page: this run's log, with the encoder test results" %}

## In your language

The interface comes with 80 translation catalogs, chosen on the General page; some newer labels are still in English.
