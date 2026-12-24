use std::path::PathBuf;

use lan_im_core::{
    config::AppConfig,
    engine::{CoreEngine, CoreEvent, TransferProgress},
    pairing::PairingChallenge,
    store::StoredMessage,
    DownloadDirChangeResult, LocalProfile, PeerInfo, UserPreferences,
};
use tauri::{
    ipc::Channel,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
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
async fn pick_folder_to_send(app: AppHandle) -> Result<Option<String>, String> {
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
async fn send_clipboard_image(
    state: State<'_, AppState>,
    peer_id: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<TransferProgress, String> {
    let path = state
        .engine
        .save_clipboard_image(&file_name, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    state
        .engine
        .send_files(&peer_id, vec![path])
        .await
        .map_err(|e| e.to_string())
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
async fn get_preferences(state: State<'_, AppState>) -> Result<UserPreferences, String> {
    Ok(state.engine.get_preferences().await)
}

#[tauri::command]
async fn set_preferences(
    state: State<'_, AppState>,
    prefs: UserPreferences,
) -> Result<UserPreferences, String> {
    state
        .engine
        .set_preferences(prefs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_test_notification(app: AppHandle) -> Result<(), String> {
    app.notification()
        .builder()
        .title("PineDrop")
        .body("系统通知与提示音已就绪，收到消息或文件时会在此提醒。")
        .show()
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

fn format_bytes_short(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let preview: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

fn maybe_notify(app: &AppHandle, title: &str, body: &str, always: bool) {
    let focused = app
        .get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false);
    if !always && focused {
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

fn spawn_event_bridge(app: AppHandle, engine: CoreEngine) {
    let mut rx = engine.subscribe();
    tauri::async_runtime::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if matches!(event, CoreEvent::TransferProgress(_)) {
                continue;
            }
            if engine.notify_enabled().await {
                match &event {
                    CoreEvent::PairRequested(ch) => {
                        let body =
                            format!("「{}」请求与本机配对，校验码 {}", ch.nickname, ch.sas_code);
                        maybe_notify(&app, "PineDrop · 配对请求", &body, true);
                    }
                    CoreEvent::MessageReceived(msg) => {
                        let sender = engine.peer_nickname(&msg.peer_id).await;
                        let body = truncate_preview(&msg.text, 64);
                        maybe_notify(&app, &format!("PineDrop · {sender}"), &body, false);
                    }
                    CoreEvent::TransferOffered {
                        peer_name,
                        file_name,
                        total_bytes,
                        ..
                    } => {
                        let body = format!(
                            "「{peer_name}」发来 {file_name}（{}）",
                            format_bytes_short(*total_bytes)
                        );
                        maybe_notify(&app, "PineDrop · 收到文件", &body, true);
                    }
                    _ => {}
                }
            }
            let _ = app.emit("core-event", &event);
        }
    });
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "打开 PineDrop", true, None::<&str>)?;
    let dir_item = MenuItem::with_id(app, "open_dir", "打开保存目录", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出 PineDrop", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &dir_item, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("PineDrop — 局域网直连快传")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "open_dir" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle.try_state::<AppState>() {
                        let dir = state.engine.get_profile().await.download_dir;
                        let _ = tokio::fs::create_dir_all(&dir).await;
                        let _ = handle
                            .opener()
                            .open_path(dir.to_string_lossy().to_string(), None::<&str>);
                    }
                });
            }
            "quit" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle.try_state::<AppState>() {
                        state.engine.shutdown().await;
                    }
                    handle.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let _ = builder.build(app)?;
    Ok(())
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
            spawn_event_bridge(handle.clone(), engine.clone());
            app.manage(AppState { engine });
            setup_tray(&handle)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Keep PineDrop alive in the system tray so incoming LAN messages/files aren't missed.
                api.prevent_close();
                let _ = window.hide();
            }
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
            pick_folder_to_send,
            send_clipboard_image,
            send_files,
            accept_transfer,
            reject_transfer,
            cancel_transfer,
            pick_download_dir,
            change_download_dir,
            set_auto_accept_from_trusted,
            get_preferences,
            set_preferences,
            send_test_notification,
            open_download_dir,
            subscribe_transfer_progress,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PineDrop desktop app");
}
