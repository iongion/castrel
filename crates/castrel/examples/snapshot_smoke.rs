//! Screenshots through the app's own line and grab: the monitor `connector` from mutter
//! (`RecordMonitor`, no dialog), taken whole (Screen) and cut to a 640x360 area at 100,100 in stream
//! pixels (Area), into `<dir>/snapshot-screen.png` and `<dir>/snapshot-area.png`. The Screen picture
//! has the monitor's shape at its scale (mutter's size is in logical pixels); the Area one is 640x360.
//!
//! `cargo run --example snapshot_smoke -- <connector> <dir>`; exits 1 when a picture is missing or
//! has the wrong size.

mod common;

use std::cell::Cell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use castrel::mutter::MutterCast;
use castrel::recorder::grab;
use castrel_core::area::Rect;
use castrel_core::pipeline::{Crop, Snapshot, pipewire_node_source};
use gtk::gdk_pixbuf::Pixbuf;

fn main() -> ExitCode {
    let Some(mut args) = common::start() else { return ExitCode::FAILURE };
    let (Some(connector), Some(dir)) = (args.next(), args.next()) else {
        eprintln!("usage: snapshot_smoke <connector> <dir>");
        return ExitCode::FAILURE;
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        eprintln!("{dir}: {err}");
        return ExitCode::FAILURE;
    }
    let passed = Rc::new(Cell::new(false));
    let verdict = passed.clone();
    common::run_local(async move {
        let cast = match MutterCast::record_monitor(&connector, false).await {
            Ok(cast) => cast,
            Err(err) => {
                eprintln!("mutter: {err}");
                return;
            }
        };
        let Some((width, height)) = cast.size else {
            eprintln!("mutter gave no stream size");
            cast.close().await;
            return;
        };
        println!("monitor {connector}: node {}, {width}x{height}", cast.node);
        let area = Rect::new(100, 100, 640, 360);
        // The area is re-fitted to the stream's own size once it is known (`grab`).
        let shots = [("screen", None), ("area", Some(Crop::of_area(area, width, height)))];
        let fits = |name: &str, (w, h): (i32, i32)| match name {
            "screen" => w >= width && w * height == h * width,
            _ => (w, h) == (area.width, area.height),
        };
        let mut ok = true;
        for (name, crop) in shots {
            let file = format!("{dir}/snapshot-{name}.png");
            let launch =
                Snapshot { source: pipewire_node_source(cast.node), crop, window: false, location: file.clone() }
                    .launch();
            println!("{}", launch.line);
            let fit = (name == "area").then_some(area);
            let size = match grab(&launch, fit, Duration::from_secs(5)).await {
                Ok(()) => Pixbuf::from_file(&file).map(|picture| (picture.width(), picture.height())),
                Err(err) => {
                    println!("FAIL {name}: {err:#}");
                    ok = false;
                    continue;
                }
            };
            match size {
                Ok(size) if fits(name, size) => println!("ok   {name}: {file} {}x{}", size.0, size.1),
                Ok(size) => {
                    println!("FAIL {name}: {}x{} does not fit", size.0, size.1);
                    ok = false;
                }
                Err(err) => {
                    println!("FAIL {name}: {file}: {err}");
                    ok = false;
                }
            }
        }
        cast.close().await;
        verdict.set(ok);
    });
    if passed.get() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
