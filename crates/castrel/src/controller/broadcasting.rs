//! Broadcasting: the line from the Broadcast page, the session, Record While Broadcasting's recording beside
//! it, and the end of it all.

use super::*;

impl Controller {
    /// Build the broadcast line from the Broadcast page and the Screencast page's source and
    /// sound devices, and go live.
    pub(super) fn launch_broadcast(self: &Rc<Self>) {
        let page = self.broadcast.clone();
        let screen = &self.page.screen;
        let Some((encoder, probe)) = page.chosen_encoder() else {
            self.alert("No Encoder Can Broadcast", "Install x264 or openh264 for GStreamer.");
            self.aborted();
            return;
        };
        let Some(destination) = page.destination() else {
            self.alert("No Destination", "Enter the server URL on the Broadcast page.");
            self.aborted();
            return;
        };
        let Some(audio_encoder) = formats::AAC.encoder(has_element) else {
            self.alert("No AAC Encoder", "Install the GStreamer libav or voaacenc plugins.");
            self.aborted();
            return;
        };
        let source = self.capture.borrow().as_ref().map(Capture::source);
        let Some(source) = source else {
            log::line("Broadcast not started: the capture is gone");
            self.aborted();
            return;
        };
        let (crop, area) = self.area_crop();
        let camera = self.camera_overlay();
        // Record While Broadcasting: the recording captures (window cut out, camera and halo drawn) and hands
        // its frames to each broadcast run; the broadcast crops and scales them itself.
        let feed = page.record_while_broadcasting().then(Feed::default);
        let live = if camera.is_some() { source } else { castrel_core::broadcast::live_source(&source, page.fps()) };
        let video_source = match &feed {
            Some(feed) => match self.start_recording(live.clone(), crop, area, Some(feed), camera.as_ref()) {
                Ok(()) => castrel_core::broadcast::feed_source(),
                Err((heading, body)) => {
                    self.alert(heading, &body);
                    self.finished(None);
                    return;
                }
            },
            None => live,
        };
        let listener = matches!(&destination, castrel_core::broadcast::Destination::Srt { url, mode, .. }
            if *mode == castrel_core::broadcast::SrtMode::Listener || url.contains("mode=listener"));
        let server = castrel_core::broadcast::mask_url(match &destination {
            castrel_core::broadcast::Destination::Rtmp { url, .. }
            | castrel_core::broadcast::Destination::Srt { url, .. } => url,
        });
        let launch = castrel_core::broadcast::Broadcast {
            source: video_source,
            crop,
            window: feed.is_none() && screen.choice.source() == SourceKind::Window,
            camera: feed.is_none() && camera.is_some(),
            halo: feed.is_none() && self.halo.borrow().is_some() && screen.choice.source() != SourceKind::Window,
            fps: page.fps(),
            size: page.size(),
            encoder,
            encoder_properties: probe::streaming_properties(&probe, page.video_kbps(), page.gop()),
            video_kbps: page.video_kbps(),
            audio_devices: screen.selected_audio_ids(),
            audio_encoder: audio_encoder.to_owned(),
            audio_kbps: page.audio_kbps(),
            destination,
        }
        .launch();
        page.store_secrets();
        let dynamic_bitrate = page.dynamic_bitrate().then(|| page.video_kbps());
        let recording = feed.as_ref().and_then(|_| self.recorder.borrow().clone());
        let halo = self.halo_hook().filter(|_| feed.is_none());
        let camera = camera.filter(|_| feed.is_none());
        let plan = Plan {
            launch,
            secrets: page.secrets(),
            area,
            server,
            listener,
            dynamic_bitrate,
            feed,
            recording,
            halo,
            camera,
        };
        let this = Rc::downgrade(self);
        let show = OnPage { page, feedback: self.feedback.clone() };
        let session = Session::start(plan, show, move || {
            if let Some(this) = this.upgrade() {
                // Out of the session's own call stack before it is dropped.
                glib::idle_add_local_once(move || this.broadcast_finished());
            }
        });
        *self.session.borrow_mut() = Some(session);
        self.show_presenter_mirror();
        self.set_phase(Phase::Broadcasting);
    }

    /// The broadcast is over: the recording beside it (if any) is saved, then back to idle.
    pub(super) fn broadcast_finished(self: &Rc<Self>) {
        self.session.borrow_mut().take();
        let recorder = self.recorder.borrow().clone();
        if let Some(recorder) = recorder {
            self.stop_recorder(&recorder);
            return;
        }
        self.aborted();
    }

    /// The Broadcast page's Source row: what the Screencast page hands over.
    pub fn broadcast_source_summary(&self) -> String {
        let screen = &self.page.screen;
        let source = tr(match screen.choice.source() {
            SourceKind::Screen => "Screen",
            SourceKind::Window => "Window",
            SourceKind::Area => "Area",
        });
        let sound = match screen.selected_audio_ids().len() {
            0 => tr("no sound device, a silent track"),
            1 => tr("1 sound device"),
            n => tr("{} sound devices").replace("{}", &n.to_string()),
        };
        format!("{source} · {sound}")
    }
}
