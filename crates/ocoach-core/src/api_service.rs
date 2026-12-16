//! The osu! API side of O!Coach: sign-in, profile snapshots, top plays and
//! community tags. Everything goes through one shared rate limiter and is
//! cached; nothing here crawls. Each user signs in with their own OAuth app
//! (created at osu.ppy.sh/home/account/edit), so O!Coach ships no secret.

use std::sync::Arc;
use std::time::Duration;

use ocoach_api::{oauth, Client, OAuthApp, RateLimiter, TokenSet};
use ocoach_store::rusqlite::params;

use crate::contract::*;
use crate::util::{date_string, day_number, now_ms};
use crate::Core;

const K_APP: &str = "osu_oauth_app";
const K_TOKEN: &str = "osu_token";
pub const CALLBACK_PORT: u16 = 7270;

pub struct ApiService {
    pub client: Client,
    /// Serialises token refreshes.
    refresh: tokio::sync::Mutex<()>,
}

impl Default for ApiService {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiService {
    pub fn new() -> Self {
        let limiter = Arc::new(RateLimiter::new(ocoach_api::limiter::PER_MINUTE, ocoach_api::limiter::MIN_SPACING));
        Self { client: Client::new(limiter), refresh: tokio::sync::Mutex::new(()) }
    }
}

fn api_err(e: ocoach_api::ApiError) -> AppError {
    let code = match e {
        ocoach_api::ApiError::NotSignedIn => ErrorCode::ApiNotSignedIn,
        ocoach_api::ApiError::RateLimited => ErrorCode::ApiRateLimited,
        ocoach_api::ApiError::Network(_) => ErrorCode::Offline,
        _ => ErrorCode::ApiFailed,
    };
    AppError::new(code, e.to_string())
}

/// Lazer API mods come as `[{"acronym":"HD"}]`, older shapes as `["HD"]`.
pub fn mods_string(v: &serde_json::Value) -> String {
    let parts: Vec<String> = v
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m.as_str().map(String::from).or_else(|| m.get("acronym").and_then(|x| x.as_str()).map(String::from)))
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        "NM".into()
    } else {
        parts.join("")
    }
}

impl Core {
    fn oauth_app(&self) -> Option<OAuthApp> {
        serde_json::from_str(&self.secrets.get(K_APP)?).ok()
    }

    fn tokens(&self) -> Option<TokenSet> {
        serde_json::from_str(&self.secrets.get(K_TOKEN)?).ok()
    }

    /// Saves the user's own OAuth app (client id and secret) to the OS credential store.
    pub fn api_configure(&self, client_id: &str, client_secret: &str) -> AppResult<ApiStatus> {
        let client_id = client_id.trim();
        if client_id.is_empty() || !client_id.chars().all(|c| c.is_ascii_digit()) || client_secret.trim().is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput, "the client ID is a number and the secret cannot be empty"));
        }
        let app = OAuthApp { client_id: client_id.into(), client_secret: client_secret.trim().into(), port: CALLBACK_PORT };
        self.secrets.set(K_APP, &serde_json::to_string(&app).unwrap_or_default()).map_err(|e| AppError::new(ErrorCode::Internal, e))?;
        let _ = self.secrets.delete(K_TOKEN);
        Ok(self.api_status())
    }

    pub fn api_status(&self) -> ApiStatus {
        let user: Option<(i64, String)> = self.db().get_json("api_user").ok().flatten();
        ApiStatus {
            configured: self.oauth_app().is_some(),
            signed_in: self.tokens().is_some(),
            username: user.as_ref().map(|u| u.1.clone()),
            user_id: user.map(|u| u.0),
            budget: self.api.client.limiter().budget(),
        }
    }

    /// The URL to open in the browser, and the state to pass to [`Core::api_finish_sign_in`].
    pub fn api_begin_sign_in(&self) -> AppResult<(String, String)> {
        let app = self.oauth_app().ok_or_else(|| AppError::new(ErrorCode::ApiNotConfigured, "add your osu! OAuth app first"))?;
        let state = oauth::new_state();
        Ok((app.authorize_url(&state), state))
    }

    /// Waits for the browser callback, exchanges the code and stores the tokens.
    pub async fn api_finish_sign_in(&self, state: String) -> AppResult<ApiStatus> {
        let app = self.oauth_app().ok_or_else(|| AppError::new(ErrorCode::ApiNotConfigured, "add your osu! OAuth app first"))?;
        let app2 = app.clone();
        let code = tokio::task::spawn_blocking(move || app2.wait_for_code(&state, Duration::from_secs(180)))
            .await
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?
            .map_err(api_err)?;
        let tokens = app.exchange_code(self.api.client.http(), &code, now_ms()).await.map_err(api_err)?;
        self.secrets
            .set(K_TOKEN, &serde_json::to_string(&tokens).unwrap_or_default())
            .map_err(|e| AppError::new(ErrorCode::Internal, e))?;
        let me = self.api.client.me(&tokens.access_token).await.map_err(api_err)?;
        self.db().set_json("api_user", &(me.id, me.username.clone()))?;
        self.record_profile(&me)?;
        Ok(self.api_status())
    }

    pub fn api_sign_out(&self) -> AppResult<ApiStatus> {
        let _ = self.secrets.delete(K_TOKEN);
        self.db().conn.execute("DELETE FROM setting WHERE key = 'api_user'", [])?;
        self.db().conn.execute("DELETE FROM api_cache", [])?;
        Ok(self.api_status())
    }

    /// A fresh access token, refreshing it when needed.
    async fn access_token(&self) -> AppResult<String> {
        let _g = self.api.refresh.lock().await;
        let t = self.tokens().ok_or_else(|| AppError::new(ErrorCode::ApiNotSignedIn, "sign in to the osu! API first"))?;
        if t.is_fresh(now_ms()) {
            return Ok(t.access_token);
        }
        let app = self.oauth_app().ok_or_else(|| AppError::new(ErrorCode::ApiNotConfigured, "add your osu! OAuth app first"))?;
        let rt = t.refresh_token.ok_or_else(|| AppError::new(ErrorCode::ApiNotSignedIn, "your sign-in expired; sign in again"))?;
        match app.refresh(self.api.client.http(), &rt, now_ms()).await {
            Ok(new) => {
                self.secrets
                    .set(K_TOKEN, &serde_json::to_string(&new).unwrap_or_default())
                    .map_err(|e| AppError::new(ErrorCode::Internal, e))?;
                Ok(new.access_token)
            }
            Err(e) => {
                let _ = self.secrets.delete(K_TOKEN);
                Err(AppError::new(ErrorCode::ApiNotSignedIn, format!("your sign-in expired; sign in again ({e})")))
            }
        }
    }

    fn after_call(&self) {
        self.emit(events::API_BUDGET, &self.api.client.limiter().budget());
    }

    fn record_profile(&self, me: &ocoach_api::types::User) -> AppResult<()> {
        if let Some(s) = &me.statistics {
            let date = date_string(day_number(now_ms(), 0));
            self.db().conn.execute(
                "INSERT OR REPLACE INTO profile_snapshot(date, pp, global_rank, country_rank, accuracy, play_count, taken_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![date, s.pp, s.global_rank, s.country_rank, s.hit_accuracy, s.play_count, now_ms()],
            )?;
        }
        Ok(())
    }

    /// One profile snapshot per UTC day (call on start-up; no-op if done today).
    pub async fn api_daily_snapshot(&self) -> AppResult<bool> {
        let date = date_string(day_number(now_ms(), 0));
        let have: i64 = self.db().conn.query_row("SELECT COUNT(*) FROM profile_snapshot WHERE date = ?1", [&date], |r| r.get(0))?;
        if have > 0 || self.tokens().is_none() {
            return Ok(false);
        }
        let token = self.access_token().await?;
        let me = self.api.client.me(&token).await.map_err(api_err);
        self.after_call();
        self.record_profile(&me?)?;
        Ok(true)
    }

    async fn cached<T, F, Fut>(&self, key: &str, ttl_ms: i64, fetch: F) -> AppResult<T>
    where
        T: serde::Serialize + serde::de::DeserializeOwned,
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = ocoach_api::Result<T>>,
    {
        if let Some(body) = self.db().cache_get(key, now_ms())? {
            if let Ok(v) = serde_json::from_str(&body) {
                return Ok(v);
            }
        }
        let token = self.access_token().await?;
        let r = fetch(token).await;
        self.after_call();
        let v = r.map_err(api_err)?;
        self.db().cache_put(key, &serde_json::to_string(&v).unwrap_or_default(), now_ms(), ttl_ms)?;
        Ok(v)
    }

    /// Your top 100 plays from the website (cached for an hour).
    pub async fn api_top_plays(&self) -> AppResult<Vec<TopPlay>> {
        let uid = self.api_status().user_id.ok_or_else(|| AppError::new(ErrorCode::ApiNotSignedIn, "sign in to the osu! API first"))?;
        let client = self.api.client.clone();
        let scores =
            self.cached(&format!("best:{uid}"), 3_600_000, |t| async move { client.user_scores(&t, uid, "best", 100).await }).await?;
        Ok(scores
            .into_iter()
            .map(|s| TopPlay {
                score_id: s.id,
                beatmap_id: s.beatmap.as_ref().map_or(0, |b| b.id),
                title: s.beatmapset.as_ref().map(|b| b.title.clone()).unwrap_or_default(),
                version: s.beatmap.as_ref().map(|b| b.version.clone()).unwrap_or_default(),
                pp: s.pp,
                accuracy: s.accuracy * 100.0,
                mods: mods_string(&s.mods),
                rank: s.rank,
                ended_at: s.ended_at.or(s.created_at),
            })
            .collect())
    }

    /// Fetches community tags for one map you open (cached for a week) and
    /// stores them next to the local tags. Only ever called for one map at a time.
    pub async fn api_community_tags(&self, md5: &str) -> AppResult<Vec<String>> {
        if !md5.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::new(ErrorCode::NotFound, "bad map key"));
        }
        let client = self.api.client.clone();
        let md5s = md5.to_string();
        let bm =
            self.cached(&format!("lookup:{md5}"), 7 * 86_400_000, |t| async move { client.beatmap_lookup_md5(&t, &md5s).await }).await?;
        let client = self.api.client.clone();
        let all = self.cached("tags", 7 * 86_400_000, |t| async move { client.tags(&t).await }).await?;
        let names: std::collections::HashMap<i64, String> = all
            .get("tags")
            .and_then(|t| t.as_array())
            .map(|a| a.iter().filter_map(|t| Some((t.get("id")?.as_i64()?, t.get("name")?.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        let counts = bm.top_tag_ids.unwrap_or_default();
        let max = counts.iter().map(|c| c.count).max().unwrap_or(1).max(1) as f64;
        let mut out = Vec::new();
        let mut store = self.db();
        let tx = store.conn.transaction()?;
        tx.execute(
            "UPDATE beatmap SET online_id = ?2, set_id = COALESCE(set_id, ?3) WHERE md5 = ?1",
            params![md5, bm.id, bm.beatmapset_id],
        )?;
        tx.execute("DELETE FROM map_tag WHERE md5 = ?1 AND source = 'community'", [md5])?;
        for c in counts {
            if let Some(n) = names.get(&c.tag_id) {
                tx.execute(
                    "INSERT OR REPLACE INTO map_tag(md5, tag, source, confidence) VALUES (?1, ?2, 'community', ?3)",
                    params![md5, n.to_lowercase(), c.count as f64 / max],
                )?;
                out.push(n.clone());
            }
        }
        tx.commit()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_shapes() {
        assert_eq!(mods_string(&serde_json::json!([{"acronym": "HD"}, {"acronym": "DT"}])), "HDDT");
        assert_eq!(mods_string(&serde_json::json!(["HR"])), "HR");
        assert_eq!(mods_string(&serde_json::json!([])), "NM");
    }

    #[test]
    fn configure_validates_and_stores_in_secrets() {
        let (c, _d) = crate::testutil::core();
        assert!(c.api_configure("abc", "x").is_err());
        let s = c.api_configure("12345", "secret").unwrap();
        assert!(s.configured && !s.signed_in);
        let (url, state) = c.api_begin_sign_in().unwrap();
        assert!(url.contains("client_id=12345") && url.contains(&state));
        // the secret never lands in the database
        let n: i64 = c.db().conn.query_row("SELECT COUNT(*) FROM setting WHERE value LIKE '%secret%'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
