---
title: Screencast
order: 1
icon: media-record
summary: Choose the screen, a window or an area, the sound devices and the video format, then record.
lead: The Screencast page sets up a recording and runs it. Start Recording is at the bottom; while recording, the page shows the time and the file size.
---

{% shot "screencast", "The Screencast page" %}

<h2 id="source">What to record</h2>

The three buttons at the top choose the source: **Screen**, **Window** or **Area** (<kbd>Ctrl</kbd>+<kbd>1</kbd>,
<kbd>Ctrl</kbd>+<kbd>2</kbd>, <kbd>Ctrl</kbd>+<kbd>3</kbd>). The row under them belongs to that source.

{% boxed %}
{% row "Monitor", "Screen: the monitor is chosen in the system dialog when the recording starts. Castrel remembers it, so the dialog does not come back each time; the row's Choose Another Monitor button forgets it, and the next start asks again." %}
{% row "Window", "Window: how to pick it. Click a Window, Choose From a List, or Same Window as Last Time." %}
{% row "Area", "Area: drag the frame on the screen, or its handles. The row shows the area's size and its monitor; its reset button (Centre the Area) puts the area back where it started." %}
{% endboxed %}

<h3 id="window">Picking a window</h3>

- **Click a Window**: a card appears at the top of the screen. Click the window you want, then **Record** on the card.
  Castrel records the window that has the keyboard focus; **Pick Again** starts over. On GNOME this goes through mutter,
  without the share dialog. Without XWayland or mutter, Castrel falls back to the list.
- **Choose From a List**: the system's share dialog lists the windows; pick one and press Share.
- **Same Window as Last Time**: records the window you last picked from the list, without asking.

<h3 id="area">The area</h3>

When Area is chosen, a white frame with round handles appears on the screen, above every window. Drag inside it to move
it, drag a handle to resize it; it can go to any monitor and settles on the one that holds its centre. The arrow keys
nudge the last handle you pressed by one pixel, until you click Castrel's window. The toolbar under the frame has
**Record**, **Reset the Area** and **Close the Area** (which goes back to Screen).

While recording, the frame turns red and shows the time; the red line sits outside the recorded area, so it is not in
the video. On GNOME the area's monitor is recorded straight from mutter, with no dialog.

On KDE Plasma 6 the system dialog can share an area, so the first button reads **Screen or Area** and the Area button
is not shown.

<h2 id="sound">Sound</h2>

Every microphone and output PipeWire knows is a row; plugging a device in or out adds or removes its row. Turn on the
devices to record. A device's level meter moves while it is on and its row is on screen.

{% boxed %}
{% row "Audio Codec", "AAC or Opus, whichever your GStreamer can encode for the chosen format. Available while a device is on." %}
{% row "Separate Tracks", "One track per sound device, instead of one mixed track.", "Off" %}
{% endboxed %}

<h2 id="video">Video</h2>

{% boxed %}
{% row "Format", "MP4 or MKV.", "MP4" %}
{% row "Video Codec", "H.264, H.265 or AV1: only codecs with a working encoder are listed.", "H.264" %}
{% row "Encoder", "Automatic picks the best encoder that passed the start-up test, shown under the row. Pick one to always use it.", "Automatic" %}
{% row "Quality", "1 to 51. Lower is sharper, with larger files.", "23" %}
{% row "Frame Rate", "10 to 60 frames per second.", "25 fps" %}
{% endboxed %}

The encoders are tested when Castrel starts; until the test ends, the button at the bottom reads **Testing
Encoders…**. If no encoder works, a banner says **No working video encoder**: its **Details** button opens Formats and
Encoders. Install the x264 or OpenH264 GStreamer plugin, then start Castrel again.

Quality, Frame Rate and Separate Tracks show a reset button once changed; it puts the default back.

<h2 id="capture">Capture</h2>

{% boxed %}
{% row "Show Pointer", "Records the mouse pointer.", "On" %}
{% row "Highlight Pointer", "Draws a translucent ring around the pointer in the recording, with a clear hole where its tip sits. Shown while Show Pointer is on.", "Off", "halo" %}
{% row "Halo Colour", "Yellow, Red, Blue, or the desktop's accent colour. Shown while Highlight Pointer is on.", "Yellow" %}
{% row "Countdown", "Seconds to wait before recording, 0 to 30. A bubble above every window counts down, with Cancel (or Esc).", "Off", "countdown" %}
{% row "Extra Delay", "Seconds to wait after the countdown before the first frame, 0 to 3.", "1 s" %}
{% row "Hide Window While Recording", "Minimizes Castrel when the recording starts; it comes back when the recording ends.", "Off" %}
{% endboxed %}

The help button in the Capture group's header opens this section. The countdown shows on the area's monitor, or on the
monitor holding Castrel's window; with Click a Window it runs on the pick card.

The halo is drawn on Screen and Area recordings and broadcasts on GNOME, where Castrel follows the pointer through a
second stream of the same monitor; that stream costs the compositor about as much as the recording itself, so the
halo is off by default. Window recordings and broadcasts, and desktops other than GNOME, go without it.

<h2 id="output">Output</h2>

{% boxed %}
{% row "Recordings Folder", "Where recordings go, with the free space there. Click the row to pick another folder; the folder button opens it, the reset button goes back to Videos.", "Videos" %}
{% row "Formats and Encoders", "Every video encoder with its test result (Works, or why not), then each format with its codecs." %}
{% endboxed %}

Recordings are named `Castrel-<date>_<time>.mp4` (or `.mkv`).

<h2 id="recording">Recording</h2>

1. **Start Recording** (<kbd>Ctrl</kbd>+<kbd>R</kbd>). For Screen and Choose From a List, the system dialog may ask what
   to share; the page says **Waiting for the System Dialog…** until you press Share.
2. The countdown and the extra delay run, then the page shows **Recording**, the time, the file size and the free space.
3. **Pause Recording**, the round button (<kbd>Ctrl</kbd>+<kbd>K</kbd>), pauses; press it again to resume.
4. **Stop Recording** (<kbd>Ctrl</kbd>+<kbd>R</kbd>), also while paused. The page shows **Saving Recording…** while the
   file is finished, then a toast offers **Show in Folder**.

GNOME sends a new picture only when something on the screen changes. Until the first picture arrives, the page says
**Waiting for the screen to change: move the pointer to start**. If nothing changed during a whole recording, there is
no picture to save: Castrel deletes the empty file and says **Nothing Was Recorded**.

If a recording fails, an alert says why, and the part recorded so far is kept.
