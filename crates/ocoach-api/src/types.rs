//! The parts of API v2 responses O!Coach uses. Unknown fields are ignored and
//! missing ones default, so API additions never break decoding.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub country_code: String,
    pub avatar_url: String,
    pub statistics: Option<UserStatistics>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserStatistics {
    pub pp: f64,
    pub global_rank: Option<i64>,
    pub country_rank: Option<i64>,
    pub hit_accuracy: f64,
    pub play_count: i64,
    pub play_time: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Score {
    pub id: i64,
    pub accuracy: f64,
    pub pp: Option<f64>,
    pub max_combo: i64,
    pub ended_at: Option<String>,
    pub created_at: Option<String>,
    pub rank: String,
    pub mods: serde_json::Value,
    pub statistics: serde_json::Value,
    pub beatmap: Option<Beatmap>,
    pub beatmapset: Option<Beatmapset>,
    pub user_id: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Beatmap {
    pub id: i64,
    pub beatmapset_id: i64,
    pub checksum: Option<String>,
    pub version: String,
    pub difficulty_rating: f64,
    pub mode: String,
    pub status: String,
    pub bpm: Option<f64>,
    pub ar: f64,
    pub cs: f64,
    pub accuracy: f64,
    pub drain: f64,
    pub total_length: i64,
    pub hit_length: i64,
    /// Community tag ids with vote counts (`[{tag_id, count}]`), when the API
    /// includes them for this map.
    pub top_tag_ids: Option<Vec<TagCount>>,
    pub beatmapset: Option<Beatmapset>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TagCount {
    pub tag_id: i64,
    pub count: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Beatmapset {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub status: String,
    pub ranked_date: Option<String>,
    pub beatmaps: Option<Vec<Beatmap>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchResult {
    pub beatmapsets: Vec<Beatmapset>,
    pub cursor_string: Option<String>,
    pub total: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BeatmapScores {
    pub scores: Vec<Score>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tolerant_decoding() {
        let u: User = serde_json::from_str(
            r#"{"id":1234567,"username":"Player","statistics":{"pp":4321.5,"global_rank":12345,"extra":1},"new_field":true}"#,
        )
        .unwrap();
        assert_eq!(u.statistics.unwrap().global_rank, Some(12345));
        let b: Beatmap = serde_json::from_str(r#"{"id":1,"top_tag_ids":[{"tag_id":7,"count":12}]}"#).unwrap();
        assert_eq!(b.top_tag_ids.unwrap()[0].count, 12);
    }
}
