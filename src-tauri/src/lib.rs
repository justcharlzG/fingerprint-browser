use fp_core::models::*;
use fp_core::AppCore;
use std::sync::Mutex;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, State, WebviewUrl, WebviewWindowBuilder,
};

type Core<'a> = State<'a, Mutex<AppCore>>;

fn lock<'a>(state: &'a Core<'a>) -> std::sync::MutexGuard<'a, AppCore> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------- environments ----------
#[tauri::command]
fn list_environments(state: Core) -> Result<Vec<Environment>, String> {
    lock(&state).list_environments()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn create_fingerprint_env(
    state: Core,
    name: String,
    group_name: String,
    browser_app_id: Option<String>,
    proxy_node_id: Option<String>,
    exit_country: Option<String>,
    timezone: Option<String>,
    language: Option<String>,
    screen_width: Option<i64>,
    screen_height: Option<i64>,
    startup_url: Option<String>,
    custom_args: Vec<String>,
    dock_icon: Option<String>,
    dock_label: Option<String>,
    dock_pinned: bool,
) -> Result<Environment, String> {
    lock(&state).create_fingerprint_env(
        name,
        group_name,
        browser_app_id,
        proxy_node_id,
        exit_country,
        timezone,
        language,
        screen_width,
        screen_height,
        startup_url,
        custom_args,
        dock_icon,
        dock_label,
        dock_pinned,
    )
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn add_chrome_env(
    state: Core,
    name: String,
    group_name: String,
    browser_app_id: Option<String>,
    user_data_dir: String,
    proxy_node_id: Option<String>,
    startup_url: Option<String>,
    custom_args: Vec<String>,
    dock_icon: Option<String>,
    dock_label: Option<String>,
    dock_pinned: bool,
) -> Result<Environment, String> {
    lock(&state).add_chrome_env(
        name,
        group_name,
        browser_app_id,
        user_data_dir,
        proxy_node_id,
        startup_url,
        custom_args,
        dock_icon,
        dock_label,
        dock_pinned,
    )
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_environment(
    state: Core,
    id: String,
    name: String,
    group_name: String,
    note: String,
    browser_app_id: Option<String>,
    custom_args: Vec<String>,
    startup_url: Option<String>,
    proxy_node_id: Option<String>,
    dock_icon: Option<String>,
    dock_label: Option<String>,
    dock_pinned: bool,
) -> Result<Environment, String> {
    lock(&state).update_environment(
        id,
        name,
        group_name,
        note,
        browser_app_id,
        custom_args,
        startup_url,
        proxy_node_id,
        dock_icon,
        dock_label,
        dock_pinned,
    )
}

#[tauri::command]
fn delete_environment(state: Core, id: String, delete_profile: bool) -> Result<(), String> {
    lock(&state).delete_environment(&id, delete_profile)
}

#[tauri::command]
fn list_orphan_profiles(state: Core) -> Result<Vec<OrphanProfile>, String> {
    lock(&state).list_orphan_profiles()
}

#[tauri::command]
fn delete_orphan_profiles(state: Core) -> Result<CleanupResult, String> {
    lock(&state).delete_orphan_profiles()
}

#[tauri::command]
fn launch_environment(state: Core, id: String) -> Result<(), String> {
    lock(&state).launch_environment(&id)
}

#[tauri::command]
fn stop_environment(state: Core, id: String) -> Result<(), String> {
    lock(&state).stop_environment(&id)
}

#[tauri::command]
fn scan_userdata(state: Core, parent_dir: String) -> Result<Vec<UserDataCandidate>, String> {
    lock(&state).scan_userdata(&parent_dir)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchItem {
    name: String,
    user_data_dir: String,
}

#[tauri::command]
fn batch_add_chrome_envs(
    state: Core,
    items: Vec<BatchItem>,
    browser_app_id: Option<String>,
    custom_args: Vec<String>,
    proxy_node_ids: Vec<Option<String>>,
) -> Result<Vec<Environment>, String> {
    let items = items
        .into_iter()
        .map(|i| (i.name, i.user_data_dir))
        .collect();
    lock(&state).batch_add_chrome_envs(items, browser_app_id, custom_args, proxy_node_ids)
}

// ---------- browser apps ----------
#[tauri::command]
fn list_browser_apps(state: Core) -> Result<Vec<BrowserApp>, String> {
    lock(&state).list_browser_apps()
}

#[tauri::command]
fn detect_browser_apps(state: Core) -> Result<Vec<BrowserApp>, String> {
    lock(&state).detect_browser_apps()
}

#[tauri::command]
fn add_browser_app(
    state: Core,
    app_path: String,
    name: String,
    kind: String,
) -> Result<BrowserApp, String> {
    lock(&state).add_browser_app(app_path, name, kind)
}

#[tauri::command]
fn delete_browser_app(state: Core, id: String) -> Result<(), String> {
    lock(&state).delete_browser_app(&id)
}

// ---------- proxy pools ----------
#[tauri::command]
fn list_proxy_pools(state: Core) -> Result<Vec<ProxyPool>, String> {
    lock(&state).list_proxy_pools()
}

#[tauri::command]
fn create_proxy_pool(
    state: Core,
    name: String,
    kind: String,
    subscription_url: Option<String>,
) -> Result<ProxyPool, String> {
    lock(&state).create_proxy_pool(name, kind, subscription_url)
}

#[tauri::command]
fn delete_proxy_pool(state: Core, id: String) -> Result<(), String> {
    lock(&state).delete_proxy_pool(&id)
}

#[tauri::command]
fn refresh_subscription(state: Core, pool_id: String) -> Result<Vec<ProxyNode>, String> {
    lock(&state).refresh_subscription(&pool_id)
}

#[tauri::command]
fn list_proxy_nodes(state: Core, pool_id: Option<String>) -> Result<Vec<ProxyNode>, String> {
    lock(&state).list_proxy_nodes(pool_id)
}

#[tauri::command]
fn add_manual_nodes(state: Core, pool_id: String, lines: String) -> Result<Vec<ProxyNode>, String> {
    lock(&state).add_manual_nodes(&pool_id, lines)
}

#[tauri::command]
fn delete_proxy_node(state: Core, id: String) -> Result<(), String> {
    lock(&state).delete_proxy_node(&id)
}

#[tauri::command]
fn check_proxy_node(state: Core, id: String) -> Result<ProxyNode, String> {
    lock(&state).check_proxy_node(&id)
}

// ---------- settings ----------
#[tauri::command]
fn get_settings(state: Core) -> Settings {
    lock(&state).get_settings()
}

#[tauri::command]
fn update_settings(state: Core, settings: Settings) -> Result<Settings, String> {
    lock(&state).update_settings(settings)
}

// ---------- sync ----------
#[tauri::command]
fn sync_start(
    state: Core,
    master_id: String,
    follower_ids: Vec<String>,
    window_width: u32,
    window_height: u32,
    click_delay_ms: u64,
    typing_delay_ms: u64,
) -> Result<SyncStatus, String> {
    lock(&state).sync_start(
        master_id,
        follower_ids,
        window_width,
        window_height,
        click_delay_ms,
        typing_delay_ms,
    )
}

#[tauri::command]
fn sync_stop(state: Core) {
    lock(&state).sync_stop()
}

#[tauri::command]
fn sync_status(state: Core) -> SyncStatus {
    lock(&state).sync_status()
}

#[tauri::command]
fn sync_set_paused(state: Core, env_id: String, paused: bool) -> Result<SyncStatus, String> {
    lock(&state).sync_set_paused(&env_id, paused)
}

#[tauri::command]
fn sync_align(state: Core) -> Result<(), String> {
    lock(&state).sync_align()
}

#[tauri::command]
fn sync_open_url(state: Core, url: String) -> Result<(), String> {
    lock(&state).sync_open_url(url)
}

#[tauri::command]
fn sync_designated_text(state: Core, lines: Vec<String>, random: bool) -> Result<(), String> {
    lock(&state).sync_designated_text(lines, random)
}

#[tauri::command]
fn sync_random_number(state: Core, min: i64, max: i64) -> Result<(), String> {
    lock(&state).sync_random_number(min, max)
}

// ---------- dock （停靠栏） ----------
#[tauri::command]
fn focus_environment(state: Core, id: String) -> Result<(), String> {
    lock(&state).focus_environment(&id)
}

#[tauri::command]
fn dock_is_open(app: AppHandle) -> bool {
    app.get_webview_window("dock").is_some()
}

/// Open (or reposition) the always-on-top dock strip. `position` is
/// "left" | "top"; omitted = the saved Settings dockPosition. The dock shows
/// running browsers plus pinned ones, so the strip length follows that count.
/// `resize_only` (dock polling saw the shown count change) just resizes /
/// moves the existing window without reloading it or stealing focus.
#[tauri::command]
fn open_dock(
    app: AppHandle,
    state: Core,
    position: Option<String>,
    resize_only: Option<bool>,
) -> Result<(), String> {
    let (position, env_count) = {
        let core = lock(&state);
        let pos = position
            .filter(|p| p == "left" || p == "top")
            .unwrap_or_else(|| core.get_settings().dock_position);
        let count = core
            .list_environments()
            .map(|v| v.iter().filter(|e| e.running || e.dock_pinned).count())
            .unwrap_or(0);
        (pos, count)
    };
    // Logical screen geometry of the primary monitor (fallback 1440x900).
    let (mon_x, mon_y, screen_w, screen_h) = match app.primary_monitor() {
        Ok(Some(m)) => {
            let scale = m.scale_factor();
            let size = m.size().to_logical::<f64>(scale);
            let pos = m.position().to_logical::<f64>(scale);
            (pos.x, pos.y, size.width, size.height)
        }
        _ => (0.0, 0.0, 1440.0, 900.0),
    };
    // Each env item ~64 logical px plus ~80 for the head/tail buttons.
    let strip_len = 80.0 + 64.0 * env_count.max(1) as f64;
    let (width, height, x, y) = if position == "top" {
        let w = strip_len.min(screen_w * 0.8);
        (w, 72.0, mon_x + (screen_w - w) / 2.0, mon_y)
    } else {
        let h = strip_len.min(screen_h * 0.8);
        (72.0, h, mon_x, mon_y + (screen_h - h) / 2.0)
    };
    // Already open (e.g. switching edge): resize/move/reload in place —
    // closing and immediately recreating the same label races on macOS.
    if let Some(existing) = app.get_webview_window("dock") {
        let _ = existing.set_size(LogicalSize::new(width, height));
        let _ = existing.set_position(LogicalPosition::new(x, y));
        if resize_only != Some(true) {
            let _ = existing.eval(format!("location.search = '?dock=1&pos={position}'"));
            let _ = existing.show();
            let _ = existing.set_focus();
        }
        return Ok(());
    }
    WebviewWindowBuilder::new(
        &app,
        "dock",
        WebviewUrl::App(format!("index.html?dock=1&pos={position}").into()),
    )
    .title("千面停靠栏")
    .inner_size(width, height)
    .position(x, y)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .visible_on_all_workspaces(true)
    .shadow(true)
    .build()
    .map_err(|e| format!("打开停靠栏失败: {e}"))?;
    Ok(())
}

#[tauri::command]
fn close_dock(app: AppHandle) {
    if let Some(dock) = app.get_webview_window("dock") {
        let _ = dock.close();
    }
}

#[tauri::command]
fn show_main_window(app: AppHandle) -> Result<(), String> {
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())?;
    let _ = main.unminimize();
    main.show().map_err(|e| e.to_string())?;
    main.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

/// Open an http(s) link in the system default browser (说明页外链).
#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("只允许打开 http(s) 链接".to_string());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&url);
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&url);
        c
    };
    cmd.spawn().map_err(|e| format!("打开链接失败: {e}"))?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir().expect("无法确定应用数据目录");
            let core = AppCore::new(data_dir).expect("初始化核心失败");
            app.manage(Mutex::new(core));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_environments,
            create_fingerprint_env,
            add_chrome_env,
            update_environment,
            delete_environment,
            list_orphan_profiles,
            delete_orphan_profiles,
            launch_environment,
            stop_environment,
            scan_userdata,
            batch_add_chrome_envs,
            list_browser_apps,
            detect_browser_apps,
            add_browser_app,
            delete_browser_app,
            list_proxy_pools,
            create_proxy_pool,
            delete_proxy_pool,
            refresh_subscription,
            list_proxy_nodes,
            add_manual_nodes,
            delete_proxy_node,
            check_proxy_node,
            get_settings,
            update_settings,
            sync_start,
            sync_stop,
            sync_status,
            sync_set_paused,
            sync_align,
            sync_open_url,
            sync_designated_text,
            sync_random_number,
            focus_environment,
            dock_is_open,
            open_dock,
            close_dock,
            show_main_window,
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
