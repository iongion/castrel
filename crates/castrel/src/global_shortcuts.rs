//! Global shortcuts (`docs/desktop.md`): one GlobalShortcuts portal session for
//! the whole run. The first bind opens the desktop's "Add Keyboard Shortcuts" dialog, so it waits
//! for Set Up on the General page; once the desktop stores the shortcuts, later starts bind them
//! again silently. Activated shortcuts run the window actions (`win.record`, `win.pause`,
//! `win.screenshot`), the same ones the buttons and the keyboard use.

use std::cell::RefCell;
use std::rc::Rc;

use ashpd::desktop::global_shortcuts::{GlobalShortcuts as Portal, NewShortcut, Shortcut};
use ashpd::desktop::{ResponseError, Session};
use castrel_core::shortcuts::{GLOBAL_SHORTCUTS, accelerators, by_id};
use futures_util::StreamExt;
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;
use crate::{log, portal, settings};

/// Castrel's own key: the user set the shortcuts up once.
const SET_UP_KEY: &str = "globalShortcuts";

/// What the General page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No GlobalShortcuts portal on this desktop (or not known yet): no group.
    Unavailable,
    /// The portal does not know Castrel's app id: no installed desktop file.
    NotInstalled,
    /// Never bound, or the shortcuts were removed in the desktop's settings.
    NotSetUp,
    /// The desktop's dialog is open.
    Binding,
    /// Bound: the accelerators of each portal id (none when the user cleared one).
    Bound(Vec<(String, Vec<String>)>),
}

type OnState = Box<dyn Fn(&State)>;

struct Inner {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    portal: RefCell<Option<Rc<Portal<'static>>>>,
    session: RefCell<Option<Rc<Session<'static, Portal<'static>>>>>,
    state: RefCell<State>,
    on_state: RefCell<Vec<OnState>>,
}

#[derive(Clone)]
pub struct GlobalShortcuts(Rc<Inner>);

/// The bound accelerators of each shortcut, from the portal's answer.
fn bound(shortcuts: &[Shortcut]) -> State {
    State::Bound(
        shortcuts
            .iter()
            .map(|shortcut| {
                let accels = accelerators(shortcut.trigger_description()).into_iter().map(str::to_owned).collect();
                (shortcut.id().to_owned(), accels)
            })
            .collect(),
    )
}

/// GNOME keeps each app's shortcuts in dconf: `Some(true)` when all of Castrel's are stored (a
/// bind is then silent), `Some(false)` when some are missing (a bind would open the dialog), `None`
/// on a desktop without that schema.
fn stored_on_gnome() -> Option<bool> {
    let source = gio::SettingsSchemaSource::default()?;
    let schema = source.lookup("org.gnome.settings-daemon.global-shortcuts.application", true)?;
    let path = format!("/org/gnome/settings-daemon/global-shortcuts/{}/", crate::app::APP_ID);
    let stored = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, Some(&path)).value("shortcuts");
    let ids: Vec<String> = (0..stored.n_children())
        .filter_map(|index| stored.child_value(index).try_child_value(0)?.get::<String>())
        .collect();
    Some(GLOBAL_SHORTCUTS.iter().all(|shortcut| ids.iter().any(|id| id == shortcut.id)))
}

/// Settings → Apps → Castrel, where GNOME changes or removes an app's global shortcuts.
fn open_gnome_settings() {
    let command = format!("gnome-control-center applications {}", crate::app::APP_ID);
    let launched = gio::AppInfo::create_from_commandline(&command, None, gio::AppInfoCreateFlags::NONE)
        .and_then(|info| info.launch(&[], None::<&gio::AppLaunchContext>));
    if let Err(err) = launched {
        log::line(format!("Global shortcuts: can not open Settings: {err}"));
    }
}

impl GlobalShortcuts {
    /// Find the portal and bind the stored shortcuts; `on_state` follows every change.
    pub fn start(window: &gtk::ApplicationWindow, on_state: impl Fn(&State) + 'static) -> Self {
        let this = Self(Rc::new(Inner {
            window: window.downgrade(),
            portal: RefCell::default(),
            session: RefCell::default(),
            state: RefCell::new(State::Unavailable),
            on_state: RefCell::new(vec![Box::new(on_state)]),
        }));
        let task = this.clone();
        glib::spawn_future_local(async move { task.connect().await });
        this
    }

    pub fn state(&self) -> State {
        self.0.state.borrow().clone()
    }

    fn set_state(&self, state: State) {
        *self.0.state.borrow_mut() = state.clone();
        for callback in self.0.on_state.borrow().iter() {
            callback(&state);
        }
    }

    /// Register, find the portal, listen, and bind again what the desktop already stores.
    async fn connect(&self) {
        // The registry first: a portal proxy built before it would tie ashpd's connection to the
        // scope's app id.
        let registered = portal::registered().await;
        let portal = match Portal::new().await {
            Ok(portal) => Rc::new(portal),
            Err(err) => {
                log::line(format!("Global shortcuts: not available: {err}"));
                return;
            }
        };
        if !registered {
            self.set_state(State::NotInstalled);
            return;
        }
        *self.0.portal.borrow_mut() = Some(portal.clone());
        self.listen(&portal).await;
        let set_up = settings::bool(settings::MAIN, SET_UP_KEY).unwrap_or(false);
        if stored_on_gnome().unwrap_or(set_up) {
            self.bind().await;
        } else {
            self.set_state(State::NotSetUp);
        }
    }

    /// Activated runs the shortcut's window action; ShortcutsChanged (an edit in Settings) updates
    /// the rows. The portal sends both only to the session's own connection.
    async fn listen(&self, portal: &Portal<'static>) {
        match portal.receive_activated().await {
            Ok(mut activated) => {
                let window = self.0.window.clone();
                glib::spawn_future_local(async move {
                    while let Some(event) = activated.next().await {
                        let (Some(shortcut), Some(window)) = (by_id(event.shortcut_id()), window.upgrade()) else {
                            continue;
                        };
                        log::line(format!("Global shortcut: {}", shortcut.title));
                        let _ = WidgetExt::activate_action(&window, shortcut.action, None);
                    }
                });
            }
            Err(err) => log::line(format!("Global shortcuts: can not listen: {err}")),
        }
        if let Ok(mut changed) = portal.receive_shortcuts_changed().await {
            let this = Rc::downgrade(&self.0);
            glib::spawn_future_local(async move {
                while let Some(event) = changed.next().await {
                    let Some(inner) = this.upgrade() else { return };
                    GlobalShortcuts(inner).set_state(bound(event.shortcuts()));
                }
            });
        }
    }

    /// Set Up on the General page: the first bind, which shows the desktop's dialog.
    pub fn set_up(&self) {
        let this = self.clone();
        glib::spawn_future_local(async move { this.bind().await });
    }

    /// Bind the three shortcuts in a fresh session. GNOME allows one bind per session, and a
    /// Cancel in its dialog spends the session too.
    async fn bind(&self) {
        let Some(portal) = self.0.portal.borrow().clone() else { return };
        self.set_state(State::Binding);
        let old = self.0.session.borrow_mut().take();
        if let Some(old) = old {
            let _ = old.close().await;
        }
        let session = match portal.create_session().await {
            Ok(session) => Rc::new(session),
            Err(err) => return self.failed(&err.to_string()),
        };
        let shortcuts: Vec<NewShortcut> = GLOBAL_SHORTCUTS
            .iter()
            .map(|shortcut| NewShortcut::new(shortcut.id, tr(shortcut.title)).preferred_trigger(Some(shortcut.trigger)))
            .collect();
        let answer = match portal.bind_shortcuts(&session, &shortcuts, None).await {
            Ok(request) => request.response(),
            Err(err) => Err(err),
        };
        match answer {
            Ok(answer) => {
                log::line(format!("Global shortcuts: bound {}", answer.shortcuts().len()));
                settings::set_bool(settings::MAIN, SET_UP_KEY, true);
                settings::save();
                self.watch_closed(&session);
                *self.0.session.borrow_mut() = Some(session);
                self.set_state(bound(answer.shortcuts()));
            }
            // GNOME answers a Cancel in its dialog with response 2 ("other").
            Err(ashpd::Error::Response(ResponseError::Cancelled | ResponseError::Other)) => {
                log::line("Global shortcuts: not added");
                let _ = session.close().await;
                self.set_state(State::NotSetUp);
            }
            Err(err) => {
                let _ = session.close().await;
                self.failed(&err.to_string());
            }
        }
    }

    fn failed(&self, err: &str) {
        log::line(format!("Global shortcuts: {err}"));
        self.set_state(State::NotSetUp);
    }

    /// The portal closes the session when it restarts; it also forgets Castrel's app id then, so
    /// register again and bind again (silent, the desktop keeps the shortcuts).
    fn watch_closed(&self, session: &Rc<Session<'static, Portal<'static>>>) {
        let (this, session) = (Rc::downgrade(&self.0), session.clone());
        glib::spawn_future_local(async move {
            let Ok(mut closed) = session.receive_closed().await else { return };
            if closed.next().await.is_none() {
                return;
            }
            let Some(inner) = this.upgrade() else { return };
            let this = GlobalShortcuts(inner);
            let current = this.0.session.borrow().as_ref().is_some_and(|current| Rc::ptr_eq(current, &session));
            if !current {
                return;
            }
            log::line("Global shortcuts: the portal closed the session");
            this.0.session.borrow_mut().take();
            if portal::register_again().await.is_ok() {
                this.bind().await;
            } else {
                this.set_state(State::NotInstalled);
            }
        });
    }

    /// Change on the General page: the desktop's own settings for Castrel's shortcuts. Portal
    /// version 2 has a dialog for it; GNOME 50 (version 1) keeps them in Settings → Apps.
    pub fn change(&self) {
        let (portal, session) = (self.0.portal.borrow().clone(), self.0.session.borrow().clone());
        glib::spawn_future_local(async move {
            if let (Some(portal), Some(session)) = (portal, session)
                && portal.get_property::<u32>("version").await.is_ok_and(|version| version >= 2)
            {
                if let Err(err) = portal.configure_shortcuts(&session, None, None).await {
                    log::line(format!("Global shortcuts: can not configure: {err}"));
                }
                return;
            }
            open_gnome_settings();
        });
    }

    /// Whether Change has somewhere to go: GNOME's Settings, or the portal's own dialog.
    pub fn can_change() -> bool {
        std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.split(':').any(|name| name == "GNOME"))
    }
}
