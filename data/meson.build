# What a desktop install needs besides the binary, each validated by `meson test` when the validator is installed.
desktop_file = files(application_id + '.desktop')
install_data(desktop_file, install_dir: get_option('datadir') / 'applications')
if desktop_file_validate.found()
  test('validate-desktop', desktop_file_validate, args: [desktop_file])
endif

metainfo_file = files(application_id + '.metainfo.xml')
install_data(metainfo_file, install_dir: get_option('datadir') / 'metainfo')
if appstreamcli.found()
  test('validate-metainfo', appstreamcli, args: ['validate', '--no-net', '--explain', metainfo_file])
endif

install_subdir('icons/hicolor', install_dir: get_option('datadir') / 'icons')
install_data(meson.project_source_root() / 'CREDITS.md', install_dir: get_option('datadir') / 'doc' / meson.project_name())
