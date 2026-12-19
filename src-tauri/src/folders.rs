#[tauri::command]
pub async fn choose_folder(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        tauri::async_runtime::spawn_blocking(move || choose(owner))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        let result = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "POSIX path of (choose folder with prompt \"选择文件夹\")",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        if result.status.success() {
            Ok(Some(
                String::from_utf8_lossy(&result.stdout)
                    .trim_end_matches(['\n', '\r'])
                    .to_owned(),
            ))
        } else if String::from_utf8_lossy(&result.stderr).contains("-128") {
            Ok(None)
        } else {
            Err("无法打开文件夹选择器，请粘贴路径".into())
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = window;
        Err("请拖入文件夹或粘贴路径".into())
    }
}

#[cfg(windows)]
fn choose(owner: isize) -> Result<Option<String>, String> {
    use windows::Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::*,
        UI::Shell::*,
    };
    // Each dialog owns an STA on its worker thread. The WebView keeps pumping messages.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let result = (|| -> windows::core::Result<Option<String>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()?
                    | FOS_PICKFOLDERS
                    | FOS_FORCEFILESYSTEM
                    | FOS_PATHMUSTEXIST
                    | FOS_NOCHANGEDIR,
            )?;
            if let Err(e) = dialog.Show(Some(HWND(owner as *mut _))) {
                if e.code() == ERROR_CANCELLED.to_hresult() {
                    return Ok(None);
                }
                return Err(e);
            }
            let ptr = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = ptr.to_string();
            CoTaskMemFree(Some(ptr.0.cast()));
            Ok(Some(path.map_err(|_| windows::core::Error::from_win32())?))
        })();
        CoUninitialize();
        result.map_err(|e| e.to_string())
    }
}
