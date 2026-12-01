//! General page: settings of the whole app (language, status icon, reset at next start),
//! Save Page Images and Global Shortcuts (`global_shortcuts`).

use adw::prelude::*;
use castrel_core::shortcuts::GLOBAL_SHORTCUTS;

use crate::global_shortcuts::State;
use crate::i18n::tr;
use crate::{i18n, settings, widgets};

pub struct GeneralPage {
    /// The restart banner over the settings.
    pub root: gtk::Box,
    /// `checkBoxShowInSystray`.
    pub show_status_icon: adw::SwitchRow,
    /// `closeToStatusIcon`: closing the window hides it while the status icon is shown.
    pub close_to_tray: adw::SwitchRow,
    /// `checkBoxResetAtNextStart`.
    pub reset_at_next_start: adw::SwitchRow,
    /// Save Page Images, run by the window with its sidebar.
    pub images: adw::ButtonRow,
    /// Its group, whose description tells where the images went .
    pub advanced: adw::PreferencesGroup,
    /// Global Shortcuts: one row per shortcut, Set Up (the desktop's dialog) and Change in Settings.
    pub shortcuts: adw::PreferencesGroup,
    shortcut_rows: Vec<(&'static str, adw::ActionRow, adw::ShortcutLabel)>,
    pub shortcuts_set_up: adw::ButtonRow,
    pub shortcuts_change: adw::ActionRow,
}

/// "English  ( United States )  ( en_US )" (the catalog's name text) as "English (United States)".
fn display_name(name: &str, code: &str) -> String {
    let name = name.trim_end().strip_suffix(&format!("( {code} )")).unwrap_or(name).trim_end();
    name.replace("  ( ", " (").replace(" )", ")")
}

/// Language: every imported catalog, searchable; a change is saved at once and applies at the next
/// start (see `i18n`), which `banner` offers.
fn language_row(banner: &adw::Banner) -> adw::ComboRow {
    let entries = i18n::languages();
    let names: Vec<String> = entries.iter().map(|(name, code)| display_name(name, code)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let row = widgets::combo_row(&tr("Language"), None, &names);
    widgets::searchable(&row);
    let in_use = i18n::current();
    if let Some(index) = entries.iter().position(|(_, code)| *code == in_use) {
        row.set_selected(index as u32);
    }
    let banner = banner.clone();
    row.connect_selected_notify(move |row| {
        let Some((_, code)) = entries.get(row.selected() as usize) else { return };
        settings::set_string(settings::MAIN, i18n::SETTING, code);
        settings::save();
        banner.set_revealed(*code != in_use);
    });
    row
}

/// "Restart Castrel to use the new language": Restart closes the window (which saves the
/// settings, and stops a recording first), then `main` starts Castrel again.
fn restart_banner() -> adw::Banner {
    let banner =
        adw::Banner::builder().title(tr("Restart Castrel to use the new language")).button_label(tr("Restart")).build();
    banner.connect_button_clicked(|banner| {
        crate::app::RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(window) = widgets::window_of(banner) {
            crate::app::quit(&window);
        }
    });
    banner
}

impl GeneralPage {
    pub fn build() -> Self {
        let show_status_icon =
            widgets::switch_row(&tr("Show Status Icon"), Some(&tr("In the top bar, with the recording controls")));
        show_status_icon.set_active(true);
        let close_to_tray = widgets::switch_row(
            &tr("Close to the Status Icon"),
            Some(&tr("Closing the window keeps Castrel running; Quit ends it")),
        );
        close_to_tray.set_active(true);
        show_status_icon.bind_property("active", &close_to_tray, "sensitive").sync_create().build();
        let banner = restart_banner();
        let general = adw::PreferencesGroup::new();
        general.add(&language_row(&banner));
        general.add(&show_status_icon);
        general.add(&close_to_tray);

        let reset_at_next_start = widgets::switch_row(
            &tr("Reset All Settings at Next Start"),
            Some(&tr("Every setting goes back to its default")),
        );
        let images = adw::ButtonRow::builder().title(tr("Save Page Images")).build();
        let advanced = adw::PreferencesGroup::builder().title(tr("Advanced")).build();
        advanced.add(&reset_at_next_start);
        advanced.add(&images);

        let shortcuts = adw::PreferencesGroup::builder().title(tr("Global Shortcuts")).visible(false).build();
        let shortcut_rows: Vec<_> = GLOBAL_SHORTCUTS
            .iter()
            .map(|shortcut| {
                let label = adw::ShortcutLabel::new("");
                label.set_disabled_text(&tr("Not set"));
                label.set_valign(gtk::Align::Center);
                let row = adw::ActionRow::builder().title(tr(shortcut.title)).build();
                row.add_suffix(&label);
                shortcuts.add(&row);
                (shortcut.id, row, label)
            })
            .collect();
        let shortcuts_set_up = adw::ButtonRow::builder().title(tr("Set Up…")).build();
        shortcuts.add(&shortcuts_set_up);
        let shortcuts_change =
            adw::ActionRow::builder().title(tr("Change in Settings")).subtitle(tr("Settings → Apps → Castrel")).build();
        shortcuts_change.set_activatable(true);
        shortcuts_change.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        shortcuts.add(&shortcuts_change);

        let page = adw::PreferencesPage::builder().vexpand(true).build();
        page.add(&general);
        page.add(&shortcuts);
        page.add(&advanced);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&banner);
        root.append(&page);
        Self {
            root,
            show_status_icon,
            close_to_tray,
            reset_at_next_start,
            images,
            advanced,
            shortcuts,
            shortcut_rows,
            shortcuts_set_up,
            shortcuts_change,
        }
    }

    /// The Global Shortcuts group for `state`: hidden without the portal; a note when Castrel is
    /// not installed; Set Up until the desktop stores them; then each trigger and Change in Settings.
    pub fn show_global_shortcuts(&self, state: &State, can_change: bool) {
        self.shortcuts.set_visible(*state != State::Unavailable);
        let description = match state {
            State::NotInstalled => tr("Install Castrel to use global shortcuts"),
            _ => tr("Work while another app has the focus. GNOME asks once to allow them."),
        };
        self.shortcuts.set_description(Some(&description));
        let bound = match state {
            State::Bound(bound) => Some(bound),
            _ => None,
        };
        for (id, row, label) in &self.shortcut_rows {
            row.set_visible(bound.is_some());
            let accels = bound.and_then(|bound| bound.iter().find(|(bound_id, _)| bound_id == id));
            label.set_accelerator(&accels.map(|(_, accels)| accels.join(" ")).unwrap_or_default());
        }
        self.shortcuts_set_up.set_visible(matches!(state, State::NotSetUp | State::Binding));
        self.shortcuts_set_up.set_sensitive(*state == State::NotSetUp);
        self.shortcuts_change.set_visible(bound.is_some() && can_change);
    }
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn language_names_lose_the_padding_and_code() {
        assert_eq!(display_name("English  ( United States )  ( en_US )", "en_US"), "English (United States)");
        assert_eq!(display_name("Deutsch  ( de )", "de"), "Deutsch");
    }
}
