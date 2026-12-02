//! Screenshot of a Region: every monitor's frame first (mutter, no dialog), then Castrel's own
//! overlay over each frozen frame (`region_window`); the region goes to the clipboard and to
//! Castrel's folder and format. Without mutter, the system's screenshot UI through the portal.

use super::snapshot::{GRAB_TIMEOUT, SETTLE};
use super::*;
use crate::region_window::{RegionActions, RegionWindow};

/// One monitor's frozen frame and the overlay over it.
pub(super) struct RegionShot {
    png: PathBuf,
    window: RegionWindow,
}

/// One frame of monitor `connector`, as the Screen screenshot takes it, to a PNG.
async fn grab_monitor(connector: String, hide_cursor: bool) -> anyhow::Result<PathBuf> {
    let cast = MutterCast::record_monitor(&connector, hide_cursor).await.map_err(|err| anyhow::anyhow!("{err}"))?;
    let png = std::env::temp_dir().join(format!("castrel-region-{connector}-{}.png", stamp("%H-%M-%S.%f")));
    let launch = pipeline::Snapshot {
        source: pipeline::pipewire_node_source(cast.node),
        crop: None,
        window: false,
        location: png.to_string_lossy().into_owned(),
    }
    .launch();
    let taken = crate::recorder::grab(&launch, None, GRAB_TIMEOUT).await;
    cast.close().await;
    taken.map(|()| png)
}

impl Controller {
    /// Screenshot of a Region (status icon). Hide Window and Show Pointer apply; the Delay does not
    /// (the region is drawn on a still frame).
    pub fn take_region_snapshot(self: &Rc<Self>) {
        if self.phase() != Phase::Idle || self.regions.borrow().is_some() {
            return;
        }
        let monitors: Vec<(gdk::Monitor, String)> = {
            let list = WidgetExt::display(&self.window).monitors();
            (0..list.n_items())
                .filter_map(|i| list.item(i).and_downcast::<gdk::Monitor>())
                .filter_map(|monitor| monitor.connector().map(|connector| (monitor, connector.to_string())))
                .collect()
        };
        *self.regions.borrow_mut() = Some(Vec::new());
        let mirror_visible = self.camera.preview_visible();
        self.camera.region_grab(true);
        if self.snapshot.hide_window.is_active() && self.window.is_visible() && !self.window.is_suspended() {
            self.window.minimize();
            self.minimized.set(true);
        }
        let hide_cursor = !self.snapshot.show_pointer.is_active();
        let this = self.clone();
        glib::spawn_future_local(async move {
            if this.minimized.get() || mirror_visible {
                glib::timeout_future(SETTLE).await;
            }
            let grabs: Vec<_> = monitors
                .iter()
                .map(|(_, connector)| glib::spawn_future_local(grab_monitor(connector.clone(), hide_cursor)))
                .collect();
            let mut frames = Vec::new();
            let mut failure = None;
            for ((monitor, connector), grab) in monitors.into_iter().zip(grabs) {
                match grab.await.map_err(|err| anyhow::anyhow!("{err}")).and_then(|taken| taken) {
                    Ok(png) => frames.push((monitor, png)),
                    Err(err) => failure = Some(format!("{connector}: {err:#}")),
                }
            }
            if failure.is_some() || frames.is_empty() {
                log::line(format!(
                    "[Snapshot] Region: no frame from mutter ({}); using the system's screenshot UI",
                    failure.unwrap_or_else(|| "no monitor".into())
                ));
                for (_, png) in &frames {
                    let _ = std::fs::remove_file(png);
                }
                this.region_by_portal().await;
                this.camera.region_grab(false);
                this.close_regions();
                return;
            }
            this.camera.region_grab(false);
            this.open_regions(frames);
        });
    }

    /// An overlay over each monitor's frozen frame.
    fn open_regions(self: &Rc<Self>, frames: Vec<(gdk::Monitor, PathBuf)>) {
        let app = self.window.application();
        let mut shots = Vec::new();
        for (index, (monitor, png)) in frames.into_iter().enumerate() {
            let frame = match Pixbuf::from_file(&png) {
                Ok(frame) => frame,
                Err(err) => {
                    log::line(format!("[Snapshot] Region: can not read {}: {err}", png.display()));
                    let _ = std::fs::remove_file(&png);
                    continue;
                }
            };
            let logical = monitor.geometry().width().max(1);
            let scale = f64::from(frame.width()) / f64::from(logical);
            let weak = Rc::downgrade(self);
            let call = move |action: fn(&Self, usize)| {
                let weak = weak.clone();
                move || {
                    if let Some(this) = weak.upgrade() {
                        action(&this, index);
                    }
                }
            };
            let actions = RegionActions {
                copy: Box::new(call(Self::copy_region)),
                save: Box::new(call(Self::save_region)),
                cancel: Box::new(call(|this, _| this.close_regions())),
                begin: Box::new(call(Self::clear_other_regions)),
            };
            let window = RegionWindow::new(app.as_ref(), frame, scale, actions);
            window.show_on(&monitor);
            shots.push(RegionShot { png, window });
        }
        log::line(format!("[Snapshot] Region: drawing on {} monitor(s)", shots.len()));
        *self.regions.borrow_mut() = Some(shots);
    }

    /// A region starts on monitor `index`: the others drop theirs.
    fn clear_other_regions(&self, index: usize) {
        if let Some(shots) = self.regions.borrow().as_ref() {
            for (i, shot) in shots.iter().enumerate() {
                if i != index {
                    shot.window.canvas.clear();
                }
            }
        }
    }

    /// The region drawn on monitor `index` with its marks, as the overlay shows it.
    fn region_pixbuf(&self, index: usize) -> Option<Result<Pixbuf, String>> {
        let shots = self.regions.borrow();
        let shot = shots.as_ref()?.get(index)?;
        if !shot.window.canvas.has_region() {
            return None;
        }
        Some(
            shot.window
                .canvas
                .render()
                .map(|texture| pixbuf_of(&texture))
                .ok_or_else(|| "the region could not be drawn".into()),
        )
    }

    /// Copy: the region to the clipboard, while the overlay still has the keyboard.
    fn copy_region(&self, index: usize) {
        let Some(taken) = self.region_pixbuf(index) else { return };
        match taken {
            Ok(pixbuf) => {
                // While the overlay still has the keyboard: a Wayland selection needs a recent input.
                self.copy_pixbuf(&pixbuf, &WidgetExt::display(&self.window));
                self.close_regions();
            }
            Err(err) => self.region_failed(&err),
        }
    }

    /// Save: the region in Castrel's folder and format.
    fn save_region(&self, index: usize) {
        let Some(taken) = self.region_pixbuf(index) else { return };
        self.close_regions();
        match taken {
            Ok(pixbuf) => self.save_pixbuf(&pixbuf, &self.snapshot.folder()),
            Err(err) => self.region_failed(&err),
        }
    }

    fn region_failed(&self, err: &str) {
        self.close_regions();
        log::line(format!("[Snapshot] Region: {err}"));
        self.alert("Could Not Take the Screenshot", err);
    }

    /// Close every overlay, delete the frames, give the window back.
    fn close_regions(&self) {
        let shots = self.regions.borrow_mut().take().unwrap_or_default();
        for shot in shots {
            shot.window.close();
            let _ = std::fs::remove_file(&shot.png);
        }
        if self.minimized.replace(false) {
            self.window.present();
        }
    }

    /// Without mutter: the system's own screenshot UI (on GNOME, the Print key's) picks the region and
    /// copies it to the clipboard; its file is saved again in Castrel's folder and format, and left
    /// where it is.
    async fn region_by_portal(self: &Rc<Self>) {
        match portal::region_screenshot().await {
            Ok(file) => {
                log::line(format!("[Snapshot] Region from the screenshot UI: {}", file.display()));
                self.save_snapshot(&file, &self.snapshot.folder());
            }
            Err(PortalError::Cancelled) => log::line("[Snapshot] Region screenshot cancelled"),
            Err(err) => {
                log::line(format!("[Snapshot] Unable to take a region screenshot: {err}"));
                self.alert("Could Not Take the Screenshot", &err.to_string());
            }
        }
    }
}

/// `texture`'s pixels as a pixbuf (for the image formats GdkPixbuf writes).
fn pixbuf_of(texture: &gdk::Texture) -> Pixbuf {
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    Pixbuf::from_bytes(
        &bytes,
        gtk::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        texture.width(),
        texture.height(),
        i32::try_from(stride).unwrap_or(i32::MAX),
    )
}
