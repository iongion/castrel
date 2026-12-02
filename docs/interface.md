# Interface

Castrel is a libadwaita app that follows the GNOME HIG. These rules shape every page; [guidelines](guidelines.md)
says how to apply them in code.

## Window and navigation

- `adw::NavigationSplitView`: a sidebar of pages (Screencast, Broadcast, Screenshot, Camera, Log, General) and one
  content pane; collapses below 400 sp.
- Settings live in the body of each page: no Preferences dialog, no expanders, no utility pane.
- Sidebar header: Take Screenshot (start), main menu (end: Keyboard Shortcuts, About Castrel; no Quit).
- Title "Castrel"; the version is in About only.
- Primary windows resize; secondary ones are modal to the main window.

## Rows

- Every setting is a row in an `adw::PreferencesGroup`, the groups in a column clamped to 600 px (`widgets::group`,
  `widgets::settings_column`).
- Number → `adw::SpinRow` with units ("25 fps", "3 s", "Off" at 0); `widgets::spin_row` turns numeric input off so
  units parse.
- Three or more choices → `adw::ComboRow` (searchable for language and image format); two or three short ones →
  `adw::ToggleGroup`; on/off → `adw::SwitchRow`; live values (camera zoom, size) → a row with a `gtk::Scale`.
- Reset: a flat `edit-undo-symbolic` suffix, shown only while the value differs from its default, always last.
- Help: a flat `help-browser-symbolic` button in the group header, opening the website's page for that group.
- Suffixes are vertically centred; one control per row, two at most.

## Running pages

- Capture pages share `widgets::Stages`: the settings, a spinner while the system dialog or the window pick waits,
  the running view, a spinner while the file closes or the stream stops.
- Bottom bar: one pill, `suggested-action` Start (or Testing Encoders… while the encoder test runs; a start from a
  shortcut, the status icon or the area toolbar meanwhile gets a "Start again in a moment" toast); while running,
  `destructive-action` Stop and, for recordings, a round Pause toggle.
- Running view: `widgets::LiveStatus` (a red dot while active, the state word, the time in `title-1 numeric`, a line
  under it), then the page's own rows.
- Start stays off with a reason: no working encoder (banner with Details), the other capture running (banner), an
  invalid destination (the field turns `error`).

## Feedback

| Event | Window on screen | Window hidden |
| --- | --- | --- |
| Recording saved | Toast with Show in Folder | Notification with Open and Show in Folder; a click opens it |
| Screenshot saved | Toast with Show in Folder | Notification with Open Folder; a click shows it in its folder |
| Recording or broadcast failed | `adw::AlertDialog`, Close | Notification; the alert shows when the window returns |
| Area on another monitor | Alert with Cancel and Try Again | — |
| Link lost or back | Toast | — |
| No working encoder | Banner with Details | — |
| Language changed | Banner with Restart | — |
| Page images saved | Toast with Open Folder | — |
| Portal dialog cancelled | Log only | — |

## Overlays

- Area: white frame with a thin dark outline, white round handles, a move disc with the size pill, a floating toolbar
  (Record, Reset the Area, Close the Area); while recording, a red frame outside the recorded area and a pill with the
  time.
- Countdown: an `osd` disc with an accent ring and the seconds, Cancel under it, on the area's or the window's
  monitor.
- Window pick card: an `osd` card at the top centre, then the picked window's size, the countdown and Pick Again.
- Colours come from the style manager (accent, dark, high contrast), never fixed RGB; hand-drawn labels use Pango.
  One exception: the area frame sits over other apps' content in any theme, so it keeps the fixed osd colours (white
  line and handles with a dark outline and shadow, osd pills, Adwaita's destructive red while recording); a pressed
  handle takes the accent.

## Writing and icons

- Header capitalization for titles, buttons, switches, menu items and tooltips; sentence case for subtitles and body
  text; "…" only when more input follows; no trailing periods.
- User terms ("Recordings Folder", "Frame Rate"), `×` in sizes, a narrow no-break space before units.
- Adwaita symbolic icon names; Castrel's own symbolic SVGs only for shapes Adwaita lacks (camera rectangle, circle,
  ellipse), listed in About's Icons section. No bitmaps.
- Every header-bar control has a tooltip; icon-only buttons have accessible names.
- Renamed labels keep their translations through the alias table in `i18n.rs`.

## Keyboard

- Ctrl+R start and stop, Ctrl+K pause, Ctrl+Shift+S screenshot, Ctrl+1/2/3 source, Ctrl+comma, Ctrl+? (Keyboard
  Shortcuts dialog), Ctrl+W, Ctrl+Q; Escape cancels the countdown and the pick.
- Overlays never get the keyboard: every key path (Escape, arrow nudge) runs in the main window.
- On the Camera page, Tab focuses the presenter tile. Arrows step between anchors, Shift with arrows slides
  along the edge, and Home and End go to its ends. The Position row offers the same anchors and Size works
  with the keyboard.
