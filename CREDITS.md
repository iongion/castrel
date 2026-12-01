# Credits

Castrel is © 2026 the Castrel authors and is licensed under the GNU General Public License,
version 3 or any later version ([LICENSE](LICENSE)).

## Reused material

- **Translations** (`crates/castrel/po/*.po`): imported from the translation catalogs of
  [vokoscreenNG](https://github.com/vkohaupt/vokoscreenNG) 4.11.0, © Volker Kohaupt and its translators, GPL-2.0-only.
  Castrel started in 2026 as a Rust rewrite of that program's Wayland interface; its settings file keeps that program's
  key names.

## Icons

- Castrel's own symbolic icons (`crates/castrel/assets/icons/`) and its app icon (`data/icons/`): GPL-3.0-or-later.
- Every other icon in the app comes from the user's icon theme (Adwaita: CC-BY-SA 3.0 or LGPL-3.0).
- The website's symbolic icons (`website/src/static/icons/`, except the two `castrel-*` ones) are copies of
  [Adwaita](https://gitlab.gnome.org/GNOME/adwaita-icon-theme) icons by the GNOME Project, CC-BY-SA 3.0 or LGPL-3.0.
- The website's distribution logos (`website/src/static/img/distros/`) come from
  [Simple Icons](https://simpleicons.org/) (CC0-1.0); each mark belongs to its project.

## Libraries

Castrel runs on GTK 4, libadwaita, GStreamer and PipeWire, and uses the Rust crates listed in `Cargo.lock`, each under
its own licence.
