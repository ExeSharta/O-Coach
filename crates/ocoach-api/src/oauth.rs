//! OAuth 2 authorization-code sign-in with a one-shot local callback.
//!
//! In the MVP each user registers their own OAuth application on their
//! osu! account settings page (callback `http://127.0.0.1:<port>/callback`)
//! and gives O!Coach its client id and secret. Tokens are handed back to the
//! caller, which stores them in the OS credential store.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{ApiError, Result};

pub const AUTHORIZE_URL: &str = "https://osu.ppy.sh/oauth/authorize";
pub const TOKEN_URL: &str = "https://osu.ppy.sh/oauth/token";
pub const SCOPES: &str = "identify public";
pub const DEFAULT_PORT: u16 = 7270;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OAuthApp {
    pub client_id: String,
    pub client_secret: String,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix ms when the access token expires.
    pub expires_at_ms: i64,
}

impl TokenSet {
    pub fn is_fresh(&self, now_ms: i64) -> bool {
        now_ms + 60_000 < self.expires_at_ms
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
}

impl OAuthApp {
    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    pub fn authorize_url(&self, state: &str) -> String {
        let mut u = url::Url::parse(AUTHORIZE_URL).expect("static url");
        u.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri())
            .append_pair("response_type", "code")
            .append_pair("scope", SCOPES)
            .append_pair("state", state);
        u.into()
    }

    /// Waits (blocking, up to `timeout`) for the browser to hit the callback
    /// and returns the authorization code. Run on a blocking thread.
    pub fn wait_for_code(&self, state: &str, timeout: Duration) -> Result<String> {
        let listener = TcpListener::bind(("127.0.0.1", self.port))
            .map_err(|e| ApiError::OAuth(format!("could not listen on port {}: {e}", self.port)))?;
        listener.set_nonblocking(true).map_err(|e| ApiError::OAuth(e.to_string()))?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).ok();
                    let mut line = String::new();
                    BufReader::new(&stream).read_line(&mut line).ok();
                    let result = parse_callback(&line, state);
                    let body = match &result {
                        Ok(_) => "<h2>O!Coach is signed in.</h2><p>You can close this tab.</p>",
                        Err(_) => "<h2>Sign-in failed.</h2><p>Go back to O!Coach and try again.</p>",
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    if line.starts_with("GET /callback") {
                        return result;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() > deadline {
                        return Err(ApiError::OAuth("timed out waiting for the browser".into()));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(ApiError::OAuth(e.to_string())),
            }
        }
    }

    pub async fn exchange_code(&self, http: &reqwest::Client, code: &str, now_ms: i64) -> Result<TokenSet> {
        self.token_request(
            http,
            &[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("code", code),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &self.redirect_uri()),
            ],
            now_ms,
        )
        .await
    }

    pub async fn refresh(&self, http: &reqwest::Client, refresh_token: &str, now_ms: i64) -> Result<TokenSet> {
        self.token_request(
            http,
            &[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("refresh_token", refresh_token),
                ("grant_type", "refresh_token"),
                ("scope", SCOPES),
            ],
            now_ms,
        )
        .await
    }

    async fn token_request(&self, http: &reqwest::Client, form: &[(&str, &str)], now_ms: i64) -> Result<TokenSet> {
        let resp = http.post(TOKEN_URL).header("Accept", "application/json").form(form).send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(ApiError::OAuth(format!("token endpoint returned {status}")));
        }
        let t: TokenResponse = serde_json::from_str(&body)?;
        Ok(TokenSet { access_token: t.access_token, refresh_token: t.refresh_token, expires_at_ms: now_ms + t.expires_in * 1000 })
    }
}

/// Random state for CSRF protection.
pub fn new_state() -> String {
    use rand::Rng;
    let mut r = rand::thread_rng();
    (0..32).map(|_| format!("{:x}", r.gen::<u8>() & 0xf)).collect()
}

/// Parses `GET /callback?code=...&state=... HTTP/1.1`.
pub fn parse_callback(request_line: &str, expected_state: &str) -> Result<String> {
    let target = request_line.split_whitespace().nth(1).ok_or_else(|| ApiError::OAuth("empty request".into()))?;
    let u = url::Url::parse(&format!("http://127.0.0.1{target}")).map_err(|e| ApiError::OAuth(e.to_string()))?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (k, v) in u.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.to_string()),
            "state" => state = Some(v.to_string()),
            "error" => error = Some(v.to_string()),
            _ => {}
        }
    }
    if let Some(e) = error {
        return Err(ApiError::OAuth(format!("osu! said: {e}")));
    }
    if state.as_deref() != Some(expected_state) {
        return Err(ApiError::OAuth("state did not match; sign-in aborted".into()));
    }
    code.ok_or_else(|| ApiError::OAuth("no code in callback".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_authorize_url() {
        let app = OAuthApp { client_id: "123".into(), client_secret: "s".into(), port: 7270 };
        let u = app.authorize_url("abc");
        assert!(u.starts_with(AUTHORIZE_URL));
        assert!(u.contains("client_id=123"));
        assert!(u.contains("scope=identify+public"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A7270%2Fcallback"));
    }

    #[test]
    fn parses_callback_and_checks_state() {
        assert_eq!(parse_callback("GET /callback?code=xyz&state=s1 HTTP/1.1", "s1").unwrap(), "xyz");
        assert!(parse_callback("GET /callback?code=xyz&state=evil HTTP/1.1", "s1").is_err());
        assert!(parse_callback("GET /callback?error=access_denied&state=s1 HTTP/1.1", "s1").is_err());
        assert_eq!(new_state().len(), 32);
    }

    #[test]
    fn one_shot_callback_server() {
        let app = OAuthApp { client_id: "1".into(), client_secret: "s".into(), port: 47_271 };
        let a2 = app.clone();
        let h = std::thread::spawn(move || a2.wait_for_code("st", Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(200));
        let mut s = std::net::TcpStream::connect(("127.0.0.1", 47_271)).unwrap();
        s.write_all(b"GET /callback?code=c0de&state=st HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(h.join().unwrap().unwrap(), "c0de");
    }
}
