//! Spotify, for the player's artist link. The user connects their account
//! once from Settings (Authorization Code with PKCE: there is no client
//! secret here); the dock then asks Spotify what is playing, only when the
//! artist is clicked.
//!
//! The sign-in is kept in `%LOCALAPPDATA%\Muelle\spotify.bin`, encrypted for
//! this Windows user. Song and artist names are never logged.

mod sign_in;
mod store;

use serde::Deserialize;
use std::{
    fmt::Write,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use store::Session;

pub use sign_in::sign_in;

/// The owner's app in Spotify's developer dashboard. Not a secret: with PKCE
/// it only names the app, and Spotify lets no one but the app's owner and the
/// people they add use a Personal app.
pub const CLIENT_ID: &str = "d255c10627044a42b64631e1d2264ddd";
/// Only what is playing: no library, playlists or playback control.
const SCOPE: &str = "user-read-currently-playing";
const AUTHORIZE: &str = "https://accounts.spotify.com/authorize";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const PLAYING: &str = "https://api.spotify.com/v1/me/player/currently-playing";
/// A token this close to running out is renewed first.
const EXPIRY_MARGIN_SECONDS: u64 = 60;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Spotify no está conectado")]
    NotConnected,
    #[error("la sesión de Spotify caducó")]
    Expired,
    #[error("falta el Client ID de Spotify")]
    NoClientId,
    #[error("Spotify respondió {0}")]
    Status(u16),
    #[error("red: {0}")]
    Network(String),
    #[error("respuesta inesperada de Spotify")]
    Answer,
    #[error("sesión de Spotify: {0}")]
    Storage(String),
    #[error("conexión con Spotify rechazada")]
    Denied,
    #[error("el navegador no volvió a tiempo")]
    TimedOut,
}

/// Whether the dock can ask Spotify what is playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Disconnected,
    Connected,
    /// Spotify no longer accepts the sign-in: connect again.
    Expired,
}

impl Status {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connected => "connected",
            Self::Expired => "expired",
        }
    }
}

#[must_use]
pub fn status() -> Status {
    match store::load() {
        Ok(Some(session)) if session.expired => Status::Expired,
        Ok(Some(_)) => Status::Connected,
        _ => Status::Disconnected,
    }
}

/// Forgets the sign-in. Spotify still lists the app under the account's
/// apps until it is removed there.
pub fn disconnect() -> Result<(), Error> {
    store::forget()
}

/// Spotify's page for the artist of `title`, the song the player shows, as a
/// `spotify:` link. `None` when Spotify is playing something else (it can
/// lag a moment behind a skip) or nothing.
pub fn artist_page(title: &str) -> Result<Option<String>, Error> {
    let client = client()?;
    let mut token = access(&client, false)?;
    for retry in [false, true] {
        let response = client
            .get(PLAYING)
            .bearer_auth(&token)
            .send()
            .map_err(network)?;
        match response.status().as_u16() {
            204 => return Ok(None),
            200 => return Ok(artist_in(&response.bytes().map_err(network)?, title)),
            // Revoked early, or the clock is off: renew once.
            401 if !retry => token = access(&client, true)?,
            status => return Err(Error::Status(status)),
        }
    }
    Err(Error::Status(401))
}

/// A Spotify search for `artist`, when their page cannot be found.
#[must_use]
pub fn search_link(artist: &str) -> String {
    format!("spotify:search:{}", encode(artist.trim()))
}

fn client() -> Result<reqwest::blocking::Client, Error> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("Muelle/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(network)
}

fn network(error: reqwest::Error) -> Error {
    // Without the address: it is always one of Spotify's own above.
    Error::Network(error.without_url().to_string())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A token for the API, renewed when it has run out (or `renew`).
fn access(client: &reqwest::blocking::Client, renew: bool) -> Result<String, Error> {
    let session = store::load()?.ok_or(Error::NotConnected)?;
    if session.expired {
        return Err(Error::Expired);
    }
    if !renew && session.expires > now() + EXPIRY_MARGIN_SECONDS {
        return Ok(session.access);
    }
    let tokens = match request_tokens(
        client,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &session.refresh),
            ("client_id", CLIENT_ID),
        ],
    ) {
        Err(Error::Expired) => {
            // Settings then offers to connect again.
            store::save(&Session {
                expired: true,
                ..session
            })?;
            return Err(Error::Expired);
        }
        tokens => tokens?,
    };
    let renewed = tokens.session(Some(&session.refresh), now())?;
    store::save(&renewed)?;
    Ok(renewed.access)
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    expires_in: u64,
}

impl Tokens {
    /// Spotify may or may not send a new refresh token; else the old one stays.
    fn session(self, previous: Option<&str>, now: u64) -> Result<Session, Error> {
        let refresh = self
            .refresh_token
            .filter(|token| !token.is_empty())
            .or_else(|| previous.map(str::to_owned))
            .ok_or(Error::Answer)?;
        if self.access_token.is_empty() {
            return Err(Error::Answer);
        }
        Ok(Session {
            access: self.access_token,
            refresh,
            expires: now.saturating_add(self.expires_in),
            expired: false,
        })
    }
}

fn request_tokens(
    client: &reqwest::blocking::Client,
    fields: &[(&str, &str)],
) -> Result<Tokens, Error> {
    let response = client
        .post(TOKEN)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(form(fields))
        .send()
        .map_err(network)?;
    let status = response.status().as_u16();
    let body = response.bytes().map_err(network)?;
    if status == 400 && refused_grant(&body) {
        return Err(Error::Expired);
    }
    if !(200..300).contains(&status) {
        return Err(Error::Status(status));
    }
    serde_json::from_slice(&body).map_err(|_| Error::Answer)
}

/// Spotify's answer when a sign-in or its renewal is no longer valid.
fn refused_grant(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Refusal {
        error: String,
    }
    serde_json::from_slice::<Refusal>(body).is_ok_and(|refusal| refusal.error == "invalid_grant")
}

/// The first artist of what is playing, if it is `title`.
fn artist_in(body: &[u8], title: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Playing {
        item: Option<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        name: String,
        #[serde(default)]
        artists: Vec<Artist>,
    }
    #[derive(Deserialize)]
    struct Artist {
        id: Option<String>,
    }
    let item = serde_json::from_slice::<Playing>(body).ok()?.item?;
    if item.name.trim().to_lowercase() != title.trim().to_lowercase() {
        return None;
    }
    let id = item
        .artists
        .into_iter()
        .find_map(|artist| artist.id)
        .filter(|id| {
            !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
        })?;
    Some(format!("spotify:artist:{id}"))
}

/// Percent-encodes all but the unreserved characters (RFC 3986).
fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// `application/x-www-form-urlencoded`, as Spotify's token address wants.
fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_id_is_the_dashboards() {
        assert_eq!(CLIENT_ID.len(), 32);
        assert!(CLIENT_ID.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn forms_and_links_encode_everything_but_plain_characters() {
        assert_eq!(
            form(&[
                ("redirect_uri", "http://127.0.0.1:5/callback"),
                ("a b", "ö&=")
            ]),
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A5%2Fcallback&a%20b=%C3%B6%26%3D"
        );
        assert_eq!(
            search_link(" Sigur Rós & Co "),
            "spotify:search:Sigur%20R%C3%B3s%20%26%20Co"
        );
    }

    #[test]
    fn the_first_artist_is_found_only_for_the_song_the_player_shows() {
        let playing = br#"{"item": {"type": "track", "name": "Song Name",
            "artists": [{"id": "0OdUWJ0sBjDrqHygGUXeCF", "name": "A"},
                        {"id": "4Z8W4fKeB5YxbusRsdQVPb", "name": "B"}]}}"#;
        assert_eq!(
            artist_in(playing, " song name "),
            Some("spotify:artist:0OdUWJ0sBjDrqHygGUXeCF".into())
        );
        // A skip the API has not caught up with yet, or an ad.
        assert_eq!(artist_in(playing, "Another"), None);
        assert_eq!(artist_in(br#"{"item": null}"#, "Song Name"), None);
        // An episode has no artists; an odd id never becomes a link.
        assert_eq!(artist_in(br#"{"item": {"name": "Show"}}"#, "Show"), None);
        assert_eq!(
            artist_in(
                br#"{"item": {"name": "S", "artists": [{"id": "x:evil/id"}]}}"#,
                "S"
            ),
            None
        );
    }

    #[test]
    fn a_renewal_keeps_the_refresh_token_unless_spotify_sends_another() -> Result<(), Error> {
        let tokens = |refresh: Option<&str>| Tokens {
            access_token: "access".into(),
            refresh_token: refresh.map(str::to_owned),
            expires_in: 3600,
        };
        let kept = tokens(None).session(Some("old"), 100)?;
        assert_eq!((kept.refresh.as_str(), kept.expires), ("old", 3700));
        assert_eq!(tokens(Some("new")).session(Some("old"), 0)?.refresh, "new");
        assert!(tokens(None).session(None, 0).is_err());
        assert!(refused_grant(
            br#"{"error":"invalid_grant","error_description":"x"}"#
        ));
        assert!(!refused_grant(br#"{"error":"invalid_client"}"#));
        Ok(())
    }
}
