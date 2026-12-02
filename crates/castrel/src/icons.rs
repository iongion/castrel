//! Icons come from the system icon theme (Adwaita symbolic names); the few shapes
//! Adwaita lacks are Castrel's own symbolic SVGs, compiled into a GResource by `build.rs` and found
//! by GTK under the application's resource path (`/io/github/iongion/Castrel/icons`).

use gtk::gio;

/// Castrel's own icons: name, author and licence, for the licence window.
pub const OWN_ICONS: &[(&str, &str)] = &[
    ("castrel-shape-rectangle-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-shape-rounded-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-shape-circle-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-shape-ellipse-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-area-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-window-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-pen-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-line-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-arrow-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-pixelate-symbolic", "Castrel, GPL-3.0-or-later"),
    ("castrel-counter-symbolic", "Castrel, GPL-3.0-or-later"),
];

/// Register the compiled icon bundle; call once before the application starts.
pub fn register() {
    if let Err(err) = gio::resources_register_include!("castrel.gresource") {
        crate::log::line(format!("Can not register icons: {err}"));
    }
}

/// The theme icon `name` at `size` pixels.
pub fn image(name: &str, size: i32) -> gtk::Image {
    let image = gtk::Image::from_icon_name(name);
    image.set_pixel_size(size);
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_icons_are_in_the_bundle() {
        register();
        for (name, _) in OWN_ICONS {
            let path = format!("/io/github/iongion/Castrel/icons/scalable/actions/{name}.svg");
            assert!(gio::resources_lookup_data(&path, gio::ResourceLookupFlags::NONE).is_ok(), "{path} missing");
        }
    }
}
