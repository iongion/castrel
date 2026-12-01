//! Loads every setting from the settings file at start and writes them back on close
//! (`load` / `save`). The keys never change, whatever widget shows the value now, so existing
//! settings files keep working.

use adw::prelude::*;
use castrel_core::area::Rect;

use crate::controller::Controller;
use crate::pages::camera::CameraPage;
use crate::pages::general::GeneralPage;
use crate::pages::source::SourceKind;
use crate::settings::{self, AREA, MAIN};
use crate::widgets;

const AUDIO_PREFIX: &str = "checkBoxAudioDevice--";

fn switch(row: &adw::SwitchRow, key: &str) {
    if let Some(value) = settings::bool(MAIN, key) {
        row.set_active(value);
    }
}

/// `row` set to the number saved under `key`, if any.
pub(crate) fn spin(row: &adw::SpinRow, key: &str) {
    if let Some(value) = settings::int(MAIN, key) {
        row.set_value(f64::from(value));
    }
}

/// The Window source's pick mode, by index (texts are translated).
const WINDOW_PICK: &str = "comboBoxWindowPick";
/// The Screenshot page's source ("screen", "window", "area").
const SNAPSHOT_SOURCE: &str = "snapshotSource";
/// The three source keys (one boolean each).
const SOURCES: [(&str, SourceKind); 3] = [
    ("radioButtonScreencastFullscreen", SourceKind::Screen),
    ("radioButtonScreencastWindow", SourceKind::Window),
    ("radioButtonScreencastArea", SourceKind::Area),
];

pub fn load(controller: &Controller, camera: &CameraPage, general: &GeneralPage) {
    let screen = &controller.page.screen;
    if let Some((_, source)) = SOURCES.iter().find(|(key, _)| settings::bool(MAIN, key) == Some(true)) {
        screen.choice.set_source(*source);
    }
    // The key stores "do not record the pointer": the inverse of Show Pointer.
    if let Some(hidden) = settings::bool(MAIN, "checkBoxMouseCursorOnOff") {
        screen.show_pointer.set_active(!hidden);
    }
    // Castrel's own keys: the Qt Wayland app has no halo.
    if let Some(on) = settings::bool(MAIN, "highlightPointer") {
        screen.highlight_pointer.set_active(on);
    }
    if let Some(colour) = settings::int(MAIN, "haloColour").and_then(|colour| u32::try_from(colour).ok()) {
        screen.halo_colour.set_selected(colour.min(castrel_core::halo::COLOURS.len() as u32 - 1));
    }
    if let Some(index) = settings::int(MAIN, WINDOW_PICK).and_then(|index| u32::try_from(index).ok()) {
        screen.choice.window_pick.set_selected(index.min(2));
    }
    if let Some(suffix) = settings::string(MAIN, "comboBoxFormat") {
        screen.select_format(&suffix);
    }
    if let Some(codec) = settings::string(MAIN, "comboBoxAudioCodec") {
        widgets::select_combo_text(&screen.audio_codec, &codec);
    }
    switch(&screen.separated_tracks, "checkBoxSeparatedAudioTracks");
    spin(&screen.frames, "sliderFrames");
    spin(&screen.quality, "sliderOpenh264");
    spin(&screen.countdown, "sliderScreencastCountDown");
    let devices = settings::keys(MAIN)
        .into_iter()
        .filter(|key| settings::bool(MAIN, key) == Some(true))
        .filter_map(|key| key.strip_prefix(AUDIO_PREFIX).map(ToOwned::to_owned))
        .collect();
    screen.select_audio(devices);
    if let Some(path) = settings::string(MAIN, "lineEditVideoPath").filter(|path| std::path::Path::new(path).is_dir()) {
        screen.set_folder(path.into());
    }
    switch(&screen.hide_window, "checkBoxMinimizedWhenRecordingStarts");
    spin(&screen.extra_delay, "sliderSecondWaitBeforeRecording");

    switch(&general.show_status_icon, "checkBoxShowInSystray");
    switch(&general.close_to_tray, "closeToStatusIcon");
    switch(&general.reset_at_next_start, "checkBoxResetAtNextStart");

    let snapshot = &controller.snapshot;
    if let Some(extension) = settings::string(MAIN, "comboBoxSnapshotImageFormats") {
        snapshot.select_format(&extension);
    }
    spin(&snapshot.wait, "sliderWaitBeforeSnapshot");
    switch(&snapshot.hide_window, "checkBoxSnapshotHideBeforeRecording");
    // Castrel's own keys; the old Interactive key is ignored (the Screenshot page takes its own capture).
    if let Some(source) = settings::string(MAIN, SNAPSHOT_SOURCE) {
        snapshot.choice.set_source(SourceKind::from_name(&source));
    }
    switch(&snapshot.show_pointer, "snapshotShowPointer");
    switch(&snapshot.show_in_systray, "checkBoxSnapshotShowBallonInSystray");

    camera.load_settings();
    controller.broadcast.load_settings();
}

/// The video codec and encoder saved last time, applied once the encoder test offers them.
pub fn load_encoder(controller: &Controller) {
    let screen = &controller.page.screen;
    if let Some(codec) = settings::string(MAIN, "comboBoxVideoCodec") {
        screen.select_codec(&codec);
    }
    if let Some(element) = settings::string(MAIN, "comboBoxVideoEncoder") {
        screen.select_encoder(&element);
    }
    controller.broadcast.load_encoder();
}

/// The saved record area, if any (`readAreaScreencast`).
pub fn saved_area() -> Option<Rect> {
    let get = |key| settings::int(AREA, key);
    Some(Rect::new(get("X")?, get("Y")?, get("Width")?, get("Height")?))
}

pub fn save(controller: &Controller, camera: &CameraPage, general: &GeneralPage) {
    let set_switch = |key: &str, row: &adw::SwitchRow| settings::set_bool(MAIN, key, row.is_active());
    let set_spin = |key: &str, row: &adw::SpinRow| settings::set_int(MAIN, key, widgets::spin_value(row));
    let screen = &controller.page.screen;
    for (key, source) in SOURCES {
        settings::set_bool(MAIN, key, screen.choice.source() == source);
    }
    settings::set_bool(MAIN, "checkBoxMouseCursorOnOff", !screen.show_pointer.is_active());
    settings::set_bool(MAIN, "highlightPointer", screen.highlight_pointer.is_active());
    settings::set_int(MAIN, "haloColour", screen.halo_colour.selected() as i32);
    settings::set_int(MAIN, WINDOW_PICK, screen.choice.window_pick.selected() as i32);
    settings::set_string(MAIN, "comboBoxFormat", &screen.format_suffix());
    settings::set_string(MAIN, "comboBoxAudioCodec", &screen.audio_codec_name());
    settings::set_string(MAIN, "comboBoxVideoCodec", screen.codec().name());
    settings::set_string(MAIN, "comboBoxVideoEncoder", &screen.saved_encoder());
    set_switch("checkBoxSeparatedAudioTracks", &screen.separated_tracks);
    set_spin("sliderFrames", &screen.frames);
    set_spin("sliderOpenh264", &screen.quality);
    set_spin("sliderScreencastCountDown", &screen.countdown);
    for (device, on) in screen.audio_selection() {
        settings::set_bool(MAIN, &format!("{AUDIO_PREFIX}{device}"), on);
    }
    settings::set_string(MAIN, "lineEditVideoPath", &screen.folder().to_string_lossy());
    set_switch("checkBoxMinimizedWhenRecordingStarts", &screen.hide_window);
    set_spin("sliderSecondWaitBeforeRecording", &screen.extra_delay);

    set_switch("checkBoxShowInSystray", &general.show_status_icon);
    set_switch("closeToStatusIcon", &general.close_to_tray);
    set_switch("checkBoxResetAtNextStart", &general.reset_at_next_start);

    let snapshot = &controller.snapshot;
    settings::set_string(MAIN, "comboBoxSnapshotImageFormats", &snapshot.extension());
    set_spin("sliderWaitBeforeSnapshot", &snapshot.wait);
    set_switch("checkBoxSnapshotHideBeforeRecording", &snapshot.hide_window);
    settings::set_string(MAIN, SNAPSHOT_SOURCE, snapshot.choice.source().name());
    set_switch("snapshotShowPointer", &snapshot.show_pointer);
    set_switch("checkBoxSnapshotShowBallonInSystray", &snapshot.show_in_systray);

    if let Some(overlay) = controller.overlay.borrow().as_ref() {
        let area = overlay.selector.area();
        settings::set_int(AREA, "X", area.x);
        settings::set_int(AREA, "Y", area.y);
        settings::set_int(AREA, "Width", area.width);
        settings::set_int(AREA, "Height", area.height);
    }
    camera.save_settings();
    controller.broadcast.save_settings();
    settings::save();
}
