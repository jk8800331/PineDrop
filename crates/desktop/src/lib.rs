use std::path::PathBuf;

use lan_im_core::{
    config::AppConfig,
    engine::{CoreEngine, CoreEvent, TransferProgress},
    pairing::PairingChallenge,
    store::StoredMessage,
    DownloadDirChangeResult, LocalProfile, PeerInfo,
};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

struct AppState {
    engine: CoreEngine,
}

#[tauri::command]
async fn get_profile(state: State<'_, AppState>) -> Result<LocalProfile, String> {
    Ok(state.engine.get_profile().await)
}

#[tauri::command]
async fn update_nickname(
    state: State<'_, AppState>,
    nickname: String,
) -> Result<LocalProfile, String> {
    Ok(state.engine.update_nickname(nickname).await)
}

#[tauri::command]
async fn list_peers(state: State<'_, AppState>) -> Result<Vec<PeerInfo>, String> {
    Ok(state.engine.list_peers().await)
}

#[tauri::command]
async fn request_pair(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<PairingChallenge, String> {
    state
        .engine
        .request_pair(&peer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn respond_pair(
    state: State<'_, AppState>,
    peer_id: String,
    accept: bool,
) -> Result<(), String> {
    state
        .engine
        .respond_pair(&peer_id, accept)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_messages(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<Vec<StoredMessage>, String> {
    state
        .engine
        .list_messages(&peer_id, 200)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_text(
    state: State<'_, AppState>,
    peer_id: String,
    text: String,
) -> Result<StoredMessage, String> {
    state
        .engine
        .send_text(&peer_id, text)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    let paths = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| {
                p.into_path()
                    .ok()
                    .map(|pb| pb.to_string_lossy().to_string())
            })
            .collect::<Vec<String>>()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(paths)
}

#[tauri::command]
async fn send_files(
    state: State<'_, AppState>,
    peer_id: String,
    paths: Vec<String>,
) -> Result<TransferProgress, String> {
    let path_bufs = paths.into_iter().map(PathBuf::from).collect();
    state
        .engine
        .send_files(&peer_id, path_bufs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn accept_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .accept_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn reject_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .reject_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cancel_transfer(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .engine
        .cancel_transfer(&task_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_download_dir(app: AppHandle) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|pb| pb.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked)
}

#[tauri::command]
async fn change_download_dir(
    state: State<'_, AppState>,
    new_dir: String,
    migrate_existing: bool,
) -> Result<DownloadDirChangeResult, String> {
    state
        .engine
        .change_download_dir(PathBuf::from(new_dir), migrate_existing)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_auto_accept_from_trusted(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    state
        .engine
        .set_auto_accept_from_trusted(enabled)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_download_dir(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.engine.get_profile().await.download_dir;
    let _ = tokio::fs::create_dir_all(&dir).await;
    app.opener()
        .open_path(dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Stream throttled (~100 ms) transfer progress snapshots directly to Vue 3.
#[tauri::command]
async fn subscribe_transfer_progress(
    state: State<'_, AppState>,
    on_progress: Channel<TransferProgress>,
) -> Result<(), String> {
    let mut rx = state.engine.subscribe();
    tauri::async_runtime::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let CoreEvent::TransferProgress(progress) = event {
                if on_progress.send(progress).is_err() {
                    break;
                }
            }
        }
    });
    Ok(())
}

fn spawn_event_bridge(app: AppHandle, engine: CoreEngine) {
    let mut rx = engine.subscribe();
    tauri::async_runtime::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if matches!(event, CoreEvent::TransferProgress(_)) {
                continue;
            }
            let _ = app.emit("core-event", &event);
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .try_init()
        .ok();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let engine = tauri::async_runtime::block_on(CoreEngine::init(AppConfig::default()))?;
            spawn_event_bridge(handle, engine.clone());
            app.manage(AppState { engine });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_profile,
            update_nickname,
            list_peers,
            request_pair,
            respond_pair,
            list_messages,
            send_text,
            pick_files,
            send_files,
            accept_transfer,
            reject_transfer,
            cancel_transfer,
            pick_download_dir,
            change_download_dir,
            set_auto_accept_from_trusted,
            open_download_dir,
            subscribe_transfer_progress,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PineDrop desktop app");
}
