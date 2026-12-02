//! Frame dimensions for the Camera page, from the Area or the selected capture's negotiated caps.

use super::*;
use gst::prelude::*;

impl Controller {
    pub(crate) fn set_camera_area(&self, size: (i32, i32)) {
        self.camera_area.set(Some((size.0 & !1, size.1 & !1)));
        self.show_camera_frame();
    }

    pub(super) fn show_camera_frame(&self) {
        let (source, size) = match self.page.screen.choice.source() {
            SourceKind::Screen => ("Screen", self.camera_screen.get()),
            SourceKind::Window => ("Window", self.camera_window.get()),
            SourceKind::Area => ("Area", self.camera_area.get()),
        };
        self.camera.set_frame_source(source, size);
    }

    pub(super) fn update_camera_frame(&self) {
        let (element, size) = match self.page.screen.choice.source() {
            SourceKind::Screen => (pipeline::VIDEO_SOURCE, &self.camera_screen),
            SourceKind::Window => (pipeline::WINDOW_SIZE, &self.camera_window),
            SourceKind::Area => return,
        };
        let capture = self
            .recorder
            .borrow()
            .as_ref()
            .map(Recorder::pipeline)
            .or_else(|| self.session.borrow().as_ref()?.pipeline());
        let Some(caps) = capture
            .and_then(|capture| capture.downcast::<gst::Bin>().ok())
            .and_then(|bin| bin.by_name(element))
            .and_then(|element| element.static_pad("src"))
            .and_then(|pad| pad.current_caps())
        else {
            return;
        };
        let Some(dimensions) = caps.structure(0) else { return };
        if let (Ok(width), Ok(height)) = (dimensions.get::<i32>("width"), dimensions.get::<i32>("height"))
            && size.replace(Some((width, height))) != Some((width, height))
        {
            self.show_camera_frame();
        }
    }
}
