//! xdg-desktop-portal calls: ScreenCast for recording and screenshots, Screenshot for the region
//! screenshot, through `ashpd`. The futures run on
//! the GLib main context; zbus drives D-Bus on its own thread (`async-io`).

use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::OnceLock;

use ashpd::desktop::screencast::{CursorMode, Screencast, SourceType};
use ashpd::desktop::screenshot::Screenshot;
use ashpd::desktop::{PersistMode, ResponseError, Session};

/// What the user is asked to share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Fullscreen and Area (portal source type 1).
    Monitor,
    /// Window (portal source type 2).
    Window,
}

/// Why a portal call gave nothing.
#[derive(Debug)]
pub enum PortalError {
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for PortalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PortalError::Cancelled => f.write_str("cancelled"),
            PortalError::Failed(text) => f.write_str(text),
        }
    }
}

impl From<ashpd::Error> for PortalError {
    fn from(err: ashpd::Error) -> Self {
        match err {
            ashpd::Error::Response(ResponseError::Cancelled) => PortalError::Cancelled,
            other => PortalError::Failed(other.to_string()),
        }
    }
}

/// A running screencast: keep it alive while recording, then [`Cast::close`] it.
pub struct Cast {
    pub fd: OwnedFd,
    pub node: u32,
    /// Logical position and size of a monitor stream, when the portal reports them.
    pub position: Option<(i32, i32)>,
    pub size: Option<(i32, i32)>,
    pub restore_token: Option<String>,
    session: Session<'static, Screencast<'static>>,
    _proxy: Screencast<'static>,
}

impl Cast {
    pub fn raw_fd(&self) -> i32 {
        self.fd.as_raw_fd()
    }

    pub async fn close(self) {
        let _ = self.session.close().await;
    }
}

/// The outcome of [`register`], once it has run.
static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
/// Closed when [`register`] is done: every waiter in [`registered`] wakes at once.
static REGISTERING: OnceLock<async_channel::Receiver<()>> = OnceLock::new();

/// Tell the portal which app this is (`org.freedesktop.host.portal.Registry`), before any other
/// portal call: an unsandboxed process is otherwise taken for the app whose systemd scope it runs
/// in (the terminal, VS Code), or for no app at all. It needs the installed
/// `io.github.iongion.Castrel.desktop`. Call once at startup.
pub fn register() {
    let (done, waiting) = async_channel::bounded::<()>(1);
    if REGISTERING.set(waiting).is_err() {
        return;
    }
    gtk::glib::spawn_future_local(async move {
        let result = register_again().await;
        let _ = REGISTERED.set(result);
        done.close();
    });
}

/// Register again on ashpd's connection, after the portal restarted (it forgets the app id).
pub async fn register_again() -> Result<(), String> {
    let app_id = ashpd::AppID::try_from(crate::app::APP_ID).map_err(|err| err.to_string())?;
    let result = ashpd::register_host_app(app_id).await.map_err(|err| err.to_string());
    match &result {
        Ok(()) => crate::log::line(format!("Portal: registered as {}", crate::app::APP_ID)),
        Err(err) => crate::log::line(format!("Portal: can not register as {}: {err}", crate::app::APP_ID)),
    }
    result
}

/// Wait for [`register`]; true when the portal knows Castrel by its own app id. Returns at once
/// when `register` never ran (the examples).
pub async fn registered() -> bool {
    if let Some(waiting) = REGISTERING.get() {
        let _ = waiting.recv().await;
    }
    REGISTERED.get().is_some_and(Result::is_ok)
}

/// The Screenshot portal, interactive: on GNOME, the shell's own screenshot UI (the Print key's), where
/// the user drags a region over every monitor. The shell copies the picture to the clipboard and keeps
/// its own file; this returns that file's path.
pub async fn region_screenshot() -> Result<PathBuf, PortalError> {
    registered().await;
    let shot = Screenshot::request().interactive(true).send().await?.response()?;
    shot.uri().to_file_path().map_err(|()| PortalError::Failed(format!("not a local file: {}", shot.uri())))
}

/// Ask for one stream of `source`; `hide_cursor` maps to cursor mode hidden (1) else embedded (2).
/// A `restore_token` from an earlier cast skips the dialog when the portal still knows the choice.
pub async fn start_cast(source: Source, hide_cursor: bool, restore_token: Option<String>) -> Result<Cast, PortalError> {
    registered().await;
    let proxy = Screencast::new().await?;
    let session = proxy.create_session().await?;
    let types = match source {
        Source::Monitor => SourceType::Monitor,
        Source::Window => SourceType::Window,
    };
    let cursor = if hide_cursor { CursorMode::Hidden } else { CursorMode::Embedded };
    // A window token restores silently while that window exists (docs/capture.md),
    // so the caller passes one only for "Same window as last time".
    let persist = PersistMode::ExplicitlyRevoked;
    proxy.select_sources(&session, cursor, types.into(), false, restore_token.as_deref(), persist).await?.response()?;
    let streams = proxy.start(&session, None).await?.response()?;
    let stream =
        streams.streams().first().ok_or_else(|| PortalError::Failed("the portal returned no stream".into()))?;
    let (node, position, size) = (stream.pipe_wire_node_id(), stream.position(), stream.size());
    let restore_token = streams.restore_token().map(ToOwned::to_owned);
    let fd = proxy.open_pipe_wire_remote(&session).await?;
    Ok(Cast { fd, node, position, size, restore_token, session, _proxy: proxy })
}
