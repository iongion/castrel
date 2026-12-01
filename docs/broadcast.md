# Broadcast

Live streaming over RTMP and SRT of the Screencast page's source and sound devices. Code: `castrel-core/src/broadcast.rs`
(the line, link judging, reconnect schedule, dynamic bitrate; unit-tested), `broadcaster.rs` (one run),
`broadcast.rs` (the session), `feed.rs` (Record While Broadcasting), `pages/broadcast/`, `keyring.rs`.

## The page

- Source: one row naming the Screencast page's source and sound devices; activating it opens that page.
- Destination: Protocol (RTMP | SRT); RTMP Server URL and Stream Key; SRT URL, Mode, Latency, Passphrase, Stream ID.
  Start stays off until the URL parses.
- Video: Encoder (Automatic + every H.264 encoder that passed the broadcast test), Bitrate, Lower Bitrate on a Slow
  Connection, Keyframe Interval, Frame Rate, Output Resolution. Audio: Bitrate. Recording: Record While Broadcasting.
- Defaults: 6000 kbit/s, 30 fps, 2 s keyframes, 1920 × 1080 (Same as Source or 16:9 sizes, scaled with borders), SRT
  latency 500 ms, AAC 160 kbit/s; a silent track when no sound device is on, since services expect one.

## The line

- Video: `videoconvert ! [overlaycomposition name=halo] ! videorate ! queue name=broadcastraw leaky=downstream
  max-size-time=0.5 s ! [videocrop] ! [videoscale add-borders ! size caps] ! framerate caps ! encoder
  name=broadcastenc ! h264parse config-interval=-1 ! queue 1 s`.
- Every encoder runs CBR, no B-frames, keyframes every fps × keyframe seconds (`encoders.rs` `streaming_properties`):
  - x264enc: `pass=cbr vbv-buf-capacity=1000 nal-hrd=cbr tune=zerolatency speed-preset=veryfast bframes=0
    option-string=scenecut=0` (`nal-hrd=cbr` adds filler; without it a still picture sends far below the rate).
  - NVENC: `preset=p4 tune=low-latency rc-mode=cbr vbv-buffer-size=<1 s> bframes=0 zerolatency=true
    repeat-sequence-header=true`.
  - VA: `rate-control=cbr cpb-size=<1 s> b-frames=0`; Quick Sync and Vulkan: CBR, no B-frames.
  - V4L2: a control string; openh264enc: `rate-control=bitrate usage-type=screen complexity=low`, bitrate in bit/s.
- Sound: each device `pipewiresrc ! audioconvert ! audioresample` (several through `audiomixer`), 48 kHz stereo, a
  leaky 0.5 s queue, the first installed AAC encoder, `aacparse`, a 1 s queue.
- RTMP: `flvmux streamable=true latency=1 s ! queue name=broadcastout ! rtmp2sink location="<server>/" sync=false
  async=false timeout=15 chunk-size=4096`; the key goes into the sink's `stream` after parsing.
- SRT: `mpegtsmux alignment=7 latency=1 s ! srtsink uri="<url>?maxbw=0&inputbw=<bytes/s>" mode latency
  auto-reconnect=false sync=false async=false`; passphrase and stream ID set after parsing; options typed into the URL
  win.

## Running it

- Once a second the sink's `stats` (`out-bytes-total` for RTMP, `bytes-sent-total` in the SRT statistics) feed the
  link judge (up after 3 moving windows, stalled after 10 still ones while frames arrive) and the rate (bytes over the
  last 2 s).
- When the link comes up: a keyframe is forced at the parser, so a receiver starts at once.
- A first connection that never comes up ends the broadcast with "Could Not Connect": a wrong URL or key does not get
  better by retrying.
- A link lost after going live drops the run and starts a new one after 2 s, ×1.5 each time, at most 15 min, 20
  attempts; the count resets after 30 s live. A new run means a fresh encoder, keyframe and headers. The capture stays
  open between runs.
- Dropped Frames: overruns of the raw queue, frames the encoder or link could not take, with their share.
- Stop: end of stream within 3 s; every pipeline goes to NULL on a thread of its own, so a sink stuck on a dead
  connection never freezes the window.

## Lower Bitrate on a Slow Connection

- Judged once a second while live. RTMP: the backlog in `queue name=broadcastout` before `rtmp2sink` (TCP pushes back
  into it). SRT paces itself and drops late packets: new `packets-sent-dropped` count as falling behind.
- Behind (backlog over 0.5 s, or sender drops) → rate × 0.8, floor 25 % of the set rate; backlog under 0.1 s for 10 s →
  × 1.1 up to the set rate; never two changes within 2 s; kept across reconnects (`Adapt`).
- The encoder's `bitrate` changes while playing, checked with `GST_PARAM_MUTABLE_PLAYING`; NVENC's and VA's buffer
  follow at one second of the rate. V4L2 can not change it: logged, the rate stays.

## Record While Broadcasting

- Two pipelines. The recording captures (window cut out, halo drawn); a `tee name=feed` before its frame rate and crop
  hands frames to `appsink name=feedsink` (leaky, 3 frames). `feed.rs` pushes them, timestamps cleared, into each
  broadcast run's `appsrc name=feedsrc` (`do-timestamp`, leaky); the broadcast crops and scales itself.
- Not one tee to both outputs: a tee passes a branch's flow error back upstream, so a dropped connection would stop the
  recording. With the hand-over a run fails and is redialled while the recording never notices.
- `appsrc do-timestamp=true` stamps only buffers without a DTS: the feed clears PTS, DTS and duration.
- Each pipeline opens the sound devices itself (PipeWire shares them).
- Stop Broadcasting ends the run, then the recording, saved as any recording; a recording failure ends the broadcast.

## Secrets

- Stream key, SRT passphrase and SRT stream ID live in the system keyring (oo7: Secret Service on the host, the Secret
  portal in a sandbox), saved on the row's apply button and at Start. An old `lineEditBroadcastSrtStreamId` value moves
  to the keyring once.
- A server or SRT URL that carries a key or credentials (a path after the application, `streamid`, `passphrase`, user
  info) is kept in the keyring too, with nothing in `castrel.ini`; a plain URL stays in `castrel.ini`.
- Every logged line and shown error goes through `mask`: the secrets' values, RTMP path parts after the application,
  query values, SRT credential-like options, user info.

## One capture at a time

- `Controller` holds one capture (`Purpose::Record` or `Purpose::Broadcast`): while one runs, the other page's Start is
  off and a banner says why.

## Rules

- Raw queues leak; encoded queues are bounded by time and never drop. Sound never waits for video.
- `sync=false` on both sinks; muxers wait 1 s for a late track.
- Delivery is judged by sent bytes, never by state or intent; every reconnect is logged with its attempt and delay.
- The URI first among `srtsink`'s properties (setting it resets the socket), never set again.
- Teardown off the UI thread.

## Checking it

- `make test-integration`: MediaMTX in containers ([guidelines](guidelines.md#tests)) and the app's own session
  (`broadcast_smoke`); RTMP with the halo's ring found in MediaMTX's recording, SRT, and Record While Broadcasting with
  the receiver restarted mid-run (the file keeps every frame, the stream comes back).
- `make e2e-dynamic`: RTMP at 6000 kbit/s with the link policed to 2 Mbit/s; the rate steps down to the floor and
  back up once freed. It streams to the container's own address: a loopback port proxy buffers many seconds of stream
  before a limit reaches the sender.
