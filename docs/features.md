# Features

What Castrel 1.0.1 does, page by page, and what it does not do yet. How each part works: the other documents in
[docs/](.); the user guide: [the website](https://iongion.github.io/castrel/help/).

## Main window

- libadwaita navigation split view: sidebar of Screencast, Broadcast, Screenshot, Camera, Log, General; collapses
  below 400 sp.
- Sidebar header: Take Screenshot and the main menu (Keyboard Shortcuts, About Castrel).
- Every page body is libadwaita rows in a clamped column ([interface](interface.md)).
- One instance (`GtkApplication`); Stop Recording and Quit? on close while recording.

## Screencast

- Source: Screen (ScreenCast portal, monitor restore token; Choose Another Monitor forgets it), Window, Area; KDE
  Plasma 6 shows "Screen or Area" and lets the portal pick the area ([capture](capture.md)).
- Window: Click a Window (GNOME, mutter's focused window, pick card with size and countdown), Choose From List
  (portal), Same Window as Last Time (restore token).
- Area: frame above every window, movable across monitors, resizable, arrow-key nudge from the main window, size and
  monitor in the Area row, Centre the Area, position saved ([overlays](overlays.md)).
- Sound: every PipeWire source and output monitor, live add and remove, a level meter per ticked device, mixed or one
  track per device.
- Video: MP4 or MKV; H.264, H.265, AV1; Automatic or a pinned encoder, hardware first; quality, frame rate
  ([recording](recording.md)).
- Pointer: Show Pointer; Highlight Pointer draws a halo in Screen and Area recordings and broadcasts, three
  colours ([pointer halo](pointer-halo.md)).
- Capture: countdown bubble above every window, Extra Delay, Hide Window While Recording.
- Recording page: time, file size, free space; Pause and Resume; Stop while paused.
- Recordings Folder: pick, reset, open; free space in the row.
- Formats and Encoders dialog: every encoder with its test result, every container with its codecs.

## Broadcast

- RTMP and SRT of the Screencast page's source and sound devices; H.264 CBR + AAC; 1920 × 1080 by default
  ([broadcast](broadcast.md)).
- Live view: Connecting, Live, Reconnecting; time, server, bitrate (and how far it was lowered), dropped frames, the
  recording beside it.
- Reconnects after a lost link with backoff; a first connection that fails stops with an alert.
- Lower Bitrate on a Slow Connection (on by default); Record While Broadcasting.
- Stream key, SRT passphrase and stream ID in the system keyring.
- One capture at a time: while recording or broadcasting, the other page's Start is off and a banner says why.

## Screenshot

- Its own Screen | Window | Area choice, captured as a recording is (the area frame and the Window pick mode are
  shared with Screencast); one frame, cut to the window or the area. Delay, Hide Window, Show Pointer; Format (every
  type GdkPixbuf writes, no ICO), Notification, Screenshots Folder (Pictures/Screenshots, else Pictures).
- The area toolbar shows Copy to Clipboard beside Take Screenshot while the Screenshot page is in view: the same
  screenshot, to the clipboard instead of a file.
- Screenshot of a Region (status icon): every monitor is grabbed first (mutter, no dialog), then a fullscreen
  window over each frozen frame, dimmed; dragging draws the region with the area frame's look (handles, move, size),
  Copy (Ctrl+C) puts it on the clipboard, Save (Enter, Ctrl+S) saves it in the folder and format, Escape cancels.
  Hide Window and Show Pointer apply. Marks on the region before taking it: Pen, Line, Arrow, Rectangle, Ellipse,
  Text, Pixelate, Counter; eight colours, three widths; Undo and Redo (Ctrl+Z, Ctrl+Shift+Z). Without mutter: the system's screenshot UI through the Screenshot portal.

## Camera

- **In Recordings** adds a presenter tile to Screen, Window and Area recordings and broadcasts. Choose a rectangle,
  rounded rectangle, circle or ellipse with an optional border, shadow and accent ring. Mirror horizontally or
  vertically, set size to 10–50% of the frame width and zoom 1.0–4.0×.
- **Show Camera** opens the optional presenter mirror and inline preview. The mirror can be shown during a
  Window capture. Drag any edge or corner to resize the mirror with its aspect ratio locked. The layout editor
  shows the live tile between captures when the mirror is on.
- Drag the tile along the frame border or choose a Position preset. Drag its inward corner or use Size.
  Corners and edge centres snap. The tile also has keyboard controls.
- **Background** can blur the room, replace it with a solid color or still image, or cut it out. Segmentation runs
  locally on the CPU and the result appears in the presenter mirror, live layout and captures.
- Camera, Format and Resolution rows. Format and resolution are kept per camera.

## Log, General, About

- Log: one file per run in `~/.config/castrel/log`, followed while shown; Open Log Folder and Copy.
- General: Language (a banner offers Restart), Show Status Icon, Close to the Status Icon, Global Shortcuts (Set Up, triggers, Change in
  Settings), Reset All Settings at Next Start, Save Page Images.
- About Castrel: links, Translations and Icons legal sections, this run's log as debug info.
- Help buttons open the website's help pages in the system browser.

## Feedback and keyboard

- Toasts while the window is on screen, notifications while hidden, alerts for failures; status icon with the
  recording controls ([desktop integration](desktop.md)).
- In Castrel: Ctrl+R start and stop, Ctrl+K pause, Escape cancels the countdown, Ctrl+Shift+S screenshot, Ctrl+1/2/3
  source, Ctrl+comma, Ctrl+?, Ctrl+W, Ctrl+Q. From any app, through the portal: Super+Alt+R, Super+Alt+P,
  Super+Print.
- 80 translation catalogs compiled in; newer labels reuse older translations through aliases.

## Not supported yet

- Halo on window recordings and window broadcasts, and outside GNOME.
- Click a Window on KDE (the portal list is used there); no X11 session support.
- VP9, an output scale for recordings, frame rates below 10.
- Mono-to-stereo and caps on monitor sources; PipeWire virtual nodes not checked.
- Camera window kept above other windows; camera through the Camera portal in the Flatpak.
- DMA-BUF caps from `pipewiresrc` on compositors that need them.
- The camera list can show one camera twice (PipeWire and libcamera providers).
- Without XWayland the area overlay covers one monitor, and a clicked window can cover it.
- Plugging in a monitor while the area overlay is open needs it reopened.
