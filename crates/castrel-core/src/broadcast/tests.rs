use super::*;
use crate::encoders::find;
use crate::pipeline::pipewire_node_source;

const RAW: &str = RAW_VIDEO_QUEUE;
const ENC: &str = ENCODED_QUEUE;
const AQ: &str = RAW_AUDIO_QUEUE;
const OUT: &str = "queue name=broadcastout max-size-buffers=0 max-size-bytes=0 max-size-time=1000000000";

fn broadcast(element: &str, destination: Destination) -> Broadcast {
    let encoder = find(element).unwrap();
    Broadcast {
        source: pipewire_node_source(73),
        crop: None,
        window: false,
        camera: false,
        halo: false,
        fps: 30,
        size: None,
        encoder,
        encoder_properties: encoder.streaming_properties(6000, 60),
        video_kbps: 6000,
        audio_devices: vec!["58".into()],
        audio_encoder: "avenc_aac".into(),
        audio_kbps: 160,
        destination,
    }
}

fn rtmp() -> Destination {
    Destination::Rtmp { url: "rtmp://live.example.com/app".into(), has_key: true }
}

fn srt() -> Destination {
    Destination::Srt { url: "srt://ingest.example.com:9000".into(), mode: SrtMode::Caller, latency_ms: 200 }
}

fn source() -> String {
    format!("pipewiresrc name=videosrc path=73 {}", crate::pipeline::PIPEWIRE_OPTIONS)
}

const AUDIO: &str = "pipewiresrc target-object=58 ! audioconvert ! audioresample";

#[test]
fn rtmp_with_x264_is_flv_over_rtmp2sink() {
    let b = broadcast("x264enc", rtmp());
    assert_eq!(b.launch().properties, [(SINK, "location", "rtmp://live.example.com/app/".to_owned())]);
    assert_eq!(
        b.launch_line(),
        format!(
            "{} ! videoconvert ! videorate ! {RAW} ! video/x-raw, framerate=30/1 ! videoconvert \
             ! video/x-raw, format=I420 ! x264enc pass=cbr bitrate=6000 vbv-buf-capacity=1000 nal-hrd=cbr tune=zerolatency \
             speed-preset=veryfast key-int-max=60 bframes=0 option-string=scenecut=0 name=broadcastenc \
             ! h264parse name=broadcastparse config-interval=-1 ! {ENC} ! mux. \
             {AUDIO} ! {AUDIO_CAPS} ! {AQ} ! avenc_aac bitrate=160000 ! aacparse ! {ENC} ! mux. \
             flvmux name=mux streamable=true latency=1000000000 ! {OUT} \
             ! rtmp2sink name=broadcastsink sync=false async=false timeout=15 chunk-size=4096",
            source()
        )
    );
}

#[test]
fn srt_with_va_is_ts_over_srtsink() {
    let mut b = broadcast("vah264enc", srt());
    b.encoder_properties = b.encoder.streaming_properties(4000, 60);
    b.video_kbps = 4000;
    b.audio_kbps = 128;
    assert_eq!(
        b.launch_line(),
        format!(
            "{} ! videoconvert ! videorate ! {RAW} ! video/x-raw, framerate=30/1 ! videoconvert \
             ! video/x-raw, format=NV12 ! vah264enc rate-control=cbr bitrate=4000 cpb-size=4000 key-int-max=60 \
             b-frames=0 name=broadcastenc ! h264parse name=broadcastparse config-interval=-1 ! {ENC} ! mux. \
             {AUDIO} ! {AUDIO_CAPS} ! {AQ} ! avenc_aac bitrate=128000 ! aacparse ! {ENC} ! mux. \
             mpegtsmux name=mux alignment=7 latency=1000000000 \
             ! srtsink name=broadcastsink auto-reconnect=false sync=false async=false",
            source()
        )
    );
    assert_eq!(
        b.launch().properties,
        [
            (SINK, "uri", "srt://ingest.example.com:9000?maxbw=0&inputbw=516000".to_owned()),
            (SINK, "mode", "caller".to_owned()),
            (SINK, "latency", "200".to_owned()),
        ]
    );
}

#[test]
fn every_h264_family_gets_its_streaming_settings_in_the_line() {
    for (element, expected) in [
        ("nvautogpuh264enc", "nvautogpuh264enc preset=p4 tune=low-latency rc-mode=cbr"),
        ("vah264lpenc", "vah264lpenc rate-control=cbr bitrate=6000 cpb-size=6000"),
        ("qsvh264enc", "qsvh264enc rate-control=cbr bitrate=6000 gop-size=60"),
        ("vulkanh264enc", "vulkanupload ! vulkanh264enc rate-control=cbr bitrate=6000 idr-period=60 b-frames=0"),
        ("v4l2h264enc", "v4l2h264enc extra-controls=\"controls,video_bitrate=6000000,video_bitrate_mode=1"),
        ("openh264enc", "openh264enc rate-control=bitrate bitrate=6000000 gop-size=60 usage-type=screen"),
    ] {
        let line = broadcast(element, srt()).launch_line();
        assert!(line.contains(expected), "{element}: {line}");
        assert!(line.contains("! h264parse name=broadcastparse config-interval=-1 !"), "{element}");
    }
}

#[test]
fn crop_scale_window_and_sound_follow_the_settings() {
    let mut b = broadcast("x264enc", rtmp());
    b.crop = Some(Crop { top: 10, right: 20, bottom: 30, left: 40 });
    b.size = Some((1280, 720));
    let line = b.launch_line();
    assert!(line.contains(&format!(
        "{RAW} ! videocrop top=10 right=20 bottom=30 left=40 ! videoscale add-borders=true \
         ! video/x-raw, width=1280, height=720, pixel-aspect-ratio=1/1 ! video/x-raw, framerate=30/1"
    )));
    b.window = true;
    assert!(b.launch_line().contains("videocrop name=windowcrop ! videoconvert ! videoscale add-borders=true"));

    b.audio_devices.clear();
    assert!(b.launch_line().contains(&format!("audiotestsrc wave=silence is-live=true ! {AUDIO_CAPS}")));
    b.audio_devices = vec!["58".into(), "61".into()];
    assert!(b.launch_line().contains(&format!(
        "pipewiresrc target-object=58 ! audioconvert ! audioresample ! {AQ} ! mix. \
         pipewiresrc target-object=61 ! audioconvert ! audioresample ! {AQ} ! mix. \
         audiomixer name=mix ! audioconvert ! audioresample ! {AUDIO_CAPS}"
    )));
}

#[test]
fn srt_options_in_the_url_win() {
    let b = broadcast(
        "x264enc",
        Destination::Srt {
            url: "srt://h:1?mode=listener&latency=500&maxbw=0".into(),
            mode: SrtMode::Caller,
            latency_ms: 200,
        },
    );
    assert_eq!(b.launch().properties, [(SINK, "uri", "srt://h:1?mode=listener&latency=500&maxbw=0".to_owned())]);
    assert_eq!(srt_uri("srt://h:1?", 1000, 0), "srt://h:1?maxbw=0&inputbw=125000");
    assert_eq!(srt_uri("srt://h:1?mode=caller", 1000, 0), "srt://h:1?mode=caller&maxbw=0&inputbw=125000");
}

#[test]
fn the_halo_is_drawn_after_the_first_conversion_as_in_a_recording() {
    let mut b = broadcast("x264enc", rtmp());
    b.halo = true;
    let line = b.launch_line();
    assert!(
        line.contains(&format!("! videoconvert ! overlaycomposition name={} ! videorate !", crate::pipeline::HALO))
    );
    b.window = true;
    assert!(!b.launch_line().contains("overlaycomposition"), "no halo on window streams");
}

#[test]
fn a_fed_broadcast_starts_at_its_appsrc() {
    let mut b = broadcast("x264enc", srt());
    b.source = feed_source();
    let line = b.launch_line();
    assert!(line.starts_with("appsrc name=feedsrc is-live=true format=time do-timestamp=true"), "{line}");
    assert!(line.contains("leaky-type=downstream ! videoconvert ! videorate ! "), "{line}");
}

#[test]
fn a_live_source_resends_every_frame_period() {
    assert_eq!(
        live_source(&crate::pipeline::pipewire_source(5, 42), 30),
        "pipewiresrc name=videosrc fd=5 path=42 do-timestamp=true keepalive-time=33 resend-last=true"
    );
}

#[test]
fn the_default_output_is_1080p_and_offered() {
    assert_eq!(DEFAULT_SIZE, (1920, 1080));
    assert!(SIZES.contains(&DEFAULT_SIZE));
}

#[test]
fn rtmp_location_leaves_room_for_the_key() {
    assert_eq!(rtmp_location("rtmp://h/app/", true), "rtmp://h/app/");
    assert_eq!(rtmp_location(" rtmp://h/app ", true), "rtmp://h/app/");
    assert_eq!(rtmp_location("rtmp://h/app/key", false), "rtmp://h/app/key");
}

#[test]
fn urls_are_checked_per_protocol() {
    assert!(url_is_valid(Protocol::Rtmp, "rtmp://a.rtmp.youtube.com/live2"));
    assert!(url_is_valid(Protocol::Rtmp, "rtmps://host:443/app"));
    assert!(!url_is_valid(Protocol::Rtmp, "rtmp://host"));
    assert!(!url_is_valid(Protocol::Rtmp, "srt://host:1"));
    assert!(url_is_valid(Protocol::Srt, "srt://host:9000"));
    assert!(url_is_valid(Protocol::Srt, "srt://:9000?mode=listener"));
    assert!(!url_is_valid(Protocol::Srt, "srt://"));
    assert!(!url_is_valid(Protocol::Srt, "http://host"));
    assert_eq!(Protocol::from_key("srt"), Some(Protocol::Srt));
    assert_eq!(SrtMode::from_key("rendezvous"), Some(SrtMode::Rendezvous));
}

#[test]
fn secrets_never_reach_the_log() {
    assert_eq!(mask_url("rtmp://h/app/live_123_abc"), format!("rtmp://h/app/{MASK}"));
    assert_eq!(mask_url("rtmp://h/app/"), "rtmp://h/app/");
    assert_eq!(mask_url("rtmps://u:p@h/app?token=x"), format!("rtmps://{MASK}@h/app?token={MASK}"));
    assert_eq!(
        mask_url("srt://h:9000?mode=caller&passphrase=0123456789&streamid=#!::r=live,m=publish&latency=200"),
        format!("srt://h:9000?mode=caller&passphrase={MASK}&streamid={MASK}&latency=200")
    );
    let line = "rtmp2sink location=\"rtmp://h/app/sk_live\" ! x srtsink uri=\"srt://h:1?passphrase=abcdefghij\"";
    let masked = mask(line, &["hunter2-key"]);
    assert!(!masked.contains("sk_live") && !masked.contains("abcdefghij"), "{masked}");
    assert_eq!(
        mask("Could not publish hunter2-key to rtmp://h/app", &["hunter2-key", "ab"]),
        format!("Could not publish {MASK} to rtmp://h/app")
    );
}

#[test]
fn reconnects_back_off_like_obs() {
    let delays: Vec<f64> = (1..=4).map(|attempt| retry_delay(attempt).as_secs_f64()).collect();
    assert_eq!(delays, [2.0, 3.0, 4.5, 6.75]);
    assert_eq!(retry_delay(17), RETRY_CAP);
    assert_eq!(retry_delay(MAX_RETRIES), RETRY_CAP);
}

#[test]
fn a_link_is_up_after_three_moving_windows_and_lost_after_ten_still_ones() {
    let mut link = Link::default();
    assert_eq!(link.tick(None, true), LinkState::Connecting);
    assert_eq!(link.tick(Some(3000), true), LinkState::Connecting);
    assert_eq!(link.tick(Some(6000), true), LinkState::Connecting);
    assert_eq!(link.tick(Some(9000), true), LinkState::Live);
    // No frames (a still screen): no verdict on the link.
    for _ in 0..20 {
        assert_eq!(link.tick(Some(9000), false), LinkState::Live);
    }
    for _ in 1..STALL_AFTER {
        assert_eq!(link.tick(Some(9000), true), LinkState::Live);
    }
    assert_eq!(link.tick(Some(9000), true), LinkState::Stalled);
    // A new socket counts from zero: movement.
    assert_eq!(link.tick(Some(10), true), LinkState::Live);
}

#[test]
fn the_rate_steps_down_while_behind_and_back_up_once_calm() {
    let ms = Duration::from_millis;
    let mut adapt = Adapt::new(6000);
    assert_eq!(adapt.tick(ms(50), 0), None);
    // Behind: × 0.8 at once, then never twice within two seconds.
    assert_eq!(adapt.tick(ms(700), 0), Some((4800, Change::Backlog(0.7))));
    assert_eq!(adapt.tick(ms(900), 0), None);
    assert_eq!(adapt.tick(ms(900), 0), Some((3840, Change::Backlog(0.9))));
    assert_eq!(adapt.tick(ms(0), 0), None);
    assert_eq!(adapt.tick(ms(0), 3), Some((3072, Change::SenderDropped(3))));
    // A backlog between the marks neither lowers nor counts as calm.
    for _ in 0..20 {
        assert_eq!(adapt.tick(ms(300), 0), None);
    }
    // Calm for ten seconds: × 1.1, then ten more for the next step.
    let calm = |adapt: &mut Adapt| {
        for _ in 1..CALM_FOR {
            assert_eq!(adapt.tick(ms(20), 0), None);
        }
        adapt.tick(ms(20), 0)
    };
    assert_eq!(calm(&mut adapt), Some((3379, Change::Recovered)));
    assert_eq!(calm(&mut adapt), Some((3717, Change::Recovered)));
    assert_eq!(adapt.target(), 3717);
}

#[test]
fn the_rate_stays_between_a_quarter_and_the_set_rate() {
    let mut adapt = Adapt::new(6000);
    for _ in 0..60 {
        adapt.tick(Duration::from_secs(1), 0);
    }
    assert_eq!(adapt.target(), 1500);
    for _ in 0..1000 {
        adapt.tick(Duration::ZERO, 0);
    }
    assert_eq!(adapt.target(), adapt.set());
}

#[test]
fn the_rate_needs_a_window_and_survives_a_reset() {
    let mut rate = Rate::default();
    assert_eq!(rate.push(0.0, 0), None);
    assert_eq!(rate.push(1.0, 750_000), Some(6000));
    assert_eq!(rate.push(2.0, 1_500_000), Some(6000));
    assert_eq!(rate.push(3.0, 1_500_000), Some(3000));
    assert_eq!(rate.push(4.0, 1000), None);
    assert_eq!(rate.push(5.0, 126_000), Some(1000));
}
