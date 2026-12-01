//! Global shortcuts through the GlobalShortcuts portal (`docs/desktop.md`): the
//! three shortcuts Castrel binds and how to read back what the desktop assigned.

/// One global shortcut: its portal id (stored by the desktop, never renamed), its English title
/// (the portal's required description), the trigger the desktop proposes first, and the window
/// action it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlobalShortcut {
    pub id: &'static str,
    pub title: &'static str,
    /// Shortcuts-spec syntax: uppercase modifiers, xkb keysym name (`LOGO+ALT+r`).
    pub trigger: &'static str,
    pub action: &'static str,
}

/// Super+Alt+R records as on KDE (Spectacle's screen recording), Super+Alt+P pauses beside it, Super+Print takes a
/// screenshot as the Print-key family does. They work while another app has the focus, so they keep off what the
/// desktop and common apps hold: GNOME's Print, Shift+Print, Alt+Print and Super+Shift+S (screenshots),
/// Ctrl+Shift+Alt+R (its recorder), Super+Alt+S (screen reader), and Ctrl or Ctrl+Shift letters (apps).
pub const GLOBAL_SHORTCUTS: [GlobalShortcut; 3] = [
    GlobalShortcut { id: "start-stop", title: "Start or Stop Recording", trigger: "LOGO+ALT+r", action: "win.record" },
    GlobalShortcut { id: "pause-resume", title: "Pause or Resume", trigger: "LOGO+ALT+p", action: "win.pause" },
    GlobalShortcut { id: "screenshot", title: "Take Screenshot", trigger: "LOGO+Print", action: "win.screenshot" },
];

/// The shortcut with portal id `id`.
pub fn by_id(id: &str) -> Option<&'static GlobalShortcut> {
    GLOBAL_SHORTCUTS.iter().find(|shortcut| shortcut.id == id)
}

/// The GTK accelerators in a portal `trigger_description`. GNOME sends a translated sentence with
/// the raw accelerators in it ("Press <Control><Shift>F10", "Press %s or %s"); the accelerators
/// are the words that hold `<Modifier>` and a key after it.
pub fn accelerators(trigger_description: &str) -> Vec<&str> {
    trigger_description
        .split_whitespace()
        .filter(|word| word.starts_with('<') && word.rfind('>').is_some_and(|end| end + 1 < word.len()))
        .collect()
}

/// The GTK accelerator of a shortcuts-spec `trigger` (`LOGO+ALT+r` → `<Super><Alt>r`).
pub fn trigger_accelerator(trigger: &str) -> String {
    let mut parts: Vec<&str> = trigger.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    let modifiers: String = parts
        .iter()
        .map(|modifier| match *modifier {
            "LOGO" => "<Super>",
            "ALT" => "<Alt>",
            "CTRL" => "<Control>",
            "SHIFT" => "<Shift>",
            _ => "",
        })
        .collect();
    format!("{modifiers}{key}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_become_gtk_accelerators() {
        assert_eq!(trigger_accelerator("LOGO+ALT+r"), "<Super><Alt>r");
        assert_eq!(trigger_accelerator("LOGO+Print"), "<Super>Print");
        assert_eq!(trigger_accelerator("CTRL+SHIFT+F10"), "<Control><Shift>F10");
    }

    #[test]
    fn gnome_trigger_descriptions_give_their_accelerators() {
        assert_eq!(accelerators("Press <Control><Shift>F10"), ["<Control><Shift>F10"]);
        assert_eq!(accelerators("Drücken Sie <Control>a oder <Alt>space"), ["<Control>a", "<Alt>space"]);
        assert!(accelerators("").is_empty());
        assert!(accelerators("Press <Control>").is_empty());
    }

    #[test]
    fn ids_are_unique_and_found() {
        for shortcut in GLOBAL_SHORTCUTS {
            assert_eq!(by_id(shortcut.id), Some(&shortcut));
            // Super first: no Ctrl or Ctrl+Shift letter, which apps use while they have the focus.
            assert!(shortcut.trigger.starts_with("LOGO+"));
        }
        assert_eq!(by_id("nothing"), None);
    }
}
