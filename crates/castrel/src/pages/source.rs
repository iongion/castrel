//! What a capture shows: the Screen | Window | Area toggle and the row for the chosen source (the
//! Monitor, the Window pick, the Area's size). The Screencast and Screenshot pages each have one.

use std::cell::Cell;

use adw::prelude::*;

use crate::i18n::tr;
use crate::widgets;

/// What the capture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Screen,
    Window,
    Area,
}

impl SourceKind {
    /// The toggle's name in the source group.
    pub fn name(self) -> &'static str {
        match self {
            SourceKind::Screen => "screen",
            SourceKind::Window => "window",
            SourceKind::Area => "area",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "window" => SourceKind::Window,
            "area" => SourceKind::Area,
            _ => SourceKind::Screen,
        }
    }
}

/// How the Window source picks its window, in the order of its combo row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPick {
    /// Click the window, then Record on the pick card (mutter; GNOME).
    Click,
    /// The portal's window list.
    List,
    /// The portal with the saved restore token: the same window, without asking.
    Same,
}

const WINDOW_PICKS: [&str; 3] = ["Click a Window", "Choose From a List", "Same Window as Last Time"];

/// The source toggle and the row for the chosen source.
pub struct SourceChoice {
    pub sources: adw::ToggleGroup,
    monitor: adw::ActionRow,
    /// Forget the monitor shared last time, so the next start asks again.
    pub monitor_forget: gtk::Button,
    /// The system dialog shares an area too (KDE Plasma 6).
    screen_or_area: Cell<bool>,
    pub window_pick: adw::ComboRow,
    area: adw::ActionRow,
    pub area_reset: gtk::Button,
    /// The rows' group, under the toggle.
    pub group: adw::PreferencesGroup,
}

impl Default for SourceChoice {
    fn default() -> Self {
        let sources = adw::ToggleGroup::builder().homogeneous(true).build();
        sources.add_css_class("round");
        for (kind, icon, label) in [
            (SourceKind::Screen, "video-display-symbolic", "Screen"),
            (SourceKind::Window, "castrel-window-symbolic", "Window"),
            (SourceKind::Area, "castrel-area-symbolic", "Area"),
        ] {
            sources.add(adw::Toggle::builder().name(kind.name()).icon_name(icon).label(tr(label)).build());
        }
        sources.set_active_name(Some(SourceKind::Screen.name()));

        // The row for the chosen source.
        let monitor =
            adw::ActionRow::builder().title(tr("Monitor")).subtitle(tr("Chosen in the system dialog")).build();
        let monitor_forget = widgets::icon_button("view-refresh-symbolic", &tr("Choose Another Monitor"));
        monitor_forget.set_visible(false);
        widgets::suffix(&monitor, &monitor_forget);
        let picks: Vec<String> = WINDOW_PICKS.iter().map(|text| tr(text)).collect();
        let window_pick =
            widgets::combo_row(&tr("Window"), None, &picks.iter().map(String::as_str).collect::<Vec<_>>());
        let area = adw::ActionRow::builder()
            .title(tr("Area"))
            .subtitle(tr("Drag the frame on the screen, or its handles"))
            .build();
        let area_reset = widgets::icon_button("edit-undo-symbolic", &tr("Centre the Area"));
        widgets::suffix(&area, &area_reset);
        let group = widgets::group(None, &[monitor.upcast_ref(), window_pick.upcast_ref(), area.upcast_ref()]);
        let rows = (monitor.clone(), window_pick.clone(), area.clone());
        show_rows(kind_of(&sources), &rows);
        sources.connect_active_name_notify(move |sources| show_rows(kind_of(sources), &rows));
        Self {
            sources,
            monitor,
            monitor_forget,
            screen_or_area: Cell::new(false),
            window_pick,
            area,
            area_reset,
            group,
        }
    }
}

impl SourceChoice {
    pub fn source(&self) -> SourceKind {
        kind_of(&self.sources)
    }

    pub fn set_source(&self, source: SourceKind) {
        if self.sources.toggle_by_name(source.name()).is_some() {
            self.sources.set_active_name(Some(source.name()));
        }
    }

    /// The chosen way to pick a window.
    pub fn window_pick(&self) -> WindowPick {
        match self.window_pick.selected() {
            1 => WindowPick::List,
            2 => WindowPick::Same,
            _ => WindowPick::Click,
        }
    }

    /// The Monitor row says whether the monitor shared last time is reused without asking, and offers
    /// Choose Another Monitor while it is.
    pub fn show_monitor(&self, remembered: bool) {
        let text = match (remembered, self.screen_or_area.get()) {
            (true, false) => "The one shared last time, without asking",
            (true, true) => "The monitor or area shared last time, without asking",
            (false, false) => "Chosen in the system dialog",
            (false, true) => "Chosen in the system dialog: a monitor or an area",
        };
        self.monitor.set_subtitle(&tr(text));
        self.monitor_forget.set_visible(remembered);
    }

    /// The Area row shows the area's size in stream pixels and its monitor.
    pub fn show_area(&self, connector: &str, width: i32, height: i32) {
        let size = format!("{width} × {height}");
        let text = if connector.is_empty() {
            size
        } else {
            tr("{} on {}").replacen("{}", &size, 1).replacen("{}", connector, 1)
        };
        self.area.set_subtitle(&text);
    }

    /// KDE Plasma 6: the portal picks the area itself, so Screen becomes "Screen or Area" and the
    /// Area source goes.
    pub fn merge_area_into_fullscreen(&self) {
        let was_area = self.source() == SourceKind::Area;
        if let Some(area) = self.sources.toggle_by_name(SourceKind::Area.name()) {
            self.sources.remove(&area);
        }
        if let Some(screen) = self.sources.toggle_by_name(SourceKind::Screen.name()) {
            screen.set_label(Some(&tr("Screen or Area")));
        }
        self.screen_or_area.set(true);
        self.show_monitor(self.monitor_forget.is_visible());
        if was_area {
            self.sources.set_active_name(Some(SourceKind::Screen.name()));
        }
    }
}

/// The row of the chosen source only.
fn show_rows(source: SourceKind, (monitor, window_pick, area): &(adw::ActionRow, adw::ComboRow, adw::ActionRow)) {
    monitor.set_visible(source == SourceKind::Screen);
    window_pick.set_visible(source == SourceKind::Window);
    area.set_visible(source == SourceKind::Area);
}

/// The source `sources` has on.
fn kind_of(sources: &adw::ToggleGroup) -> SourceKind {
    SourceKind::from_name(sources.active_name().as_deref().unwrap_or_default())
}
