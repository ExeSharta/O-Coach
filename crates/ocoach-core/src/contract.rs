//! The typed contract between the back end and the UI (v1).
//!
//! Every type here derives `ts_rs::TS`; `cargo test -p ocoach-core
//! export_bindings` writes them to `app/src/bindings/`, so the UI's types are
//! generated from these and cannot drift. Times are Unix ms, durations and
//! offsets are ms, playfield coordinates are osu! pixels (512 × 384).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub use ocoach_analysis::analysis::{Counts, Mistake, MistakeKind, ObjectResult};
pub use ocoach_analysis::heatmap::{AimPoint, Heatmap};
pub use ocoach_analysis::judge::{Cause, Judgement};
pub use ocoach_analysis::map::ObjectKind;
pub use ocoach_analysis::patterns::{MapTag, Pattern, PatternSection};
pub use ocoach_analysis::pp::{MapAttrs, PpAtAcc, StrainSeries};
pub use ocoach_analysis::stats::Histogram;
pub use ocoach_api::Budget;
pub use ocoach_readers::install::Client;

/// Every error the UI can receive. `code` is a stable identifier.
#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
#[ts(export)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, TS, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorCode {
    InstallNotFound,
    LazerHelperMissing,
    LazerReadFailed,
    StableReadFailed,
    ReplayNotFound,
    MapNotFound,
    NotStandard,
    AnalysisFailed,
    ApiNotConfigured,
    ApiNotSignedIn,
    ApiRateLimited,
    ApiFailed,
    Offline,
    ClientNotFound,
    ImportFailed,
    InvalidInput,
    QueryInvalid,
    NotFound,
    Database,
    Io,
    Internal,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}
impl std::error::Error for AppError {}

impl From<ocoach_store::StoreError> for AppError {
    fn from(e: ocoach_store::StoreError) -> Self {
        Self::new(ErrorCode::Database, e.to_string())
    }
}
impl From<ocoach_store::rusqlite::Error> for AppError {
    fn from(e: ocoach_store::rusqlite::Error) -> Self {
        Self::new(ErrorCode::Database, e.to_string())
    }
}
impl From<ocoach_api::ApiError> for AppError {
    fn from(e: ocoach_api::ApiError) -> Self {
        let code = match e {
            ocoach_api::ApiError::NotSignedIn => ErrorCode::ApiNotSignedIn,
            ocoach_api::ApiError::RateLimited => ErrorCode::ApiRateLimited,
            _ => ErrorCode::ApiFailed,
        };
        Self::new(code, e.to_string())
    }
}
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::new(ErrorCode::Io, e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

// ---- paging -----------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PageReq {
    pub cursor: Option<u32>,
    pub limit: Option<u32>,
}

impl PageReq {
    pub fn offset(&self) -> u32 {
        self.cursor.unwrap_or(0)
    }
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(50).clamp(1, 500)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export, concrete(T = MapSummary))]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<u32>,
    pub total: u32,
}

// ---- installs and settings -------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Install {
    pub client: Client,
    pub path: String,
    pub status: InstallStatus,
    pub detail: Option<String>,
    #[ts(type = "number | null")]
    pub last_scan_at: Option<i64>,
    pub maps: u32,
    pub scores: u32,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize, TS, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InstallStatus {
    Ok,
    NotFound,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, PartialEq)]
#[serde(default)]
#[ts(export)]
pub struct Settings {
    /// Where one-click adds go: "stable", "lazer" or "both".
    pub add_target: String,
    /// Which client's pp rules to show: "stable" or "lazer".
    pub pp_mode: String,
    pub post_play_popup: bool,
    pub break_reminder_minutes: Option<u32>,
    pub accent: String,
    pub stable_path: Option<String>,
    pub lazer_path: Option<String>,
    /// Plays this many minutes apart start a new session.
    pub session_gap_minutes: u32,
    pub weakness_window: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            add_target: "stable".into(),
            pp_mode: "stable".into(),
            post_play_popup: true,
            break_reminder_minutes: Some(60),
            accent: "#FF5C93".into(),
            stable_path: None,
            lazer_path: None,
            session_gap_minutes: 30,
            weakness_window: 50,
        }
    }
}

// ---- library ---------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct MapQuery {
    /// osu!-style query, e.g. `stars>5 ar>=9 bpm<200 tag=streams camellia`.
    pub text: String,
    pub sort: Option<String>,
    pub descending: Option<bool>,
    pub page: PageReq,
    pub mods: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QueryError {
    pub message: String,
    /// Byte span in the query text to underline.
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapSummary {
    pub md5: String,
    #[ts(type = "number | null")]
    pub set_id: Option<i64>,
    #[ts(type = "number | null")]
    pub beatmap_id: Option<i64>,
    pub title: String,
    pub artist: String,
    pub mapper: String,
    pub version: String,
    pub status: String,
    pub stars: Option<f64>,
    pub ar: f64,
    pub cs: f64,
    pub od: f64,
    pub hp: f64,
    pub bpm: f64,
    #[ts(type = "number")]
    pub length_ms: i64,
    pub best_grade: Option<String>,
    pub best_pp: Option<f64>,
    pub play_count: u32,
    pub in_stable: bool,
    pub in_lazer: bool,
    pub tags: Vec<String>,
    /// Ask `get_cover` with this key.
    pub cover_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Facet {
    pub key: String,
    pub label: String,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapList {
    pub page: Page<MapSummary>,
    pub facets: Vec<Facet>,
    pub query_errors: Vec<QueryError>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DensityPoint {
    pub time_ms: f64,
    pub objects_per_sec: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapDetail {
    pub summary: MapSummary,
    pub attrs: MapAttrs,
    pub tags: Vec<MapTag>,
    pub sections: Vec<PatternSection>,
    pub hardest_section: Option<PatternSection>,
    pub density: Vec<DensityPoint>,
    pub strains: StrainSeries,
    pub pp_table: Vec<PpAtAcc>,
    pub scores: Vec<ScoreSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Cover {
    /// Local file paths, for Tauri's `convertFileSrc`.
    pub small: String,
    pub large: String,
}

// ---- scores and reports ---------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct ScoreQuery {
    pub beatmap_md5: Option<String>,
    #[ts(type = "number | null")]
    pub from_ms: Option<i64>,
    #[ts(type = "number | null")]
    pub to_ms: Option<i64>,
    pub client: Option<Client>,
    pub page: PageReq,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ScoreSummary {
    pub id: String,
    pub client: Client,
    pub beatmap_md5: String,
    pub title: String,
    pub version: String,
    pub artist: String,
    #[ts(type = "number")]
    pub played_at: i64,
    pub mods: String,
    pub accuracy: f64,
    pub grade: String,
    pub max_combo: u32,
    pub misses: u32,
    pub pp: Option<f64>,
    pub ur: Option<f64>,
    pub stars: Option<f64>,
    pub has_replay: bool,
    pub analyzed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ScorePage {
    pub items: Vec<ScoreSummary>,
    pub next_cursor: Option<u32>,
    pub total: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct SkillQuery {
    pub skill: Option<String>,
    pub stars_min: Option<f64>,
    pub stars_max: Option<f64>,
    pub bpm_min: Option<f64>,
    pub bpm_max: Option<f64>,
    pub mods: Option<String>,
    pub tags: Vec<String>,
    /// Let O!Coach pick ranges from the weakness profile.
    pub auto: bool,
    pub page: PageReq,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Fix {
    pub title: String,
    pub detail: String,
    pub drill: SkillQuery,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Deltas {
    /// This play minus your recent average.
    pub accuracy: Option<f64>,
    pub ur: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PlayReport {
    pub score: ScoreSummary,
    pub client: Client,
    pub mods: String,
    pub rate: f64,
    pub ar: f64,
    pub od: f64,
    pub cs: f64,
    pub bpm: f64,
    pub stars: f64,
    pub grade: String,
    pub accuracy: f64,
    /// 1-based rank of this play among your scores on the map.
    pub personal_rank: u32,
    pub deltas: Deltas,
    pub best_ur_on_map: Option<f64>,
    pub ur: Option<f64>,
    pub ur_converted: Option<f64>,
    pub mean_offset_ms: Option<f64>,
    pub hit_error_histogram: Histogram,
    pub counts: Counts,
    pub judged_match: bool,
    pub slider_breaks: u32,
    pub mistakes: Vec<Mistake>,
    pub cause_summary: Vec<CauseCount>,
    pub pattern_mistakes: Vec<PatternCount>,
    pub pp: f64,
    pub if_fc_pp: f64,
    pub strains: StrainSeries,
    pub sections: Vec<PatternSection>,
    pub fixes: Vec<Fix>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CauseCount {
    pub cause: Cause,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PatternCount {
    pub pattern: Pattern,
    pub count: u32,
}

/// Lightweight summary sent with `analysis_ready` for the post-play popup.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AnalysisReady {
    pub score_id: String,
    pub title: String,
    pub version: String,
    pub grade: String,
    pub accuracy: f64,
    pub pp: Option<f64>,
    pub ur: Option<f64>,
    pub misses: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReplayMeta {
    pub score_id: String,
    pub duration_ms: f64,
    pub frame_count: u32,
    pub radius: f64,
    pub hard_rock: bool,
    pub objects: Vec<ObjectResult>,
    pub mistakes: Vec<Mistake>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct HeatmapQuery {
    pub score_id: Option<String>,
    pub last_n: Option<u32>,
    pub min_jump_px: Option<f32>,
    pub pattern: Option<Pattern>,
    pub max_points: Option<u32>,
}

// ---- coaching ---------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillValue {
    pub axis: String,
    /// 0..100
    pub value: f64,
    pub previous: Option<f64>,
    pub delta: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Weakness {
    pub axis: String,
    pub title: String,
    pub evidence: String,
    pub drill: SkillQuery,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillProfile {
    pub plays_used: u32,
    pub axes: Vec<SkillValue>,
    pub weaknesses: Vec<Weakness>,
    pub avg_ur: Option<f64>,
    pub mean_bias_ms: Option<f64>,
    pub slider_breaks_per_play: f64,
    pub misses_per_play: f64,
    pub comfort_stars: Option<f64>,
    #[ts(type = "number | null")]
    pub previous_taken_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapPick {
    pub map: MapSummary,
    /// 0..100: how well the map trains the asked skill at your level.
    pub fit: u32,
    pub reason: String,
    pub pp_ss: Option<f64>,
    pub pp_98: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PickPage {
    pub items: Vec<MapPick>,
    pub next_cursor: Option<u32>,
    pub total: u32,
    pub resolved: SkillQuery,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProgressPoint {
    pub date: String,
    pub pp: Option<f64>,
    #[ts(type = "number | null")]
    pub global_rank: Option<i64>,
    pub accuracy: Option<f64>,
    #[ts(type = "number | null")]
    pub play_count: Option<i64>,
    /// From local analyses that day.
    pub avg_ur: Option<f64>,
    pub plays: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionPlay {
    pub score_id: String,
    #[ts(type = "number")]
    pub played_at: i64,
    pub title: String,
    pub accuracy: f64,
    pub ur: Option<f64>,
    pub misses: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Session {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub start_at: i64,
    #[ts(type = "number")]
    pub end_at: i64,
    #[ts(type = "number | null")]
    pub warmup_end_at: Option<i64>,
    pub plays: Vec<SessionPlay>,
    pub avg_ur: Option<f64>,
    pub avg_accuracy: f64,
    /// UR climbed over the session (fatigue hint).
    pub ur_rising: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Goal {
    #[ts(type = "number")]
    pub id: i64,
    pub kind: String,
    pub target: f64,
    pub unit: String,
    pub period: String,
    pub current: f64,
    pub done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NewGoal {
    /// `plays`, `practice_days`, `ur_below`, `accuracy_above`, `pp`.
    pub kind: String,
    pub target: f64,
    /// `week` or `month`.
    pub period: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DayActivity {
    pub date: String,
    pub plays: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Streak {
    pub current_days: u32,
    pub longest_days: u32,
    pub played_today: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WeeklyReport {
    pub week_start: String,
    pub plays: u32,
    pub practice_minutes: u32,
    pub avg_ur: Option<f64>,
    pub avg_accuracy: Option<f64>,
    pub best_play: Option<ScoreSummary>,
    pub top_cause: Option<Cause>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApiStatus {
    pub configured: bool,
    pub signed_in: bool,
    pub username: Option<String>,
    #[ts(type = "number | null")]
    pub user_id: Option<i64>,
    pub budget: Budget,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TopPlay {
    #[ts(type = "number")]
    pub score_id: i64,
    #[ts(type = "number")]
    pub beatmap_id: i64,
    pub title: String,
    pub version: String,
    pub pp: Option<f64>,
    pub accuracy: f64,
    pub mods: String,
    pub rank: String,
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Collection {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub source: String,
    pub smart_query: Option<String>,
    pub size: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImportResult {
    pub path: String,
    pub target: Client,
    pub started: bool,
    pub detail: String,
}

// ---- events -----------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ScanProgress {
    pub client: Client,
    pub phase: String,
    pub done: u32,
    pub total: u32,
}

/// Event names, so both sides agree.
pub mod events {
    pub const SCAN_PROGRESS: &str = "scan_progress";
    pub const NEW_SCORE: &str = "new_score";
    pub const ANALYSIS_READY: &str = "analysis_ready";
    pub const API_BUDGET: &str = "api_budget";
    pub const LIBRARY_CHANGED: &str = "library_changed";
    pub const SETTINGS_CHANGED: &str = "settings_changed";
    pub const IMPORT_PROGRESS: &str = "import_progress";
}
