//! Composite the latest camera frame into a recording or RTMP broadcast.
//! See docs/guidelines.md for the source and output options.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use castrel::broadcaster::{Broadcaster, Secrets};
use castrel::camera_tile::CameraTile;
use castrel::feed::Feed;
use castrel::matte::{Background, read_image};
use castrel::mutter::MutterCast;
use castrel::probe;
use castrel::recorder::Recorder;
use castrel::xwayland::monitors_of;
use castrel_core::area::Rect;
use castrel_core::broadcast::{self, Broadcast, Destination, Protocol};
use castrel_core::camera_layout::{Edge, MAX_SIZE, MIN_SIZE, Placement};
use castrel_core::camera_style::{FrameStyle, Shape};
use castrel_core::encoders;
use castrel_core::pipeline::{self, Crop, Muxer, Recording};
use gst::prelude::*;
use gtk::gdk::prelude::MonitorExt;
use gtk::{gio, glib};

const FPS: i32 = 30;
const USAGE: &str = "camera_overlay_smoke <seconds> <test W H | screen CONNECTOR | area CONNECTOR X Y W H | window> \
    [--record FILE] [--broadcast RTMP_URL] [--camera GST_LINE | --no-camera] [--placement EDGE ALONG SIZE] \
    [--shape SHAPE] [--frame-effects] [--background blur|cutout|#RRGGBB|FILE] [--audio SERIAL] [--encoder ELEMENT]";

enum Source {
    Test(i32, i32),
    Monitor(String, Option<Rect>),
    Window,
}

struct Options {
    duration: Duration,
    source: Source,
    record: Option<String>,
    broadcast: Option<String>,
    camera: Option<String>,
    placement: Placement,
    style: FrameStyle,
    background: Option<String>,
    audio: Vec<String>,
    encoder: String,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let seconds = common::next_as(&mut args).filter(|n| *n > 0).context(USAGE)?;
        let source = match args.next().as_deref() {
            Some("test") => {
                let width = common::next_as(&mut args).context(USAGE)?;
                let height = common::next_as(&mut args).context(USAGE)?;
                Source::Test(width, height)
            }
            Some("screen") => Source::Monitor(args.next().context(USAGE)?, None),
            Some("area") => {
                let connector = args.next().context(USAGE)?;
                let x = common::next_as(&mut args).context(USAGE)?;
                let y = common::next_as(&mut args).context(USAGE)?;
                let width = common::next_as(&mut args).context(USAGE)?;
                let height = common::next_as(&mut args).context(USAGE)?;
                ensure!(x >= 0 && y >= 0, "Area origin must be nonnegative");
                Source::Monitor(connector, Some(Rect::new(x, y, width, height)))
            }
            Some("window") => Source::Window,
            _ => bail!("{USAGE}"),
        };
        let mut options = Self {
            duration: Duration::from_secs(seconds),
            source,
            record: None,
            broadcast: None,
            camera: Some("videotestsrc is-live=true pattern=green ! video/x-raw,width=640,height=360".into()),
            placement: Placement::default(),
            style: FrameStyle::default(),
            background: None,
            audio: Vec::new(),
            encoder: "x264enc".into(),
        };
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--record" => options.record = Some(args.next().context(USAGE)?),
                "--broadcast" => {
                    let url = args.next().context(USAGE)?;
                    ensure!(broadcast::url_is_valid(Protocol::Rtmp, &url), "Expected an RTMP URL");
                    options.broadcast = Some(url);
                }
                "--camera" => options.camera = Some(args.next().context(USAGE)?),
                "--no-camera" => options.camera = None,
                "--shape" => {
                    options.style.shape = args
                        .next()
                        .as_deref()
                        .and_then(Shape::from_key)
                        .context("Expected rectangle, rounded, circle or ellipse")?;
                }
                "--frame-effects" => {
                    options.style.border = Some([255; 3]);
                    options.style.shadow = true;
                    options.style.ring = Some([230, 30, 60]);
                }
                "--background" => options.background = Some(args.next().context(USAGE)?),
                "--placement" => {
                    let edge = args
                        .next()
                        .as_deref()
                        .and_then(Edge::from_key)
                        .context("Expected top, right, bottom or left")?;
                    let along = common::next_as(&mut args)
                        .filter(|along| (0..=100).contains(along))
                        .context("Expected an edge position from 0 to 100")?;
                    let size = common::next_as(&mut args)
                        .filter(|size| (MIN_SIZE..=MAX_SIZE).contains(size))
                        .context("Expected a tile size from 10 to 50")?;
                    options.placement = Placement { size, ..options.placement.at(edge, along) };
                }
                "--audio" => options.audio.push(common::next_as::<u64>(&mut args).context(USAGE)?.to_string()),
                "--encoder" => options.encoder = args.next().context(USAGE)?,
                _ => bail!("{USAGE}"),
            }
        }
        ensure!(options.record.is_some() || options.broadcast.is_some(), "{USAGE}");
        Ok(options)
    }
}

struct Camera {
    pipeline: gst::Pipeline,
    tile: CameraTile,
    _watch: gst::bus::BusWatchGuard,
}

impl Camera {
    fn start(source: &str, style: FrameStyle, background: Background) -> Result<Self> {
        let source = gst::parse::bin_from_description(&format!("{source} ! identity"), true)?;
        let tile = CameraTile::default();
        tile.set_style(style);
        tile.set_background(background);
        let sink = tile.sink()?;
        let pipeline = gst::Pipeline::new();
        pipeline.add_many([&source, &sink])?;
        source.link(&sink)?;

        let stopped = tile.clone();
        let watch = pipeline.bus().context("Camera line has no bus")?.add_watch(move |_, message| {
            match message.view() {
                gst::MessageView::Error(err) => eprintln!("Camera stopped: {}", err.error()),
                gst::MessageView::Eos(_) => eprintln!("Camera ended"),
                _ => return glib::ControlFlow::Continue,
            }
            stopped.end();
            glib::ControlFlow::Break
        })?;
        let camera = Self { pipeline, tile, _watch: watch };
        camera.pipeline.set_state(gst::State::Playing).context("Camera cannot start")?;
        Ok(camera)
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.tile.stop(&self.pipeline);
    }
}

fn monitor_size(connector: &str) -> Result<(i32, i32)> {
    gtk::init()?;
    let display = gtk::gdk::Display::default().context("No display")?;
    let monitor = monitors_of(&display)
        .into_iter()
        .find(|monitor| monitor.connector().as_deref() == Some(connector))
        .context("Unknown monitor connector")?;
    let geometry = monitor.geometry();
    let pixels = |logical| (f64::from(logical) * monitor.scale()).round() as i32;
    Ok((pixels(geometry.width()), pixels(geometry.height())))
}

async fn capture(options: &Options) -> Result<()> {
    let background = match options.background.as_deref() {
        None => Background::Off,
        Some("blur") => Background::Blur,
        Some("cutout") => Background::Cutout,
        Some(color) if color.starts_with('#') && color.len() == 7 => {
            let [_, r, g, b] = u32::from_str_radix(&color[1..], 16)?.to_be_bytes();
            Background::Color([r, g, b])
        }
        Some(path) => Background::Image(Some(read_image(&gio::File::for_path(path)).await?)),
    };
    let (cast, area) = match &options.source {
        Source::Test(..) => (None, None),
        Source::Monitor(connector, area) => {
            let area = if let Some(area) = *area {
                let (width, height) = monitor_size(connector)?;
                ensure!(
                    (2..=width - area.x).contains(&area.width) && (2..=height - area.y).contains(&area.height),
                    "Area must fit inside the {width}×{height} stream"
                );
                Some((area, Crop::of_area(area, width, height)))
            } else {
                None
            };
            (Some(MutterCast::record_monitor(connector, true).await.map_err(|err| anyhow::anyhow!("{err}"))?), area)
        }
        Source::Window => (Some(MutterCast::record_focused(true).await.map_err(|err| anyhow::anyhow!("{err}"))?), None),
    };
    let capture = match (&options.source, &cast) {
        (Source::Test(width, height), _) => {
            format!(
                "videotestsrc name={} is-live=true pattern=blue ! video/x-raw,width={width},height={height},framerate={FPS}/1",
                pipeline::VIDEO_SOURCE
            )
        }
        (_, Some(cast)) => {
            println!("PipeWire node {}, size {:?}", cast.node, cast.size);
            pipeline::pipewire_node_source(cast.node)
        }
        _ => unreachable!("monitor and window sources have a screencast session"),
    };
    let result = run(options, capture, area, background).await;
    if let Some(cast) = cast {
        cast.close().await;
    }
    result
}

async fn run(options: &Options, source: String, region: Option<(Rect, Crop)>, background: Background) -> Result<()> {
    let (area, crop) = region.unzip();
    let window = matches!(options.source, Source::Window);
    let encoder = encoders::find(&options.encoder).context("Unknown video encoder")?;
    let tested = probe::probe_isolated(encoder);
    ensure!(tested.result.is_ok(), "{}: {:?}", encoder.element, tested.result);
    if options.broadcast.is_some() {
        ensure!(tested.stream.is_ok(), "{} cannot broadcast: {:?}", encoder.element, tested.stream);
    }
    let audio_encoder =
        castrel_core::formats::AAC.encoder(|name| gst::ElementFactory::find(name).is_some()).map(str::to_owned);
    let feed = (options.record.is_some() && options.broadcast.is_some()).then(Feed::default);
    let camera_start =
        options.camera.as_deref().map(|source| Camera::start(source, options.style, background)).transpose();
    if let Err(err) = &camera_start {
        eprintln!("Camera unavailable: {err:#}");
    }
    let camera =
        camera_start.as_ref().ok().and_then(Option::as_ref).map(|camera| camera.tile.overlay(options.placement));
    let source =
        if camera.is_none() && options.broadcast.is_some() { broadcast::live_source(&source, FPS) } else { source };
    let mut recorder = None;
    let mut broadcaster = None;
    let errors = Rc::new(RefCell::new(Vec::new()));
    let started: Result<()> = (|| {
        if let Some(file) = &options.record {
            let launch = Recording {
                source: source.clone(),
                crop,
                window,
                camera: camera.is_some(),
                halo: false,
                feed: feed.is_some(),
                fps: FPS,
                encoder: encoder.parts(&probe::properties(&tested, 23, FPS)),
                audio_devices: options.audio.clone(),
                audio_encoder: audio_encoder.clone(),
                separated_tracks: false,
                muxer: Muxer::Mp4,
                location: file.clone(),
            }
            .launch();
            ensure!(options.audio.is_empty() || audio_encoder.is_some(), "No AAC encoder");
            let reported = errors.clone();
            let run = recorder
                .insert(Recorder::start(&launch, area, camera.as_ref(), move |err| reported.borrow_mut().push(err))?);
            if let Some(feed) = &feed {
                feed.attach_recording(&run.pipeline())?;
            }
        }
        if let Some(url) = &options.broadcast {
            let broadcast_source = feed.as_ref().map_or_else(|| source.clone(), |_| broadcast::feed_source());
            let window = window && feed.is_none();
            let camera = camera.as_ref().filter(|_| feed.is_none());
            let launch = Broadcast {
                source: broadcast_source,
                crop,
                window,
                camera: camera.is_some(),
                halo: false,
                fps: FPS,
                size: None,
                encoder,
                encoder_properties: probe::streaming_properties(&tested, 6000, (FPS * 2) as u32),
                video_kbps: 6000,
                audio_devices: options.audio.clone(),
                audio_encoder: audio_encoder.context("No AAC encoder")?,
                audio_kbps: 128,
                destination: Destination::Rtmp { url: url.clone(), has_key: false },
            }
            .launch();
            let reported = errors.clone();
            broadcaster =
                Some(Broadcaster::start(&launch, &Secrets::default(), area, feed.as_ref(), camera, move |err| {
                    reported.borrow_mut().push(err)
                })?);
        }
        Ok(())
    })();
    if started.is_ok() {
        glib::timeout_future(options.duration).await;
    }
    let broadcast_frames = if let Some(run) = broadcaster {
        finish(|done| run.stop(done), &errors).await;
        println!("Broadcast frames: {}, dropped: {}", run.frames(), run.dropped());
        Some(run.frames())
    } else {
        None
    };
    let record_frames = if let Some(run) = recorder {
        finish(|done| run.stop(done), &errors).await;
        println!("Recording frames: {}, handed to broadcast: {}", run.source_frames(), feed.map_or(0, |f| f.handed()));
        Some(run.source_frames() > 0 && run.has_output())
    } else {
        None
    };
    started?;
    ensure!(errors.borrow().is_empty(), "Capture failed: {}", errors.borrow().join("; "));
    ensure!(broadcast_frames != Some(0), "Broadcast received no frames");
    ensure!(record_frames != Some(false), "No video written to the recording");
    camera_start?;
    Ok(())
}

async fn finish(stop: impl FnOnce(Box<dyn FnOnce(Option<String>)>), errors: &RefCell<Vec<String>>) {
    if let Some(error) = common::stopped(stop).await {
        errors.borrow_mut().push(error);
    }
}

fn main() -> Result<()> {
    probe::run_child_if_asked();
    let args = common::start().context("Could not start GStreamer")?;
    let options = Options::parse(args)?;
    glib::MainContext::default().block_on(capture(&options))
}
