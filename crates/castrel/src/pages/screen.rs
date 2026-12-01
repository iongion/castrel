//! The Screencast page body: what to record (Screen, Window, Area),
//! the row for that source, then Sound, Video, Capture and Output as libadwaita rows; `bindings.rs`
//! keeps their INI keys.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use castrel_core::controls::{COUNTDOWN, FRAMES, OPENH264_QUALITY, SECOND_WAIT_BEFORE_RECORDING};
use castrel_core::encoders::{VideoCodec, VideoEncoder};
use castrel_core::formats;
use gtk::{gio, glib};

use super::encoder_row;
use super::source::SourceChoice;
use crate::audio::{self, AudioChange, AudioDevice, AudioKind, AudioWatcher, LevelMeter};
use crate::i18n::tr;
use crate::probe::{self, Probe};
use crate::widgets::{self, Unit};

/// The encoder entry that means "the best one that works".
pub const AUTOMATIC: &str = "Automatic";

/// Whether GStreamer has the element `name`.
pub fn has_element(name: &str) -> bool {
    gst::ElementFactory::find(name).is_some()
}

/// The default recordings folder: the XDG Videos folder, else home.
pub fn default_video_folder() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Videos).unwrap_or_else(glib::home_dir)
}

/// One sound device row: the whole row toggles its switch, and its
/// level bar moves while the device is on and the row is on screen.
struct AudioRow {
    id: String,
    /// PipeWire `node.name`, the settings key.
    device: String,
    row: adw::ActionRow,
    switch: gtk::Switch,
}

pub struct ScreenSettings {
    /// The page body: groups in a clamp, in a scroller.
    pub root: gtk::ScrolledWindow,
    /// What to record: Screen, Window or Area, and the row for it.
    pub choice: SourceChoice,
    sound: adw::PreferencesGroup,
    audio_codec_group: adw::PreferencesGroup,
    pub audio_codec: adw::ComboRow,
    pub separated_tracks: adw::SwitchRow,
    /// Shown as "MP4", "MKV"; `format_suffix` gives the suffix.
    pub format: adw::ComboRow,
    format_suffixes: Vec<&'static str>,
    pub video_codec: adw::ComboRow,
    pub encoder: adw::ComboRow,
    pub quality: adw::SpinRow,
    pub frames: adw::SpinRow,
    pub show_pointer: adw::SwitchRow,
    /// The cursor halo (`cursor`, `castrel_core::halo`), shown while Show Pointer is on.
    pub highlight_pointer: adw::SwitchRow,
    /// `castrel_core::halo::COLOURS`, shown while Highlight Pointer is on.
    pub halo_colour: adw::ComboRow,
    pub countdown: adw::SpinRow,
    pub extra_delay: adw::SpinRow,
    pub hide_window: adw::SwitchRow,
    folder_row: adw::ActionRow,
    folder: RefCell<PathBuf>,
    folder_reset: widgets::ResetSuffix,
    pub formats_row: adw::ActionRow,
    /// The encoder test results, once the probe finished.
    pub probes: RefCell<Vec<Probe>>,
    /// Devices (`node.name`) to switch on when they appear (from settings).
    pending_audio: RefCell<Vec<String>>,
    audio_rows: RefCell<Vec<AudioRow>>,
    audio_watcher: RefCell<Option<AudioWatcher>>,
    /// The folder's free space ("320.8 GB"), as GIO last answered off the UI thread, and whether it is asked now.
    free: RefCell<Option<String>>,
    asking_free: Cell<bool>,
}

impl ScreenSettings {
    pub fn new() -> Rc<Self> {
        // What to record, and the row for that source.
        let choice = SourceChoice::default();

        // Sound: the devices, then the codec rows (on only while a device is on).
        let sound = adw::PreferencesGroup::builder().title(tr("Sound")).build();
        let audio_codec = widgets::combo_row(&tr("Audio Codec"), None, &[]);
        let separated_tracks = widgets::switch_row(&tr("Separate Tracks"), Some(&tr("One track per sound device")));
        widgets::reset_switch(&separated_tracks, false, &tr("Reset"));
        let audio_codec_group = widgets::group(None, &[audio_codec.upcast_ref(), separated_tracks.upcast_ref()]);
        audio_codec_group.set_sensitive(false);

        // Video.
        let format_suffixes: Vec<&'static str> =
            formats::available_formats(has_element).iter().map(|format| format.suffix).collect();
        let labels: Vec<String> = format_suffixes.iter().map(|suffix| suffix.to_uppercase()).collect();
        let format = widgets::combo_row(&tr("Format"), None, &labels.iter().map(String::as_str).collect::<Vec<_>>());
        let video_codec = widgets::combo_row(&tr("Video Codec"), None, &[VideoCodec::H264.name()]);
        let encoder = widgets::combo_row(&tr("Encoder"), Some(&tr("Testing encoders…")), &[AUTOMATIC]);
        encoder.set_sensitive(false);
        let quality = widgets::spin_row_with_reset(
            &tr("Quality"),
            Some(&tr("Lower is sharper, with larger files")),
            OPENH264_QUALITY,
            Unit::Plain,
        );
        let frames = widgets::spin_row_with_reset(&tr("Frame Rate"), None, FRAMES, Unit::Fps);
        let video = widgets::group(
            Some(&tr("Video")),
            &[
                format.upcast_ref(),
                video_codec.upcast_ref(),
                encoder.upcast_ref(),
                quality.upcast_ref(),
                frames.upcast_ref(),
            ],
        );

        // Capture.
        let show_pointer = widgets::switch_row(&tr("Show Pointer"), None);
        show_pointer.set_active(true);
        let highlight_pointer =
            widgets::switch_row(&tr("Highlight Pointer"), Some(&tr("A halo around the pointer in the recording")));
        let colours: Vec<String> = castrel_core::halo::COLOURS.iter().map(|colour| tr(colour)).collect();
        let halo_colour =
            widgets::combo_row(&tr("Halo Colour"), None, &colours.iter().map(String::as_str).collect::<Vec<_>>());
        show_pointer.bind_property("active", &highlight_pointer, "visible").sync_create().build();
        let halo_shown = |show: &adw::SwitchRow, highlight: &adw::SwitchRow, colour: &adw::ComboRow| {
            colour.set_visible(show.is_active() && highlight.is_active());
        };
        halo_shown(&show_pointer, &highlight_pointer, &halo_colour);
        show_pointer.connect_active_notify({
            let (highlight, colour) = (highlight_pointer.clone(), halo_colour.clone());
            move |show| halo_shown(show, &highlight, &colour)
        });
        highlight_pointer.connect_active_notify({
            let (show, colour) = (show_pointer.clone(), halo_colour.clone());
            move |highlight| halo_shown(&show, highlight, &colour)
        });
        let countdown = widgets::spin_row(&tr("Countdown"), None, COUNTDOWN, Unit::SecondsOff);
        let extra_delay = widgets::spin_row(
            &tr("Extra Delay"),
            Some(&tr("Wait after the countdown before the first frame")),
            SECOND_WAIT_BEFORE_RECORDING,
            Unit::Seconds,
        );
        let hide_window = widgets::switch_row(&tr("Hide Window While Recording"), None);
        let capture = widgets::group(
            Some(&tr("Capture")),
            &[
                show_pointer.upcast_ref(),
                highlight_pointer.upcast_ref(),
                halo_colour.upcast_ref(),
                countdown.upcast_ref(),
                extra_delay.upcast_ref(),
                hide_window.upcast_ref(),
            ],
        );
        widgets::group_help(&capture, "help_screencast_countdown");

        // Output.
        let folder_row =
            adw::ActionRow::builder().title(tr("Recordings Folder")).activatable(true).use_markup(false).build();
        folder_row.add_css_class("numeric");
        let folder_reset = widgets::ResetSuffix::new(&folder_row, &tr("Use the Videos Folder"));
        let open = widgets::icon_button("folder-open-symbolic", &tr("Open Recordings Folder"));
        widgets::suffix(&folder_row, &open);
        let formats_row = adw::ActionRow::builder().title(tr("Formats and Encoders")).activatable(true).build();
        widgets::suffix(&formats_row, &gtk::Image::from_icon_name("go-next-symbolic"));
        let output = widgets::group(Some(&tr("Output")), &[folder_row.upcast_ref(), formats_row.upcast_ref()]);

        let root = widgets::settings_column(&[
            choice.sources.upcast_ref(),
            choice.group.upcast_ref(),
            sound.upcast_ref(),
            audio_codec_group.upcast_ref(),
            video.upcast_ref(),
            capture.upcast_ref(),
            output.upcast_ref(),
        ]);

        let settings = Rc::new(ScreenSettings {
            root,
            choice,
            sound,
            audio_codec_group,
            audio_codec,
            separated_tracks,
            format,
            format_suffixes,
            video_codec,
            encoder,
            quality,
            frames,
            show_pointer,
            highlight_pointer,
            halo_colour,
            countdown,
            extra_delay,
            hide_window,
            folder_row,
            folder: RefCell::new(default_video_folder()),
            folder_reset,
            formats_row,
            probes: RefCell::default(),
            pending_audio: RefCell::default(),
            audio_rows: RefCell::default(),
            audio_watcher: RefCell::default(),
            free: RefCell::default(),
            asking_free: Cell::default(),
        });
        settings.wire(&open);
        settings
    }

    /// The format's audio codecs, then what follows from them.
    fn format_changed(&self) {
        let suffix = self.format_suffix();
        let codecs: Vec<&str> =
            formats::available_audio_codecs(&suffix, has_element).iter().map(|codec| codec.name).collect();
        widgets::set_combo_items(&self.audio_codec, &codecs);
        self.refresh_codecs();
    }

    /// The folder dialog; the folder picked becomes the recordings folder.
    fn pick_folder(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder().title(tr("Recordings Folder")).modal(true).build();
        dialog.set_initial_folder(Some(&gio::File::for_path(self.folder())));
        let picked = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |result: Result<gio::File, glib::Error>| {
                if let Some(path) = result.ok().and_then(|folder| folder.path()) {
                    this.set_folder(path);
                }
            }
        );
        dialog.select_folder(widgets::window_of(&self.folder_row).as_ref(), None::<&gio::Cancellable>, picked);
    }

    fn wire(self: &Rc<Self>, open: &gtk::Button) {
        // The format offers its audio codecs.
        self.format_changed();
        self.format.connect_selected_notify(widgets::while_alive(self, |this| this.format_changed()));
        self.video_codec.connect_selected_notify(widgets::while_alive(self, |this| this.refresh_encoders()));
        self.encoder.connect_selected_notify(widgets::while_alive(self, |this| this.update_encoder_subtitle()));

        // The folder: pick it, open it, reset it; its free space every second.
        self.folder_row.connect_activated(widgets::while_alive(self, |this| this.pick_folder()));
        open.connect_clicked(widgets::while_alive(self, |this| widgets::open_folder(&this.folder_row, &this.folder())));
        self.folder_reset
            .button
            .connect_clicked(widgets::while_alive(self, |this| this.set_folder(default_video_folder())));
        self.update_folder_row();
        glib::timeout_add_local(
            std::time::Duration::from_secs(1),
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    this.update_folder_row();
                    glib::ControlFlow::Continue
                }
            ),
        );

        // Sound devices come and go (PipeWire).
        let this = Rc::downgrade(self);
        let watcher = audio::watch(move |change| {
            let Some(this) = this.upgrade() else { return };
            match change {
                AudioChange::Added(device) => this.add_audio_row(device),
                AudioChange::Removed(id) => {
                    let removed = {
                        let mut rows = this.audio_rows.borrow_mut();
                        rows.iter().position(|row| row.id == id).map(|index| rows.remove(index))
                    };
                    if let Some(removed) = removed {
                        this.sound.remove(&removed.row);
                    }
                    this.audio_selection_changed();
                }
            }
        });
        *self.audio_watcher.borrow_mut() = watcher;
    }

    fn add_audio_row(self: &Rc<Self>, device: AudioDevice) {
        if device.id.is_empty() || self.audio_rows.borrow().iter().any(|row| row.id == device.id) {
            return;
        }
        // One line, ellipsized; the full name in the tooltip (HDMI outputs have long names).
        let row = adw::ActionRow::builder().title(&device.description).title_lines(1).use_markup(false).build();
        row.set_tooltip_text(Some(&format!("{}\nID: {}\nDevice: {}", device.description, device.id, device.device)));
        row.add_prefix(&gtk::Image::from_icon_name(match device.kind {
            AudioKind::Source => "audio-input-microphone-symbolic",
            AudioKind::Playback => "audio-speakers-symbolic",
        }));
        let bar = widgets::level_bar(&device.description);
        widgets::suffix(&row, &bar);
        let switch = gtk::Switch::new();
        widgets::suffix(&row, &switch);
        row.set_activatable_widget(Some(&switch));

        // The meter runs while the device is on and its row is on screen.
        let meter: Rc<RefCell<Option<LevelMeter>>> = Rc::default();
        let update_meter = {
            let (id, switch, row, bar) = (device.id.clone(), switch.clone(), row.downgrade(), bar.downgrade());
            move || {
                let wanted = switch.is_active() && row.upgrade().is_some_and(|row| row.is_mapped());
                if wanted == meter.borrow().is_some() {
                    return;
                }
                if wanted {
                    let bar = bar.clone();
                    *meter.borrow_mut() = LevelMeter::start(&id, move |value| {
                        if let Some(bar) = bar.upgrade() {
                            bar.set_value(value);
                        }
                    });
                } else {
                    meter.borrow_mut().take();
                    if let Some(bar) = bar.upgrade() {
                        bar.set_value(0.0);
                    }
                }
            }
        };
        let update_meter = Rc::new(update_meter);
        for signal in ["map", "unmap"] {
            let update_meter = update_meter.clone();
            row.connect_local(signal, false, move |_| {
                update_meter();
                None
            });
        }
        switch.connect_active_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                update_meter();
                this.audio_selection_changed();
            }
        ));
        if self.pending_audio.borrow().contains(&device.device) {
            switch.set_active(true);
        }
        self.sound.add(&row);
        self.audio_rows.borrow_mut().push(AudioRow { id: device.id, device: device.device, row, switch });
    }

    /// The format's suffix ("mp4").
    pub fn format_suffix(&self) -> String {
        self.format_suffixes
            .get(self.format.selected() as usize)
            .map_or_else(|| formats::DEFAULT_FORMAT.to_owned(), |suffix| (*suffix).to_owned())
    }

    pub fn select_format(&self, suffix: &str) {
        if let Some(index) = self.format_suffixes.iter().position(|known| *known == suffix) {
            self.format.set_selected(index as u32);
        }
    }

    /// The recordings folder.
    pub fn folder(&self) -> PathBuf {
        self.folder.borrow().clone()
    }

    pub fn set_folder(self: &Rc<Self>, folder: PathBuf) {
        *self.folder.borrow_mut() = folder;
        self.free.borrow_mut().take();
        self.update_folder_row();
    }

    /// "~/Videos · 320.8 GB free", then the free space asked again.
    fn update_folder_row(self: &Rc<Self>) {
        let folder = self.folder();
        let mut text = widgets::tilde(&folder);
        if let Some(free) = self.free_space() {
            text.push_str(&format!(" · {}", tr("{} free").replace("{}", &free)));
        }
        self.folder_row.set_subtitle(&text);
        self.folder_reset.show(folder != default_video_folder());
        self.ask_free_space(folder);
    }

    /// Ask GIO for `folder`'s free space off the UI thread (a hung network mount never freezes the window); one
    /// question at a time.
    fn ask_free_space(self: &Rc<Self>, folder: PathBuf) {
        if self.asking_free.replace(true) {
            return;
        }
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let info = gio::File::for_path(&folder)
                .query_filesystem_info_future("filesystem::free", glib::Priority::DEFAULT)
                .await;
            let Some(this) = this.upgrade() else { return };
            this.asking_free.set(false);
            // A folder changed meanwhile gets its own answer on the next update.
            if this.folder() == folder {
                let free = info.ok().map(|info| glib::format_size(info.attribute_uint64("filesystem::free")));
                *this.free.borrow_mut() = free.map(|free| free.to_string());
            }
        });
    }

    /// Free space in the recordings folder, as "320.8 GB", as last asked.
    pub fn free_space(&self) -> Option<String> {
        self.free.borrow().clone()
    }

    /// Take the encoder test results and offer what works.
    pub fn set_probes(&self, probes: Vec<Probe>) {
        *self.probes.borrow_mut() = probes;
        self.refresh_codecs();
    }

    /// Codecs with at least one working encoder.
    fn refresh_codecs(&self) {
        let suffix = self.format_suffix();
        let probes = self.probes.borrow();
        let codecs: Vec<&str> = match formats::find(&suffix) {
            Some(format) if !probes.is_empty() => format
                .video
                .iter()
                .filter(|codec| !probe::usable(&probes, **codec).is_empty())
                .map(|codec| codec.name())
                .collect(),
            _ => vec![VideoCodec::H264.name()],
        };
        drop(probes);
        widgets::set_combo_items(&self.video_codec, &codecs);
        self.video_codec.set_sensitive(codecs.len() > 1);
        self.refresh_encoders();
    }

    fn refresh_encoders(&self) {
        let codec = self.codec();
        let probes = self.probes.borrow();
        encoder_row::offer(&self.encoder, &probe::usable(&probes, codec), !probes.is_empty());
        drop(probes);
        self.update_encoder_subtitle();
    }

    /// The selected video codec.
    pub fn codec(&self) -> VideoCodec {
        widgets::combo_text(&self.video_codec).and_then(|name| VideoCodec::from_name(&name)).unwrap_or(VideoCodec::H264)
    }

    pub fn select_codec(&self, name: &str) {
        widgets::select_combo_text(&self.video_codec, name);
    }

    /// The encoder that will record, and its test result: the pinned one, else the best usable.
    pub fn chosen_encoder(&self) -> Option<(&'static VideoEncoder, Probe)> {
        let probes = self.probes.borrow();
        encoder_row::chosen(&self.encoder, &probe::usable(&probes, self.codec()))
    }

    /// The settings value: Automatic, or the pinned encoder.
    pub fn saved_encoder(&self) -> String {
        encoder_row::saved(&self.encoder, self.chosen_encoder())
    }

    /// Under the Encoder row: what Automatic picked, or why there is nothing.
    fn update_encoder_subtitle(&self) {
        let none = tr("No working encoder");
        encoder_row::show_choice(&self.encoder, self.chosen_encoder(), &self.probes.borrow(), &none);
    }

    /// Pin the encoder `element`, or Automatic.
    pub fn select_encoder(&self, element: &str) {
        encoder_row::select(&self.encoder, element);
    }

    pub fn audio_codec_name(&self) -> String {
        widgets::combo_text(&self.audio_codec).unwrap_or_default()
    }

    /// `object.serial` of each device that is on, in list order.
    pub fn selected_audio_ids(&self) -> Vec<String> {
        self.audio_rows.borrow().iter().filter(|row| row.switch.is_active()).map(|row| row.id.clone()).collect()
    }

    /// Every listed device's `node.name` and whether it is on.
    pub fn audio_selection(&self) -> Vec<(String, bool)> {
        self.audio_rows.borrow().iter().map(|row| (row.device.clone(), row.switch.is_active())).collect()
    }

    /// Switch these devices on now and when they appear.
    pub fn select_audio(&self, devices: Vec<String>) {
        for row in self.audio_rows.borrow().iter() {
            if devices.contains(&row.device) {
                row.switch.set_active(true);
            }
        }
        *self.pending_audio.borrow_mut() = devices;
    }

    fn audio_selection_changed(&self) {
        let any = self.audio_rows.borrow().iter().any(|row| row.switch.is_active());
        self.audio_codec_group.set_sensitive(any);
    }
}
