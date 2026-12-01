//! The Encoder row of the Screencast and Broadcast pages: Automatic, then each encoder the test
//! passed for that use, best first; under it, what Automatic picked or why there is none.

use adw::prelude::*;
use castrel_core::encoders::{self, VideoEncoder};

use super::screen::AUTOMATIC;
use crate::i18n::tr;
use crate::probe::Probe;
use crate::widgets;

/// Offer Automatic and `usable`; locked until the test is `done` and something passed.
pub fn offer(row: &adw::ComboRow, usable: &[&Probe], done: bool) {
    let mut items = vec![AUTOMATIC.to_owned()];
    items.extend(usable.iter().map(|probe| probe.encoder.label()));
    widgets::set_combo_items(row, &items.iter().map(String::as_str).collect::<Vec<_>>());
    row.set_sensitive(done && items.len() > 1);
}

/// The encoder that will run and its test result: the pinned one, else the best of `usable`.
pub fn chosen(row: &adw::ComboRow, usable: &[&Probe]) -> Option<(&'static VideoEncoder, Probe)> {
    let pinned = widgets::combo_text(row).filter(|text| text != AUTOMATIC);
    let probe = match pinned {
        Some(label) => usable.iter().find(|probe| probe.encoder.label() == label).copied(),
        None => usable.first().copied(),
    }?;
    Some((probe.encoder, probe.clone()))
}

/// Whether Automatic is chosen.
pub fn is_automatic(row: &adw::ComboRow) -> bool {
    widgets::combo_text(row).is_none_or(|text| text == AUTOMATIC)
}

/// Under the row: what Automatic picked ([`chosen`]), or why there is nothing: the test still
/// running (no `probes` yet), else `none`.
pub fn show_choice(row: &adw::ComboRow, chosen: Option<(&VideoEncoder, Probe)>, probes: &[Probe], none: &str) {
    let text = match chosen {
        Some((encoder, _)) if is_automatic(row) => encoder.label(),
        Some(_) => String::new(),
        None if probes.is_empty() => tr("Testing encoders…"),
        None => none.to_owned(),
    };
    row.set_subtitle(&text);
}

/// Pin the encoder `element`, or Automatic when it is unknown.
pub fn select(row: &adw::ComboRow, element: &str) {
    match encoders::find(element) {
        Some(encoder) => widgets::select_combo_text(row, &encoder.label()),
        None => widgets::select_combo_text(row, AUTOMATIC),
    }
}

/// The settings value: Automatic, or the pinned encoder's element ([`chosen`]).
pub fn saved(row: &adw::ComboRow, chosen: Option<(&VideoEncoder, Probe)>) -> String {
    if is_automatic(row) {
        AUTOMATIC.to_owned()
    } else {
        chosen.map(|(encoder, _)| encoder.element.to_owned()).unwrap_or_default()
    }
}
