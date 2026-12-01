---
title: Screenshot
order: 3
icon: camera-photo
summary: Take a screenshot of the Screen, a Window or an Area, after a delay, in the image format you pick.
lead: Take Screenshot is on this page, in the sidebar header (the camera button), in the status icon's menu and on Ctrl+Shift+S. Castrel captures the source as it does for a recording and saves one frame in your format.
---

{% shot "screenshot", "The Screenshot page" %}

<h2 id="source">What to take</h2>

{% boxed %}
{% row "Screen", "A whole monitor, chosen in the system dialog the first time; later screenshots reuse it without asking.", "On" %}
{% row "Window", "One window, cut to its edges: click it, then Take Screenshot on the card at the top of the screen, or choose it from a list. The Window row's choice is the Screencast page's too." %}
{% row "Area", "The area frame on the screen, the same frame as for recordings: drag it or its handles; Take Screenshot under it takes the picture." %}
{% endboxed %}

<h2 id="capture">Capture</h2>

{% boxed %}
{% row "Delay", "Wait before the screenshot, 0.0 to 3.0 seconds.", "0.4 s" %}
{% row "Hide Window", "Keep Castrel out of the screenshot: it is minimized first and comes back afterwards.", "Off" %}
{% row "Show Pointer", "Put the mouse pointer in the picture.", "Off" %}
{% endboxed %}

<h2 id="output">Output</h2>

{% boxed %}
{% row "Format", "Every image type your system can write (through GdkPixbuf), such as PNG, JPEG, WebP, AVIF, JPEG XL, TIFF or BMP. Type to search the list.", "PNG" %}
{% row "Notification", "Notify when a screenshot is saved while Castrel is hidden. While its window is on screen, a toast says so instead.", "On" %}
{% row "Screenshots Folder", "Pictures/Screenshots, or Pictures when there is no such folder. The folder button opens it." %}
{% endboxed %}

Screenshots are named `Castrel-<date>_<time>.<format>`. Press Escape in Castrel's window to cancel while the window
pick card shows.
