//! The main window: a libadwaita split view, the sidebar of pages on the left (Screencast,
//! Screenshot, Camera, Log, General) under a header with Take Screenshot and the main menu, the
//! chosen page on the right under its own header. Below 400sp the split view collapses.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use castrel_core::shortcuts::{GLOBAL_SHORTCUTS, trigger_accelerator};
use gtk::{gdk, gio, glib};

use crate::area_window::AreaWindow;
use crate::controller::{Controller, Phase};
use crate::feedback::Feedback;
use crate::global_shortcuts::{GlobalShortcuts, State as GlobalState};
use crate::i18n::tr;
use crate::pages::broadcast::BroadcastPage;
use crate::pages::camera::CameraPage;
use crate::pages::general::GeneralPage;
use crate::pages::log::LogPage;
use crate::pages::screencast::ScreencastPage;
use crate::pages::snapshot::SnapshotPage;
use crate::pages::source::{SourceChoice, SourceKind};
use crate::tray::{Command, Tray};
use crate::{bindings, log, widgets};

/// The sidebar pages: stack name, icon, title.
const PAGES: [(&str, &str, &str); 6] = [
    ("screencast", "media-record-symbolic", "Screencast"),
    ("broadcast", "network-wireless-hotspot-symbolic", "Broadcast"),
    ("screenshot", "camera-photo-symbolic", "Screenshot"),
    ("camera", "camera-web-symbolic", "Camera"),
    ("log", "text-x-generic-symbolic", "Log"),
    ("general", "preferences-system-symbolic", "General"),
];

/// Show or hide the area overlay with the Area source.
/// The source choice of the page in view: the Screenshot page's own, else the Screencast page's.
fn choice_in_view<'a>(controller: &'a Controller, sidebar: &adw::Sidebar) -> &'a SourceChoice {
    match PAGES.get(sidebar.selected() as usize) {
        Some(("screenshot", ..)) => &controller.snapshot.choice,
        _ => &controller.page.screen.choice,
    }
}

/// Show the area frame while the page in view captures an Area.
fn wire_area(window: &gtk::ApplicationWindow, controller: &Rc<Controller>, sidebar: &adw::Sidebar) {
    let overlay = controller.overlay.clone();
    let show = glib::clone!(
        #[weak]
        window,
        #[weak]
        controller,
        #[weak]
        sidebar,
        #[strong]
        overlay,
        move |visible: bool| {
            if !visible {
                if let Some(overlay) = overlay.borrow().as_ref() {
                    overlay.hide();
                }
                return;
            }
            let monitor = window.surface().and_then(|surface| WidgetExt::display(&window).monitor_at_surface(&surface));
            let monitor =
                monitor.or_else(|| gdk::Display::default()?.monitors().item(0).and_downcast::<gdk::Monitor>());
            let Some(monitor) = monitor else { return };
            let mut slot = overlay.borrow_mut();
            let created = slot.is_none();
            let overlay = slot.get_or_insert_with(AreaWindow::new);
            if created {
                wire_overlay(&overlay.selector, &controller, &sidebar);
            }
            overlay.show(&monitor);
            if created && let Some(area) = bindings::saved_area() {
                overlay.selector.set_area(area);
            }
        }
    );
    let update = Rc::new(glib::clone!(
        #[weak]
        controller,
        #[weak]
        sidebar,
        move || {
            let choice = choice_in_view(&controller, &sidebar);
            show(choice.source() == SourceKind::Area);
            let snapshot = std::ptr::eq(choice, &controller.snapshot.choice);
            if let Some(overlay) = controller.overlay.borrow().as_ref() {
                overlay.set_start(&tr(if snapshot { "Take Screenshot" } else { "Record" }), snapshot);
            }
        }
    ));
    sidebar.connect_selected_notify(glib::clone!(
        #[strong]
        update,
        move |_| update()
    ));
    for choice in [&controller.page.screen.choice, &controller.snapshot.choice] {
        choice.sources.connect_active_name_notify(glib::clone!(
            #[strong]
            update,
            move |_| update()
        ));
        choice.area_reset.connect_clicked({
            let overlay = overlay.clone();
            move |_| {
                if let Some(overlay) = overlay.borrow().as_ref() {
                    overlay.selector.reset();
                }
            }
        });
    }
    // Restored from the settings before the window was shown.
    glib::idle_add_local_once(move || update());
    wire_area_keys(window, &overlay);
}

/// The overlay's toolbar (Record, Close the Area) and the Area row's size line.
fn wire_overlay(selector: &crate::area_window::AreaSelector, controller: &Rc<Controller>, sidebar: &adw::Sidebar) {
    // The toolbar's Record takes the screenshot while the Screenshot page is in view.
    selector.connect_record(glib::clone!(
        #[weak]
        controller,
        #[weak]
        sidebar,
        move || {
            if controller.phase() != Phase::Idle {
                return;
            }
            if std::ptr::eq(choice_in_view(&controller, &sidebar), &controller.snapshot.choice) {
                controller.take_snapshot();
            } else {
                controller.start();
            }
        }
    ));
    // Copy to Clipboard shows only while the Screenshot page is in view.
    selector.connect_copy(glib::clone!(
        #[weak]
        controller,
        move || {
            if controller.phase() == Phase::Idle {
                controller.copy_snapshot();
            }
        }
    ));
    selector.connect_close(glib::clone!(
        #[weak]
        controller,
        #[weak]
        sidebar,
        move || choice_in_view(&controller, &sidebar).set_source(SourceKind::Screen)
    ));
    let show_size = glib::clone!(
        #[weak]
        controller,
        #[weak]
        selector,
        move || {
            let (connector, physical) = selector.placement();
            controller.set_camera_area((physical.width, physical.height));
            for choice in [&controller.page.screen.choice, &controller.snapshot.choice] {
                choice.show_area(&connector, physical.width, physical.height);
            }
        }
    );
    show_size();
    selector.connect_changed(move |_| show_size());
}

/// Arrow keys nudge the last pressed area handle by one pixel. The overlay never
/// takes the keyboard, so the main window passes them on until it gets a click of its own.
fn wire_area_keys(window: &gtk::ApplicationWindow, overlay: &Rc<RefCell<Option<AreaWindow>>>) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed({
        let overlay = overlay.clone();
        move |_, key, _, _| {
            let (dx, dy) = match key {
                gdk::Key::Left | gdk::Key::KP_Left => (-1, 0),
                gdk::Key::Right | gdk::Key::KP_Right => (1, 0),
                gdk::Key::Up | gdk::Key::KP_Up => (0, -1),
                gdk::Key::Down | gdk::Key::KP_Down => (0, 1),
                _ => return glib::Propagation::Proceed,
            };
            let slot = overlay.borrow();
            match slot.as_ref() {
                Some(overlay) if overlay.window.is_visible() && overlay.selector.nudge(dx, dy) => {
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        }
    });
    window.add_controller(keys);

    let click = gtk::GestureClick::new();
    click.set_button(0);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    click.connect_pressed({
        let overlay = overlay.clone();
        move |_, _, _, _| {
            if let Some(overlay) = overlay.borrow().as_ref() {
                overlay.selector.disarm();
            }
        }
    });
    window.add_controller(click);
}

/// A handler that shows the page `name` (one of [`PAGES`]), also when the split view is collapsed.
fn shows_page<A: ?Sized>(
    sidebar: &adw::Sidebar,
    split: &adw::NavigationSplitView,
    name: &'static str,
) -> impl Fn(&A) + 'static {
    let (sidebar, split) = (sidebar.clone(), split.clone());
    move |_| {
        sidebar.set_selected(PAGES.iter().position(|(page, ..)| *page == name).unwrap_or(0) as u32);
        split.set_show_content(true);
    }
}

/// The Broadcast page's Source row says what the Screencast page hands over, and leads there.
fn wire_broadcast(controller: &Rc<Controller>, sidebar: &adw::Sidebar, split: &adw::NavigationSplitView) {
    let page = controller.broadcast.clone();
    page.source_row.connect_activated(shows_page(sidebar, split, "screencast"));
    let refresh = widgets::while_alive(controller, |controller| {
        controller.broadcast.set_source_summary(&controller.broadcast_source_summary());
    });
    refresh(&());
    page.root.connect_map(move |_| refresh(&()));
}

/// The primary menu (HIG): Keyboard Shortcuts and About Castrel.
fn menu_button() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    menu.append(Some(&tr("Keyboard Shortcuts")), Some("win.shortcuts"));
    menu.append(Some(&tr("About Castrel")), Some("win.about"));
    let button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .primary(true)
        .tooltip_text(tr("Main Menu"))
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&tr("Main Menu"))]);
    button
}

/// The sidebar column: Take Screenshot and the main menu over the list of pages.
fn sidebar_page(sidebar: &adw::Sidebar) -> adw::NavigationPage {
    let screenshot = gtk::Button::from_icon_name("camera-photo-symbolic");
    screenshot.set_tooltip_text(Some(&tr("Take Screenshot")));
    screenshot.update_property(&[gtk::accessible::Property::Label(&tr("Take Screenshot"))]);
    screenshot.set_action_name(Some("win.screenshot"));
    let header = adw::HeaderBar::new();
    header.pack_start(&screenshot);
    header.pack_end(&menu_button());
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(sidebar));
    adw::NavigationPage::new(&view, "Castrel")
}

/// `win.<name>` runs `f` with the window.
fn action(window: &adw::ApplicationWindow, name: &str, f: impl Fn(&adw::ApplicationWindow) + 'static) {
    let action = gio::SimpleAction::new(name, None);
    let f = widgets::while_alive(window, f);
    action.connect_activate(move |action, _| f(action));
    window.add_action(&action);
}

/// Keyboard shortcuts: (action, accelerators, title, section). Ctrl+W closes the window through
/// GTK's own `window.close`.
const SHORTCUTS: [(&str, &str, &str, &str); 11] = [
    ("win.record", "<Control>r", "Start or Stop Recording", "Recording"),
    ("win.pause", "<Control>k", "Pause or Resume", "Recording"),
    ("win.cancel", "Escape", "Cancel", "Recording"),
    ("win.screenshot", "<Control><Shift>s", "Take Screenshot", "Recording"),
    ("win.source-screen", "<Control>1", "Record the Screen", "Recording"),
    ("win.source-window", "<Control>2", "Record a Window", "Recording"),
    ("win.source-area", "<Control>3", "Record an Area", "Recording"),
    ("win.preferences", "<Control>comma", "Preferences", "General"),
    ("win.shortcuts", "<Control>question", "Keyboard Shortcuts", "General"),
    ("window.close", "<Control>w", "Close Window", "General"),
    ("app.quit", "<Control>q", "Quit", "General"),
];

/// The Keyboard Shortcuts dialog (`adw::ShortcutsDialog`): the global shortcuts as the desktop bound
/// them (the defaults, marked, until they are set up), then the window's own from `SHORTCUTS`.
fn shortcuts_dialog(global: &GlobalState) -> adw::ShortcutsDialog {
    let dialog = adw::ShortcutsDialog::new();
    if *global != GlobalState::Unavailable {
        let section = adw::ShortcutsSection::new(Some(&tr("From Any App")));
        for shortcut in GLOBAL_SHORTCUTS {
            let item = match global {
                GlobalState::Bound(bound) => {
                    let accels = bound.iter().find(|(id, _)| id == shortcut.id).map(|(_, accels)| accels.join(" "));
                    let Some(accels) = accels.filter(|accels| !accels.is_empty()) else { continue };
                    adw::ShortcutsItem::new(&tr(shortcut.title), &accels)
                }
                _ => {
                    let item = adw::ShortcutsItem::new(&tr(shortcut.title), &trigger_accelerator(shortcut.trigger));
                    item.set_subtitle(&tr("Not set up yet: Set Up on the General page"));
                    item
                }
            };
            section.add(item);
        }
        dialog.add(section);
    }
    for name in ["Recording", "General"] {
        let section = adw::ShortcutsSection::new(Some(&tr(name)));
        for (_, accel, title, _) in SHORTCUTS.iter().filter(|(.., section)| *section == name) {
            section.add(adw::ShortcutsItem::new(&tr(title), accel));
        }
        dialog.add(section);
    }
    dialog
}

/// Ask before closing while recording or broadcasting: it stops (a recording is saved), then
/// Castrel quits.
fn confirm_quit(window: &adw::ApplicationWindow, broadcasting: bool, quit: impl Fn() + 'static) {
    window.present();
    let (heading, body) = if broadcasting {
        ("Stop Broadcasting and Quit?", "The broadcast ends before Castrel quits.")
    } else {
        ("Stop Recording and Quit?", "The recording stops and is saved before Castrel quits.")
    };
    let dialog = adw::AlertDialog::new(Some(&tr(heading)), Some(&tr(body)));
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("quit", &tr("Stop and Quit"));
    dialog.set_response_appearance("quit", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    dialog.connect_response(Some("quit"), move |_, _| quit());
    dialog.connect_response(Some("cancel"), |_, _| crate::app::quit_cancelled());
    dialog.present(Some(window));
}

pub fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Castrel")
        .default_width(1200)
        .default_height(720)
        .width_request(360)
        .height_request(294)
        .build();

    let screencast = ScreencastPage::build();
    let broadcast = BroadcastPage::build();
    let camera = CameraPage::new();
    let snapshot = SnapshotPage::build();
    let log_page = Rc::new(LogPage::build());
    let general = Rc::new(GeneralPage::build());

    // One body per sidebar item, in `PAGES` order.
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::None);
    let bodies: [gtk::Widget; 6] = [
        screencast.root.clone().upcast(),
        broadcast.root.clone().upcast(),
        snapshot.root.clone().upcast(),
        camera.root.clone().upcast(),
        log_page.root.clone().upcast(),
        general.root.clone().upcast(),
    ];
    for ((name, _, _), body) in PAGES.iter().zip(&bodies) {
        stack.add_named(body, Some(name));
    }
    // The Log page's buttons live in the shared content header, shown with that page.
    let content_header = adw::HeaderBar::new();
    content_header.pack_start(&log_page.folder);
    content_header.pack_end(&log_page.copy);
    log_page.folder.set_visible(false);
    log_page.copy.set_visible(false);
    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&stack));
    let content = adw::NavigationPage::new(&content_view, &tr(PAGES[0].2));

    let section = adw::SidebarSection::new();
    for (_, icon, title) in PAGES {
        section.append(adw::SidebarItem::builder().title(tr(title)).icon_name(icon).build());
    }
    let sidebar = adw::Sidebar::new();
    sidebar.append(section);

    let split = adw::NavigationSplitView::new();
    split.set_sidebar(Some(&sidebar_page(&sidebar)));
    split.set_content(Some(&content));
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&split));
    window.set_content(Some(&toasts));
    if let Ok(narrow) = adw::BreakpointCondition::parse("max-width: 400sp") {
        let breakpoint = adw::Breakpoint::new(narrow);
        breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(breakpoint);
    }

    sidebar.connect_selected_notify({
        let (stack, content, log_page) = (stack.clone(), content.clone(), log_page.clone());
        move |sidebar| {
            let Some((name, _, title)) = PAGES.get(sidebar.selected() as usize) else { return };
            stack.set_visible_child_name(name);
            content.set_title(&tr(title));
            let log = *name == "log";
            log_page.folder.set_visible(log);
            log_page.copy.set_visible(log);
            if log {
                log_page.refresh();
            }
        }
    });
    // Collapsed, picking a page shows it.
    sidebar.connect_activated({
        let split = split.clone();
        move |_, _| split.set_show_content(true)
    });
    let gtk_window: &gtk::ApplicationWindow = window.upcast_ref();
    let feedback = Feedback::new(gtk_window, &toasts);
    general.images.connect_activated({
        let (sidebar, feedback) = (sidebar.clone(), feedback.clone());
        move |row| {
            let feedback = feedback.clone();
            crate::tab_images::create(&sidebar, row, move |folder| {
                let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                feedback.toast_folder(&tr("Images saved in {}").replace("{}", &name), folder);
            });
        }
    });

    let overlay: Rc<RefCell<Option<AreaWindow>>> = Rc::default();
    let controller =
        Controller::new(gtk_window, feedback.clone(), screencast, snapshot, overlay, broadcast, camera.clone());
    bindings::load(&controller, &camera, &general);
    wire_broadcast(&controller, &sidebar, &split);
    let env = |key: &str| std::env::var(key).unwrap_or_default();
    if castrel_core::desktop::portal_picks_area(&env("XDG_CURRENT_DESKTOP"), &env("KDE_SESSION_VERSION")) {
        controller.page.screen.choice.merge_area_into_fullscreen();
        controller.snapshot.choice.merge_area_into_fullscreen();
    }
    wire_area(gtk_window, &controller, &sidebar);
    let tray = wire_tray(app.upcast_ref(), gtk_window, &controller, &general.show_status_icon, &camera);
    action(&window, "about", crate::about::present);
    action(&window, "preferences", shows_page(&sidebar, &split, "general"));
    for (name, kind) in [
        ("source-screen", SourceKind::Screen),
        ("source-window", SourceKind::Window),
        ("source-area", SourceKind::Area),
    ] {
        action(
            &window,
            name,
            widgets::while_alive(&controller, move |controller| {
                if controller.phase() == Phase::Idle {
                    controller.page.screen.choice.set_source(kind);
                }
            }),
        );
    }
    action(&window, "pause", widgets::while_alive(&controller, |controller| controller.toggle_pause()));
    let cancel = gio::SimpleAction::new("cancel", None);
    let cancel_start = widgets::while_alive(&controller, |controller| controller.cancel());
    cancel.connect_activate(move |action, _| cancel_start(action));
    window.add_action(&cancel);
    controller.set_cancel_action(&cancel);
    for (action, accel, ..) in SHORTCUTS {
        app.set_accels_for_action(action, &[accel]);
    }
    if app.lookup_action("quit").is_none() {
        let quit = gio::SimpleAction::new("quit", None);
        let quit_app = widgets::while_alive(&window, crate::app::quit);
        quit.connect_activate(move |action, _| quit_app(action));
        app.add_action(&quit);
    }
    // Start Recording, or Stop Recording while recording or paused (Ctrl+R).
    action(
        &window,
        "record",
        widgets::while_alive(&controller, |controller| match controller.phase() {
            Phase::Idle => controller.start(),
            Phase::Recording | Phase::Paused => controller.stop(),
            Phase::Starting | Phase::Stopping | Phase::Broadcasting => {}
        }),
    );
    action(&window, "screenshot", widgets::while_alive(&controller, |controller| controller.take_snapshot()));
    let global = wire_global_shortcuts(gtk_window, &general);
    action(&window, "shortcuts", move |window| shortcuts_dialog(&global.state()).present(Some(window)));

    // Closing while recording asks, then stops the recording (saved) and closes.
    let closing = Rc::new(Cell::new(false));
    controller.connect_phase(glib::clone!(
        #[weak]
        window,
        #[strong]
        closing,
        move |phase| {
            if phase == Phase::Idle && closing.get() {
                glib::idle_add_local_once(move || window.close());
            }
        }
    ));
    let camera = RefCell::new(Some(camera));
    let told = Cell::new(false);
    window.connect_close_request(move |window| {
        // Close to the status icon: hidden, still running (a recording goes on); a real quit ends it.
        let quitting = crate::app::QUITTING.load(std::sync::atomic::Ordering::Relaxed);
        if !quitting && general.close_to_tray.is_active() && tray.borrow().is_some() {
            window.set_visible(false);
            if !told.replace(true) {
                let body = tr("Its status icon shows the window again; Quit ends Castrel");
                feedback.notify("castrel-hidden", "Castrel Is Still Running", &body, None, &[]);
            }
            log::line("Window closed to the status icon");
            return glib::Propagation::Stop;
        }
        match controller.phase() {
            phase @ (Phase::Recording | Phase::Paused | Phase::Broadcasting) => {
                let stop = glib::clone!(
                    #[strong]
                    closing,
                    #[weak]
                    controller,
                    move || {
                        closing.set(true);
                        controller.stop();
                    }
                );
                confirm_quit(window, phase == Phase::Broadcasting, stop);
                return glib::Propagation::Stop;
            }
            // A start still waiting (the share dialog, the pick, the countdown) is cancelled; Castrel closes.
            Phase::Starting => controller.cancel_start(),
            // Saving takes a moment: Castrel closes once the file is complete.
            Phase::Stopping => {
                closing.set(true);
                return glib::Propagation::Stop;
            }
            Phase::Idle => {}
        }
        if let Some(camera) = camera.borrow_mut().take() {
            bindings::save(&controller, &camera, &general);
            camera.close();
        }
        if let Some(overlay) = controller.overlay.borrow_mut().take() {
            overlay.window.destroy();
        }
        log::line("Castrel closed");
        glib::Propagation::Proceed
    });
    window
}

/// Global shortcuts run the window actions above; the General page shows their state.
/// The General page's Global Shortcuts group follows the portal; the shortcuts are handed back for
/// the Keyboard Shortcuts dialog.
fn wire_global_shortcuts(window: &gtk::ApplicationWindow, general: &Rc<GeneralPage>) -> GlobalShortcuts {
    let can_change = GlobalShortcuts::can_change();
    let shortcuts = GlobalShortcuts::start(
        window,
        glib::clone!(
            #[weak]
            general,
            move |state| general.show_global_shortcuts(state, can_change)
        ),
    );
    general.show_global_shortcuts(&shortcuts.state(), can_change);
    general.shortcuts_set_up.connect_activated({
        let shortcuts = shortcuts.clone();
        move |_| shortcuts.set_up()
    });
    general.shortcuts_change.connect_activated({
        let shortcuts = shortcuts.clone();
        move |_| shortcuts.change()
    });
    shortcuts
}

/// The systray icon follows "Show in systray" (`checkBoxShowInSystray`); it is handed back, empty while
/// none is shown (turned off, or the desktop has no status icons).
fn wire_tray(
    app: &gtk::Application,
    window: &gtk::ApplicationWindow,
    controller: &Rc<Controller>,
    status_icon: &adw::SwitchRow,
    camera: &Rc<CameraPage>,
) -> Rc<RefCell<Option<Tray>>> {
    let tray: Rc<RefCell<Option<Tray>>> = Rc::default();
    // Turning the icon off while one is being shown drops that one when it arrives.
    let generation = Rc::new(Cell::new(0u32));
    controller.connect_phase({
        let tray = tray.clone();
        move |phase| {
            if let Some(tray) = tray.borrow().as_ref() {
                tray.set_phase(phase);
            }
        }
    });
    camera.connect_on({
        let tray = tray.clone();
        move |on| {
            if let Some(tray) = tray.borrow().as_ref() {
                tray.set_camera(on);
            }
        }
    });
    let toggle = glib::clone!(
        #[strong]
        tray,
        #[weak]
        controller,
        #[weak]
        window,
        #[weak]
        app,
        #[weak]
        camera,
        move |show: bool| {
            let current = generation.get().wrapping_add(1);
            generation.set(current);
            if !show {
                tray.borrow_mut().take();
                return;
            }
            if tray.borrow().is_some() {
                return;
            }
            let (generation, tray) = (generation.clone(), tray.clone());
            let camera_on = camera.is_on();
            // The icon's menu holds the window, the app and the camera page weakly.
            let on_command = glib::clone!(
                #[weak_allow_none]
                window,
                #[weak_allow_none]
                app,
                #[weak_allow_none]
                camera,
                move |command| match command {
                    Command::Camera => camera.iter().for_each(|camera| camera.toggle()),
                    Command::Show => window.iter().for_each(|window| window.present()),
                    Command::Exit => match (&window, &app) {
                        (Some(window), _) => crate::app::quit(window),
                        (None, Some(app)) => app.quit(),
                        (None, None) => {}
                    },
                    _ => {}
                }
            );
            glib::spawn_future_local(async move {
                let spawned = Tray::spawn(&controller, on_command).await;
                if generation.get() != current {
                    return;
                }
                if let Some(spawned) = &spawned {
                    spawned.set_camera(camera_on);
                }
                *tray.borrow_mut() = spawned;
            });
        }
    );
    toggle(status_icon.is_active());
    status_icon.connect_active_notify(move |row| toggle(row.is_active()));
    tray
}
