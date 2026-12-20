use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::fs;
use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, WindowEvent,
};

#[cfg(windows)]
fn startup(change: Option<bool>) -> io::Result<bool> {
    use winreg::{enums::*, RegKey};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let path = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let name = if cfg!(feature = "smoke") {
        "DevPilotSmoke"
    } else {
        "DevPilot"
    };
    let desired = format!("\"{}\" --background", std::env::current_exe()?.display());
    let key = if change.is_some() {
        user.create_subkey(path)?.0
    } else {
        match user.open_subkey(path) {
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        }
    };
    match change {
        Some(true) => key.set_value(name, &desired)?,
        Some(false) => {
            if key.get_value::<String, _>(name).is_ok() {
                key.delete_value(name)?
            }
        }
        None => (),
    }
    Ok(key.get_value::<String, _>(name).ok().as_ref() == Some(&desired))
}
#[cfg(target_os = "macos")]
fn startup(change: Option<bool>) -> io::Result<bool> {
    let dir = std::env::home_dir()
        .ok_or(io::ErrorKind::NotFound)?
        .join("Library/LaunchAgents");
    let file = dir.join("dev.local.devpilot.plist");
    let exe = std::env::current_exe()?
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let contents = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>dev.local.devpilot</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>--background</string></array>
<key>RunAtLoad</key><true/></dict></plist>"#
    );
    match change {
        Some(true) => {
            fs::create_dir_all(dir)?;
            fs::write(&file, &contents)?
        }
        Some(false) if file.is_file() => fs::remove_file(&file)?,
        _ => (),
    }
    Ok(fs::read_to_string(&file).ok().as_ref() == Some(&contents))
}
#[cfg(not(any(windows, target_os = "macos")))]
fn startup(_: Option<bool>) -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

#[tauri::command]
pub fn autostart(enabled: Option<bool>) -> Result<bool, String> {
    startup(enabled).map_err(|e| e.to_string())
}

struct Binding {
    manager: GlobalHotKeyManager,
    active: Option<HotKey>,
    path: std::path::PathBuf,
}
thread_local! {static HOTKEY: RefCell<Option<Binding>>=const{RefCell::new(None)};}
pub(crate) static HAS_TRAY: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
pub struct Shortcut(pub std::sync::Mutex<String>);
struct QuickMenu(MenuItem<tauri::Wry>);

#[tauri::command]
pub fn shortcut(value: tauri::State<Shortcut>) -> String {
    value.0.lock().unwrap().clone()
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("mini") {
        let _ = w.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
fn toggle(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("mini") {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
            return;
        }
        let _ = w.center();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = w.emit("mini-open", ());
    }
}
pub(crate) fn quit(app: &AppHandle) {
    QUITTING.store(true, Ordering::SeqCst);
    app.exit(0)
}

#[tauri::command]
pub fn window_action(app: AppHandle, action: String, service: Option<(String, String)>) {
    match action.as_str() {
        "main" => {
            show_main(&app);
            if let Some(s) = service {
                let _ = app.emit_to("main", "select-service", s);
            }
        }
        "toggle" => toggle(&app),
        "dismiss" => {
            if let Some(w) = app.get_webview_window("mini") {
                let _ = w.hide();
            }
        }
        "quit" => quit(&app),
        _ => (),
    }
}
pub fn window_event(window: &tauri::Window, event: &WindowEvent) {
    if QUITTING.load(Ordering::SeqCst) {
        return;
    }
    if window.label().starts_with("log-") {
        return;
    }
    let mini = window.label() == "mini";
    match event {
        WindowEvent::CloseRequested { api, .. } if mini || HAS_TRAY.load(Ordering::Relaxed) => {
            api.prevent_close();
            let _ = window.hide();
        }
        WindowEvent::CloseRequested { .. } => quit(window.app_handle()),
        WindowEvent::Focused(false) if mini => {
            let _ = window.hide();
        }
        WindowEvent::Resized(_)
            if !mini
                && HAS_TRAY.load(Ordering::Relaxed)
                && window.is_minimized().unwrap_or(false) =>
        {
            let _ = window.hide();
        }
        _ => (),
    }
}

const DEFAULT_KEYS: [&str; 2] = ["Ctrl+Alt+Space", "Ctrl+Alt+D"];
fn parse_key(text: &str) -> Result<HotKey, String> {
    let hot = text.parse::<HotKey>().map_err(|_| "快捷键格式无效")?;
    if hot.mods.is_empty() {
        return Err("请至少使用一个修饰键".into());
    }
    Ok(hot)
}
fn label(hot: HotKey) -> String {
    use global_hotkey::hotkey::Modifiers;
    let mac = cfg!(target_os = "macos");
    let mut names = Vec::new();
    for (modifier, name) in [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, if mac { "Option" } else { "Alt" }),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::SUPER, if mac { "Cmd" } else { "Win" }),
    ] {
        if hot.mods.contains(modifier) {
            names.push(name)
        }
    }
    let code = hot.key.to_string();
    names.push(code.trim_start_matches("Key").trim_start_matches("Digit"));
    names.join(" + ")
}
fn register(app: &AppHandle, path: std::path::PathBuf) -> String {
    let Ok(manager) = GlobalHotKeyManager::new() else {
        return String::new();
    };
    let custom = fs::read_to_string(&path).ok();
    let active = custom
        .as_deref()
        .into_iter()
        .chain(DEFAULT_KEYS)
        .filter_map(|s| parse_key(s.trim()).ok())
        .find(|&key| manager.register(key).is_ok());
    HOTKEY.with(|h| {
        *h.borrow_mut() = Some(Binding {
            manager,
            active,
            path,
        })
    });
    let handle = app.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state != HotKeyState::Pressed {
            return;
        }
        let ui = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let matches = HOTKEY.with(|h| {
                h.borrow()
                    .as_ref()
                    .and_then(|b| b.active)
                    .is_some_and(|k| k.id() == event.id)
            });
            if matches {
                toggle(&ui)
            }
        });
    }));
    active.map(label).unwrap_or_default()
}
impl Binding {
    fn change(&mut self, text: &str) -> Result<String, String> {
        let reset = text.is_empty();
        let keys = if reset {
            DEFAULT_KEYS
                .iter()
                .map(|v| parse_key(v))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            vec![parse_key(text)?]
        };
        let next = keys
            .into_iter()
            .find(|&k| Some(k) == self.active || self.manager.register(k).is_ok())
            .ok_or("该快捷键已被占用或系统不支持，原快捷键保持不变")?;
        let saved = if reset {
            fs::remove_file(&self.path).or_else(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
        } else {
            let temp = self.path.with_extension("tmp");
            fs::write(&temp, next.to_string()).and_then(|_| fs::rename(&temp, &self.path))
        };
        if let Err(e) = saved {
            if Some(next) != self.active {
                let _ = self.manager.unregister(next);
            }
            return Err(format!("无法保存快捷键 · {e}"));
        }
        if let Some(old) = self.active.replace(next) {
            if old != next {
                let _ = self.manager.unregister(old);
            }
        }
        Ok(label(next))
    }
}
#[tauri::command]
pub async fn set_shortcut(
    app: AppHandle,
    window: tauri::WebviewWindow,
    keys: String,
) -> Result<String, String> {
    if window.label() != "main" {
        return Err("仅主窗口可修改快捷键".into());
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = HOTKEY.with(|h| {
            h.borrow_mut()
                .as_mut()
                .ok_or_else(|| "系统快捷键不可用".to_owned())?
                .change(&keys)
        });
        if let Ok(current) = &result {
            *handle.state::<Shortcut>().0.lock().unwrap() = current.clone();
            if let Some(item) = handle.try_state::<QuickMenu>() {
                let _ = item.0.set_text(format!("迷你启动窗    {current}"));
            }
        }
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "快捷键更新失败")?
}
#[cfg(test)]
mod shortcut_tests {
    use super::*;
    #[test]
    fn roundtrip() {
        for input in [
            "Ctrl+Alt+Space",
            "Ctrl+Shift+KeyK",
            "Alt+Digit3",
            "Super+F8",
        ] {
            let hot = parse_key(input).unwrap();
            assert_eq!(parse_key(&hot.to_string()).unwrap(), hot);
        }
        assert!(parse_key("KeyK").is_err());
        assert!(parse_key("Ctrl+Shift").is_err());
    }
}
fn tray(app: &App, shortcut: &str) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开 DevPilot", true, None::<&str>)?;
    let mini = MenuItem::with_id(
        app,
        "quick",
        format!("迷你启动窗    {shortcut}"),
        true,
        None::<&str>,
    )?;
    let exit = MenuItem::with_id(app, "quit", "退出并停止托管服务", true, None::<&str>)?;
    let start = MenuItem::with_id(app, "tray-start", "启动当前服务", true, None::<&str>)?;
    let restart = MenuItem::with_id(app, "tray-restart", "重启当前服务", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, "tray-stop", "停止当前服务", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &mini, &start, &restart, &stop, &exit])?;
    let mut builder = TrayIconBuilder::new()
        .tooltip("DevPilot · 本地服务")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"));
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone())
    }
    builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "quick" => toggle(app),
            "tray-start" | "tray-restart" | "tray-stop" => {
                let _ = app.emit_to(
                    "main",
                    "tray-service",
                    event.id.as_ref().trim_start_matches("tray-"),
                );
            }
            "quit" => quit(app),
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if cfg!(windows)
                && matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                )
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(QuickMenu(mini));
    Ok(())
}
pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(feature = "smoke"))]
    {
        let dir = app.path().app_local_data_dir()?;
        fs::create_dir_all(&dir)?;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("app.lock"))?;
        let signal = dir.join("show-window");
        match lock.try_lock() {
            Ok(()) => (),
            Err(fs::TryLockError::WouldBlock) => {
                fs::write(signal, [])?;
                std::process::exit(0)
            }
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            let _lock = lock;
            loop {
                if signal.exists() && fs::remove_file(&signal).is_ok() {
                    show_main(&handle);
                }
                std::thread::sleep(std::time::Duration::from_millis(600))
            }
        });
    }
    #[cfg(feature = "smoke")]
    let base = crate::smoke::report().parent().unwrap().join("app-data");
    #[cfg(not(feature = "smoke"))]
    let base = app.path().app_local_data_dir()?;
    fs::create_dir_all(&base)?;
    let key = register(app.handle(), base.join("shortcut.txt"));
    app.state::<crate::Shared>().lock().unwrap().archive =
        Some(crate::archive::Archive::start(base, app.handle().clone()));
    let has_tray = tray(app, &key).is_ok();
    HAS_TRAY.store(has_tray, Ordering::Relaxed);
    app.manage(Shortcut(std::sync::Mutex::new(key)));
    #[cfg(not(feature = "smoke"))]
    if !has_tray || !std::env::args().any(|a| a == "--background") {
        show_main(app.handle())
    }
    #[cfg(feature = "smoke")]
    crate::smoke::setup(app)?;
    Ok(())
}
