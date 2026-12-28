use fp_core::models::*;
use fp_core::AppCore;
use std::sync::Mutex;
use tauri::{Manager, State};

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
) -> Result<Environment, String> {
    lock(&state).add_chrome_env(
        name,
        group_name,
        browser_app_id,
        user_data_dir,
        proxy_node_id,
        startup_url,
        custom_args,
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
    )
}

#[tauri::command]
fn delete_environment(state: Core, id: String, delete_profile: bool) -> Result<(), String> {
    lock(&state).delete_environment(&id, delete_profile)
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
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
