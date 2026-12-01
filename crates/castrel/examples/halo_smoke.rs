//! The halo's pointer source alone (`cursor::CursorTracker`): a metadata-mode side stream of one
//! monitor, read for `seconds`. Prints each second's buffers (cursor-only ones apart) and the
//! position, then gnome-shell's CPU time per second with and without the side stream, so the cost
//! of the extra stream shows before the halo goes into recordings. With `<mp4>`, it also records
//! that monitor for the same time with the halo drawn, as the app does.
//!
//! `cargo run --example halo_smoke -- <connector> <seconds> [<fps> [<mp4>]]`

mod common;

use std::time::Duration;

use castrel::cursor::{CursorTracker, draw_halo};
use castrel::mutter::MutterCast;
use castrel::recorder::Recorder;
use gst::prelude::*;
use gtk::glib;

/// gnome-shell's user + system CPU time, in clock ticks.
fn shell_ticks() -> Option<u64> {
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
        if comm.trim() != "gnome-shell" {
            continue;
        }
        let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        return Some(fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?);
    }
    None
}

fn main() {
    let Some(mut args) = common::start() else { return };
    let (Some(connector), Some(seconds)) = (args.next(), common::next_as::<u64>(&mut args)) else {
        eprintln!("usage: halo_smoke <connector> <seconds> [<fps> [<mp4>]]");
        return;
    };
    let fps = common::next_as(&mut args).unwrap_or(30);
    let mp4 = args.next();
    common::run_local(async move {
        let before = shell_ticks();
        glib::timeout_future(Duration::from_secs(seconds)).await;
        let idle = shell_ticks().zip(before).map(|(after, before)| after - before);
        let tracker = match CursorTracker::start(&connector, fps).await {
            Ok(tracker) => tracker,
            Err(err) => {
                eprintln!("mutter: {err}");
                return;
            }
        };
        let reader = tracker.reader();
        let recording = match &mp4 {
            Some(mp4) => record_with_halo(&connector, mp4, tracker.reader()).await,
            None => None,
        };
        let before = shell_ticks();
        let mut last = (0, 0);
        for second in 1..=seconds {
            glib::timeout_future(Duration::from_secs(1)).await;
            let (buffers, cursor_only) = tracker.counts();
            println!(
                "{second:>3} s: {} buffers ({} cursor-only), pointer {:?}",
                buffers - last.0,
                cursor_only - last.1,
                reader.position()
            );
            last = (buffers, cursor_only);
        }
        let streaming = shell_ticks().zip(before).map(|(after, before)| after - before);
        if let Some((recorder, cast)) = recording {
            println!("recording stopped: {:?}", common::stopped(|done| recorder.stop(done)).await);
            cast.close().await;
        }
        tracker.stop().await;
        println!("gnome-shell CPU ticks over {seconds} s: without the side stream {idle:?}, with it {streaming:?}");
    });
}

/// The monitor recorded as the app records Area and Screen (embedded pointer), with the halo.
async fn record_with_halo(
    connector: &str,
    mp4: &str,
    reader: castrel::cursor::PointerReader,
) -> Option<(Recorder, MutterCast)> {
    let cast = MutterCast::record_monitor(connector, false).await.map_err(|err| eprintln!("mutter: {err}")).ok()?;
    let line = format!(
        "{} ! videoconvert ! overlaycomposition name={} ! videorate ! video/x-raw,framerate=30/1 ! videoconvert \
         ! x264enc tune=zerolatency speed-preset=ultrafast ! h264parse ! mp4mux ! filesink location=\"{mp4}\"",
        castrel_core::pipeline::pipewire_node_source(cast.node),
        castrel_core::pipeline::HALO
    );
    let Some(recorder) = common::start_recorder(&line) else {
        cast.close().await;
        return None;
    };
    let halo = recorder.pipeline().downcast_ref::<gst::Bin>().and_then(|bin| bin.by_name(castrel_core::pipeline::HALO));
    match halo.map(|halo| draw_halo(&halo, reader, 2.0, castrel_core::halo::FIXED_RGB[0])) {
        Some(Ok(())) => println!("recording {mp4} with the halo"),
        other => eprintln!("halo: {other:?}"),
    }
    Some((recorder, cast))
}
