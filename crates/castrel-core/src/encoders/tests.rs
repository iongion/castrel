use super::*;

#[test]
fn a_broadcast_changes_each_family_s_rate_in_its_own_unit() {
    let live = |element: &str| find(element).and_then(VideoEncoder::live_bitrate).map(|live| live.properties(4800));
    let p = |name: &'static str, value: &str| (name, value.to_owned());
    assert_eq!(live("x264enc"), Some(vec![p("bitrate", "4800")]));
    assert_eq!(live("openh264enc"), Some(vec![p("bitrate", "4800000")]));
    assert_eq!(live("nvautogpuh264enc"), Some(vec![p("bitrate", "4800"), p("vbv-buffer-size", "4800")]));
    assert_eq!(live("vah264enc"), Some(vec![p("bitrate", "4800"), p("cpb-size", "4800")]));
    assert_eq!(live("vulkanh264enc"), Some(vec![p("bitrate", "4800")]));
    assert_eq!(live("v4l2h264enc"), None);
    assert_eq!(live("x265enc"), None);
}

#[test]
fn hardware_comes_before_software_in_every_codec() {
    for codec in VideoCodec::ALL {
        let list: Vec<_> = candidates(codec).collect();
        assert!(!list.is_empty());
        let first_software = list.iter().position(|e| !e.api.hardware()).unwrap_or(list.len());
        assert!(list[first_software..].iter().all(|e| !e.api.hardware()), "{codec:?} mixes hardware after software");
        assert!(list.iter().all(|e| e.codec == codec));
    }
    let h264: Vec<_> = candidates(H264).map(|e| e.element).collect();
    assert_eq!(h264.last(), Some(&"openh264enc"));
    assert_eq!(h264[h264.len() - 2], "x264enc");
}

#[test]
fn pick_takes_the_first_usable() {
    let usable = |e: &VideoEncoder| matches!(e.element, "x264enc" | "vah264enc" | "openh264enc");
    assert_eq!(pick(H264, usable).map(|e| e.element), Some("vah264enc"));
    assert_eq!(pick(H264, |e: &VideoEncoder| e.element == "openh264enc").map(|e| e.element), Some("openh264enc"));
    assert_eq!(pick(H265, |_: &VideoEncoder| false), None);
}

#[test]
fn openh264_parts_match_the_qt_string() {
    let encoder = find("openh264enc").unwrap();
    let parts = encoder.parts(&encoder.properties(23, 25));
    assert_eq!(
        parts,
        ["openh264enc qp-min=23 qp-max=23 usage-type=camera complexity=low multi-thread=0 slice-mode=auto ! h264parse"]
    );
}

#[test]
fn x264_gets_i420_and_constant_quality() {
    let encoder = find("x264enc").unwrap();
    let parts = encoder.parts(&encoder.properties(23, 30));
    assert_eq!(
        parts,
        [
            "videoconvert",
            "video/x-raw, format=I420",
            "x264enc pass=qual quantizer=23 speed-preset=veryfast key-int-max=60 ! h264parse"
        ]
    );
}

#[test]
fn hardware_gets_nv12_and_vulkan_uploads() {
    assert_eq!(find("vah264enc").unwrap().before(), ["videoconvert", "video/x-raw, format=NV12"]);
    assert_eq!(find("vulkanh264enc").unwrap().before().last(), Some(&"vulkanupload"));
    assert_eq!(find("nvh265enc").unwrap().parts(&[])[2], "nvh265enc ! h265parse");
}

#[test]
fn streaming_is_cbr_without_b_frames_on_a_keyframe_grid() {
    let x264 = find("x264enc").unwrap().streaming_properties(6000, 60);
    assert_eq!(
        find("x264enc").unwrap().element_part(&x264),
        "x264enc pass=cbr bitrate=6000 vbv-buf-capacity=1000 nal-hrd=cbr tune=zerolatency speed-preset=veryfast \
         key-int-max=60 bframes=0 option-string=scenecut=0"
    );
    let open = find("openh264enc").unwrap().streaming_properties(2500, 50);
    assert!(open.contains(&("bitrate", "2500000".to_owned())) && open.contains(&("gop-size", "50".to_owned())));
    let nv = find("nvh264enc").unwrap().streaming_properties(6000, 60);
    for expected in [("rc-mode", "cbr"), ("vbv-buffer-size", "6000"), ("bframes", "0"), ("zerolatency", "true")] {
        assert!(nv.contains(&(expected.0, expected.1.to_owned())), "{expected:?}");
    }
    let va = find("vah264lpenc").unwrap().streaming_properties(6000, 2000);
    assert!(va.contains(&("key-int-max", "1024".to_owned())) && va.contains(&("cpb-size", "6000".to_owned())));
    assert!(find("vulkanh264enc").unwrap().streaming_properties(1, 1).contains(&("idr-period", "1".to_owned())));
    assert!(find("x265enc").unwrap().streaming_properties(6000, 60).is_empty());
}

#[test]
fn quality_is_clamped_and_mapped() {
    let props = find("x264enc").unwrap().properties(0, 25);
    assert!(props.contains(&("quantizer", "1".to_owned())));
    let props = find("svtav1enc").unwrap().properties(51, 25);
    assert!(props.contains(&("crf", "63".to_owned())));
    assert_eq!(VideoCodec::from_name("AV1"), Some(Av1));
    assert_eq!(find("nvh264enc").unwrap().label(), "nvh264enc (NVIDIA NVENC)");
}
