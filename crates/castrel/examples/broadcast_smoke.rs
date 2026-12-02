//! A short broadcast through the app's own line builder and broadcast session (`broadcast::Session`): the
//! link judged once a second, reconnects with backoff, dynamic bitrate; the live view printed each second.
//!
//! `cargo run --example broadcast_smoke -- <seconds> <url> [options]`
//!
//! - `--test`: `videotestsrc` (default); `--monitor <connector>`: that monitor from mutter
//!   (`RecordMonitor`, no dialog), the app's Area stream.
//! - `--key <stream key>` (RTMP), `--passphrase <p>`, `--streamid <id>`, `--mode caller|listener`,
//!   `--latency <ms>` (SRT).
//! - `--encoder <element>` (default x264enc), `--kbps <n>` (default 2500), `--fps <n>` (30),
//!   `--audio <object.serial>` (repeatable; none gives the silent track).
//! - `--dynamic`: dynamic bitrate as the app runs it, the target printed each second.
//! - `--record <file.mp4>`: Record While Broadcasting as the app does it: the test picture is
//!   recorded and its frames handed to the broadcast (`feed.rs`); a lost link is redialled while the
//!   recording goes on.
//! - `--halo`: the pointer halo (yellow) drawn at a fixed point, the middle of the 1280×720 test picture.
//!
//! Exits 1 when the link was not up at the end, the session gave up, or the recording failed:
//! `make test-integration` relies on it.

mod common;

use std::cell::Cell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use castrel::broadcast::{HaloHook, Plan, Session, Show};
use castrel::broadcaster::Secrets;
use castrel::cursor::{PointerReader, draw_halo, halo_element};
use castrel::feed::Feed;
use castrel::mutter::MutterCast;
use castrel::pages::broadcast::{LiveState, LiveView};
use castrel::probe;
use castrel::recorder::Recorder;
use castrel_core::broadcast::{self, Broadcast, Destination, Keyed, Protocol, SrtMode};
use castrel_core::encoders;
use gtk::glib;

/// Where the fixed halo sits: the middle of the 1280×720 test picture.
const HALO_AT: (i32, i32) = (640, 360);

/// The halo drawn at [`HALO_AT`] in GNOME yellow on each run, as the app's hook does at the pointer.
fn fixed_halo() -> HaloHook {
    Rc::new(|pipeline: &gst::Element| {
        let (x, y) = HALO_AT;
        let drawn = halo_element(pipeline)
            .ok_or_else(|| anyhow::anyhow!("the line has no halo element"))
            .and_then(|halo| draw_halo(&halo, PointerReader::fixed(x, y), 1.0, castrel_core::halo::FIXED_RGB[0]));
        if let Err(err) = drawn {
            eprintln!("halo: {err:#}");
        }
    })
}

/// What the verdict needs from the session.
#[derive(Default)]
struct Seen {
    live: Cell<bool>,
    failed: Cell<bool>,
}

/// The session's view, printed.
#[derive(Clone, Default)]
struct Printer(Rc<Seen>);

impl Show for Printer {
    fn live(&self, server: &str, view: &LiveView) {
        self.0.live.set(view.state == LiveState::Live);
        let kbps = view.bitrate_kbps.map_or("—".to_owned(), |kbps| kbps.to_string());
        let lowered = view.lowered_kbps.map(|kbps| format!(", lowered to {kbps}")).unwrap_or_default();
        let recording = view.recording.as_ref().map(|text| format!(", recording {text}")).unwrap_or_default();
        println!(
            "{}: {:?} to {server}, {kbps} kbit/s{lowered}, frames {}, dropped {}{recording} {}",
            view.time, view.state, view.frames, view.dropped, view.hint
        );
    }

    fn stopping(&self) {
        println!("stopping");
    }

    fn note(&self, text: &str) {
        println!("{text}");
    }

    fn failure(&self, heading: &str, body: &str) {
        self.0.failed.set(true);
        eprintln!("{heading}: {body}");
    }
}

struct Options {
    seconds: u64,
    url: String,
    monitor: Option<String>,
    secrets: Secrets,
    mode: SrtMode,
    latency: u32,
    encoder: String,
    kbps: u32,
    fps: i32,
    audio: Vec<String>,
    dynamic: bool,
    record: Option<String>,
    halo: bool,
}

fn options() -> Option<Options> {
    let mut args = std::env::args().skip(1);
    let seconds = args.next()?.parse().ok()?;
    let url = args.next()?;
    let mut o = Options {
        seconds,
        url,
        monitor: None,
        secrets: Secrets::default(),
        mode: SrtMode::Caller,
        latency: 200,
        encoder: "x264enc".into(),
        kbps: 2500,
        fps: 30,
        audio: Vec::new(),
        dynamic: false,
        record: None,
        halo: false,
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_default();
        match flag.as_str() {
            "--test" => o.monitor = None,
            "--monitor" => o.monitor = Some(value()),
            "--key" => o.secrets.stream_key = value(),
            "--passphrase" => o.secrets.passphrase = value(),
            "--streamid" => o.secrets.stream_id = value(),
            "--mode" => o.mode = SrtMode::from_key(&value()).unwrap_or(SrtMode::Caller),
            "--latency" => o.latency = value().parse().unwrap_or(200),
            "--encoder" => o.encoder = value(),
            "--kbps" => o.kbps = value().parse().unwrap_or(2500),
            "--fps" => o.fps = value().parse().unwrap_or(30),
            "--audio" => o.audio.push(value()),
            "--dynamic" => o.dynamic = true,
            "--record" => o.record = Some(value()),
            "--halo" => o.halo = true,
            other => {
                eprintln!("unknown option {other}");
                return None;
            }
        }
    }
    Some(o)
}

fn main() -> ExitCode {
    probe::run_child_if_asked();
    if let Err(err) = gst::init() {
        eprintln!("GStreamer failed to start: {err}");
        return ExitCode::FAILURE;
    }
    let Some(o) = options() else {
        eprintln!("usage: broadcast_smoke <seconds> <url> [--test | --monitor <connector>] [--key K] ...");
        return ExitCode::FAILURE;
    };
    let Some(encoder) = encoders::find(&o.encoder) else {
        eprintln!("unknown encoder {}", o.encoder);
        return ExitCode::FAILURE;
    };
    let tested = probe::probe_isolated(encoder);
    if let Err(reason) = tested.result.clone().map(|_| ()).and(tested.stream.clone()) {
        eprintln!("{} cannot broadcast here: {reason}", encoder.element);
        return ExitCode::FAILURE;
    }
    let protocol = if o.url.starts_with("srt://") { Protocol::Srt } else { Protocol::Rtmp };
    if !broadcast::url_is_valid(protocol, &o.url) {
        eprintln!("not a {} URL: {}", protocol.name(), o.url);
        return ExitCode::FAILURE;
    }
    let destination = match protocol {
        Protocol::Rtmp => Destination::Rtmp { url: o.url.clone(), has_key: !o.secrets.stream_key.is_empty() },
        Protocol::Srt => Destination::Srt { url: o.url.clone(), mode: o.mode, latency_ms: o.latency },
    };
    let Some(audio_encoder) = castrel_core::formats::AAC.encoder(|name| gst::ElementFactory::find(name).is_some())
    else {
        eprintln!("no AAC encoder");
        return ExitCode::FAILURE;
    };
    let main_loop = glib::MainLoop::new(None, false);
    let quit = main_loop.clone();
    let passed = Rc::new(Cell::new(false));
    let verdict = passed.clone();
    glib::MainContext::default().spawn_local(async move {
        let mut cast = None;
        let source = match &o.monitor {
            Some(connector) => match MutterCast::record_monitor(connector, false).await {
                Ok(c) => {
                    println!("monitor {connector}: node {} size {:?}", c.node, c.size);
                    let source = castrel_core::pipeline::pipewire_node_source(c.node);
                    cast = Some(c);
                    broadcast::live_source(&source, o.fps)
                }
                Err(err) => {
                    eprintln!("mutter: {err}");
                    quit.quit();
                    return;
                }
            },
            None => "videotestsrc is-live=true pattern=ball ! video/x-raw, width=1280, height=720".to_owned(),
        };
        // Record While Broadcasting: the recording captures, the broadcast takes its frames.
        let feed = o.record.as_ref().map(|_| Feed::default());
        let mut recorder = None;
        let source = match (&o.record, &feed) {
            (Some(file), Some(feed)) => {
                let record = castrel_core::pipeline::Recording {
                    source,
                    crop: None,
                    window: false,
                    camera: false,
                    halo: false,
                    feed: true,
                    fps: o.fps,
                    encoder: encoder.parts(&probe::properties(&tested, 23, o.fps)),
                    audio_devices: Vec::new(),
                    audio_encoder: None,
                    separated_tracks: false,
                    muxer: castrel_core::pipeline::Muxer::Mp4,
                    location: file.clone(),
                };
                let started = Recorder::start(&record.launch(), None, None, |err| eprintln!("recording error: {err}"));
                match started.and_then(|r| feed.attach_recording(&r.pipeline()).map(|()| r)) {
                    Ok(r) => recorder = Some(r),
                    Err(err) => {
                        eprintln!("recording: {err:#}");
                        quit.quit();
                        return;
                    }
                }
                println!("recording to {file}");
                broadcast::feed_source()
            }
            _ => source,
        };
        let gop = (o.fps * 2) as u32;
        let halo = o.halo && feed.is_none();
        let launch = Broadcast {
            source,
            crop: None,
            window: false,
            camera: false,
            halo,
            fps: o.fps,
            size: None,
            encoder,
            encoder_properties: probe::streaming_properties(&tested, o.kbps, gop),
            video_kbps: o.kbps,
            audio_devices: o.audio.clone(),
            audio_encoder: audio_encoder.to_owned(),
            audio_kbps: 128,
            destination,
        }
        .launch();
        println!("{}", o.secrets.mask(&launch.describe()));
        let plan = Plan {
            launch,
            server: o.secrets.mask(&o.url),
            secrets: o.secrets.clone(),
            area: None,
            listener: protocol == Protocol::Srt && o.mode == SrtMode::Listener,
            dynamic_bitrate: o.dynamic.then_some(o.kbps),
            feed: feed.clone(),
            recording: recorder.clone(),
            halo: halo.then(fixed_halo),
            camera: None,
        };
        // The app's own session: link judging, reconnects with backoff, dynamic bitrate.
        let seen = Printer::default();
        let (done, ended) = async_channel::bounded(1);
        let session = Session::start(plan, seen.clone(), move || {
            let _ = done.try_send(());
        });
        // The session stays held until it ends, as the app holds it: dropped while stopping, its run would be too.
        let stopper = session.clone();
        glib::timeout_add_local_once(Duration::from_secs(o.seconds), move || stopper.stop());
        let _ = ended.recv().await;
        drop(session);
        let mut saved = true;
        if let Some(recorder) = recorder {
            let frames = recorder.clone();
            let error = common::stopped(|done| recorder.stop(done)).await;
            println!(
                "recording stopped: {:?}, {} source frames, {} handed to the broadcast",
                error,
                frames.source_frames(),
                feed.as_ref().map_or(0, Feed::handed)
            );
            saved = error.is_none();
        }
        let live = seen.0.live.get() && !seen.0.failed.get() && saved;
        println!("verdict: {}", if live { "the link came up and held" } else { "FAILED" });
        verdict.set(live);
        if let Some(cast) = cast {
            cast.close().await;
        }
        // Let the teardown thread finish.
        glib::timeout_future(Duration::from_millis(500)).await;
        quit.quit();
    });
    main_loop.run();
    if passed.get() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
