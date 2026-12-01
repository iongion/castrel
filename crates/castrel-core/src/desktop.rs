//! Facts about the desktop the app runs on.

/// KDE Plasma 6 and later share a region from their own portal dialog, so the Fullscreen radio
/// becomes "Screen or Area" and the Area source goes. The version is compared as a number, so
/// "10" counts as newer than "6".
pub fn portal_picks_area(current_desktop: &str, kde_session_version: &str) -> bool {
    current_desktop == "KDE" && kde_session_version.trim().parse::<u32>().is_ok_and(|version| version >= 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasma_six_and_later_pick_the_area_in_the_portal() {
        assert!(portal_picks_area("KDE", "6"));
        assert!(portal_picks_area("KDE", "10"));
        assert!(!portal_picks_area("KDE", "5"));
        assert!(!portal_picks_area("KDE", ""));
        assert!(!portal_picks_area("ubuntu:GNOME", "6"));
    }
}
