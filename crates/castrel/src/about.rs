//! About Castrel (`adw::AboutDialog`): Castrel's website, source and issues, the legal
//! sections (translations, icons) and this run's log as debug info.

use adw::prelude::*;

use crate::icons;

/// Castrel's source repository (the app id's GitHub account).
pub const SOURCE_URL: &str = "https://github.com/iongion/castrel";
/// Castrel's website, with the help pages under `help/`.
pub const WEBSITE_URL: &str = "https://iongion.github.io/castrel/";

/// Where the translations came from (CREDITS.md).
const TRANSLATIONS: &str = "Castrel's translations are imported GPL-2.0-only catalogs; CREDITS.md names their authors.";

/// Troubleshooting: the toolkit versions, then this run's log (system info and encoder test).
fn debug_info() -> String {
    format!(
        "Castrel {}\nGTK {}.{}.{}\nlibadwaita {}.{}.{}\n\n{}",
        env!("CARGO_PKG_VERSION"),
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version(),
        adw::major_version(),
        adw::minor_version(),
        adw::micro_version(),
        crate::log::read(),
    )
}

/// What the Icons legal section says: the theme's licence, then each of Castrel's own icons.
fn icons_legal() -> String {
    let theme = gtk::Settings::default().and_then(|settings| settings.gtk_icon_theme_name()).unwrap_or_default();
    let mut text =
        format!("Icons come from your icon theme ({theme}). Adwaita, the GNOME theme, is CC-BY-SA 3.0 or LGPL-3.0.");
    for (name, license) in icons::OWN_ICONS {
        text.push_str(&format!("\n{name}: {license}"));
    }
    text
}

pub fn dialog() -> adw::AboutDialog {
    let about = adw::AboutDialog::builder()
        .application_name("Castrel")
        .application_icon(crate::app::APP_ID)
        .version(env!("CARGO_PKG_VERSION"))
        .comments("Record your screen, a window or an area, with sound and a camera")
        .copyright("© 2026 the Castrel authors")
        .website(WEBSITE_URL)
        .issue_url(format!("{SOURCE_URL}/issues"))
        .license_type(gtk::License::Gpl30)
        .debug_info(debug_info())
        .debug_info_filename("castrel-log.txt")
        .build();
    about.add_link("Source Code", SOURCE_URL);
    about.add_link("Help", &format!("{WEBSITE_URL}help/"));
    about.add_link("Log Folder", &gtk::gio::File::for_path(crate::log::folder()).uri());
    about.add_legal_section("Translations", None, gtk::License::Custom, Some(TRANSLATIONS));
    about.add_legal_section("Icons", None, gtk::License::Custom, Some(&icons_legal()));
    about.add_legal_section(
        "MediaPipe Selfie Segmentation",
        Some("Copyright Google LLC"),
        gtk::License::Custom,
        Some(concat!(
            include_str!("../../../data/models/NOTICE.md"),
            "\n",
            include_str!("../../../data/models/LICENSE-APACHE-2.0.txt"),
        )),
    );
    about
}

/// Present About over `parent`; built each time so the debug info holds the log so far.
pub fn present(parent: &impl IsA<gtk::Widget>) {
    dialog().present(Some(parent));
}
