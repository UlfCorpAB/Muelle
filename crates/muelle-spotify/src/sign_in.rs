//! Connecting an account: Spotify's approval page in the browser, which
//! comes back to a one-time address on this PC with a code to exchange.

use crate::{AUTHORIZE, CLIENT_ID, Error, SCOPE, client, form, now, request_tokens, store};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

/// How long the approval page may take.
const WAIT: Duration = Duration::from_secs(300);
const CALLBACK: &str = "/callback";

/// Connects the user's Spotify account. `open` shows Spotify's approval page
/// in the browser. Blocks until they answer there, for at most five minutes.
pub fn sign_in(open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), Error> {
    if CLIENT_ID.is_empty() {
        return Err(Error::NoClientId);
    }
    let io = |error: std::io::Error| Error::Network(error.kind().to_string());
    // Any free port: Spotify accepts one on 127.0.0.1 for the address the
    // app registered, http://127.0.0.1:8000/callback.
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(io)?;
    let redirect = format!(
        "http://127.0.0.1:{}{CALLBACK}",
        listener.local_addr().map_err(io)?.port()
    );
    let verifier = URL_SAFE_NO_PAD.encode(random::<64>()?);
    let state = URL_SAFE_NO_PAD.encode(random::<16>()?);
    open(&authorize_url(&redirect, &challenge(&verifier), &state)).map_err(Error::Network)?;
    listener.set_nonblocking(true).map_err(io)?;
    let deadline = Instant::now() + WAIT;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let exchange = |code: &str| exchange(code, &redirect, &verifier);
                if let Some(answer) = answer(stream, &state, exchange) {
                    return answer;
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(Error::TimedOut);
                }
                thread::sleep(Duration::from_millis(100));
            }
            Err(error) => return Err(io(error)),
        }
    }
}

fn exchange(code: &str, redirect: &str, verifier: &str) -> Result<(), Error> {
    let tokens = request_tokens(
        &client()?,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("client_id", CLIENT_ID),
            ("code_verifier", verifier),
        ],
    )?;
    store::save(&tokens.session(None, now())?)
}

fn authorize_url(redirect: &str, challenge: &str, state: &str) -> String {
    format!(
        "{AUTHORIZE}?{}",
        form(&[
            ("client_id", CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", redirect),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge),
            ("scope", SCOPE),
            ("state", state),
        ])
    )
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    // SAFETY: Fills our own buffer from the system's random number generator.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|error| Error::Storage(error.message()))?;
    Ok(bytes)
}

/// Reads one request from the browser and answers it. `None` for anything but
/// Spotify's return (a favicon, a stray visit): keep waiting.
fn answer(
    mut stream: TcpStream,
    state: &str,
    exchange: impl FnOnce(&str) -> Result<(), Error>,
) -> Option<Result<(), Error>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    BufReader::new((&stream).take(8192))
        .read_line(&mut line)
        .ok()?;
    let Some(query) = callback_query(&line) else {
        respond(&mut stream, "404 Not Found", "");
        return None;
    };
    let field = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| decode(value))
    };
    if field("state").as_deref() != Some(state) {
        // Not the page this sign-in opened.
        respond(&mut stream, "400 Bad Request", "");
        return None;
    }
    let result = match field("code") {
        Some(code) if !code.is_empty() => exchange(&code),
        _ => Err(Error::Denied),
    };
    let (title, text) = if result.is_ok() {
        (
            "Muelle is connected to Spotify",
            "Click the artist in the player to open their page. You can close this tab.",
        )
    } else {
        (
            "Spotify was not connected",
            "Nothing was changed. You can close this tab and try again from Settings.",
        )
    };
    respond(
        &mut stream,
        "200 OK",
        &format!(
            "<!doctype html><meta charset=utf-8><title>Muelle</title>\
             <body style=\"font:16px system-ui,sans-serif;text-align:center;margin-top:18vh;\
             color:#222\"><h2>{title}</h2><p>{text}</p></body>"
        ),
    );
    Some(result)
}

/// The query of `GET /callback?…`, Spotify's return.
fn callback_query(request: &str) -> Option<&str> {
    let target = request.strip_prefix("GET ")?.split(' ').next()?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    (path == CALLBACK).then_some(query)
}

fn respond(stream: &mut TcpStream, status: &str, page: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.flush();
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (b'+', _) => {
                decoded.push(b' ');
                index += 1;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_follows_the_pkce_standard() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let url = authorize_url("http://127.0.0.1:5000/callback", "abc", "xyz");
        assert!(url.starts_with("https://accounts.spotify.com/authorize?client_id="));
        for part in [
            "response_type=code",
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fcallback",
            "code_challenge_method=S256",
            "code_challenge=abc",
            "scope=user-read-currently-playing",
            "state=xyz",
        ] {
            assert!(url.contains(part), "{part}");
        }
    }

    #[test]
    fn only_spotifys_return_is_read() {
        assert_eq!(
            callback_query("GET /callback?code=a&state=b HTTP/1.1\r\n"),
            Some("code=a&state=b")
        );
        assert_eq!(callback_query("GET /favicon.ico HTTP/1.1\r\n"), None);
        assert_eq!(callback_query("POST /callback?code=a HTTP/1.1\r\n"), None);
        assert_eq!(decode("a%2Fb+c%zz"), "a/b c%zz");
    }

    /// The browser's visit, as a test client sends it, and the page it gets.
    fn visit(
        request: &str,
        exchange: impl FnOnce(&str) -> Result<(), Error>,
    ) -> std::io::Result<(Option<Result<(), Error>>, String)> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let mut browser = TcpStream::connect(listener.local_addr()?)?;
        browser.write_all(request.as_bytes())?;
        let (stream, _) = listener.accept()?;
        let result = answer(stream, "the-state", exchange);
        let mut page = String::new();
        browser.read_to_string(&mut page)?;
        Ok((result, page))
    }

    #[test]
    fn the_browser_hears_whether_the_account_was_connected() -> std::io::Result<()> {
        let mut used = None;
        let (result, page) = visit(
            "GET /callback?code=the%2Dcode&state=the-state HTTP/1.1\r\n\r\n",
            |code| {
                used = Some(code.to_owned());
                Ok(())
            },
        )?;
        assert!(matches!(result, Some(Ok(()))));
        assert_eq!(used.as_deref(), Some("the-code"));
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("is connected"));

        let (result, page) = visit(
            "GET /callback?error=access_denied&state=the-state HTTP/1.1\r\n\r\n",
            |_| unreachable!("nothing to exchange"),
        )?;
        assert!(matches!(result, Some(Err(Error::Denied))));
        assert!(page.contains("was not connected"));

        // Another page's return, or a favicon: ignored, still waiting.
        for request in [
            "GET /callback?code=x&state=other HTTP/1.1\r\n\r\n",
            "GET /favicon.ico HTTP/1.1\r\n\r\n",
        ] {
            let (result, _) = visit(request, |_| unreachable!("not ours"))?;
            assert!(result.is_none());
        }
        Ok(())
    }
}
