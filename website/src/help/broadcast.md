---
title: Broadcast
order: 2
icon: network-wireless-hotspot
summary: Stream what the Screencast page records, live over RTMP or SRT, and record it at the same time if you like.
lead: The Broadcast page streams the Screencast page's source and sound devices to a streaming service or your own server. Start Broadcasting is at the bottom; while live, the page shows the link's state, time, bitrate and dropped frames.
---

{% shot "broadcast", "The Broadcast page" %}

<h2 id="source">What it broadcasts</h2>

The **Source** row names what the Screencast page records: its screen, window or area, and its sound devices. Activate
the row to change them there. With no sound device on, the stream carries a silent track, as services expect.

<h2 id="destination">Destination</h2>

{% boxed %}
{% row "Protocol", "RTMP (most services: YouTube, Twitch and others) or SRT (media servers and services that take it)." %}
{% row "Server URL, Stream Key", "RTMP: the server URL, <code>rtmp://host/app</code> or <code>rtmps://</code>, and the stream key the service gives you. Press the row's apply button to keep the key." %}
{% row "URL, Mode, Latency", "SRT: <code>srt://host:port</code>, Caller (the default), Listener or Rendezvous, and the latency (500 ms by default; four times the round trip is a good start). Options written in the URL win over the rows." %}
{% row "Passphrase, Stream ID", "SRT: the passphrase and the stream ID the server asks for. Press each row's apply button to keep it." %}
{% endboxed %}

Start Broadcasting stays off until the URL is one; the row turns red when it is not. The stream key, the passphrase and
the stream ID are kept in the system keyring, never in Castrel's settings file, and they are masked in the log. A
server URL with a key or a password in it is kept in the keyring the same way.

<h2 id="video">Video and audio</h2>

{% boxed %}
{% row "Encoder", "Automatic picks the best H.264 encoder that passed a test encode with the broadcast settings; hardware encoders come first." %}
{% row "Bitrate", "6000 kbit/s by default, constant: services expect a steady rate." %}
{% row "Lower Bitrate on a Slow Connection", "On by default. While the network falls behind, the bitrate steps down (to a quarter of the set rate at most), and back up once the network keeps up again." %}
{% row "Keyframe Interval", "2 s by default, the interval most services ask for." %}
{% row "Frame Rate", "30 fps by default." %}
{% row "Output Resolution", "1920 × 1080 by default, or Same as Source, or another 16:9 size; other shapes get borders." %}
{% row "Audio Bitrate", "AAC at 48 kHz stereo, 160 kbit/s by default." %}
{% endboxed %}

<h2 id="recording">Record While Broadcasting</h2>

Turn on **Record While Broadcasting** to save the broadcast's picture and sound as a recording too, with the Screencast
page's format, encoder and quality, in its Recordings Folder. The recording keeps going while the connection drops and
comes back, and it is saved when you stop broadcasting. The live view shows its time and size.

<h2 id="live">While live</h2>

The live view shows **Connecting**, **Live** or **Reconnecting**, the time since the stream went live, the server
(without its secrets), the bitrate actually sent (and how far it was lowered on a slow connection) and the frames
dropped before encoding. **Stop Broadcasting** ends the stream cleanly.

If the first connection fails, Castrel stops and says why: a wrong URL or key does not get better by retrying. If the
connection drops once live, Castrel reconnects after 2 seconds, then waits longer each time (up to 15 minutes), 20
times; after 30 seconds live again the count starts over.

Recording from the Screencast page and broadcasting share one capture: while one runs, the other's Start is off and its
page says why. To do both, use Record While Broadcasting.
