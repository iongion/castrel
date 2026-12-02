---
title: Camera
order: 4
icon: camera-web
summary: Place, resize and style the presenter tile in your recording or broadcast.
lead: Turn on In Recordings to add your camera to a Screen, Window or Area recording or broadcast. Set its position and size in Camera Layout.
---

{% shot "camera", "The Camera layout with Position and Size" %}

**Show Camera** opens the presenter mirror and shows the live tile in Camera Layout between captures. The status
icon's menu has the same action.

<h2 id="layout">Camera Layout</h2>

- Drag the tile along the frame border. It snaps to corners and edge centres.
- Drag the tile’s corner nearest the center of the frame when the resize cursor appears, or use **Size**
  to set its width from 10% to 50% of the frame.
- Choose a **Position** preset or focus the tile with <kbd>Tab</kbd>. Arrow keys step between presets,
  <kbd>Shift</kbd> with an arrow slides along an edge, and <kbd>Home</kbd> and <kbd>End</kbd> move to its ends.
- Screen and Window use the last measured dimensions when available. Area uses the selected capture area.

<h2 id="camera">Camera</h2>

{% boxed %}
{% row "Camera", "Every camera GStreamer finds when Castrel starts." %}
{% row "Format", "The camera's pixel formats." %}
{% row "Resolution", "The sizes the chosen format offers. Format and resolution are remembered for each camera." %}
{% row "In Recordings", "Add the camera to recordings and broadcasts.", "Off" %}
{% endboxed %}

Changing the format or the resolution while the camera window is open reopens it with the new mode.

<h2 id="look">Look</h2>

{% boxed %}
{% row "Shape", "Rectangle, Rounded Rectangle, Circle or Ellipse.", "Rectangle" %}
{% row "Mirror", "Mirror Horizontally, Mirror Vertically, or both.", "Off" %}
{% row "Zoom", "1.0× to 4.0×: crops into the middle of the picture.", "1.0×" %}
{% row "Border", "Draw a thin outline around the tile.", "Off" %}
{% row "Shadow", "Draw a soft shadow behind the tile.", "Off" %}
{% row "Accent Ring", "Ring the tile with the system accent color.", "Off" %}
{% endboxed %}

These frame effects appear in the live Camera Layout preview, recordings and broadcasts.

{% shot "camera-look", "Camera Look and Background controls" %}

<h2 id="background">Background</h2>

Choose **Effect** to change the background in the presenter mirror, live Camera Layout preview, recordings, and broadcasts.
Castrel finds the person on your CPU using a bundled model.

{% boxed %}
{% row "Off", "Keep the camera background.", "Default" %}
{% row "Blur", "Soften the room behind you." %}
{% row "Solid Color", "Replace the room with the selected color." %}
{% row "Image", "Replace the room with a still image. Castrel crops it to fill the tile." %}
{% row "Cutout", "Let the screen recording show through behind you." %}
{% endboxed %}

<h2 id="window">Presenter mirror</h2>

- Drag the picture to move the mirror.
- Drag any edge or corner to resize the mirror while keeping its aspect ratio. A corner drag keeps the opposite
  corner in place. An edge drag keeps the opposite edge’s midpoint in place. Set the recorded tile’s size
  in **Camera Layout**.
- <kbd>Esc</kbd> closes it.
- Castrel hides the mirror and inline preview during Screen and Area capture and screenshots. The separate
  mirror can be shown after a Window recording or broadcast starts.

If the page says **No Camera Found**, connect a camera, then start Castrel again: the camera list is read at start.
