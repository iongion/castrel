//! Recording straight from mutter (GNOME), without the portal's dialog:
//! `org.gnome.Mutter.ScreenCast` `RecordWindow` with no `window-id` records the window that has the
//! keyboard focus, so "click the window, then Record" picks it without the portal list
//! (docs/capture.md); `RecordMonitor` records the monitor that holds the
//! record area, wherever it was dragged.
//!
//! The API is private to GNOME and may gain a caller check one day; every failure here sends the
//! caller back to the portal. The Flatpak reaches it through its `--talk-name=org.gnome.Mutter.ScreenCast`.

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

/// The oldest API version whose `RecordWindow` records the focused window without an id.
pub const MIN_VERSION: i32 = 4;

#[zbus::proxy(
    interface = "org.gnome.Mutter.ScreenCast",
    default_service = "org.gnome.Mutter.ScreenCast",
    default_path = "/org/gnome/Mutter/ScreenCast"
)]
trait ScreenCast {
    fn create_session(&self, properties: HashMap<&str, Value<'_>>) -> zbus::Result<OwnedObjectPath>;

    #[zbus(property)]
    fn version(&self) -> zbus::Result<i32>;
}

#[zbus::proxy(interface = "org.gnome.Mutter.ScreenCast.Session", default_service = "org.gnome.Mutter.ScreenCast")]
trait Session {
    fn start(&self) -> zbus::Result<()>;
    fn stop(&self) -> zbus::Result<()>;
    fn record_window(&self, properties: HashMap<&str, Value<'_>>) -> zbus::Result<OwnedObjectPath>;
    fn record_monitor(&self, connector: &str, properties: HashMap<&str, Value<'_>>) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(interface = "org.gnome.Mutter.ScreenCast.Stream", default_service = "org.gnome.Mutter.ScreenCast")]
trait Stream {
    #[zbus(signal, name = "PipeWireStreamAdded")]
    fn pipe_wire_stream_added(&self, node_id: u32) -> zbus::Result<()>;

    #[zbus(property)]
    fn parameters(&self) -> zbus::Result<HashMap<String, OwnedValue>>;
}

/// Why a mutter stream did not start.
#[derive(Debug)]
pub enum MutterError {
    /// No window had the focus (a click on the top bar or nothing at all): pick again.
    NoWindow,
    /// mutter is not there, too old, or refused: use the portal.
    Unavailable(String),
}

impl std::fmt::Display for MutterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MutterError::NoWindow => f.write_str("no window has the focus"),
            MutterError::Unavailable(reason) => f.write_str(reason),
        }
    }
}

impl From<zbus::Error> for MutterError {
    fn from(err: zbus::Error) -> Self {
        match &err {
            zbus::Error::MethodError(_, Some(message), _) if message.to_lowercase().contains("not found") => {
                MutterError::NoWindow
            }
            _ => MutterError::Unavailable(err.to_string()),
        }
    }
}

/// What mutter records.
enum Target<'a> {
    FocusedWindow,
    /// A monitor by connector ("DP-4").
    Monitor(&'a str),
}

/// A running window or monitor stream; keep it for the whole recording, then
/// [`MutterCast::close`].
pub struct MutterCast {
    pub node: u32,
    /// The window's or monitor's size in stream pixels when the stream started.
    pub size: Option<(i32, i32)>,
    session: SessionProxy<'static>,
    _connection: zbus::Connection,
}

impl MutterCast {
    /// Record the focused window; `hide_cursor` maps to cursor mode hidden (0) else embedded (1).
    pub async fn record_focused(hide_cursor: bool) -> Result<Self, MutterError> {
        Self::record(Target::FocusedWindow, if hide_cursor { 0 } else { 1 }, true).await
    }

    /// Record the monitor `connector`, the same stream the portal gives for that monitor.
    pub async fn record_monitor(connector: &str, hide_cursor: bool) -> Result<Self, MutterError> {
        Self::record(Target::Monitor(connector), if hide_cursor { 0 } else { 1 }, true).await
    }

    /// A side stream of the monitor `connector` in metadata cursor mode (2), read only for the
    /// pointer's position (`cursor`, the halo); not a recording, so no second recording indicator.
    pub async fn pointer_of_monitor(connector: &str) -> Result<Self, MutterError> {
        Self::record(Target::Monitor(connector), 2, false).await
    }

    async fn record(target: Target<'_>, cursor_mode: u32, recording: bool) -> Result<Self, MutterError> {
        let connection = zbus::Connection::session().await?;
        let screen_cast = ScreenCastProxy::new(&connection).await?;
        let version = screen_cast.version().await?;
        if matches!(target, Target::FocusedWindow) && version < MIN_VERSION {
            return Err(MutterError::Unavailable(format!("mutter ScreenCast API {version} is too old")));
        }
        let session_path = screen_cast.create_session(HashMap::new()).await?;
        let session = SessionProxy::builder(&connection).path(session_path)?.build().await?;
        let properties =
            HashMap::from([("cursor-mode", Value::from(cursor_mode)), ("is-recording", Value::from(recording))]);
        let recorded = match target {
            Target::FocusedWindow => session.record_window(properties).await,
            Target::Monitor(connector) => session.record_monitor(connector, properties).await,
        };
        let stream_path = match recorded {
            Ok(path) => path,
            Err(err) => {
                let _ = session.stop().await;
                return Err(err.into());
            }
        };
        let stream = StreamProxy::builder(&connection).path(stream_path)?.build().await?;
        // mutter emits the node during Start, so listen first.
        let mut added = stream.receive_pipe_wire_stream_added().await?;
        session.start().await?;
        let node = match gtk::glib::future_with_timeout(Duration::from_secs(5), added.next()).await {
            Ok(Some(signal)) => signal.args()?.node_id,
            _ => {
                let _ = session.stop().await;
                return Err(MutterError::Unavailable("mutter sent no PipeWire stream within 5 s".into()));
            }
        };
        let size = stream.parameters().await.ok().and_then(|parameters| {
            let value = parameters.get("size")?.try_clone().ok()?;
            <(i32, i32)>::try_from(value).ok()
        });
        Ok(Self { node, size, session, _connection: connection })
    }

    pub async fn close(self) {
        let _ = self.session.stop().await;
    }
}
