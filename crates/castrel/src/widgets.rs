//! The row recipe (docs/interface.md) and small helpers: help button, launching URIs and folders.

use std::path::Path;

use adw::prelude::*;
use castrel_core::controls::SliderRange;
use gtk::glib::clone::{Downgrade, Upgrade};
use gtk::{gdk, gio, glib};

use crate::i18n::tr;

/// A signal handler that runs `f` on `owner` (an `Rc` or an object) while it lives: it holds `owner`
/// weakly, so a widget never keeps its page or controller alive. Handlers with more to do use `glib::clone!`.
pub fn while_alive<T, A: ?Sized>(owner: &T, f: impl Fn(&T) + 'static) -> impl Fn(&A) + 'static
where
    T: Downgrade,
    T::Weak: Upgrade<Strong = T> + 'static,
{
    let owner = owner.downgrade();
    move |_| {
        if let Some(owner) = owner.upgrade() {
            f(&owner);
        }
    }
}

/// Run `action` when Escape is pressed while `widget` has the focus.
pub fn on_escape(widget: &impl IsA<gtk::Widget>, action: impl Fn() + 'static) {
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            action();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    widget.add_controller(keys);
}

pub(crate) fn primary_drag() -> gtk::GestureDrag {
    gtk::GestureDrag::builder().button(gdk::BUTTON_PRIMARY).propagation_phase(gtk::PropagationPhase::Capture).build()
}

/// The window that holds `widget`, for dialogs and launchers.
pub fn window_of(widget: &impl IsA<gtk::Widget>) -> Option<gtk::Window> {
    widget.root().and_downcast::<gtk::Window>()
}

/// The website's help page for `name`, written `help_<page>_<section>`:
/// `help_screencast_countdown` is the Screencast page's Countdown section.
fn help_url(name: &str) -> String {
    let name = name.strip_prefix("help_").unwrap_or(name);
    match name.split_once('_') {
        Some((page, section)) => format!("{}help/{page}/#{section}", crate::about::WEBSITE_URL),
        None => format!("{}help/{name}/", crate::about::WEBSITE_URL),
    }
}

/// Open `uri` with the system's handler (browser for web links).
pub fn open_uri(widget: &impl IsA<gtk::Widget>, uri: &str) {
    let uri = uri.to_owned();
    gtk::UriLauncher::new(&uri).launch(window_of(widget).as_ref(), None::<&gio::Cancellable>, move |result| {
        if let Err(err) = result {
            crate::log::line(format!("Can not open {uri}: {err}"));
        }
    });
}

/// Show `folder` in the file manager.
pub fn open_folder(widget: &impl IsA<gtk::Widget>, folder: &Path) {
    let file = gio::File::for_path(folder);
    let shown = folder.display().to_string();
    gtk::FileLauncher::new(Some(&file)).launch(window_of(widget).as_ref(), None::<&gio::Cancellable>, move |result| {
        if let Err(err) = result {
            crate::log::line(format!("Can not open folder {shown}: {err}"));
        }
    });
}

// ---- The row recipe (docs/interface.md) ---------------------------------------------------------
//
// Every setting is a libadwaita row in a boxed list: numbers are spin rows with their unit, choices
// of three or more are combo rows, on/off is a switch row (the whole row toggles), suffixes are
// centred, and a reset button shows only while a value differs from its default.

/// How a spin row writes its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Plain,
    Fps,
    /// Seconds, and "Off" at 0.
    SecondsOff,
    Seconds,
    /// Seconds with one decimal, from a value in tenths.
    Tenths,
    /// Kilobits per second.
    Kbps,
    Milliseconds,
}

impl Unit {
    /// The text for `value`; units follow a narrow no-break space.
    pub fn format(self, value: f64) -> String {
        match self {
            Unit::Plain => format!("{}", value.round()),
            Unit::Fps => format!("{}\u{202f}fps", value.round()),
            Unit::SecondsOff if value.round() == 0.0 => tr("Off"),
            Unit::Seconds | Unit::SecondsOff => format!("{}\u{202f}s", value.round()),
            Unit::Tenths => format!("{:.1}\u{202f}s", value / 10.0),
            Unit::Kbps => format!("{}\u{202f}kbit/s", value.round()),
            Unit::Milliseconds => format!("{}\u{202f}ms", value.round()),
        }
    }

    /// The number typed into the row: the leading digits, or 0 for "Off".
    pub fn parse(self, text: &str) -> Option<f64> {
        let text = text.trim();
        if self == Unit::SecondsOff && text.to_lowercase().starts_with(&tr("Off").to_lowercase()) {
            return Some(0.0);
        }
        let number: String = text.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
        let number: f64 = number.replace(',', ".").parse().ok()?;
        Some(if self == Unit::Tenths { (number * 10.0).round() } else { number })
    }

    /// Characters the entry needs for the widest value.
    fn width(self) -> i32 {
        match self {
            Unit::Plain => 3,
            Unit::Fps => 6,
            Unit::Seconds | Unit::SecondsOff => 4,
            Unit::Tenths => 5,
            Unit::Kbps => 12,
            Unit::Milliseconds => 7,
        }
    }
}

/// A suffix widget, centred in the row.
pub fn suffix(row: &impl IsA<adw::ActionRow>, widget: &impl IsA<gtk::Widget>) {
    widget.set_valign(gtk::Align::Center);
    row.add_suffix(widget);
}

/// A flat icon button with a tooltip and an accessible name.
pub fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    button.set_tooltip_text(Some(tooltip));
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    button
}

/// A pill button (the page's main action), optionally `suggested-action` or `destructive-action`.
pub fn pill(label: &str, style: Option<&str>) -> gtk::Button {
    let button = gtk::Button::builder().label(label).halign(gtk::Align::Center).build();
    button.add_css_class("pill");
    if let Some(style) = style {
        button.add_css_class(style);
    }
    button
}

/// A number with its unit, at `range`'s default; the `numeric` style class gives tabular figures.
pub fn spin_row(title: &str, subtitle: Option<&str>, range: SliderRange, unit: Unit) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(f64::from(range.min), f64::from(range.max), 1.0);
    row.set_title(title);
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row.add_css_class("numeric");
    row.set_width_chars(unit.width());
    // libadwaita 1.9 spin rows are numeric by default and drop any text with letters ("25 fps",
    // "Off"); the input handler below parses the number back.
    row.set_numeric(false);
    row.connect_output(move |row| {
        row.set_text(&unit.format(row.value()));
        true
    });
    row.connect_input(move |row| Some(unit.parse(&row.text()).ok_or(())));
    row.set_value(f64::from(range.default));
    row.set_text(&unit.format(row.value()));
    row
}

/// The spin row's value as the integer the settings store.
pub fn spin_value(row: &adw::SpinRow) -> i32 {
    row.value().round() as i32
}

/// A choice of three or more, from strings.
pub fn combo_row(title: &str, subtitle: Option<&str>, items: &[&str]) -> adw::ComboRow {
    let row = adw::ComboRow::builder().title(title).model(&gtk::StringList::new(items)).build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row
}

/// A combo row with a search entry (language).
pub fn searchable(row: &adw::ComboRow) {
    row.set_expression(Some(gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    )));
    row.set_enable_search(true);
}

/// The text of the combo row's selected entry.
pub fn combo_text(row: &adw::ComboRow) -> Option<String> {
    row.selected_item().and_downcast::<gtk::StringObject>().map(|item| item.string().to_string())
}

/// Select the entry whose text is `text`, if there is one.
pub fn select_combo_text(row: &adw::ComboRow, text: &str) {
    let Some(model) = row.model() else { return };
    for index in 0..model.n_items() {
        if model.item(index).and_downcast::<gtk::StringObject>().is_some_and(|item| item.string() == text) {
            row.set_selected(index);
            return;
        }
    }
}

/// Replace the combo row's entries, keeping the selected text when it is still there.
pub fn set_combo_items(row: &adw::ComboRow, items: &[&str]) {
    let current = combo_text(row);
    match row.model().and_downcast::<gtk::StringList>() {
        Some(model) => model.splice(0, model.n_items(), items),
        None => row.set_model(Some(&gtk::StringList::new(items))),
    }
    if let Some(current) = current {
        select_combo_text(row, &current);
    }
}

pub fn switch_row(title: &str, subtitle: Option<&str>) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row
}

/// A flat undo button, the row's last suffix, shown only while the value differs from its default.
/// It slides out, then hides for real so it leaves no spacing behind.
#[derive(Clone)]
pub struct ResetSuffix {
    revealer: gtk::Revealer,
    pub button: gtk::Button,
}

impl ResetSuffix {
    pub fn new(row: &impl IsA<adw::ActionRow>, tooltip: &str) -> Self {
        let button = icon_button("edit-undo-symbolic", tooltip);
        let revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .valign(gtk::Align::Center)
            .child(&button)
            .visible(false)
            .build();
        revealer.connect_child_revealed_notify(|revealer| {
            if !revealer.reveals_child() && !revealer.is_child_revealed() {
                revealer.set_visible(false);
            }
        });
        row.add_suffix(&revealer);
        Self { revealer, button }
    }

    pub fn show(&self, differs: bool) {
        if differs {
            self.revealer.set_visible(true);
        }
        self.revealer.set_reveal_child(differs);
    }
}

/// A [`spin_row`] with the Reset suffix back to the range's default.
pub fn spin_row_with_reset(title: &str, subtitle: Option<&str>, range: SliderRange, unit: Unit) -> adw::SpinRow {
    let row = spin_row(title, subtitle, range, unit);
    reset_spin(&row, range.default, &tr("Reset"));
    row
}

/// A reset suffix for a spin row: back to `default`.
fn reset_spin(row: &adw::SpinRow, default: i32, tooltip: &str) {
    let reset = ResetSuffix::new(row, tooltip);
    let default = f64::from(default);
    reset.button.connect_clicked({
        let row = row.clone();
        move |_| row.set_value(default)
    });
    let update = move |row: &adw::SpinRow| reset.show((row.value() - default).abs() > 1e-9);
    update(row);
    row.connect_value_notify(update);
}

/// A reset suffix for a switch row: back to `default`.
pub fn reset_switch(row: &adw::SwitchRow, default: bool, tooltip: &str) {
    let reset = ResetSuffix::new(row, tooltip);
    reset.button.connect_clicked({
        let row = row.clone();
        move |_| row.set_active(default)
    });
    let update = move |row: &adw::SwitchRow| reset.show(row.is_active() != default);
    update(row);
    row.connect_active_notify(update);
}

/// A reset suffix for a combo row: back to the entry `default`.
pub fn reset_combo(row: &adw::ComboRow, default: &str, tooltip: &str) {
    let reset = ResetSuffix::new(row, tooltip);
    reset.button.connect_clicked({
        let (row, default) = (row.clone(), default.to_owned());
        move |_| select_combo_text(&row, &default)
    });
    let default = default.to_owned();
    let update = move |row: &adw::ComboRow| reset.show(combo_text(row).is_some_and(|text| text != default));
    update(row);
    row.connect_selected_notify(update);
}

/// A preferences group holding `rows`, titled when `title` is given.
pub fn group(title: Option<&str>, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    if let Some(title) = title {
        group.set_title(title);
    }
    for row in rows {
        group.add(*row);
    }
    group
}

/// A page's settings: `children` 24 px apart in a 600 px clamp, scrolling vertically.
pub fn settings_column(children: &[&gtk::Widget]) -> gtk::ScrolledWindow {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 24);
    column.set_margin_top(18);
    column.set_margin_bottom(18);
    column.set_margin_start(12);
    column.set_margin_end(12);
    for child in children {
        column.append(*child);
    }
    let clamp = adw::Clamp::builder().maximum_size(600).child(&column).build();
    gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build()
}

/// A status page with a spinner, while something outside the window decides.
pub fn spinner_page(title: &str) -> adw::StatusPage {
    let page = adw::StatusPage::builder().title(title).build();
    page.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&page))));
    page
}

/// The bottom bar's pill while the encoder test runs: a spinner and its text, never clickable.
pub fn testing_pill(text: &str) -> gtk::Button {
    let content = gtk::Box::builder().spacing(8).build();
    content.append(&adw::Spinner::new());
    content.append(&gtk::Label::new(Some(text)));
    let pill = gtk::Button::builder().child(&content).sensitive(false).build();
    pill.add_css_class("pill");
    pill
}

/// The bottom bar: `child` (a pill, or a stack of them) centred in a toolbar.
pub fn pill_bar(child: &impl IsA<gtk::Widget>) -> gtk::CenterBox {
    let bar = gtk::CenterBox::new();
    bar.add_css_class("toolbar");
    bar.add_css_class("castrel-pill-bar");
    bar.set_center_widget(Some(child));
    bar
}

/// The stages of a page that runs something (a recording, a broadcast), with its bottom bar: the
/// settings, a spinner while the system dialog waits, the running view, a spinner while it closes;
/// under them Start (or the encoder test still running) and, while running, the page's controls.
pub struct Stages {
    states: gtk::Stack,
    waiting: adw::StatusPage,
    bottom: gtk::Stack,
    pub bar: gtk::CenterBox,
    pub start: gtk::Button,
}

impl Stages {
    pub fn new(
        idle: &impl IsA<gtk::Widget>,
        running: &impl IsA<gtk::Widget>,
        closing: &str,
        start: &str,
        controls: &impl IsA<gtk::Widget>,
    ) -> Self {
        let states = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
        states.add_named(idle, Some("idle"));
        let waiting = spinner_page(&tr("Waiting for the System Dialog…"));
        states.add_named(&waiting, Some("waiting"));
        states.add_named(running, Some("running"));
        states.add_named(&spinner_page(closing), Some("closing"));
        let bottom = gtk::Stack::builder()
            .hhomogeneous(false)
            .vhomogeneous(false)
            .transition_type(gtk::StackTransitionType::Crossfade)
            .build();
        let start = pill(start, Some("suggested-action"));
        bottom.add_named(&start, Some("start"));
        bottom.add_named(&testing_pill(&tr("Testing Encoders…")), Some("testing"));
        bottom.add_named(controls, Some("running"));
        let bar = pill_bar(&bottom);
        Self { states, waiting, bottom, bar, start }
    }

    /// The page's content (the bar goes under it).
    pub fn content(&self) -> &gtk::Stack {
        &self.states
    }

    /// The settings, with Start (or the encoder test still running).
    pub fn show_idle(&self, testing: bool) {
        self.states.set_visible_child_name("idle");
        self.bar.set_visible(true);
        self.bottom.set_visible_child_name(if testing { "testing" } else { "start" });
    }

    pub fn is_idle(&self) -> bool {
        self.states.visible_child_name().as_deref() == Some("idle")
    }

    /// The settings locked (or not) while something runs.
    pub fn set_idle_sensitive(&self, sensitive: bool) {
        if let Some(idle) = self.states.child_by_name("idle") {
            idle.set_sensitive(sensitive);
        }
    }

    /// A spinner page with `title` and `description` while something outside the window decides.
    pub fn show_waiting(&self, title: &str, description: &str) {
        self.waiting.set_title(title);
        self.waiting.set_description(Some(description).filter(|text| !text.is_empty()));
        self.states.set_visible_child_name("waiting");
        self.bar.set_visible(false);
    }

    /// The running view, with the page's controls.
    pub fn show_running(&self) {
        self.states.set_visible_child_name("running");
        self.bar.set_visible(true);
        self.bottom.set_visible_child_name("running");
    }

    pub fn show_closing(&self) {
        self.states.set_visible_child_name("closing");
        self.bar.set_visible(false);
    }
}

/// The running view's heading: a dot and a word over the time, a line under it. `numeric` keeps
/// the figures from jumping.
pub struct LiveStatus {
    pub root: gtk::Box,
    dot: gtk::Image,
    word: gtk::Label,
    time: gtk::Label,
    detail: gtk::Label,
}

impl LiveStatus {
    pub fn new(word: &str) -> Self {
        let root =
            gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).build();
        let heading = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        let dot = gtk::Image::from_icon_name("media-record-symbolic");
        dot.add_css_class("castrel-rec-dot");
        let word = gtk::Label::new(Some(word));
        word.add_css_class("heading");
        heading.append(&dot);
        heading.append(&word);
        let time = gtk::Label::new(Some("00:00:00"));
        time.add_css_class("title-1");
        time.add_css_class("numeric");
        let detail = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).build();
        detail.add_css_class("dimmed");
        detail.add_css_class("numeric");
        root.append(&heading);
        root.append(&time);
        root.append(&detail);
        Self { root, dot, word, time, detail }
    }

    /// The state's word; the dot only while `active`, the time dimmed otherwise.
    pub fn show(&self, word: &str, active: bool) {
        self.dot.set_visible(active);
        self.word.set_text(word);
        if active {
            self.time.remove_css_class("dimmed");
        } else {
            self.time.add_css_class("dimmed");
        }
    }

    /// The time, and the line under it (hidden when empty).
    pub fn set_progress(&self, time: &str, detail: &str) {
        self.time.set_text(time);
        self.detail.set_text(detail);
        self.detail.set_visible(!detail.is_empty());
    }
}

/// The contextual help button: a group header suffix, never a per-row control. Opens the website's
/// help page `name` (see [`help_url`]) in the browser.
pub fn group_help(group: &adw::PreferencesGroup, name: &'static str) {
    let button = gtk::Button::from_icon_name("help-browser-symbolic");
    button.set_tooltip_text(Some(tr("Help").as_str()));
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    button.connect_clicked(move |button| open_uri(button, &help_url(name)));
    group.set_header_suffix(Some(&button));
}

/// A level bar for a sound device: no low/high/full colours, just the level.
pub fn level_bar(name: &str) -> gtk::LevelBar {
    let bar = gtk::LevelBar::builder().min_value(0.0).max_value(1.0).width_request(96).build();
    for offset in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        bar.remove_offset_value(Some(offset));
    }
    bar.update_property(&[gtk::accessible::Property::Label(&format!("{name} {}", tr("Level")))]);
    bar.set_valign(gtk::Align::Center);
    bar
}

/// `path` with the home folder written as `~`.
pub fn tilde(path: &Path) -> String {
    let home = glib::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_format_with_a_narrow_space_and_off_at_zero() {
        assert_eq!(Unit::Fps.format(25.0), "25\u{202f}fps");
        assert_eq!(Unit::SecondsOff.format(0.0), "Off");
        assert_eq!(Unit::SecondsOff.format(3.0), "3\u{202f}s");
        assert_eq!(Unit::Tenths.format(4.0), "0.4\u{202f}s");
    }

    #[test]
    fn units_parse_what_they_format() {
        for (unit, value) in [
            (Unit::Fps, 25.0),
            (Unit::SecondsOff, 0.0),
            (Unit::SecondsOff, 7.0),
            (Unit::Tenths, 15.0),
            (Unit::Kbps, 6000.0),
            (Unit::Milliseconds, 500.0),
        ] {
            assert_eq!(unit.parse(&unit.format(value)), Some(value));
        }
        assert_eq!(Unit::Tenths.parse("0,4"), Some(4.0));
        assert_eq!(Unit::Plain.parse("x"), None);
    }

    #[test]
    fn home_reads_as_tilde() {
        assert_eq!(tilde(&glib::home_dir()), "~");
        assert_eq!(tilde(&glib::home_dir().join("Videos")), "~/Videos");
        assert_eq!(tilde(Path::new("/srv/videos")), "/srv/videos");
    }

    #[test]
    fn help_names_point_at_website_sections() {
        assert_eq!(
            help_url("help_screencast_countdown"),
            "https://iongion.github.io/castrel/help/screencast/#countdown"
        );
        assert_eq!(help_url("help_camera"), "https://iongion.github.io/castrel/help/camera/");
    }
}
