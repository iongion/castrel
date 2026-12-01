//! Translations: the catalogs in `po/*.po` (sources in CREDITS.md), compiled into the binary by
//! `build.rs`.
//!
//! The language is chosen once at start (setting `comboBoxLanguage`, else the system language); a
//! change on the General page applies at the next start; rebuilding a running GTK window is not
//! worth it for a setting changed this rarely.

use std::sync::OnceLock;

/// One language: its code (the `.po` file name), English name, and `(english, translation)` pairs
/// sorted by the English text.
pub struct Catalog {
    pub code: &'static str,
    pub name: &'static str,
    pub entries: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

/// The setting that holds the chosen language code.
pub const SETTING: &str = "comboBoxLanguage";
/// English, the language of the source texts.
pub const ENGLISH: &str = "en";

static CURRENT: OnceLock<Option<&'static Catalog>> = OnceLock::new();

fn find(code: &str) -> Option<&'static Catalog> {
    CATALOGS.iter().find(|catalog| catalog.code == code)
}

/// The catalog for a language name such as `de_DE.UTF-8`, `de_DE` or `de`: the exact code first,
/// then the language alone.
pub fn catalog_for(name: &str) -> Option<&'static Catalog> {
    let code = name.split(['.', '@']).next().unwrap_or(name);
    find(code).or_else(|| find(code.split('_').next().unwrap_or(code)))
}

/// The language code to use: `chosen` (from the settings) when it is known, else the first system
/// language with a catalog, else English.
pub fn pick(chosen: Option<&str>, system: &[&str]) -> &'static str {
    if let Some(chosen) = chosen {
        if chosen == ENGLISH {
            return ENGLISH;
        }
        if let Some(catalog) = find(chosen) {
            return catalog.code;
        }
    }
    system.iter().find_map(|name| catalog_for(name)).map_or(ENGLISH, |catalog| catalog.code)
}

/// Use language `code` for every later [`tr`]; only the first call counts.
pub fn init(code: &str) {
    let _ = CURRENT.set(find(code));
}

/// The code of the language in use.
pub fn current() -> &'static str {
    CURRENT.get().copied().flatten().map_or(ENGLISH, |catalog| catalog.code)
}

/// Castrel's labels (GNOME HIG wording) mapped to the older catalog text whose
/// translation they reuse, so the catalogs keep working after the renames.
const ALIASES: &[(&str, &str)] = &[
    ("Audio Codec", "Audiocodec"),
    ("Delay", "Seconds"),
    ("Extra Delay", "Second wait before recording"),
    ("Formats and Encoders", "Available"),
    ("Frame Rate", "Frames"),
    ("Global Shortcuts", "Global keyboard shortcuts"),
    ("Hide Window", "Hide this window"),
    ("Hide Window While Recording", "Minimized when recording starts"),
    ("Open Folder", "Open folder"),
    ("Open Log Folder", "Open folder"),
    ("Open Recordings Folder", "Open folder"),
    ("Open Screenshots Folder", "Open folder"),
    ("Pause Recording", "Pause"),
    ("Quit", "Exit"),
    ("Recordings Folder", "Videopath"),
    ("Reset All Settings at Next Start", "Reset all settings at the next start"),
    ("Resume Recording", "Continue"),
    ("Save Page Images", "Create images of tabs"),
    ("Screen", "Fullscreen"),
    ("Screenshot", "Snapshot"),
    ("Screenshots Folder", "Imagepath"),
    ("Show in Folder", "Open folder"),
    ("Show Status Icon", "Show in systray"),
    ("Sound", "Audio"),
    ("Start Recording", "Start"),
    ("Stop Recording", "Stop"),
    ("Take Screenshot", "Snapshot"),
    ("Video Codec", "Videocodec"),
];

/// `text` in `catalog`, directly or through its alias.
fn translate(catalog: &Catalog, text: &str) -> Option<&'static str> {
    // A renamed label is English already; an English catalog (en_US, en_GB…) only knows the Qt
    // wording it replaced ("Frame Rate" would come back as "Frames").
    if catalog.code.starts_with(ENGLISH) {
        return lookup(catalog, text);
    }
    lookup(catalog, text).or_else(|| {
        let (_, old) = ALIASES.iter().find(|(new, _)| *new == text)?;
        lookup(catalog, old)
    })
}

fn lookup(catalog: &Catalog, text: &str) -> Option<&'static str> {
    let found = |key: &str| catalog.entries.binary_search_by(|(id, _)| (*id).cmp(key)).ok();
    // Some catalog texts end in a space ("Create images of tabs ") that the label dropped.
    let index = found(text).or_else(|| found(&format!("{text} ")))?;
    Some(catalog.entries[index].1)
}

/// `text` in the language in use, or `text` itself when it has no translation.
pub fn tr(text: &str) -> String {
    let translated = CURRENT.get().copied().flatten().and_then(|catalog| translate(catalog, text));
    translated.map_or_else(|| text.to_owned(), |t| t.trim_end().to_owned())
}

/// Every language for the General page, as the catalogs name them: "German  ( Germany )  ( de_DE )", sorted by
/// that text, English included; each with its code.
pub fn languages() -> Vec<(String, &'static str)> {
    let mut list: Vec<(String, &'static str)> = CATALOGS
        .iter()
        .map(|catalog| (format!("{}  ( {} )", catalog.name, catalog.code), catalog.code))
        .chain(std::iter::once((format!("English  ( United States )  ( {ENGLISH} )"), ENGLISH)))
        .collect();
    list.sort();
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_are_sorted_for_binary_search() {
        assert!(!CATALOGS.is_empty());
        for catalog in CATALOGS {
            assert!(catalog.entries.windows(2).all(|pair| pair[0].0 < pair[1].0), "{}", catalog.code);
        }
    }

    #[test]
    fn german_translates_the_screen_tab() {
        let de = find("de_DE").expect("de_DE catalog");
        assert_eq!(lookup(de, "Area"), Some("Bereich"));
        assert_eq!(lookup(de, "no such text"), None);
    }

    #[test]
    fn renamed_labels_reuse_the_qt_translation() {
        let de = find("de_DE").expect("de_DE catalog");
        assert_eq!(translate(de, "Frame Rate"), lookup(de, "Frames"));
        assert_eq!(translate(de, "Recordings Folder"), lookup(de, "Videopath"));
        assert_eq!(translate(de, "Save Page Images"), lookup(de, "Create images of tabs"));
        assert!(translate(de, "Start Recording").is_some());
        // English keeps the new label.
        let en = find("en_US").expect("en_US catalog");
        assert_eq!(translate(en, "Frame Rate"), None);
        assert_eq!(translate(en, "Hide Window While Recording"), None);
        // Every alias points at a text the catalogs have.
        for (new, old) in ALIASES {
            assert!(lookup(de, old).is_some(), "{new} -> {old}");
        }
    }

    #[test]
    fn the_saved_choice_wins_then_the_system_language() {
        assert_eq!(pick(Some("de_AT"), &["fr_FR.UTF-8"]), "de_AT");
        assert_eq!(pick(Some(ENGLISH), &["fr_FR.UTF-8"]), ENGLISH);
        assert_eq!(pick(None, &["fr_FR.UTF-8", "en"]), "fr_FR");
        assert_eq!(pick(None, &["it_CH.UTF-8"]), ENGLISH, "no it_CH and no plain it catalog");
        assert_eq!(pick(None, &["ro_MD"]), "ro", "the language alone");
        assert_eq!(pick(Some("xx"), &["C"]), ENGLISH);
    }

    #[test]
    fn languages_list_english_and_every_catalog() {
        let list = languages();
        assert_eq!(list.len(), CATALOGS.len() + 1);
        assert!(list.iter().any(|(name, code)| *code == "de_DE" && name == "German  ( Germany )  ( de_DE )"));
    }
}
