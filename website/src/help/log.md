---
title: Log
order: 5
icon: text-x-generic
summary: Read what Castrel did this run, copy it, or open the folder with every run's log.
lead: Every run of Castrel writes one log file. The Log page shows this run's file and follows it as it grows.
---

{% shot "log", "The Log page" %}

<h2 id="contents">What the log holds</h2>

- Castrel, GTK and GStreamer versions, the language, the session and the desktop.
- The default folders and the log file's path.
- Which formats and audio encoders are installed (`+` yes, `-` no).
- The result of every video encoder's test encode, and why a failed one failed.
- For each recording: the portal or mutter stream, the full GStreamer pipeline, the free space before and after, and
  how it ended.

<h2 id="buttons">The header buttons</h2>

{% boxed %}
{% row "Open Log Folder", "Opens <code>~/.config/castrel/log</code> in the file manager. Files are named <code>castrel-&lt;date&gt;_&lt;time&gt;.log</code>." %}
{% row "Copy Log", "Copies the whole log to the clipboard; a toast says Log copied." %}
{% endboxed %}

The view sticks to the end while new lines arrive; scroll up to read, scroll back to the end to follow again.

When you report a problem, attach the log: **About Castrel › Troubleshooting** in the main menu has it too, with a
button to save it as `castrel-log.txt`.
