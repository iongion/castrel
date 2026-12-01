//! The region screenshot's toolbar (an osd bar under the region): the drawing tools as linked
//! toggles, the style menu (colour, line width), Undo and Redo, Copy and Save as one linked pill,
//! then Cancel. No tool on means the region itself is adjusted.

use std::cell::Cell;
use std::rc::Rc;

use castrel_core::annotate::Tool;
use gtk::prelude::*;

use crate::i18n::tr;
use crate::region_marks::{COLORS, WIDTHS};
use crate::widgets;

fn tool_look(tool: Tool) -> (&'static str, &'static str) {
    match tool {
        Tool::Pen => ("castrel-pen-symbolic", "Pen"),
        Tool::Line => ("castrel-line-symbolic", "Line"),
        Tool::Arrow => ("castrel-arrow-symbolic", "Arrow"),
        Tool::Rectangle => ("castrel-shape-rectangle-symbolic", "Rectangle"),
        Tool::Ellipse => ("castrel-shape-ellipse-symbolic", "Ellipse"),
        Tool::Text => ("insert-text-symbolic", "Text"),
        Tool::Pixelate => ("castrel-pixelate-symbolic", "Pixelate"),
        Tool::Counter => ("castrel-counter-symbolic", "Counter"),
    }
}

/// A colour dot (`castrel-swatch-<name>` in style.css).
fn swatch(name: &str) -> gtk::Box {
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("castrel-swatch");
    dot.add_css_class(&format!("castrel-swatch-{name}"));
    dot.set_valign(gtk::Align::Center);
    dot.set_halign(gtk::Align::Center);
    dot
}

/// The toolbar and what it holds.
pub struct RegionTools {
    pub bar: gtk::Box,
    pub undo: gtk::Button,
    pub redo: gtk::Button,
    pub copy: gtk::Button,
    pub save: gtk::Button,
    pub cancel: gtk::Button,
    tools: Vec<(Tool, gtk::ToggleButton)>,
    color: Rc<Cell<usize>>,
    width: Rc<Cell<usize>>,
}

impl Default for RegionTools {
    fn default() -> Self {
        let tool_group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        tool_group.add_css_class("linked");
        let mut tools: Vec<(Tool, gtk::ToggleButton)> = Vec::new();
        for tool in Tool::ALL {
            let (icon, name) = tool_look(tool);
            let button = gtk::ToggleButton::builder().icon_name(icon).tooltip_text(tr(name)).build();
            // One tool at a time; pressing the one on turns it off (the region is adjusted again).
            if let Some((_, first)) = tools.first() {
                button.set_group(Some(first));
            }
            tool_group.append(&button);
            tools.push((tool, button));
        }
        // A group keeps one toggle on; a click on the active one turns them all off.
        for (_, button) in &tools {
            let gesture = gtk::GestureClick::new();
            gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
            gesture.connect_pressed(turn_off_on_press(button));
            button.add_controller(gesture);
        }

        let (color, width) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(1)));
        let style = gtk::MenuButton::builder().tooltip_text(tr("Colour and Width")).build();
        let current = swatch(COLORS[0].0);
        style.set_child(Some(&current));
        style.set_popover(Some(&style_popover(&style, &current, &color, &width)));

        let undo = widgets::icon_button("edit-undo-symbolic", &tr("Undo"));
        let redo = widgets::icon_button("edit-redo-symbolic", &tr("Redo"));
        undo.set_sensitive(false);
        redo.set_sensitive(false);
        let history = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        history.add_css_class("linked");
        history.append(&undo);
        history.append(&redo);

        let copy = gtk::Button::from_icon_name("edit-copy-symbolic");
        copy.set_tooltip_text(Some(&tr("Copy to Clipboard")));
        let save = gtk::Button::builder()
            .child(&adw::ButtonContent::builder().icon_name("document-save-symbolic").label(tr("Save")).build())
            .tooltip_text(tr("Save the Screenshot"))
            .build();
        let take = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        take.add_css_class("linked");
        take.add_css_class("castrel-split-pill");
        for button in [&copy, &save] {
            button.add_css_class("suggested-action");
            take.append(button);
        }
        let cancel = widgets::icon_button("window-close-symbolic", &tr("Cancel"));
        cancel.add_css_class("circular");

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for class in ["osd", "toolbar", "castrel-osd-bar"] {
            bar.add_css_class(class);
        }
        bar.append(&tool_group);
        bar.append(&style);
        bar.append(&history);
        bar.append(&take);
        bar.append(&cancel);
        bar.set_cursor_from_name(Some("default"));
        Self { bar, undo, redo, copy, save, cancel, tools, color, width }
    }
}

impl RegionTools {
    /// Turn `tool` on (or every tool off).
    pub fn set_tool(&self, tool: Option<Tool>) {
        for (each, button) in &self.tools {
            button.set_active(Some(*each) == tool);
        }
    }

    /// The tool on, if any.
    pub fn tool(&self) -> Option<Tool> {
        self.tools.iter().find(|(_, button)| button.is_active()).map(|(tool, _)| *tool)
    }

    /// The chosen colour (RGBA) and line width.
    pub fn style(&self) -> ([f32; 4], f64) {
        (COLORS[self.color.get()].1, WIDTHS[self.width.get()].1)
    }

    pub fn connect_tool_changed(&self, callback: impl Fn() + Clone + 'static) {
        for (_, button) in &self.tools {
            let callback = callback.clone();
            button.connect_toggled(move |_| callback());
        }
    }
}

/// A press on the active toggle turns it off (a toggle group alone would keep it on).
fn turn_off_on_press(button: &gtk::ToggleButton) -> impl Fn(&gtk::GestureClick, i32, f64, f64) + 'static {
    let weak = button.downgrade();
    move |gesture, _, _, _| {
        if let Some(button) = weak.upgrade()
            && button.is_active()
        {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            button.set_active(false);
        }
    }
}

/// The style menu: a row of colour swatches, then the widths as linked toggles.
fn style_popover(
    style: &gtk::MenuButton,
    current: &gtk::Box,
    color: &Rc<Cell<usize>>,
    width: &Rc<Cell<usize>>,
) -> gtk::Popover {
    let colors = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for (index, (name, _)) in COLORS.iter().enumerate() {
        let button = gtk::Button::builder().child(&swatch(name)).tooltip_text(tr(name)).build();
        button.add_css_class("flat");
        button.add_css_class("circular");
        let (style, current, color) = (style.downgrade(), current.downgrade(), color.clone());
        button.connect_clicked(move |_| {
            color.set(index);
            if let Some(current) = current.upgrade() {
                for (other, _) in COLORS {
                    current.remove_css_class(&format!("castrel-swatch-{other}"));
                }
                current.add_css_class(&format!("castrel-swatch-{}", COLORS[index].0));
            }
            if let Some(style) = style.upgrade() {
                style.popdown();
            }
        });
        colors.append(&button);
    }
    let widths = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    widths.add_css_class("linked");
    widths.set_homogeneous(true);
    let mut first: Option<gtk::ToggleButton> = None;
    for (index, (name, _)) in WIDTHS.iter().enumerate() {
        let button = gtk::ToggleButton::with_label(&tr(name));
        button.set_group(first.as_ref());
        button.set_active(index == width.get());
        let width = width.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                width.set(index);
            }
        });
        widths.append(&button);
        first.get_or_insert(button);
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(6);
    content.set_margin_bottom(6);
    content.set_margin_start(6);
    content.set_margin_end(6);
    content.append(&colors);
    content.append(&widths);
    gtk::Popover::builder().child(&content).build()
}
