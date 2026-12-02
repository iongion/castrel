//! What the smoke examples share (`mod common;` in each): GStreamer and a GLib main loop to run
//! on, the app's `Recorder` for a few seconds, a test recording line, the output folder.

#![allow(dead_code, reason = "each example uses a part")]

use std::future::Future;
use std::str::FromStr;
use std::time::Duration;

use castrel::probe::{self, Probe};
use castrel::recorder::Recorder;
use castrel_core::controls::{FRAMES, OPENH264_QUALITY};
use castrel_core::encoders::VideoEncoder;
use castrel_core::pipeline::{Launch, Muxer, Recording};
use gtk::glib;

/// Start GStreamer and hand over the arguments after the program name; `None` (with the reason
/// printed) when it can not start.
pub fn start() -> Option<impl Iterator<Item = String>> {
    match gst::init() {
        Ok(()) => Some(std::env::args().skip(1)),
        Err(err) => {
            eprintln!("GStreamer failed to start: {err}");
            None
        }
    }
}

/// The next argument read as a `T`; `None` when there is none or it does not read as one.
pub fn next_as<T: FromStr>(args: &mut impl Iterator<Item = String>) -> Option<T> {
    args.next().and_then(|text| text.parse().ok())
}

/// The app's `Recorder` on `line`; `None` (with the reason printed) when it does not start.
pub fn start_recorder(line: &str) -> Option<Recorder> {
    Recorder::start(&Launch::from(line), None, None, |err| eprintln!("error: {err}"))
        .map_err(|err| eprintln!("start: {err:#}"))
        .ok()
}

/// Run `body` on a GLib main loop until it is done.
pub fn run_local(body: impl Future<Output = ()> + 'static) {
    let main_loop = glib::MainLoop::new(None, false);
    let quit = main_loop.clone();
    glib::MainContext::default().spawn_local(async move {
        body.await;
        quit.quit();
    });
    main_loop.run();
}

/// Stop something that reports its end through a callback (a recording, a broadcast run) and wait
/// for that end.
pub async fn stopped(stop: impl FnOnce(Box<dyn FnOnce(Option<String>)>)) -> Option<String> {
    let (sender, receiver) = async_channel::bounded(1);
    stop(Box::new(move |error| {
        let _ = sender.try_send(error);
    }));
    receiver.recv().await.ok().flatten()
}

/// Record `line` with the app's `Recorder` for `seconds`, then stop and say how it ended.
pub async fn record_for(line: &str, seconds: u64) {
    println!("{line}");
    let Some(recorder) = start_recorder(line) else { return };
    glib::timeout_future(Duration::from_secs(seconds)).await;
    println!("stopped: {:?}", stopped(|done| recorder.stop(done)).await);
}

/// The folder from the first argument (else `.`), created; GStreamer started, and this process
/// answers the encoder test's child call.
pub fn output_dir() -> anyhow::Result<String> {
    probe::run_child_if_asked();
    gst::init()?;
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Each of `encoders` that passes the app's encoder test, with its result; the others are named
/// (unless not installed) and skipped.
pub fn tested(
    encoders: impl IntoIterator<Item = &'static VideoEncoder>,
) -> impl Iterator<Item = (&'static VideoEncoder, Probe)> {
    encoders.into_iter().filter_map(|encoder| {
        eprintln!("probing {}", encoder.element);
        let probe = probe::probe_isolated(encoder);
        match &probe.result {
            Ok(_) => Some((encoder, probe)),
            Err(reason) => {
                if reason != "not installed" {
                    println!("skip {}: {reason}", encoder.label());
                }
                None
            }
        }
    })
}

/// The containers a test records into, by file suffix.
pub fn containers() -> [(&'static str, Muxer); 2] {
    [("mp4", Muxer::Mp4), ("mkv", Muxer::Matroska { writing_app: "Castrel_smoke".into() })]
}

/// The app's recording line (and its file) for a test `source`, with `encoder` as its test found it.
pub fn test_launch(
    source: String,
    window: bool,
    encoder: &VideoEncoder,
    probe: &Probe,
    muxer: Muxer,
    location: &str,
) -> Launch {
    Recording {
        source,
        crop: None,
        window,
        camera: false,
        halo: false,
        feed: false,
        fps: FRAMES.default,
        encoder: encoder.parts(&probe::properties(probe, OPENH264_QUALITY.default, FRAMES.default)),
        audio_devices: Vec::new(),
        audio_encoder: None,
        separated_tracks: false,
        muxer,
        location: location.to_owned(),
    }
    .launch()
}
