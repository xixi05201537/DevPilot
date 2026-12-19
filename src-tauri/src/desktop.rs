use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
#[cfg(any(not(feature = "smoke"), target_os = "macos"))]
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

thread_local! {static HOTKEY: RefCell<Option<GlobalHotKeyManager>>=const{RefCell::new(None)};}
pub(crate) static HAS_TRAY: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
pub struct Shortcut(pub String);

#[tauri::command]
pub fn shortcut(value: tauri::State<Shortcut>) -> String {
    value.0.clone()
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
fn quit(app: &AppHandle) {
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

fn register(app: &AppHandle) -> String {
    let Ok(manager) = GlobalHotKeyManager::new() else {
        return String::new();
    };
    let mask = Modifiers::CONTROL | Modifiers::ALT;
    for (code, label) in [(Code::Space, "Space"), (Code::KeyD, "D")] {
        let hot = HotKey::new(Some(mask), code);
        if manager.register(hot).is_ok() {
            let handle = app.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.id == hot.id() && event.state == HotKeyState::Pressed {
                    let ui = handle.clone();
                    let _ = handle.run_on_main_thread(move || toggle(&ui));
                }
            }));
            HOTKEY.with(|h| *h.borrow_mut() = Some(manager));
            return format!(
                "{} + {label}",
                if cfg!(target_os = "macos") {
                    "Ctrl + Option"
                } else {
                    "Ctrl + Alt"
                }
            );
        }
    }
    String::new()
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
    let menu = Menu::with_items(app, &[&open, &mini, &exit])?;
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
    app.state::<crate::Shared>().lock().unwrap().archive =
        Some(crate::archive::Archive::start(base, app.handle().clone()));
    let key = register(app.handle());
    let has_tray = tray(app, &key).is_ok();
    HAS_TRAY.store(has_tray, Ordering::Relaxed);
    app.manage(Shortcut(key));
    #[cfg(not(feature = "smoke"))]
    if !has_tray || !std::env::args().any(|a| a == "--background") {
        show_main(app.handle())
    }
    #[cfg(feature = "smoke")]
    crate::smoke::setup(app)?;
    Ok(())
}
