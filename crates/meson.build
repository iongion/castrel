# The app, built by cargo into the Meson build directory (a debug build for buildtype=debug, release otherwise).
# CARGO_HOME and CARGO_NET_OFFLINE come from the environment: the Flatpak sets them to its vendored crates.
cargo_options = [
  '--manifest-path', meson.project_source_root() / 'Cargo.toml',
  '--target-dir', meson.project_build_root() / 'target',
  '--locked',
]
if get_option('buildtype') == 'debug'
  rust_target = 'debug'
else
  cargo_options += ['--release']
  rust_target = 'release'
endif

custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  output: meson.project_name(),
  console: true,
  install: true,
  install_dir: get_option('bindir'),
  command: [
    cargo, 'build', cargo_options, '-p', 'castrel',
    '&&', 'cp', meson.project_build_root() / 'target' / rust_target / meson.project_name(), '@OUTPUT@',
  ],
)

test(
  'cargo-test',
  cargo,
  args: ['test', cargo_options],
  timeout: 3600,
  is_parallel: false,
)
