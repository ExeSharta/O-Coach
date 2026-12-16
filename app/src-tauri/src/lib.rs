//! The Tauri shell: wires `ocoach-core` to the web UI.
//!
//! Every command is a thin wrapper. Heavy work runs on a blocking thread so
//! the UI never stalls; errors reach the UI as `AppError { code, message }`.

mod commands;

use std::sync::{Arc, Mutex};

use ocoach_core::{secrets::OsKeyring, watcher::WatchHandle, Core, Dirs, EventSink};
use tauri::{AppHandle, Emitter, Manager};

/// Forwards core events to the web view.
struct TauriEvents(AppHandle);

impl EventSink for TauriEvents {
    fn emit(&self, name: &str, payload: serde_json::Value) {
        let _ = self.0.emit(name, payload);
    }
}

pub struct AppState {
    pub core: Arc<Core>,
    pub watch: Mutex<Option<WatchHandle>>,
}

/// Start-up work, in the background: scan, sessions, map attributes, the
/// daily profile snapshot and the folder watcher.
fn warm_up(app: AppHandle) {
    let state = app.state::<AppState>();
    let core = Arc::clone(&state.core);
    tauri::async_runtime::spawn(async move {
        let c = Arc::clone(&core);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for (client, r) in c.scan_all() {
                if let Err(e) = r {
                    tracing::warn!(client = client.as_str(), "scan failed: {}", e.message);
                }
            }
            let _ = c.assign_sessions();
            let _ = c.clean_import_cache();
        })
        .await;
        match core.start_watching() {
            Ok(h) => *app.state::<AppState>().watch.lock().unwrap_or_else(|p| p.into_inner()) = Some(h),
            Err(e) => tracing::warn!("watcher not started: {}", e.message),
        }
        if let Err(e) = core.api_daily_snapshot().await {
            tracing::info!("no profile snapshot today: {}", e.message);
        }
        // stars and tags for maps that lack them, in small batches
        loop {
            let c = Arc::clone(&core);
            let done = tauri::async_runtime::spawn_blocking(move || c.compute_missing_attrs(200)).await;
            match done {
                Ok(Ok(n)) if n > 0 => core.emit(ocoach_core::contract::events::LIBRARY_CHANGED, &serde_json::json!({ "attrs": n })),
                _ => break,
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            let cache = app.path().app_cache_dir()?;
            // the lazer reader ships as a bundled resource
            if std::env::var_os("OCOACH_LAZER_EXPORT").is_none() {
                if let Ok(res) = app.path().resource_dir() {
                    let exe = if cfg!(windows) { "lazer-export.exe" } else { "lazer-export" };
                    let p = res.join("helpers").join("lazer-export").join(exe);
                    if p.is_file() {
                        std::env::set_var("OCOACH_LAZER_EXPORT", p);
                    }
                }
            }
            let events = Arc::new(TauriEvents(app.handle().clone()));
            let core = Core::open(Dirs::new(data, cache), events, Arc::new(OsKeyring)).map_err(|e| e.message)?;
            app.manage(AppState { core: Arc::new(core), watch: Mutex::new(None) });
            warm_up(app.handle().clone());
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running O!Coach");
}
