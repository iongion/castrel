# Architecture

Castrel's structure in the [C4 model](https://c4model.com): who and what it talks to, what it is made of, the parts of
the app and how a recording and a broadcast flow through them. Diagrams are Mermaid C4 and render on GitHub. How each
part works and why: the other documents in [docs/](.).

## 1. System context

```mermaid
C4Context
  title Castrel: system context

  Person(user, "User", "Records the screen, a window or an area; takes screenshots; broadcasts live")

  System(castrel, "Castrel", "Screencast recorder and live broadcaster for GNOME on Wayland (Rust, GTK 4, libadwaita)")

  System_Ext(shell, "GNOME Shell / mutter", "Compositor: screen and window streams (org.gnome.Mutter.ScreenCast), the pointer, XWayland")
  System_Ext(portals, "xdg-desktop-portal", "ScreenCast, GlobalShortcuts, host app registry, Secret (in the sandbox)")
  System_Ext(pipewire, "PipeWire", "Video streams from mutter, sound devices, cameras")
  System_Ext(keyring, "Secret Service", "System keyring: stream key, SRT passphrase and stream ID")
  System_Ext(service, "Streaming service", "RTMP or SRT ingest (YouTube, Twitch, a media server)")
  System_Ext(website, "Castrel website", "GitHub Pages: presentation, install, user guide")

  Rel(user, castrel, "Uses")
  Rel(castrel, shell, "Asks for monitor and window streams, reads the pointer", "D-Bus")
  Rel(castrel, portals, "Asks to share, bind shortcuts", "D-Bus")
  Rel(castrel, pipewire, "Reads video and sound", "libpipewire / pipewiresrc")
  Rel(castrel, keyring, "Keeps broadcast secrets", "D-Bus (oo7)")
  Rel(castrel, service, "Streams H.264 + AAC", "RTMP / SRT")
  Rel(castrel, website, "Opens help pages", "HTTPS, system browser")
  Rel(shell, pipewire, "Publishes streams")
```

## 2. Containers

```mermaid
C4Container
  title Castrel: containers

  Person(user, "User")

  System_Boundary(castrel, "Castrel") {
    Container(app, "castrel", "Rust, GTK 4, libadwaita", "The app: window, pages, overlays, tray, controller; drives capture, recording and broadcast")
    Container(core, "castrel-core", "Rust library, no toolkit", "Pure logic with unit tests: pipeline and broadcast line builders, encoders, formats, area geometry, camera placement and frame masks, halo ring, dynamic bitrate")
    Container(gst, "GStreamer pipelines", "GStreamer 1.24+", "One per recording or broadcast: pipewiresrc, crop, camera and halo overlays, encoder, muxer, filesink / rtmp2sink / srtsink")
    Container(probe, "Encoder test", "Child processes", "Short test encodes per encoder at start-up; a crashing encoder only kills its child")
    ContainerDb(settings, "castrel.ini and logs", "INI file, text logs", "~/.config/castrel/: settings with stable keys, one log per run")
  }

  System_Ext(desktop, "GNOME desktop services", "mutter, portals, PipeWire, Secret Service")
  System_Ext(service, "Streaming service", "RTMP / SRT")

  Rel(user, app, "Uses")
  Rel(app, core, "Builds lines, judges links, computes geometry with")
  Rel(app, gst, "Launches and watches", "gst::parse::launch, bus")
  Rel(app, probe, "Spawns", "fork/exec")
  Rel(app, settings, "Reads and writes")
  Rel(app, desktop, "Talks to", "D-Bus, libpipewire")
  Rel(gst, desktop, "Reads streams and sound from", "PipeWire")
  Rel(gst, service, "Sends to", "RTMP / SRT")
```

Builds: cargo for development, Meson for a system install and the Flatpak (GNOME 50 runtime, crates vendored);
`make help` lists every task. Packages: Flatpak first, then `.deb`, `.rpm` and Arch ([building](building.md)).

## 3. Components of the app

```mermaid
C4Component
  title castrel (the app): components

  Container_Boundary(app, "castrel") {
    Component(window, "Window and pages", "window.rs, pages/*", "Sidebar split view: Screencast, Broadcast, Screenshot, Camera, Log, General; settings as libadwaita rows")
    Component(controller, "Controller", "controller/", "Start, countdown, record or broadcast, pause, stop, finish; one capture at a time")
    Component(capture, "Capture", "portal.rs, mutter.rs", "A PipeWire node from the ScreenCast portal or straight from mutter (Area, Click a Window)")
    Component(overlays, "Overlays", "area_window.rs, countdown.rs, pick_card.rs, region_window.rs, frame_look.rs", "XWayland override-redirect windows above every window: area frame, countdown, pick card; fullscreen region screenshot windows")
    Component(recorder, "Recorder", "recorder.rs, pipeline_run.rs", "Runs a recording line: pause, resume, stop by end of stream with a deadline")
    Component(session, "Broadcast session", "broadcast.rs, broadcaster.rs", "Runs a broadcast line, judges the link each second, dynamic bitrate, reconnects with backoff")
    Component(cursor, "Halo pointer source", "cursor.rs", "A metadata-only mutter stream read with libpipewire; draws the ring into the pipeline")
    Component(camera, "Presenter camera", "camera.rs, camera_tile.rs, matte.rs, camera_layout_widget.rs", "One camera pipeline shares the background effects between the presenter mirror, layout preview and capture")
    Component(probe, "Encoder test", "probe.rs", "Which encoders really work, for recording and for broadcast")
    Component(shortcuts, "Global shortcuts", "global_shortcuts.rs", "GlobalShortcuts portal session; actions while another app has the focus")
    Component(secrets, "Keyring", "keyring.rs", "Broadcast secrets through oo7")
    Component(feedback, "Feedback", "feedback.rs, notify.rs, tray.rs", "Toasts, notifications, alerts, the status icon")
    Component(store, "Settings and log", "settings.rs, bindings.rs, log.rs", "INI with stable keys; the run's log")
  }

  Container(core, "castrel-core", "Rust library")
  Container(gst, "GStreamer pipelines")

  Rel(window, controller, "Start, Stop, Pause")
  Rel(controller, capture, "Asks for a stream")
  Rel(controller, overlays, "Shows")
  Rel(controller, recorder, "Starts a recording")
  Rel(controller, session, "Starts a broadcast")
  Rel(controller, cursor, "Starts for the halo")
  Rel(controller, camera, "Attaches the presenter tile")
  Rel(controller, core, "Builds the line with")
  Rel(recorder, gst, "Runs")
  Rel(session, gst, "Runs")
  Rel(session, secrets, "Gets secrets from (via the page)")
  Rel(shortcuts, window, "Activates actions on")
  Rel(controller, feedback, "Reports through")
  Rel(window, store, "Loads and saves")
  Rel(probe, window, "Offers encoders to")
```

## 4. A recording

```mermaid
C4Dynamic
  title Record the screen, a window or an area

  Person(user, "User")
  Component(controller, "Controller", "controller/")
  Component(capture, "Capture", "portal.rs, mutter.rs")
  Component(cursor, "Halo pointer source", "cursor.rs")
  Component(recorder, "Recorder", "recorder.rs")
  Container(core, "castrel-core")
  Container(gst, "GStreamer pipeline")

  Rel(user, controller, "1. Start Recording")
  Rel(controller, capture, "2. A PipeWire node: portal dialog, or mutter for Area and Click a Window")
  Rel(controller, cursor, "3. With Highlight Pointer: the pointer stream")
  Rel(controller, core, "4. The recording line (crop, camera, halo, encoder, muxer)")
  Rel(controller, recorder, "5. After the countdown: start")
  Rel(recorder, gst, "6. PLAYING; on Stop, end of stream, then the file is saved")
```

## 5. A broadcast

```mermaid
C4Dynamic
  title Broadcast live over RTMP or SRT

  Person(user, "User")
  Component(controller, "Controller", "controller/")
  Component(capture, "Capture", "portal.rs, mutter.rs")
  Component(session, "Broadcast session", "broadcast.rs")
  Component(broadcaster, "Broadcaster", "broadcaster.rs")
  Container(core, "castrel-core")
  Container(gst, "GStreamer pipeline")
  System_Ext(service, "Streaming service")

  Rel(user, controller, "1. Start Broadcasting")
  Rel(controller, capture, "2. The Screencast page's source")
  Rel(controller, core, "3. The broadcast line: CBR H.264 on a keyframe grid, AAC, flvmux or mpegtsmux")
  Rel(controller, session, "4. Start with the secrets from the keyring")
  Rel(session, broadcaster, "5. A run of the line; secrets set on the sink")
  Rel(broadcaster, gst, "6. PLAYING")
  Rel(gst, service, "7. RTMP / SRT")
  Rel(session, broadcaster, "8. Each second: bytes sent, backlog, sender drops; lower or raise the encoder's rate")
  Rel(session, broadcaster, "9. Link lost: a new run after 2 s, ×1.5 up to 15 min, 20 attempts")
```

With Record While Broadcasting, the controller first starts a recording whose pipeline captures and hands each frame
(`feed.rs`, appsink to appsrc) to the broadcast run of the moment; step 2's source is then that hand-over, and a lost
link replaces only the broadcast run, never the recording.
