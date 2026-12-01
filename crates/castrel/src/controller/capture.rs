//! The capture: a PipeWire node from mutter (Area, Click a Window, with its pick card and countdown) or from
//! the ScreenCast portal.

use super::*;

impl Controller {
    /// Area: the monitor that holds the area, straight from mutter, so the area can sit on any
    /// monitor and no dialog asks which one. Without mutter, the portal (which may ask).
    pub(super) fn start_area(self: &Rc<Self>, hide_cursor: bool) {
        let connector = self.overlay.borrow().as_ref().map(|overlay| overlay.selector.capture().0);
        let (this, round) = (self.clone(), self.start_round.get());
        glib::spawn_future_local(async move {
            let result = match &connector {
                Some(connector) => MutterCast::record_monitor(connector, hide_cursor).await,
                None => Err(MutterError::Unavailable("the area overlay is not shown".into())),
            };
            match result {
                Ok(cast) => {
                    log::line(format!(
                        "Mutter monitor stream {}: node {} size {:?}",
                        connector.unwrap_or_default(),
                        cast.node,
                        cast.size
                    ));
                    if this.captured(round, Capture::Mutter(cast)) {
                        this.pre_start();
                    }
                }
                Err(_) if !this.still_starting(round) => {}
                Err(err) => {
                    log::line(format!("Mutter monitor recording: {err}; using the portal"));
                    this.show_waiting(
                        &tr("Waiting for the System Dialog…"),
                        &tr("Share the monitor that holds the area, then press Share"),
                    );
                    this.start_portal(Source::Monitor, hide_cursor, true, None);
                }
            }
        });
    }

    /// The ScreenCast portal; for a window, `pick` says whether to restore the last one.
    pub(super) fn start_portal(
        self: &Rc<Self>,
        source: Source,
        hide_cursor: bool,
        area: bool,
        pick: Option<WindowPick>,
    ) {
        let (this, round) = (self.clone(), self.start_round.get());
        glib::spawn_future_local(async move {
            let key = token_key(source);
            // A window token restores that window without asking, so only "Same window" uses it.
            let token = if pick == Some(WindowPick::List) { None } else { settings::string(MAIN, key) };
            let mut result = portal::start_cast(source, hide_cursor, token).await;
            if !this.still_starting(round) {
                if let Ok(cast) = result {
                    log::line("A stream arrived after its start was cancelled; closing it");
                    cast.close().await;
                }
                return;
            }
            if area
                && let Ok(cast) = &result
                && !this.cast_matches_area(cast)
            {
                log::line("The shared monitor is not the one holding the area; asking again");
                if let Ok(cast) = result {
                    cast.close().await;
                }
                settings::remove(MAIN, key);
                result = portal::start_cast(source, hide_cursor, None).await;
                if !this.still_starting(round) {
                    if let Ok(cast) = result {
                        cast.close().await;
                    }
                    return;
                }
                if let Ok(cast) = &result
                    && !this.cast_matches_area(cast)
                {
                    if let Ok(cast) = result {
                        cast.close().await;
                    }
                    let purpose = this.purpose.get();
                    this.aborted();
                    let again = Rc::downgrade(&this);
                    this.feedback.ask(
                        "Area Is on Another Monitor",
                        "Share the monitor that holds the area, or move the area there.",
                        "Try Again",
                        move || {
                            if let Some(this) = again.upgrade() {
                                this.begin(purpose);
                            }
                        },
                    );
                    return;
                }
            }
            match result {
                Ok(cast) => {
                    if let Some(token) = &cast.restore_token {
                        settings::set_string(MAIN, key, token);
                        settings::save();
                    }
                    this.show_monitor_token();
                    log::line(format!(
                        "Portal stream: node {} position {:?} size {:?}",
                        cast.node, cast.position, cast.size
                    ));
                    if this.captured(round, Capture::Portal(cast)) {
                        this.pre_start();
                    }
                }
                Err(PortalError::Cancelled) => {
                    log::line("Portal dialog aborted");
                    this.aborted();
                }
                Err(err) => {
                    this.alert("Could Not Start the Screen Cast", &err.to_string());
                    this.aborted();
                }
            }
        });
    }

    /// "Click a window": the pick card stays above every window and never takes the focus, so the
    /// user clicks the window to record, then Record on the card, and mutter records the focused
    /// window. No XWayland for the card: the portal list.
    pub(super) fn start_click_pick(self: &Rc<Self>, hide_cursor: bool) {
        // The card's start button says what it starts.
        let start = tr(if self.purpose.get() == Purpose::Snapshot { "Take Screenshot" } else { "Record" });
        let card = match PickCard::show(self.window_connector().as_deref(), &start) {
            Ok(card) => card,
            Err(err) => {
                log::line(format!("Window pick card: {err:#}; using the portal list"));
                self.start_portal(Source::Window, hide_cursor, false, Some(WindowPick::List));
                return;
            }
        };
        card.pick_again.connect_clicked(widgets::while_alive(self, |this| this.pick_again()));
        card.cancel.connect_clicked(widgets::while_alive(self, |this| this.cancel()));
        card.record.connect_clicked(widgets::while_alive(self, move |this| this.record_focused_window(hide_cursor)));
        *self.card.borrow_mut() = Some(card);
        self.sync_cancel();
    }

    /// The monitor that holds the main window.
    pub(super) fn window_connector(&self) -> Option<String> {
        self.window
            .surface()
            .and_then(|surface| WidgetExt::display(&self.window).monitor_at_surface(&surface))
            .and_then(|monitor| monitor.connector())
            .map(|connector| connector.to_string())
    }

    /// Pick Again on the card: drop the picked window's stream and its countdown, pick anew.
    pub(super) fn pick_again(self: &Rc<Self>) {
        self.pick_round.set(self.pick_round.get() + 1);
        // A window stream still on its way belongs to the old pick.
        self.start_round.set(self.start_round.get().wrapping_add(1));
        self.close_capture();
        if let Some(card) = self.card.borrow().as_ref() {
            card.set_picking();
        }
        self.show_waiting(
            &tr("Click the Window to Record"),
            &tr("Then press Record on the card at the top of the screen"),
        );
        log::line("Window pick: again");
    }

    pub(super) fn card_text(&self, title: &str, detail: &str) {
        if let Some(card) = self.card.borrow().as_ref() {
            card.set_text(&tr(title), &tr(detail));
        }
    }

    /// Record pressed on the pick card: start a mutter stream of the focused window.
    pub(super) fn record_focused_window(self: &Rc<Self>, hide_cursor: bool) {
        if self.window.is_active() {
            self.card_text(
                "Click the Window to Record",
                "Castrel's own window has the focus. Click the window you want, then Record.",
            );
            return;
        }
        if let Some(card) = self.card.borrow().as_ref() {
            card.record.set_sensitive(false);
        }
        let (this, round) = (self.clone(), self.start_round.get());
        glib::spawn_future_local(async move {
            let result = MutterCast::record_focused(hide_cursor).await;
            if !this.still_starting(round) {
                if let Ok(cast) = result {
                    log::line("A stream arrived after its start was cancelled; closing it");
                    cast.close().await;
                }
                return;
            }
            match result {
                Ok(cast) => {
                    log::line(format!("Mutter window stream: node {} size {:?}", cast.node, cast.size));
                    let size = cast.size.map(|(w, h)| format!("{w} × {h}")).unwrap_or_default();
                    if !this.captured(round, Capture::Mutter(cast)) {
                        return;
                    }
                    if let Some(card) = this.card.borrow().as_ref() {
                        card.set_picked(&size);
                    }
                    this.pre_start();
                }
                Err(MutterError::NoWindow) => {
                    this.card_text("No Window Has the Focus", "Click the window to record, then Record.");
                    if let Some(card) = this.card.borrow().as_ref() {
                        card.record.set_sensitive(true);
                    }
                }
                Err(MutterError::Unavailable(reason)) => {
                    log::line(format!("Mutter window recording: {reason}; using the portal list"));
                    this.close_card();
                    this.start_portal(Source::Window, hide_cursor, false, Some(WindowPick::List));
                }
            }
        });
    }

    /// The countdown on the pick card: a new window would open behind the picked one, which has
    /// the focus.
    pub(super) fn card_countdown(self: &Rc<Self>, seconds: i32) {
        let left = Rc::new(Cell::new(seconds));
        let round = self.pick_round.get();
        let show = {
            let this = Rc::downgrade(self);
            let left = left.clone();
            move || {
                if let Some(this) = this.upgrade()
                    && let Some(card) = this.card.borrow().as_ref()
                {
                    card.set_countdown(left.get());
                }
            }
        };
        show();
        self.every_second(move |this| {
            if this.card.borrow().is_none() || this.phase.get() != Phase::Starting || this.pick_round.get() != round {
                return glib::ControlFlow::Break;
            }
            left.set(left.get() - 1);
            if left.get() > 0 {
                show();
                return glib::ControlFlow::Continue;
            }
            this.close_card();
            this.start_gst();
            glib::ControlFlow::Break
        });
    }

    /// Does the shared monitor hold the area? Unknown positions count as yes.
    pub(super) fn cast_matches_area(&self, cast: &ScreenCast) -> bool {
        let Some(position) = cast.position else { return true };
        let Some(overlay) = self.overlay.borrow().as_ref().map(|overlay| overlay.selector.capture()) else {
            return true;
        };
        let (connector, ..) = overlay;
        let Some(display) = gdk::Display::default() else { return true };
        let monitors = display.monitors();
        for index in 0..monitors.n_items() {
            let Some(monitor) = monitors.item(index).and_downcast::<gdk::Monitor>() else { continue };
            if monitor.connector().is_some_and(|name| name == connector) {
                let g = monitor.geometry();
                return (g.x(), g.y()) == position;
            }
        }
        true
    }
}
