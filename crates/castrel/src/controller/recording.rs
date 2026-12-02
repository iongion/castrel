//! Recording: the line from the Screencast page, the halo, Pause, Resume, Stop, and saving the file (or
//! saying why not).

use super::*;
use crate::camera_tile::CameraOverlay;

impl Controller {
    /// The monitor whose pointer the halo follows: with Show Pointer and Highlight Pointer on, the
    /// Area's monitor, or the monitor the portal shared for Screen. Window recordings get no halo
    /// (mutter gives their pointer relative to the window, which a monitor stream can not place).
    pub(super) fn halo_connector(&self) -> Option<String> {
        let screen = &self.page.screen;
        let wanted = screen.show_pointer.is_active() && screen.highlight_pointer.is_active();
        if !wanted || self.purpose.get() == Purpose::Snapshot {
            return None;
        }
        match screen.choice.source() {
            SourceKind::Area => self.overlay.borrow().as_ref().map(|overlay| overlay.selector.capture().0),
            SourceKind::Screen => match self.capture.borrow().as_ref()? {
                Capture::Portal(cast) => monitor_at(cast.position?).and_then(|monitor| monitor.connector()),
                Capture::Mutter(_) => None,
            }
            .map(|connector| connector.to_string()),
            SourceKind::Window => {
                log::line("Halo: not drawn on window recordings");
                None
            }
        }
    }

    /// What hooks a pipeline's halo (`overlaycomposition name=halo`) to the pointer source: a recording's
    /// pipeline, or each broadcast run's. `None` without a pointer source.
    pub(super) fn halo_hook(&self) -> Option<HaloHook> {
        let (reader, connector) = self.halo.borrow().as_ref().map(|halo| (halo.reader(), halo.connector.clone()))?;
        let scale = monitor_named(&connector).map_or(1.0, |monitor| monitor.scale());
        let rgb = match castrel_core::halo::FIXED_RGB.get(self.page.screen.halo_colour.selected() as usize) {
            Some(rgb) => *rgb,
            None => {
                let accent = adw::StyleManager::default().accent_color_rgba();
                let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                [channel(accent.red()), channel(accent.green()), channel(accent.blue())]
            }
        };
        Some(Rc::new(move |pipeline: &gst::Element| {
            let Some(element) = crate::cursor::halo_element(pipeline) else { return };
            match crate::cursor::draw_halo(&element, reader.clone(), scale, rgb) {
                Ok(()) => log::line(format!("Halo: drawn around the pointer on {connector} at scale {scale}")),
                Err(err) => log::line(format!("Halo: can not draw: {err:#}")),
            }
        }))
    }

    /// The Area source's crop in stream pixels and the area itself; the overlay turns red.
    pub(super) fn area_crop(&self) -> (Option<Crop>, Option<castrel_core::area::Rect>) {
        if self.choice().source() != SourceKind::Area {
            return (None, None);
        }
        match self.overlay.borrow().as_ref() {
            Some(overlay) => {
                let (connector, rect, width, height) = overlay.selector.capture();
                let crop = Crop::of_area(rect, width, height);
                log::line(format!("Area crop from the screen {connector}, {width}x{height} {}", crop.element()));
                overlay.selector.set_record_mode(true);
                (Some(crop), Some(rect))
            }
            None => (None, None),
        }
    }

    pub(super) fn launch(self: &Rc<Self>) {
        if self.purpose.get() == Purpose::Broadcast {
            self.launch_broadcast();
            return;
        }
        let source = self.capture.borrow().as_ref().map(Capture::source);
        let Some(source) = source else {
            log::line("Recording not started: the capture is gone");
            self.aborted();
            return;
        };
        let (crop, area) = self.area_crop();
        let camera = self.camera_overlay();
        match self.start_recording(source, crop, area, None, camera.as_ref()) {
            Ok(()) => {
                self.show_presenter_mirror();
                self.seconds.set(0);
                self.set_phase(Phase::Recording);
                self.page.show_recording(false);
                self.show_progress();
            }
            Err((heading, body)) => {
                self.alert(heading, &body);
                self.finished(None);
            }
        }
    }

    pub(super) fn camera_overlay(&self) -> Option<CameraOverlay> {
        match self.camera.capture_tile() {
            Ok(camera) => camera,
            Err(error) => {
                log::line(format!("[Camera] {error:#}"));
                self.feedback.toast(&tr("Camera unavailable. Capture will continue."), None);
                None
            }
        }
    }

    pub(super) fn show_presenter_mirror(&self) {
        if self.choice().source() == SourceKind::Window {
            self.camera.window_capture_started();
        }
    }

    /// Build the recording line from the Screencast page and start it; with `feed`, it also hands
    /// its frames to a broadcast. On success the recorder and the file are kept.
    pub(super) fn start_recording(
        self: &Rc<Self>,
        source: String,
        crop: Option<Crop>,
        area: Option<castrel_core::area::Rect>,
        feed: Option<&Feed>,
        camera: Option<&CameraOverlay>,
    ) -> Result<(), (&'static str, String)> {
        let screen = &self.page.screen;
        let Some((encoder, probe)) = screen.chosen_encoder() else {
            return Err(("No Working Video Encoder", tr("Install x264 or openh264 for GStreamer.")));
        };
        let suffix = screen.format_suffix();
        let format = formats::find(&suffix).ok_or(("No Format", suffix.clone()))?;
        let quality = widgets::spin_value(&screen.quality);
        let fps = widgets::spin_value(&screen.frames);
        let parts = encoder.parts(&probe::properties(&probe, quality, fps));
        let audio_devices = if format.audio.is_empty() { Vec::new() } else { screen.selected_audio_ids() };
        let codec_name = screen.audio_codec_name();
        let audio_encoder = format
            .audio
            .iter()
            .find(|codec| codec.name == codec_name)
            .and_then(|codec| codec.encoder(has_element))
            .map(ToOwned::to_owned);
        let location = screen.folder().join(pipeline::file_name(&stamp("%Y-%m-%d_%H-%M-%S"), format.suffix));
        let muxer = if format.suffix == "mp4" {
            Muxer::Mp4
        } else {
            Muxer::Matroska { writing_app: format!("Castrel_{}", env!("CARGO_PKG_VERSION")) }
        };
        let recording = Recording {
            source,
            crop,
            // Window frames (mutter, directly or through the portal) are monitor-sized; cut the
            // window out and keep its first size.
            window: screen.choice.source() == SourceKind::Window,
            camera: camera.is_some(),
            halo: self.halo.borrow().is_some() && screen.choice.source() != SourceKind::Window,
            feed: feed.is_some(),
            fps,
            encoder: parts,
            audio_devices,
            audio_encoder,
            separated_tracks: screen.separated_tracks.is_active(),
            muxer,
            location: location.to_string_lossy().into_owned(),
        };
        let launch = recording.launch();
        log::line(format!(
            "Free disk space at the beginning of the recording: {}",
            screen.free_space().unwrap_or_default()
        ));
        log::line(format!("Start record with: {}", launch.describe()));
        let this = Rc::downgrade(self);
        let recorder = Recorder::start(&launch, area, camera, move |error| {
            if let Some(this) = this.upgrade() {
                this.recording_failed(&error);
            }
        })
        .map_err(|err| ("Could Not Start the Recording", format!("{err:#}")))?;
        if let Some(feed) = feed {
            feed.attach_recording(&recorder.pipeline())
                .map_err(|err| ("Could Not Start the Recording", format!("{err:#}")))?;
        }
        if let Some(halo) = self.halo_hook() {
            halo(&recorder.pipeline());
        }
        *self.recorder.borrow_mut() = Some(recorder);
        *self.file.borrow_mut() = Some(location);
        Ok(())
    }

    pub(super) fn recording_failed(self: &Rc<Self>, error: &str) {
        // Beside a broadcast the recording is the capture: the broadcast ends with it.
        if self.phase.get() == Phase::Broadcasting && self.recorder.borrow().is_some() {
            log::line(format!("Recording beside the broadcast failed: {error}"));
            self.recorder.borrow_mut().take();
            let body = self.failure_body(error);
            self.alert("Recording Failed", &body);
            self.stop_session();
            return;
        }
        if matches!(self.phase.get(), Phase::Recording | Phase::Paused) {
            let body = self.failure_body(error);
            self.finished(Some(error.to_owned()));
            self.show_failure(&body);
        }
    }

    /// "Recording Failed": an alert, and a notification while the window is hidden.
    fn show_failure(&self, body: &str) {
        if self.feedback.hidden() {
            self.feedback.notify("castrel-recording", "Recording Failed", body, None, &[]);
        }
        self.alert("Recording Failed", body);
    }

    /// What a failed recording's alert says: the error, and whether the part recorded so far was kept.
    pub(super) fn failure_body(&self, error: &str) -> String {
        let file = self.file.borrow_mut().take();
        let kept = file.as_ref().and_then(|file| std::fs::metadata(file).ok()).is_some_and(|meta| meta.len() > 0);
        if kept { format!("{error}\n\n{}", tr("The part recorded so far was kept.")) } else { error.to_owned() }
    }

    /// The file is complete: a toast, or a notification while the window is hidden.
    pub(super) fn recording_saved(&self, file: &std::path::Path) {
        log::line(format!("Recording saved: {}", file.display()));
        if self.feedback.hidden() {
            let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            self.feedback.notify(
                "castrel-recording",
                "Recording Saved",
                &name,
                Some(("app.open-file", file)),
                &[("Open", "app.open-file", file.to_owned()), ("Show in Folder", "app.show-file", file.to_owned())],
            );
        } else {
            self.feedback.toast(&tr("Recording saved"), Some(file));
        }
    }

    pub fn pause(&self) {
        if self.phase.get() != Phase::Recording {
            return;
        }
        if let Some(recorder) = self.recorder.borrow().as_ref() {
            recorder.pause();
        }
        // Phase first: the pause toggle's handler then sees nothing left to do.
        self.set_phase(Phase::Paused);
        self.page.show_recording(true);
    }

    pub fn resume(&self) {
        if self.phase.get() != Phase::Paused {
            return;
        }
        if let Some(recorder) = self.recorder.borrow().as_ref() {
            recorder.resume();
        }
        self.set_phase(Phase::Recording);
        self.page.show_recording(false);
    }

    /// Stop the broadcast session, if one runs (cloned out first: stopping calls back in).
    fn stop_session(&self) {
        let session = self.session.borrow().clone();
        if let Some(session) = session {
            session.stop();
        }
    }

    pub fn stop(self: &Rc<Self>) {
        if self.phase.get() == Phase::Broadcasting {
            self.stop_session();
            return;
        }
        // Stop while paused resumes first, as closing the window does.
        if self.phase.get() == Phase::Paused {
            self.resume();
        }
        if self.phase.get() != Phase::Recording {
            return;
        }
        self.set_phase(Phase::Stopping);
        self.page.show_saving();
        let Some(recorder) = self.recorder.borrow().clone() else { return };
        self.stop_recorder(&recorder);
    }

    /// End the recording, then save it (or say why not) and go back to idle.
    pub(super) fn stop_recorder(self: &Rc<Self>, recorder: &Recorder) {
        let this = self.clone();
        let counted = recorder.clone();
        recorder.stop(move |error| {
            let no_source_frames = counted.source_frames() == 0;
            if error.is_none() && (no_source_frames || !counted.has_output()) {
                this.nothing_recorded(no_source_frames);
                return;
            }
            // An error while the file is finished (a full disk, the stream gone) is a failure too.
            if let Some(error) = error {
                let body = this.failure_body(&error);
                this.finished(Some(error));
                this.show_failure(&body);
                return;
            }
            this.finished(None);
            let file = this.file.borrow_mut().take();
            if let Some(file) = file {
                this.recording_saved(&file);
            }
        });
    }

    /// Delete an empty recording and say where the frames stopped.
    fn nothing_recorded(&self, no_source_frames: bool) {
        if let Some(file) = self.file.borrow_mut().take() {
            let _ = std::fs::remove_file(&file);
            log::line(format!("No frame arrived; removed the empty {}", file.display()));
        }
        let message = if no_source_frames {
            "The screen did not change during the recording, so there was no picture to save. Move the pointer or change something on the screen while recording."
        } else {
            "The recorder did not write any video data to the file."
        };
        self.alert("Nothing Was Recorded", message);
        self.finished(None);
    }

    /// Everything back to idle.
    pub(super) fn finished(&self, error: Option<String>) {
        if let Some(error) = &error {
            log::line(format!("Recording ended with: {error}"));
        }
        self.recorder.borrow_mut().take();
        log::line(format!(
            "Free disk space at the end of the recording: {}",
            self.page.screen.free_space().unwrap_or_default()
        ));
        self.aborted();
    }
}

/// The monitor whose top-left corner is at `position` (logical pixels).
pub(super) fn monitor_at(position: (i32, i32)) -> Option<gdk::Monitor> {
    monitors().find(|monitor| {
        let g = monitor.geometry();
        (g.x(), g.y()) == position
    })
}

/// The monitor on `connector`.
pub(super) fn monitor_named(connector: &str) -> Option<gdk::Monitor> {
    monitors().find(|monitor| monitor.connector().is_some_and(|name| name == connector))
}

pub(super) fn monitors() -> impl Iterator<Item = gdk::Monitor> {
    let list = gdk::Display::default().map(|display| display.monitors());
    let count = list.as_ref().map_or(0, |list| list.n_items());
    (0..count).filter_map(move |index| list.as_ref()?.item(index).and_downcast::<gdk::Monitor>())
}
