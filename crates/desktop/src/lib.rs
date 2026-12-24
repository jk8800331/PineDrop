use lan_im_core::{
    config::AppConfig,
    engine::{CoreEngine, CoreEvent, TransferProgress},
    pairing::PairingChallenge,
    store::StoredMessage,
    LocalProfile, PeerInfo,
};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, State};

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
        .save_outgoing_message(&peer_id, text)
        .await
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
            subscribe_transfer_progress,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PineDrop desktop app");
}
