//! The status notifier (systray) icon: its picture follows the
//! state; the menu has Start, Pause or Resume and Stop Recording, then Take Screenshot, Screenshot
//! of a Region and Show or Hide Camera, then Show Castrel and Quit. ksni serves it on its own thread; menu clicks come back
//! to the GTK thread through a channel.

use std::rc::Rc;

use ksni::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};

use crate::controller::{Controller, Phase};
use crate::log;

/// What a tray menu entry asks for.
#[derive(Clone, Copy, Debug)]
pub enum Command {
    Start,
    Stop,
    /// Pause, or Resume while paused.
    Pause,
    Snapshot,
    /// A region dragged in the system's screenshot UI.
    RegionSnapshot,
    /// Show or hide the camera window.
    Camera,
    Show,
    Exit,
}

struct CastrelTray {
    phase: Phase,
    camera: bool,
    commands: async_channel::Sender<Command>,
}

impl CastrelTray {
    fn item(&self, label: &str, icon: &str, enabled: bool, command: Command) -> MenuItem<Self> {
        StandardItem {
            label: crate::i18n::tr(label),
            icon_name: icon.into(),
            enabled,
            activate: Box::new(move |tray: &mut Self| {
                let _ = tray.commands.try_send(command);
            }),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for CastrelTray {
    fn id(&self) -> String {
        crate::app::APP_ID.into()
    }

    fn title(&self) -> String {
        match self.phase {
            Phase::Recording => format!("Castrel — {}", crate::i18n::tr("Recording")),
            Phase::Paused => format!("Castrel — {}", crate::i18n::tr("Paused")),
            Phase::Broadcasting => format!("Castrel — {}", crate::i18n::tr("Broadcasting")),
            _ => "Castrel".into(),
        }
    }

    fn icon_name(&self) -> String {
        match self.phase {
            Phase::Recording => "media-record-symbolic".into(),
            Phase::Paused => "media-playback-pause-symbolic".into(),
            Phase::Broadcasting => "network-wireless-hotspot-symbolic".into(),
            // The ghost (data/icons/hicolor/symbolic), as installs and `make desktop-entry` put it.
            _ => format!("{}-symbolic", crate::app::APP_ID),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.commands.try_send(Command::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let idle = self.phase == Phase::Idle;
        let live = matches!(self.phase, Phase::Recording | Phase::Paused);
        let (pause, pause_icon) = if self.phase == Phase::Paused {
            ("Resume Recording", "media-playback-start-symbolic")
        } else {
            ("Pause Recording", "media-playback-pause-symbolic")
        };
        let camera = if self.camera { "Hide Camera" } else { "Show Camera" };
        vec![
            self.item("Start Recording", "media-record-symbolic", idle, Command::Start),
            self.item(pause, pause_icon, live, Command::Pause),
            self.item("Stop Recording", "media-playback-stop-symbolic", live, Command::Stop),
            MenuItem::Separator,
            self.item("Take Screenshot", "camera-photo-symbolic", idle, Command::Snapshot),
            self.item("Screenshot of a Region", "edit-select-symbolic", idle, Command::RegionSnapshot),
            self.item(camera, "camera-web-symbolic", true, Command::Camera),
            MenuItem::Separator,
            self.item("Show Castrel", "", true, Command::Show),
            self.item("Quit", "", true, Command::Exit),
        ]
    }
}

/// A running tray icon; drop it to remove the icon.
pub struct Tray {
    handle: ksni::Handle<CastrelTray>,
}

impl Drop for Tray {
    fn drop(&mut self) {
        // The request is sent at once; no need to wait for it to finish.
        drop(self.handle.shutdown());
    }
}

impl Tray {
    /// The Show or Hide Camera item follows the camera window.
    pub fn set_camera(&self, on: bool) {
        let handle = self.handle.clone();
        gtk::glib::spawn_future_local(async move {
            handle.update(|tray| tray.camera = on).await;
        });
    }

    /// The icon follows the controller's phase (one listener, kept by the window for every tray it shows).
    pub fn set_phase(&self, phase: Phase) {
        let handle = self.handle.clone();
        gtk::glib::spawn_future_local(async move {
            handle.update(|tray| tray.phase = phase).await;
        });
    }

    /// Show the icon; commands go to `controller` and `on_command` (Camera, Show, Exit). In a sandbox the
    /// item takes no well-known D-Bus name (Flatpak's bus proxy refuses it) and registers by its connection.
    pub async fn spawn(controller: &Rc<Controller>, on_command: impl Fn(Command) + 'static) -> Option<Self> {
        let (sender, receiver) = async_channel::unbounded();
        let tray = CastrelTray { phase: controller.phase(), camera: false, commands: sender };
        let sandboxed = ashpd::is_sandboxed().await;
        let handle = match tray.disable_dbus_name(sandboxed).spawn().await {
            Ok(handle) => handle,
            Err(err) => {
                log::line(format!("Systray: Not supported ({err})"));
                return None;
            }
        };
        log::line("Systray: Supported");
        let weak = Rc::downgrade(controller);
        gtk::glib::spawn_future_local(async move {
            while let Ok(command) = receiver.recv().await {
                let Some(controller) = weak.upgrade() else { break };
                match command {
                    Command::Start => controller.start(),
                    Command::Stop => controller.stop(),
                    Command::Pause => controller.toggle_pause(),
                    Command::Snapshot => controller.take_snapshot(),
                    Command::RegionSnapshot => controller.take_region_snapshot(),
                    Command::Camera | Command::Show | Command::Exit => on_command(command),
                }
            }
        });
        Some(Self { handle })
    }
}
