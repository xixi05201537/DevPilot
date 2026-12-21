#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ai;
mod archive;
mod desktop;
mod folders;
mod inspectors;
mod jvm;
mod metrics;
mod live_java;
mod local_listener;
#[cfg(target_os = "macos")]
mod mac_jdk;
mod manager;
mod maven;
mod mcp;
mod platform;
mod readiness;
mod resources;
mod runtime;
mod scan;
#[cfg(feature = "smoke")]
mod smoke;
mod studio;
mod system;
mod terminal;
mod tools;
mod update;
use manager::{Line, Manager, Spec, Status};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tauri::State;
type Shared = Arc<Mutex<Manager>>;

#[tauri::command]
fn working_directory(path: String) -> Result<String, String> {
    let dir = std::path::Path::new(path.trim().trim_matches('"'));
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("请填写已存在的工作目录完整路径".into());
    }
    dunce::canonicalize(dir)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn inspect(path: String) -> Result<scan::Project, String> {
    tauri::async_runtime::spawn_blocking(move || scan::scan(path))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn control(state: State<'_, Shared>, spec: Spec, op: String) -> Result<(), String> {
    let manager = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || manager.lock().unwrap().action(spec, &op))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
fn unlock_edits(
    window: tauri::WebviewWindow,
    state: State<'_, Shared>,
    id: String,
) -> Result<usize, String> {
    if window.label() != "main" {
        return Err("请在主窗口解除编辑锁".into());
    }
    state.lock().unwrap().end_edit(&id, None)
}
#[tauri::command]
async fn run_group(
    state: State<'_, Shared>,
    specs: Vec<Spec>,
    group: scan::Group,
    op: String,
) -> Result<(), String> {
    let manager = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || manager.lock().unwrap().group(specs, &group, &op))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn merged_logs(
    state: State<'_, Shared>,
    ids: Vec<String>,
    after: u64,
) -> Result<Vec<(String, Line)>, String> {
    Ok(state.lock().unwrap().merged_logs(&ids, after))
}
#[tauri::command]
async fn snapshot(
    state: State<'_, Shared>,
    id: String,
    after: u64,
) -> Result<(HashMap<String, Status>, Vec<Line>), String> {
    Ok(state.lock().unwrap().snapshot(id, after))
}
#[tauri::command]
fn resize_main(window: tauri::WebviewWindow, width: u32, height: u32) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可调整".into());
    }
    window
        .set_size(tauri::LogicalSize::new(
            width.clamp(980, 7680),
            height.clamp(680, 4320),
        ))
        .map_err(|e| e.to_string())
}
fn main() {
    resources::sample();
    let shared = Shared::default();
    let worker = Arc::downgrade(&shared);
    thread::spawn(move || {
        while let Some(manager) = worker.upgrade() {
            manager.lock().unwrap().tick();
            drop(manager);
            thread::sleep(Duration::from_millis(300))
        }
    });
    let builder = tauri::Builder::default()
        .manage(shared.clone())
        .manage(mcp::Config::default())
        .setup(desktop::setup)
        .on_window_event(desktop::window_event);
    #[cfg(feature = "smoke")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        inspectors::preflight,
        inspectors::limits,
        archive::log_settings,
        folders::choose_folder,
        working_directory,
        inspect,
        system::utility,
        studio::studio,
        update::install_update,
        resize_main,
        archive::history,
        ai::diagnostics,
        system::log_window,
        control,
        run_group,
        unlock_edits,
        merged_logs,
        snapshot,
        mcp::configure_mcp,
        mcp::group_reply,
        desktop::shortcut,
        desktop::set_shortcut,
        desktop::autostart,
        desktop::window_action,
        smoke::probe,
        smoke::mini_check,
        smoke::done
    ]);
    #[cfg(not(feature = "smoke"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        inspectors::preflight,
        inspectors::limits,
        archive::log_settings,
        folders::choose_folder,
        working_directory,
        inspect,
        system::utility,
        studio::studio,
        update::install_update,
        resize_main,
        archive::history,
        ai::diagnostics,
        system::log_window,
        control,
        run_group,
        unlock_edits,
        merged_logs,
        snapshot,
        mcp::configure_mcp,
        mcp::group_reply,
        desktop::shortcut,
        desktop::set_shortcut,
        desktop::autostart,
        desktop::window_action
    ]);
    builder
        .build(tauri::generate_context!())
        .expect("启动 DevPilot 失败")
        .run(move |_, event| {
            if let tauri::RunEvent::Exit = event {
                shared.lock().unwrap().shutdown()
            }
        });
}
