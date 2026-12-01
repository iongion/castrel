//! Broadcast secrets (the RTMP stream key, the SRT passphrase and stream ID, and a server URL that carries a key or
//! credentials) in the system keyring through oo7: the Secret Service on the host, the Secret portal in a sandbox.
//! Never in `castrel.ini`; a stream ID an older version kept there moves here once ([`plain_text_move`]).

use std::collections::HashMap;

/// One kind of secret Castrel keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    StreamKey,
    Passphrase,
    /// It can carry an access token.
    StreamId,
    /// The RTMP server URL, kept here only while it carries the key or credentials.
    RtmpUrl,
    /// The SRT URL, kept here only while it carries credentials (`streamid`, `passphrase`).
    SrtUrl,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::StreamKey, Kind::Passphrase, Kind::StreamId, Kind::RtmpUrl, Kind::SrtUrl];

    fn attribute(self) -> &'static str {
        match self {
            Kind::StreamKey => "broadcast-stream-key",
            Kind::Passphrase => "broadcast-srt-passphrase",
            Kind::StreamId => "broadcast-srt-stream-id",
            Kind::RtmpUrl => "broadcast-rtmp-url",
            Kind::SrtUrl => "broadcast-srt-url",
        }
    }

    /// The label the keyring app (Passwords and Keys) shows.
    fn label(self) -> &'static str {
        match self {
            Kind::StreamKey => "Castrel broadcast stream key",
            Kind::Passphrase => "Castrel broadcast SRT passphrase",
            Kind::StreamId => "Castrel broadcast SRT stream ID",
            Kind::RtmpUrl => "Castrel broadcast RTMP server URL",
            Kind::SrtUrl => "Castrel broadcast SRT URL",
        }
    }
}

fn attributes(kind: Kind) -> HashMap<&'static str, &'static str> {
    HashMap::from([("application", crate::app::APP_ID), ("castrel-secret", kind.attribute())])
}

/// The stored secret, empty when there is none; an error when the keyring cannot be reached.
pub async fn load(kind: Kind) -> Result<String, String> {
    let keyring = oo7::Keyring::new().await.map_err(|err| err.to_string())?;
    let items = keyring.search_items(&attributes(kind)).await.map_err(|err| err.to_string())?;
    let Some(item) = items.first() else { return Ok(String::new()) };
    let secret = item.secret().await.map_err(|err| err.to_string())?;
    Ok(String::from_utf8_lossy(secret.as_bytes()).into_owned())
}

/// Keep `value` (replacing the old one); an empty value deletes it.
pub async fn store(kind: Kind, value: &str) -> Result<(), String> {
    let keyring = oo7::Keyring::new().await.map_err(|err| err.to_string())?;
    if value.is_empty() {
        return keyring.delete(&attributes(kind)).await.map_err(|err| err.to_string());
    }
    keyring
        .create_item(kind.label(), &attributes(kind), oo7::Secret::text(value), true)
        .await
        .map_err(|err| err.to_string())
}

/// What to do with a secret an older `castrel.ini` holds in plain text.
#[derive(Debug, PartialEq, Eq)]
pub enum Move {
    Nothing,
    /// The keyring has none: store this there, then remove the INI key.
    ToKeyring(String),
    /// The keyring already has one, and it wins: only remove the INI key.
    RemoveFromIni,
}

/// The move for the INI value `ini` when the keyring holds `stored` (empty for none).
pub fn plain_text_move(ini: Option<&str>, stored: &str) -> Move {
    match ini.map(str::trim).filter(|value| !value.is_empty()) {
        None => Move::Nothing,
        Some(value) if stored.is_empty() => Move::ToKeyring(value.to_owned()),
        Some(_) => Move::RemoveFromIni,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_text_stream_id_moves_to_the_keyring_once() {
        assert_eq!(plain_text_move(None, ""), Move::Nothing);
        assert_eq!(plain_text_move(Some("  "), ""), Move::Nothing);
        assert_eq!(plain_text_move(Some(" #!::r=live,t=abc "), ""), Move::ToKeyring("#!::r=live,t=abc".into()));
        assert_eq!(plain_text_move(Some("old"), "new"), Move::RemoveFromIni);
    }
}
