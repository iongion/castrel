//! Finds the video encoders that really work here: the element must exist and finish a
//! short test encode with the settings Castrel records with. H.264 encoders that pass also get a
//! test encode with the broadcast settings (constant bitrate, keyframe grid). Runs in a worker
//! thread.

use std::time::Duration;

use castrel_core::controls::{FRAMES, OPENH264_QUALITY};
use castrel_core::encoders::{self, Property, VideoCodec, VideoEncoder};
use gst::prelude::*;

/// What the test found for one encoder.
#[derive(Clone, Debug)]
pub struct Probe {
    pub encoder: &'static VideoEncoder,
    /// The property names the installed element has, or why it is not usable.
    pub result: Result<Vec<&'static str>, String>,
    /// Whether it also encodes with the broadcast settings, or why not.
    pub stream: Result<(), String>,
}

/// The broadcast settings the test uses: kbit/s and frames between keyframes.
const STREAM_TEST: (u32, u32) = (2000, 50);

impl Probe {
    pub fn usable(&self) -> bool {
        self.result.is_ok()
    }

    /// Usable for a broadcast.
    pub fn streams(&self) -> bool {
        self.result.is_ok() && self.stream.is_ok()
    }
}

/// Every property name Castrel may set on `encoder`, for recording or broadcasting.
fn wanted_names(encoder: &VideoEncoder) -> Vec<&'static str> {
    let mut names: Vec<&'static str> =
        encoder.properties(OPENH264_QUALITY.default, FRAMES.default).into_iter().map(|(name, _)| name).collect();
    for (name, _) in encoder.streaming_properties(STREAM_TEST.0, STREAM_TEST.1) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The encoder's properties for `quality` and `fps`, keeping only the names the element has.
pub fn properties(probe: &Probe, quality: i32, fps: i32) -> Vec<Property> {
    let Ok(names) = &probe.result else { return Vec::new() };
    probe.encoder.properties(quality, fps).into_iter().filter(|(name, _)| names.contains(name)).collect()
}

/// The encoder's broadcast properties for `kbps` and a keyframe every `gop` frames, keeping only
/// the names the element has.
pub fn streaming_properties(probe: &Probe, kbps: u32, gop: u32) -> Vec<Property> {
    let Ok(names) = &probe.result else { return Vec::new() };
    probe.encoder.streaming_properties(kbps, gop).into_iter().filter(|(name, _)| names.contains(name)).collect()
}

fn known_properties(encoder: &VideoEncoder) -> Result<Vec<&'static str>, String> {
    let element = gst::ElementFactory::make(encoder.element).build().map_err(|_| "not installed".to_owned())?;
    Ok(wanted_names(encoder).into_iter().filter(|name| element.find_property(name).is_some()).collect())
}

/// Encode a few test frames through `parts`; Ok when the stream reaches its end.
fn test_encode(parts: &[String]) -> Result<(), String> {
    let line = format!(
        "videotestsrc num-buffers=10 ! video/x-raw, width=640, height=360, framerate=25/1 ! {} ! fakesink",
        parts.join(" ! ")
    );
    let pipeline = gst::parse::launch(&line).map_err(|err| err.to_string())?;
    let bus = pipeline.bus().ok_or("no bus")?;
    pipeline.set_state(gst::State::Playing).map_err(|_| "cannot start".to_owned())?;
    let message = bus.timed_pop_filtered(
        gst::ClockTime::from_mseconds(Duration::from_secs(5).as_millis() as u64),
        &[gst::MessageType::Eos, gst::MessageType::Error],
    );
    let _ = pipeline.set_state(gst::State::Null);
    match message.as_ref().map(|message| message.view()) {
        Some(gst::MessageView::Eos(_)) => Ok(()),
        Some(gst::MessageView::Error(err)) => Err(err.error().to_string()),
        _ => Err("no result within 5 s".to_owned()),
    }
}

pub fn probe_one(encoder: &'static VideoEncoder) -> Probe {
    let untested = || Err("not tested".to_owned());
    let result = known_properties(encoder).and_then(|names| {
        let probe = Probe { encoder, result: Ok(names.clone()), stream: untested() };
        let props = properties(&probe, OPENH264_QUALITY.default, FRAMES.default);
        test_encode(&encoder.parts(&props)).map(|()| names)
    });
    let stream = match &result {
        Ok(names) if encoder.codec == VideoCodec::H264 => {
            let probe = Probe { encoder, result: Ok(names.clone()), stream: untested() };
            let props = streaming_properties(&probe, STREAM_TEST.0, STREAM_TEST.1);
            test_encode(&encoder.parts(&props))
        }
        _ => untested(),
    };
    Probe { encoder, result, stream }
}

const CHILD_FLAG: &str = "--probe-encoder";

/// In a child started by [`probe_isolated`]: test the encoder named on the command line, print the
/// result and exit. Call first thing in `main`; returns normally when not a probe child.
pub fn run_child_if_asked() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some(CHILD_FLAG) {
        return;
    }
    // A driver that crashes here is expected: no core dump for it at every start.
    let _ = rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable);
    let code = match (gst::init(), args.get(2).and_then(|name| encoders::find(name))) {
        (Ok(()), Some(encoder)) => match probe_one(encoder) {
            Probe { result: Ok(names), stream, .. } => {
                println!("OK {}", names.join(","));
                match stream {
                    Ok(()) => println!("STREAM OK"),
                    Err(reason) => println!("STREAM ERR {}", reason.replace('\n', " ")),
                }
                0
            }
            Probe { result: Err(reason), .. } => {
                println!("ERR {}", reason.replace('\n', " "));
                1
            }
        },
        _ => {
            println!("ERR unknown encoder");
            1
        }
    };
    std::process::exit(code);
}

/// Test `encoder` in a child process, so a driver that crashes (seen with vulkanh264enc) takes
/// down only the child.
pub fn probe_isolated(encoder: &'static VideoEncoder) -> Probe {
    if gst::ElementFactory::find(encoder.element).is_none() {
        return Probe { encoder, result: Err("not installed".into()), stream: Err("not installed".into()) };
    }
    let mut stream = Err("not tested".to_owned());
    let result = (|| {
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        let mut child = std::process::Command::new(exe)
            .args([CHILD_FLAG, encoder.element])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|err| err.to_string())?;
        let started = std::time::Instant::now();
        loop {
            match child.try_wait().map_err(|err| err.to_string())? {
                Some(_) => break,
                None if started.elapsed() > Duration::from_secs(15) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("no result within 15 s".to_owned());
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let output = child.wait_with_output().map_err(|err| err.to_string())?;
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(line) = text.lines().find(|line| line.starts_with("STREAM ")) {
            stream = match line.strip_prefix("STREAM ERR") {
                Some(reason) => Err(reason.trim().to_owned()),
                None => Ok(()),
            };
        }
        let line = text.lines().find(|line| line.starts_with("OK") || line.starts_with("ERR"));
        match line {
            Some(line) if line.starts_with("OK") => {
                let names: Vec<&'static str> = wanted_names(encoder)
                    .into_iter()
                    .filter(|name| line[2..].trim().split(',').any(|known| known == *name))
                    .collect();
                Ok(names)
            }
            Some(line) => Err(line[3..].trim().to_owned()),
            None => Err(format!("the test crashed ({})", output.status)),
        }
    })();
    Probe { encoder, result, stream }
}

/// Test every candidate encoder of every codec, best first, each in its own process.
pub fn probe_all() -> Vec<Probe> {
    encoders::VIDEO_ENCODERS.iter().map(probe_isolated).collect()
}

/// The encoders that broadcast (H.264, both test encodes passed), best first.
pub fn streaming(probes: &[Probe]) -> Vec<&Probe> {
    probes.iter().filter(|probe| probe.encoder.codec == VideoCodec::H264 && probe.streams()).collect()
}

/// The usable encoders of `codec`, best first.
pub fn usable(probes: &[Probe], codec: VideoCodec) -> Vec<&Probe> {
    probes.iter().filter(|probe| probe.encoder.codec == codec && probe.usable()).collect()
}
