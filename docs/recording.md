# Recording

A recording is one GStreamer line, built as text by `castrel-core` (`pipeline.rs`, unit-tested per setting) and run by
the app (`recorder.rs` on `pipeline_run.rs`).

## Formats and codecs

- MP4 (`mp4mux`, the default) and MKV (`matroskamux`); a format is offered only when its muxer is installed.
- Video: H.264 (default), H.265, AV1. Audio: AAC (default; the first installed of `fdkaacenc`, `avenc_aac`,
  `voaacenc`, `faac`) or Opus.
- MP4 is written fragmented, so a cut file still plays.

## Encoders, hardware first

- Each codec lists its encoders in order: NVIDIA (`nvautogpu…`, `nvcuda…`, `nv…`), VA-API (`va…`, `va…lp…`), Quick
  Sync (`qsv…`), Vulkan Video (`vulkan…`), V4L2, then software (`x264enc` then `openh264enc`; `x265enc`; `svtav1enc`,
  `rav1enc`, `av1enc`) (`encoders.rs`).
- An encoder counts only when it exists **and** finishes a short test encode with the exact settings Castrel records
  with; H.264 encoders also get a test with the broadcast settings (`probe.rs`).
- Each test runs in a child process (`probe::run_child_if_asked`): some encoders (`vulkanh264enc`) abort the process
  that loads them; the child is not dumpable, so such a crash leaves no core dump. The tests run in the background
  at start-up; Start waits for them.
- Automatic picks the first that passed; the user can pin one (Encoder row). Formats and Encoders lists every result
  with its reason.
- Property names an installed element lacks are dropped from its line.

## The line

`source ! [windowcrop ! windowsize] ! videoconvert ! [overlaycomposition name=halo] ! [tee name=feed] ! videorate !
[videocrop] ! framerate caps ! encoder ! parser ! muxer ! filesink`, with each sound device
`pipewiresrc ! audioconvert ! audioresample` into the muxer, mixed through `audiomixer` or one track per device.

- The window parts are shared with broadcasts (`pipeline::window_parts`); see [capture](capture.md).
- The halo comes before any crop, so its coordinates are stream pixels ([pointer halo](pointer-halo.md)).
- The feed tee exists only with Record While Broadcasting ([broadcast](broadcast.md)).
- Area: the crop's right and bottom are fitted to the stream size GStreamer negotiates (`recorder::fit_crop`).

## Running it

- `Recorder::start` parses the line, hooks the crops and frame counts, sets PLAYING; `pipeline_run::Run` watches the
  bus.
- Pause and Resume set PAUSED and PLAYING; Stop is allowed while paused (it resumes first).
- Stop sends end of stream and waits for it on the bus watch, at most 5 s, never blocking the UI; then the pipeline
  goes to NULL and the file is closed.
- The log counts frames from the source and buffers written, so an empty file says where frames stopped.
- An error ends the recording as if stopped: the partial file is kept and an alert explains.

## Sound

- Devices are PipeWire sources and sink monitors (by `media.class`), listed live; settings keep them by node name.
- A level meter runs only while its device is ticked; no device streams otherwise.

## Camera

- `gst::DeviceMonitor` (`Video/Source`) lists cameras; the preview is `source ! videoconvert ! gtk4paintablesink`.
- The camera is a frameless window on screen, recorded with the screen; shape, mirror, size and zoom apply to it.
