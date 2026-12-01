//! The Broadcast page's settings in `castrel.ini` and its secrets in the keyring, with the one-time move of a
//! plain-text stream ID.

use super::*;

/// Whether `url` carries a key, a stream ID, a passphrase or a password (what masking hides).
fn has_credentials(url: &str) -> bool {
    broadcast::mask_url(url) != url
}

impl BroadcastPage {
    pub(super) fn secret_row(&self, kind: Kind) -> adw::EntryRow {
        match kind {
            Kind::StreamKey => self.stream_key.clone().upcast(),
            Kind::Passphrase => self.passphrase.clone().upcast(),
            Kind::StreamId => self.stream_id.clone().upcast(),
            Kind::RtmpUrl => self.rtmp_url.clone(),
            Kind::SrtUrl => self.srt_url.clone(),
        }
    }

    /// The secret as typed: the passphrase exactly, the others without surrounding spaces; a URL only while it
    /// carries a key or credentials (it goes to `castrel.ini` otherwise).
    pub(super) fn secret_text(&self, kind: Kind) -> String {
        let text = self.secret_row(kind).text();
        match kind {
            Kind::Passphrase => text.to_string(),
            Kind::RtmpUrl | Kind::SrtUrl => {
                Some(text.trim()).filter(|url| has_credentials(url)).unwrap_or_default().to_owned()
            }
            _ => text.trim().to_owned(),
        }
    }

    pub(super) fn set_stored(&self, kind: Kind, value: String) {
        self.stored.borrow_mut().insert(kind, value);
    }

    pub(super) fn stored(&self, kind: Kind) -> String {
        self.stored.borrow().get(&kind).cloned().unwrap_or_default()
    }

    pub(super) fn store_secret(self: &Rc<Self>, kind: Kind) {
        let value = self.secret_text(kind);
        if value == self.stored(kind) {
            return;
        }
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            match keyring::store(kind, &value).await {
                Ok(()) => {
                    crate::log::line(format!("Broadcast: {kind:?} saved in the keyring"));
                    if let Some(this) = this.upgrade() {
                        this.set_stored(kind, value);
                    }
                }
                Err(err) => crate::log::line(format!("Broadcast: the keyring did not keep the {kind:?}: {err}")),
            }
        });
    }

    /// Write the secrets in use to the keyring when they changed.
    pub fn store_secrets(self: &Rc<Self>) {
        for kind in Kind::ALL {
            self.store_secret(kind);
        }
    }

    pub fn load_settings(self: &Rc<Self>) {
        if let Some(protocol) = settings::string(MAIN, PROTOCOL_KEY).and_then(|key| Protocol::from_key(&key)) {
            self.protocols.set_active_name(Some(protocol.key()));
        }
        for (row, key) in [(&self.rtmp_url, RTMP_URL_KEY), (&self.srt_url, SRT_URL_KEY)] {
            if let Some(text) = settings::string(MAIN, key) {
                row.set_text(&text);
            }
        }
        if let Some(index) =
            settings::string(MAIN, SRT_MODE_KEY).and_then(|key| SrtMode::ALL.iter().position(|mode| mode.key() == key))
        {
            self.srt_mode.set_selected(index as u32);
        }
        for (row, key) in [
            (&self.srt_latency, SRT_LATENCY_KEY),
            (&self.video_kbps, VIDEO_KBPS_KEY),
            (&self.keyframes, KEYFRAMES_KEY),
            (&self.frames, FRAMES_KEY),
        ] {
            crate::bindings::spin(row, key);
        }
        if let Some(text) = settings::string(MAIN, SIZE_KEY) {
            if text == SAME_SIZE_KEY {
                self.size.set_selected(0);
            } else if let Some(index) = SIZES.iter().position(|(w, h)| format!("{w}x{h}") == text) {
                self.size.set_selected(index as u32 + 1);
            }
        }
        if let Some(on) = settings::bool(MAIN, DYNAMIC_BITRATE_KEY) {
            self.dynamic_bitrate.set_active(on);
        }
        if let Some(on) = settings::bool(MAIN, RECORD_KEY) {
            self.record.set_active(on);
        }
        if let Some(kbps) = settings::int(MAIN, AUDIO_KBPS_KEY) {
            widgets::select_combo_text(&self.audio_kbps, &kbps_label(kbps.max(0) as u32));
        }
        let plain_stream_id = settings::string(MAIN, STREAM_ID_KEY);
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            for kind in Kind::ALL {
                let loaded = keyring::load(kind).await;
                let Some(this) = this.upgrade() else { return };
                let value = match loaded {
                    Ok(value) => value,
                    Err(err) => {
                        crate::log::line(format!("Broadcast: the keyring is not available: {err}"));
                        // The old plain-text stream ID still works; it moves once the keyring answers.
                        if kind == Kind::StreamId
                            && let Some(text) = plain_stream_id.as_deref()
                            && this.stream_id.text().is_empty()
                        {
                            this.stream_id.set_text(text.trim());
                        }
                        continue;
                    }
                };
                let row = this.secret_row(kind);
                if row.text().is_empty() {
                    row.set_text(&value);
                }
                this.set_stored(kind, value.clone());
                if kind == Kind::StreamId {
                    this.move_plain_stream_id(plain_stream_id.as_deref(), &value).await;
                }
                this.update_start();
            }
        });
    }

    /// Move a stream ID an older version kept in `castrel.ini` into the keyring; the INI key goes
    /// once the keyring holds one.
    pub(super) async fn move_plain_stream_id(&self, plain: Option<&str>, stored: &str) {
        match keyring::plain_text_move(plain, stored) {
            keyring::Move::Nothing => {}
            keyring::Move::RemoveFromIni => {
                settings::remove(MAIN, STREAM_ID_KEY);
                crate::log::line("Broadcast: the old plain-text stream ID removed from castrel.ini");
            }
            keyring::Move::ToKeyring(value) => {
                if self.stream_id.text().is_empty() {
                    self.stream_id.set_text(&value);
                }
                match keyring::store(Kind::StreamId, &value).await {
                    Ok(()) => {
                        self.set_stored(Kind::StreamId, value);
                        settings::remove(MAIN, STREAM_ID_KEY);
                        crate::log::line("Broadcast: the stream ID moved from castrel.ini to the keyring");
                    }
                    Err(err) => crate::log::line(format!("Broadcast: the keyring did not keep the StreamId: {err}")),
                }
            }
        }
    }

    /// The broadcast encoder saved last time, once the encoder test offers it.
    pub fn load_encoder(&self) {
        if let Some(element) = settings::string(MAIN, ENCODER_KEY) {
            encoder_row::select(&self.encoder, &element);
        }
    }

    /// The settings to `castrel.ini`; a URL that carries a key or credentials goes to the keyring instead.
    pub fn save_settings(self: &Rc<Self>) {
        settings::set_string(MAIN, PROTOCOL_KEY, self.protocol().key());
        for (row, key, kind) in
            [(&self.rtmp_url, RTMP_URL_KEY, Kind::RtmpUrl), (&self.srt_url, SRT_URL_KEY, Kind::SrtUrl)]
        {
            let url = row.text().trim().to_owned();
            if has_credentials(&url) {
                settings::remove(MAIN, key);
            } else {
                settings::set_string(MAIN, key, &url);
            }
            self.store_secret(kind);
        }
        settings::set_string(MAIN, SRT_MODE_KEY, self.srt_mode().key());
        settings::set_int(MAIN, SRT_LATENCY_KEY, widgets::spin_value(&self.srt_latency));
        settings::set_int(MAIN, VIDEO_KBPS_KEY, widgets::spin_value(&self.video_kbps));
        settings::set_bool(MAIN, DYNAMIC_BITRATE_KEY, self.dynamic_bitrate());
        settings::set_bool(MAIN, RECORD_KEY, self.record_while_broadcasting());
        settings::set_int(MAIN, KEYFRAMES_KEY, widgets::spin_value(&self.keyframes));
        settings::set_int(MAIN, FRAMES_KEY, widgets::spin_value(&self.frames));
        let size = self.size().map_or_else(|| SAME_SIZE_KEY.to_owned(), |(w, h)| format!("{w}x{h}"));
        settings::set_string(MAIN, SIZE_KEY, &size);
        settings::set_int(MAIN, AUDIO_KBPS_KEY, self.audio_kbps() as i32);
        let encoder = encoder_row::saved(&self.encoder, self.chosen_encoder());
        settings::set_string(MAIN, ENCODER_KEY, &encoder);
    }
}
