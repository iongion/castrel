//! Formats and Encoders:
//! every video encoder with its test result, then each container with its codecs.

use adw::prelude::*;
use castrel_core::encoders;
use castrel_core::formats::FORMATS;

use super::screen::has_element;
use crate::i18n::tr;
use crate::probe::Probe;

fn row(title: &str, subtitle: &str, ok: bool) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle(subtitle).use_markup(false).build();
    let mark = gtk::Image::from_icon_name(if ok { "object-select-symbolic" } else { "action-unavailable-symbolic" });
    mark.add_css_class(if ok { "success" } else { "dimmed" });
    mark.update_property(&[gtk::accessible::Property::Label(&tr(if ok { "Available" } else { "Not available" }))]);
    row.add_suffix(&mark);
    row
}

/// Present the dialog over `parent`, with the test results in `probes` (empty while testing).
pub fn present(parent: &impl IsA<gtk::Widget>, probes: &[Probe]) {
    let page = adw::PreferencesPage::new();

    let tested = adw::PreferencesGroup::builder()
        .title(tr("Video Encoders"))
        .description(tr("Tested at start; only working encoders are offered"))
        .build();
    let installed: Vec<&Probe> =
        probes.iter().filter(|probe| !matches!(&probe.result, Err(reason) if reason == "not installed")).collect();
    if probes.is_empty() {
        tested.add(&adw::ActionRow::builder().title(tr("Testing encoders…")).build());
    } else if installed.is_empty() {
        tested.add(&adw::ActionRow::builder().title(tr("No video encoder is installed")).build());
    }
    for probe in installed {
        let subtitle = match &probe.result {
            Ok(_) => format!("{} · {}", probe.encoder.codec.name(), tr("Works")),
            Err(reason) => format!("{} · {reason}", probe.encoder.codec.name()),
        };
        tested.add(&row(&probe.encoder.label(), &subtitle, probe.usable()));
    }
    page.add(&tested);

    let containers = adw::PreferencesGroup::builder().title(tr("Containers")).build();
    for format in FORMATS {
        let video: Vec<&str> = format
            .video
            .iter()
            .filter(|codec| encoders::candidates(**codec).any(|encoder| has_element(encoder.element)))
            .map(|codec| codec.name())
            .collect();
        let audio: Vec<String> = format
            .audio
            .iter()
            .filter_map(|codec| codec.encoder(has_element).map(|encoder| format!("{} ({encoder})", codec.name)))
            .collect();
        let subtitle = format!("{}: {} · {}: {}", tr("Video"), video.join(", "), tr("Sound"), audio.join(", "));
        containers.add(&row(&format.suffix.to_uppercase(), &subtitle, has_element(format.muxer)));
    }
    page.add(&containers);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(tr("Formats and Encoders"))
        .content_width(480)
        .content_height(560)
        .child(&view)
        .build();
    dialog.present(Some(parent));
}
