# Castrel's Meson build, as GNOME's Rust apps do it: Meson checks the system libraries, builds the app through cargo,
# installs the binary with the desktop entry, AppStream metadata and icon, and `meson test` runs the Rust tests and
# the desktop and AppStream validators. Plain cargo keeps working on its own (`cargo build`, `cargo run`,
# `cargo test`). The Makefile wraps both (`make help`).
project(
  'castrel',
  'rust',
  version: '1.0.1',
  license: 'GPL-3.0-or-later',
  meson_version: '>= 1.4.0',
)

application_id = 'io.github.iongion.Castrel'

# The floor (docs/building.md): GTK 4.14 features, libadwaita 1.9 (GNOME 50).
dependency('gtk4', version: '>= 4.14')
dependency('libadwaita-1', version: '>= 1.9')
dependency('gstreamer-1.0', version: '>= 1.24')
dependency('gstreamer-base-1.0', version: '>= 1.24')
dependency('gstreamer-video-1.0', version: '>= 1.24')
# The cursor halo reads the pointer through libpipewire (bindgen needs libclang too).
dependency('libpipewire-0.3')

cargo = find_program('cargo')
desktop_file_validate = find_program('desktop-file-validate', required: false)
appstreamcli = find_program('appstreamcli', required: false)

gnome = import('gnome')

subdir('data')
subdir('crates')

gnome.post_install(
  gtk_update_icon_cache: true,
  update_desktop_database: true,
)
