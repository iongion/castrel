---
title: Camera
order: 4
icon: camera-web
summary: Show your camera in a window the recording picks up, and set its shape, mirror, size and zoom.
lead: Show Camera opens the camera in its own frameless window. The recording sees it like any other window on the screen, so place it where you want it in the video.
---

{% shot "camera", "The Camera page with the camera off" %}

While the camera window is open, the page shows the same picture at the top. **Show Camera** and **Hide Camera** are
at the bottom; the status icon's menu has the same item. Castrel shows one camera at a time.

<h2 id="camera">Camera</h2>

{% boxed %}
{% row "Camera", "Every camera GStreamer finds when Castrel starts." %}
{% row "Format", "The camera's pixel formats." %}
{% row "Resolution", "The sizes the chosen format offers. Format and resolution are remembered for each camera." %}
{% endboxed %}

Changing the format or the resolution while the camera window is open reopens it with the new mode.

<h2 id="look">Look</h2>

{% boxed %}
{% row "Shape", "Rectangle, Circle or Ellipse.", "Rectangle" %}
{% row "Mirror", "Mirror Horizontally, Mirror Vertically, or both.", "Off" %}
{% row "Size", "The window's width, 25 to 100 percent of the camera's.", "100 %" %}
{% row "Zoom", "1.0× to 4.0×: crops into the middle of the picture.", "1.0×" %}
{% endboxed %}

{% shot "camera-look", "The Look group" %}

<h2 id="window">The camera window</h2>

- Drag it anywhere to move it.
- <kbd>Esc</kbd> closes it; the page goes back to **Camera Off**.

If the page says **No Camera Found**, connect a camera, then start Castrel again: the camera list is read at start.
