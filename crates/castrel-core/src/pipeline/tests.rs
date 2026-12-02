use super::*;

const OPENH264: &str =
    "openh264enc qp-min=23 qp-max=23 usage-type=camera complexity=low multi-thread=0 slice-mode=auto ! h264parse";
const MKV: &str = "/home/u/Videos/Castrel-2026-12-01_10-00-00.mkv";

/// The end of a line without sound: frame rate, encoder, muxer and file.
fn silent_end() -> String {
    format!(
        "! video/x-raw, framerate=25/1 ! {OPENH264} ! matroskamux name=mux writing-app=Castrel_0.1.0 \
         ! filesink name=file"
    )
}

fn two_devices() -> Recording {
    Recording { audio_devices: vec!["58".to_owned(), "61".to_owned()], ..recording() }
}

fn recording() -> Recording {
    Recording {
        source: pipewire_source(42, 97),
        crop: None,
        window: false,
        camera: false,
        halo: false,
        feed: false,
        fps: 25,
        encoder: vec![OPENH264.to_owned()],
        audio_devices: Vec::new(),
        audio_encoder: Some("opusenc".to_owned()),
        separated_tracks: false,
        muxer: Muxer::Matroska { writing_app: "Castrel_0.1.0".to_owned() },
        location: MKV.to_owned(),
    }
}

#[test]
fn a_feed_takes_the_frames_after_the_halo_and_before_the_crop() {
    let mut r = recording();
    r.halo = true;
    r.feed = true;
    r.crop = Some(Crop { top: 10, right: 20, bottom: 30, left: 40 });
    let line = r.launch_line();
    assert!(line.contains("overlaycomposition name=halo ! tee name=feed ! videorate !"), "{line}");
    assert!(line.ends_with(&format!(" feed. ! {FEED_BRANCH}")), "{line}");
    assert_eq!(line.matches("appsink").count(), 1);
    r.feed = false;
    assert!(!r.launch_line().contains("tee name=feed"));
}

#[test]
fn the_halo_is_drawn_before_any_crop() {
    let area = Recording {
        halo: true,
        crop: Some(Crop { top: 2, right: 4, bottom: 6, left: 8 }),
        audio_encoder: None,
        ..recording()
    };
    let line = area.launch_line();
    let halo = line.find(&format!("overlaycomposition name={HALO}")).unwrap_or(usize::MAX);
    assert!(halo > line.find("videoconvert").unwrap_or(0));
    assert!(halo < line.find("videocrop").unwrap_or(0));
    let window = Recording { halo: true, window: true, ..recording() };
    assert!(!window.launch_line().contains("overlaycomposition"), "no halo on window recordings");
}

#[test]
fn camera_is_paced_before_the_halo_feed_and_area_crop() {
    let launch = Recording {
        camera: true,
        halo: true,
        feed: true,
        crop: Some(Crop { top: 40, ..Crop::default() }),
        ..recording()
    }
    .launch_line();
    assert!(launch.contains("imagefreeze name=camera-pace is-live=true allow-replace=true"), "{launch}");
    assert!(
        launch.contains("overlaycomposition name=camera ! overlaycomposition name=halo ! tee name=feed"),
        "{launch}"
    );
    assert!(launch.find("tee name=feed") < launch.find("videocrop top=40"));
    let window = Recording { camera: true, window: true, ..recording() }.launch_line();
    assert!(window.contains("capsfilter name=windowsize caps=video/x-raw ! imagefreeze"), "{window}");
}

// The expected lines for these inputs; a change to the builder changes them on purpose.

#[test]
fn fullscreen_without_audio_is_the_qt_line() {
    assert_eq!(
        recording().launch_line(),
        format!(
            "pipewiresrc name=videosrc fd=42 path=97 {PIPEWIRE_OPTIONS} ! videoconvert ! videorate ! {QUEUE} {}",
            silent_end()
        )
    );
}

#[test]
fn area_with_one_device_is_the_qt_line() {
    let mut r = recording();
    r.crop = Some(Crop { top: 400, right: 2800, bottom: 1360, left: 400 });
    r.audio_devices = vec!["58".to_owned()];
    assert_eq!(
        r.launch_line(),
        format!(
            "pipewiresrc name=videosrc fd=42 path=97 {PIPEWIRE_OPTIONS} ! videoconvert ! videorate ! {QUEUE} \
             ! videocrop top=400 right=2800 bottom=1360 left=400 ! video/x-raw, framerate=25/1 ! {OPENH264} \
             ! {QUEUE} ! mux. pipewiresrc target-object=58 ! audioconvert ! audiorate ! audio/x-raw, channels=2 \
             ! {QUEUE} ! opusenc ! {QUEUE} ! mux. matroskamux name=mux writing-app=Castrel_0.1.0 \
             ! filesink name=file"
        )
    );
}

#[test]
fn two_devices_mix_like_qt() {
    let mut r = two_devices();
    r.muxer = Muxer::Mp4;
    r.location = "/v/a.mp4".to_owned();
    assert_eq!(
        r.launch_line(),
        format!(
            "pipewiresrc name=videosrc fd=42 path=97 {PIPEWIRE_OPTIONS} ! videoconvert ! videorate ! {QUEUE} \
             ! video/x-raw, framerate=25/1 ! {OPENH264} ! {QUEUE} ! mux. \
             pipewiresrc target-object=58 ! audioconvert ! audioresample ! {QUEUE} ! mix. \
             pipewiresrc target-object=61 ! audioconvert ! audioresample ! {QUEUE} ! mix. \
             audiomixer name=mix ! audioconvert ! audiorate ! {QUEUE} ! opusenc ! {QUEUE} ! mux. \
             mp4mux name=mux fragment-duration=2000 ! filesink name=file"
        )
    );
}

#[test]
fn separated_tracks_encode_each_device_like_qt() {
    let mut r = two_devices();
    r.separated_tracks = true;
    let line = r.launch_line();
    let track = |id: &str| {
        format!(
            "pipewiresrc target-object={id} ! audio/x-raw,channels=2 ! audioconvert ! audioresample ! {QUEUE} \
             ! opusenc ! mux."
        )
    };
    assert!(line.contains(&format!("! mux. {} {} matroskamux", track("58"), track("61"))), "{line}");
}

#[test]
fn devices_without_an_encoder_record_no_audio() {
    let mut r = recording();
    r.audio_devices = vec!["58".to_owned()];
    r.audio_encoder = None;
    assert!(!r.launch_line().contains("mux. "));
}

#[test]
fn crop_matches_qt_and_keeps_sizes_even() {
    // A 640x400 area at 400,400 of a 3840x2160 stream.
    let crop = Crop::of_area(Rect::new(400, 400, 640, 400), 3840, 2160);
    assert_eq!(crop, Crop { top: 400, right: 2800, bottom: 1360, left: 400 });
    let odd = Crop::of_area(Rect::new(1, 1, 641, 401), 3840, 2160);
    assert_eq!((3840 - odd.left - odd.right) % 2, 0);
    assert_eq!((2160 - odd.top - odd.bottom) % 2, 0);
    assert_eq!(odd.element(), format!("videocrop top=1 right={} bottom={} left=1", odd.right, odd.bottom));
}

#[test]
fn a_window_stream_is_cut_out_and_held_at_one_size() {
    let mut r = recording();
    r.source = pipewire_node_source(73);
    r.window = true;
    assert_eq!(
        r.launch_line(),
        format!(
            "pipewiresrc name=videosrc path=73 {PIPEWIRE_OPTIONS} ! videocrop name={WINDOW_CROP} ! videoconvert \
             ! videoscale add-borders=true ! capsfilter name={WINDOW_SIZE} caps=video/x-raw ! videorate ! {QUEUE} {}",
            silent_end()
        )
    );
}

#[test]
fn the_file_is_set_after_parsing_never_quoted_into_the_line() {
    let r = Recording { location: "/home/u/Q\"&A\\/a.mkv".to_owned(), ..recording() };
    assert!(!r.launch_line().contains("location"));
    assert_eq!(r.launch().properties, [(FILE_SINK, "location", r.location.clone())]);
}

#[test]
fn file_names() {
    assert_eq!(file_name("2026-12-01_10-00-00", "mp4"), "Castrel-2026-12-01_10-00-00.mp4");
}

#[test]
fn a_screenshot_is_one_png_frame_of_the_capture_cut_to_the_area() {
    let launch = Snapshot {
        source: pipewire_node_source(42),
        crop: Some(Crop { top: 2, right: 4, bottom: 6, left: 8 }),
        window: false,
        location: "/tmp/Castrel.png".into(),
    }
    .launch();
    assert!(launch.line.starts_with("pipewiresrc name=videosrc path=42"), "{}", launch.line);
    assert!(
        launch.line.ends_with(
            " ! videoconvert ! videocrop top=2 right=4 bottom=6 left=8 ! pngenc snapshot=true ! filesink name=file"
        ),
        "{}",
        launch.line
    );
    assert_eq!(launch.properties, vec![(FILE_SINK, "location", "/tmp/Castrel.png".to_owned())]);
}

#[test]
fn a_window_screenshot_is_cut_to_the_window() {
    let launch =
        Snapshot { source: pipewire_node_source(7), crop: None, window: true, location: "/tmp/w.png".into() }.launch();
    assert!(launch.line.contains("videocrop name=windowcrop"), "{}", launch.line);
    assert!(!launch.line.contains("overlaycomposition"), "{}", launch.line);
}
