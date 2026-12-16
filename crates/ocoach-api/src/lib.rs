//! osu! API v2 client.
//!
//! Rules this client enforces (see <https://osu.ppy.sh/docs/index.html>):
//! - at most 60 requests per minute, spaced about 1 per second, shared by
//!   every caller through one [`RateLimiter`];
//! - on HTTP 429 the whole client rests for 60 s;
//! - every request sends `x-api-version`;
//! - no crawling: callers ask for single, user-triggered lookups and cache
//!   the results (O!Coach caches in its SQLite `api_cache`).

pub mod limiter;
pub mod oauth;
pub mod types;

use std::sync::Arc;

use serde::de::DeserializeOwned;

pub use limiter::{Budget, RateLimiter};
pub use oauth::{OAuthApp, TokenSet};

pub const API_BASE: &str = "https://osu.ppy.sh/api/v2";
pub const API_VERSION: &str = "20240529";

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("not signed in to the osu! API")]
    NotSignedIn,
    #[error("the osu! API rate limit was hit; resting until it resets")]
    RateLimited,
    #[error("osu! API returned {status}: {body}")]
    Status { status: u16, body: String },
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("unexpected response: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("sign-in failed: {0}")]
    OAuth(String),
}

pub type Result<T, E = ApiError> = std::result::Result<T, E>;

/// Thin client. Cheap to clone; all clones share one limiter.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    limiter: Arc<RateLimiter>,
    base: String,
}

impl Client {
    pub fn new(limiter: Arc<RateLimiter>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("O!Coach/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .expect("reqwest client");
        Self { http, limiter, base: API_BASE.into() }
    }

    /// The underlying HTTP client (for the OAuth token endpoint).
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.limiter
    }

    /// GET `path` (relative to the API base) with the given access token.
    pub async fn get_json<T: DeserializeOwned>(&self, token: &str, path: &str, query: &[(&str, String)]) -> Result<T> {
        let text = self.get_text(token, path, query).await?;
        Ok(serde_json::from_str(&text)?)
    }

    pub async fn get_text(&self, token: &str, path: &str, query: &[(&str, String)]) -> Result<String> {
        self.limiter.acquire().await?;
        let resp = self
            .http
            .get(format!("{}{}", self.base, path))
            .bearer_auth(token)
            .header("x-api-version", API_VERSION)
            .header("Accept", "application/json")
            .query(query)
            .send()
            .await?;
        let status = resp.status();
        if status.as_u16() == 429 {
            self.limiter.rest_after_429();
            return Err(ApiError::RateLimited);
        }
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(ApiError::Status { status: status.as_u16(), body: body.chars().take(300).collect() });
        }
        Ok(body)
    }

    // ---- endpoints used by O!Coach --------------------------------------

    pub async fn me(&self, token: &str) -> Result<types::User> {
        self.get_json(token, "/me/osu", &[]).await
    }

    pub async fn user(&self, token: &str, user_id: i64) -> Result<types::User> {
        self.get_json(token, &format!("/users/{user_id}/osu"), &[]).await
    }

    /// `kind` is `best`, `recent` or `firsts`.
    pub async fn user_scores(&self, token: &str, user_id: i64, kind: &str, limit: u32) -> Result<Vec<types::Score>> {
        self.get_json(
            token,
            &format!("/users/{user_id}/scores/{kind}"),
            &[("mode", "osu".into()), ("limit", limit.min(100).to_string()), ("legacy_only", "0".into())],
        )
        .await
    }

    pub async fn beatmap_lookup_md5(&self, token: &str, md5: &str) -> Result<types::Beatmap> {
        self.get_json(token, "/beatmaps/lookup", &[("checksum", md5.to_string())]).await
    }

    pub async fn beatmapset_search(&self, token: &str, query: &str, cursor: Option<&str>) -> Result<types::SearchResult> {
        let mut q = vec![("q", query.to_string()), ("m", "0".to_string())];
        if let Some(c) = cursor {
            q.push(("cursor_string", c.to_string()));
        }
        self.get_json(token, "/beatmapsets/search", &q).await
    }

    pub async fn beatmap_scores(&self, token: &str, beatmap_id: i64) -> Result<types::BeatmapScores> {
        self.get_json(token, &format!("/beatmaps/{beatmap_id}/scores"), &[("mode", "osu".into())]).await
    }

    pub async fn tags(&self, token: &str) -> Result<serde_json::Value> {
        self.get_json(token, "/tags", &[]).await
    }
}
