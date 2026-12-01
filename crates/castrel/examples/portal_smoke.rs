//! A few seconds of a monitor through the ScreenCast portal, recorded by the app's `Recorder` with
//! a given line tail, so the log shows where frames go (first source frame, frames at the source,
//! buffers written). Restores the saved monitor (`portalRestoreTokenMonitor`, no dialog when the
//! token is valid) and saves the new token.
//!
//! `cargo run --example portal_smoke -- <seconds> "<line after pipewiresrc>" [<wait before launch, ms> [<extra pipewiresrc properties>]]`
//! (the app waits the Extra Delay there).

mod common;

use std::time::Duration;

use castrel::portal::{self, Source};
use castrel::settings::{self, MAIN};
use gtk::glib;

const TOKEN: &str = "portalRestoreTokenMonitor";

fn main() {
    let Some(mut args) = common::start() else { return };
    let seconds: u64 = common::next_as(&mut args).unwrap_or(4);
    let Some(tail) = args.next() else {
        eprintln!("usage: portal_smoke <seconds> \"<line after pipewiresrc>\" [<wait ms>]");
        return;
    };
    let wait: u64 = common::next_as(&mut args).unwrap_or(0);
    let extra = args.next().unwrap_or_default();
    common::run_local(async move {
        settings::load();
        let cast = match portal::start_cast(Source::Monitor, false, settings::string(MAIN, TOKEN)).await {
            Ok(cast) => cast,
            Err(err) => {
                eprintln!("portal: {err:?}");
                return;
            }
        };
        if let Some(token) = &cast.restore_token {
            settings::set_string(MAIN, TOKEN, token);
            settings::save();
        }
        println!("stream node {} at {:?}, size {:?}", cast.node, cast.position, cast.size);
        glib::timeout_future(Duration::from_millis(wait)).await;
        let source = castrel_core::pipeline::pipewire_source(cast.raw_fd(), cast.node);
        common::record_for(&format!("{source} {extra} ! {tail}"), seconds).await;
        cast.close().await;
    });
}
