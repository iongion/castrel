//! Print every camera GStreamer reports, without opening any: `cargo run --example list_cameras`.

fn main() -> anyhow::Result<()> {
    gst::init()?;
    let cameras = castrel::camera::list_cameras();
    println!("{} camera source(s)", cameras.len());
    for camera in &cameras {
        println!("  {}", camera.label());
    }
    Ok(())
}
