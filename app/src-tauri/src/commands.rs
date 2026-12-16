//! IPC commands. Names and argument names match `app/src/api.ts`.

use std::path::PathBuf;
use std::sync::Arc;

use ocoach_core::contract::*;
use ocoach_core::Core;
use tauri::ipc::Response;
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::AppState;

type R<T> = Result<T, AppError>;

/// Runs `f` on a blocking thread with the core.
async fn blocking<T: Send + 'static>(s: &State<'_, AppState>, f: impl FnOnce(&Core) -> R<T> + Send + 'static) -> R<T> {
    let core: Arc<Core> = Arc::clone(&s.core);
    tauri::async_runtime::spawn_blocking(move || f(&core)).await.map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?
}

// ---- settings and installs ---------------------------------------------

#[tauri::command]
async fn get_settings(s: State<'_, AppState>) -> R<Settings> {
    s.core.get_settings()
}

#[tauri::command]
async fn set_settings(s: State<'_, AppState>, settings: Settings) -> R<Settings> {
    s.core.set_settings(&settings)
}

#[tauri::command]
async fn get_installs(s: State<'_, AppState>) -> R<Vec<Install>> {
    blocking(&s, |c| c.get_installs()).await
}

#[tauri::command]
async fn set_install_path(s: State<'_, AppState>, client: Client, path: String) -> R<Install> {
    blocking(&s, move |c| c.set_install_path(client, &path)).await
}

#[tauri::command]
async fn rescan(s: State<'_, AppState>) -> R<Vec<Install>> {
    blocking(&s, |c| {
        c.scan_all();
        c.assign_sessions()?;
        c.get_installs()
    })
    .await
}

// ---- library -------------------------------------------------------------

#[tauri::command]
async fn list_maps(s: State<'_, AppState>, query: MapQuery) -> R<MapList> {
    blocking(&s, move |c| c.list_maps(&query)).await
}

#[tauri::command]
async fn get_map(s: State<'_, AppState>, md5: String, mods: Option<String>) -> R<MapDetail> {
    blocking(&s, move |c| c.get_map(&md5, mods.as_deref())).await
}

#[tauri::command]
async fn find_similar(s: State<'_, AppState>, md5: String, limit: Option<u32>) -> R<Vec<MapSummary>> {
    blocking(&s, move |c| c.find_similar(&md5, limit.unwrap_or(20))).await
}

#[tauri::command]
async fn get_cover(s: State<'_, AppState>, key: String) -> R<Cover> {
    blocking(&s, move |c| c.get_cover(&key)).await
}

#[tauri::command]
async fn list_collections(s: State<'_, AppState>) -> R<Vec<Collection>> {
    blocking(&s, |c| c.list_collections()).await
}

#[tauri::command]
async fn save_smart_collection(s: State<'_, AppState>, name: String, query: String) -> R<Collection> {
    blocking(&s, move |c| c.save_smart_collection(&name, &query)).await
}

#[tauri::command]
async fn import_osz(s: State<'_, AppState>, path: String) -> R<Vec<ImportResult>> {
    blocking(&s, move |c| c.import_osz(&PathBuf::from(path))).await
}

// ---- scores, reports, replays ------------------------------------------

#[tauri::command]
async fn list_scores(s: State<'_, AppState>, query: ScoreQuery) -> R<ScorePage> {
    blocking(&s, move |c| c.list_scores(&query)).await
}

#[tauri::command]
async fn get_report(s: State<'_, AppState>, score_id: String) -> R<PlayReport> {
    blocking(&s, move |c| c.get_report(&score_id)).await
}

#[tauri::command]
async fn get_replay_meta(s: State<'_, AppState>, score_id: String) -> R<ReplayMeta> {
    blocking(&s, move |c| c.get_replay_meta(&score_id)).await
}

/// Raw little-endian frames: `f32 t, f32 x, f32 y, u32 keys` per record.
#[tauri::command]
async fn get_replay_frames(s: State<'_, AppState>, score_id: String, from_ms: Option<f64>, to_ms: Option<f64>) -> R<Response> {
    blocking(&s, move |c| c.get_replay_frames_bin(&score_id, from_ms, to_ms)).await.map(Response::new)
}

#[tauri::command]
async fn import_replay(s: State<'_, AppState>, path: String) -> R<AnalysisReady> {
    blocking(&s, move |c| c.import_replay_file(&PathBuf::from(path))).await
}

#[tauri::command]
async fn get_heatmap(s: State<'_, AppState>, query: HeatmapQuery) -> R<Heatmap> {
    blocking(&s, move |c| c.get_heatmap(&query)).await
}

// ---- coaching --------------------------------------------------------------

#[tauri::command]
async fn get_skill_profile(s: State<'_, AppState>) -> R<SkillProfile> {
    blocking(&s, |c| c.get_skill_profile()).await
}

#[tauri::command]
async fn search_by_skill(s: State<'_, AppState>, query: SkillQuery) -> R<PickPage> {
    blocking(&s, move |c| c.search_by_skill(&query)).await
}

// ---- sessions, goals, progress ---------------------------------------------

#[tauri::command]
async fn list_sessions(s: State<'_, AppState>, from_ms: i64, to_ms: i64) -> R<Vec<Session>> {
    blocking(&s, move |c| c.list_sessions(from_ms, to_ms)).await
}

#[tauri::command]
async fn get_streak(s: State<'_, AppState>, tz_offset_min: i32) -> R<Streak> {
    blocking(&s, move |c| c.get_streak(tz_offset_min)).await
}

#[tauri::command]
async fn get_activity(s: State<'_, AppState>, days: u32, tz_offset_min: i32) -> R<Vec<DayActivity>> {
    blocking(&s, move |c| c.get_activity(days, tz_offset_min)).await
}

#[tauri::command]
async fn get_weekly_report(s: State<'_, AppState>, day_ms: i64, tz_offset_min: i32) -> R<WeeklyReport> {
    blocking(&s, move |c| c.get_weekly_report(day_ms, tz_offset_min)).await
}

#[tauri::command]
async fn list_goals(s: State<'_, AppState>, tz_offset_min: i32) -> R<Vec<Goal>> {
    blocking(&s, move |c| c.list_goals(tz_offset_min)).await
}

#[tauri::command]
async fn add_goal(s: State<'_, AppState>, goal: NewGoal) -> R<Goal> {
    blocking(&s, move |c| c.add_goal(&goal)).await
}

#[tauri::command]
async fn delete_goal(s: State<'_, AppState>, id: i64) -> R<()> {
    blocking(&s, move |c| c.delete_goal(id)).await
}

#[tauri::command]
async fn get_progress(s: State<'_, AppState>, days: u32, tz_offset_min: i32) -> R<Vec<ProgressPoint>> {
    blocking(&s, move |c| c.get_progress(days, tz_offset_min)).await
}

// ---- osu! API ----------------------------------------------------------------

#[tauri::command]
async fn api_status(s: State<'_, AppState>) -> R<ApiStatus> {
    Ok(s.core.api_status())
}

#[tauri::command]
async fn api_configure(s: State<'_, AppState>, client_id: String, client_secret: String) -> R<ApiStatus> {
    s.core.api_configure(&client_id, &client_secret)
}

/// Opens the osu! sign-in page in the browser and waits for the callback.
#[tauri::command]
async fn api_sign_in(app: tauri::AppHandle, s: State<'_, AppState>) -> R<ApiStatus> {
    let (url, state) = s.core.api_begin_sign_in()?;
    app.opener().open_url(url, None::<&str>).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    s.core.api_finish_sign_in(state).await
}

#[tauri::command]
async fn api_sign_out(s: State<'_, AppState>) -> R<ApiStatus> {
    s.core.api_sign_out()
}

#[tauri::command]
async fn api_top_plays(s: State<'_, AppState>) -> R<Vec<TopPlay>> {
    s.core.api_top_plays().await
}

#[tauri::command]
async fn api_community_tags(s: State<'_, AppState>, md5: String) -> R<Vec<String>> {
    s.core.api_community_tags(&md5).await
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_settings,
        set_settings,
        get_installs,
        set_install_path,
        rescan,
        list_maps,
        get_map,
        find_similar,
        get_cover,
        list_collections,
        save_smart_collection,
        import_osz,
        list_scores,
        get_report,
        get_replay_meta,
        get_replay_frames,
        import_replay,
        get_heatmap,
        get_skill_profile,
        search_by_skill,
        list_sessions,
        get_streak,
        get_activity,
        get_weekly_report,
        list_goals,
        add_goal,
        delete_goal,
        get_progress,
        api_status,
        api_configure,
        api_sign_in,
        api_sign_out,
        api_top_plays,
        api_community_tags,
    ]
}
