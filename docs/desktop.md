# Desktop integration

How Castrel talks to the desktop: portals, its app id, global shortcuts, the keyring, the status icon, settings and
the log. Code: `app.rs`, `portal.rs`, `global_shortcuts.rs`, `castrel-core/src/shortcuts.rs`, `keyring.rs`, `tray.rs`,
`feedback.rs`, `notify.rs`, `settings.rs`, `bindings.rs`, `log.rs`, `i18n.rs`.

## App id and registration

- App id `io.github.iongion.Castrel`; binary and crate `castrel`, core crate `castrel-core`.
- The portal needs to know which app calls it. Unsandboxed, Castrel registers its id
  (`ashpd::register_host_app`, `org.freedesktop.host.portal.Registry`) at start-up, before any other portal call on
  ashpd's connection: registering later fails, and GTK's own registration covers only GTK's connection.
- Registration needs the installed `io.github.iongion.Castrel.desktop`; without it the portal guesses from the
  launcher's systemd scope (a terminal's or an editor's id) or refuses. Castrel then turns global shortcuts off rather
  than bind them under a borrowed id.
- ScreenCast restore tokens belong to the id the portal saw when it issued them.

## Global shortcuts

- GlobalShortcuts portal, one long-lived session. GNOME 50 implements version 1: bind, list, the activation and
  change signals; no `ConfigureShortcuts`.
- Three ids, never renamed: `start-stop` (Super+Alt+R, KDE Spectacle's screen recording), `pause-resume`
  (Super+Alt+P), `screenshot` (Super+Print). They fire while other apps have the focus, so they keep off GNOME's
  Print, Shift+Print, Alt+Print, Super+Shift+S, Ctrl+Shift+Alt+R and Super+Alt+S, and off the Ctrl letters apps
  use. Triggers are written in the shortcuts-spec form (`LOGO+ALT+r`, uppercase modifiers, keysym names).
- The defaults apply when a shortcut is first set up; ones already stored stay until changed in Settings.
- The first bind shows GNOME Settings' Add Keyboard Shortcuts dialog, so it happens only from General › Global
  Shortcuts › Set Up. Later starts bind silently (every id stored).
- Cancel spends the session (GNOME marks it bound before the dialog): a new session for the next try.
- Activations run the window actions `win.record`, `win.pause`, `win.screenshot`, as the buttons do. Users change
  them in Settings › Apps › Castrel, and the rows follow `ShortcutsChanged`.
- The Keyboard Shortcuts dialog lists them first, under From Any App: as bound, or the defaults marked "Not set up
  yet" until Set Up.
- No portal (non-GNOME without it, X11): the group is hidden, and so is the dialog's section.

## Keyring

- Broadcast secrets (stream key, SRT passphrase, SRT stream ID, a URL that carries credentials) through oo7: Secret
  Service on the host, the Secret
  portal in a sandbox. Items carry `application = <app id>` and Castrel's own secret name.

## Status icon and notifications

- ksni (StatusNotifierItem) on its own thread; its picture follows the state (the ghost,
  `io.github.iongion.Castrel-symbolic`, while idle); menu: Start, Pause or Resume, Stop Recording, Take Screenshot,
  Screenshot of a Region, Show or Hide Camera, Show Castrel, Quit. Clicks come back to the GTK thread through a channel. Off with General ›
  Show Status Icon.
- Close to the Status Icon (`closeToStatusIcon`, on): while the icon is shown, closing the window hides it and Castrel
  keeps running, a recording or broadcast too; a notification says so the first time in a run. Quit (Ctrl+Q, the
  icon's Quit) and the language Restart end Castrel (`app::quit`), asking first while recording; Cancel takes the
  quit back. Without an icon (turned off, or no status icon host) closing quits: a start still waiting (share dialog,
  pick, countdown) is cancelled, and a stopping recording closes once its file is complete.
- Notifications through `gio::Notification` while the window is hidden ([interface](interface.md#feedback)).

## Help

- Help buttons open the website's pages (`https://iongion.github.io/castrel/help/<page>/`) in the system browser
  (`gtk::UriLauncher`); no web view, no WebKit.

## Settings

- `~/.config/castrel/castrel.ini` (`glib::user_config_dir`): controls under group `castrel`, the area under
  `AreaScreencast_wl`.
- Key names are stable: a widget may change, its key does not, so every existing settings file keeps working
  (`bindings.rs` lists them; Castrel's newer settings use their own keys, such as `checkBoxBroadcastDynamicBitrate`).
- Sound devices are keyed by PipeWire `node.name`, which stays the same between starts.
- Reset All Settings at Next Start clears the file on the next launch.

## Log

- One file per run in `~/.config/castrel/log`; the Log page follows it; About attaches it as debug info.
- Secrets never reach it ([broadcast](broadcast.md#secrets)).

## Translations

- 80 catalogs in `crates/castrel/po`, compiled into a lookup table by `build.rs`; `tr` looks strings up at run time.
- Labels renamed to GNOME wording keep their older translations through an alias table (`i18n.rs`).
- libadwaita mirrors rows and toggle groups for right-to-left languages; hand-drawn labels use Pango.
