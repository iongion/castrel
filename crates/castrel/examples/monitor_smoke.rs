//! A few seconds of one monitor straight from mutter (`RecordMonitor`, no dialog), recorded by the
//! app's `Recorder` with a given line tail: the Area source's stream.
//!
//! `cargo run --example monitor_smoke -- <connector> <seconds> "<line after pipewiresrc>"`

mod common;

use castrel::mutter::MutterCast;

fn main() {
    let Some(mut args) = common::start() else { return };
    let (Some(connector), Some(seconds), Some(tail)) = (args.next(), common::next_as::<u64>(&mut args), args.next())
    else {
        eprintln!("usage: monitor_smoke <connector> <seconds> \"<line after pipewiresrc>\"");
        return;
    };
    common::run_local(async move {
        let cast = match MutterCast::record_monitor(&connector, false).await {
            Ok(cast) => cast,
            Err(err) => {
                eprintln!("mutter: {err}");
                return;
            }
        };
        println!("monitor {connector}: node {} size {:?}", cast.node, cast.size);
        let line = format!("{} ! {tail}", castrel_core::pipeline::pipewire_node_source(cast.node));
        common::record_for(&line, seconds).await;
        cast.close().await;
    });
}
