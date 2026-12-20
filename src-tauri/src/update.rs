use reqwest::blocking::Client;
use semver::Version;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::Command,
    time::Duration,
};
use tauri::{Emitter, Manager};

const REPO: &str = "xixi05201537/DevPilot";
const ASSET: &str = if cfg!(target_os = "macos") {
    "DevPilot-macOS-universal.zip"
} else {
    "DevPilot.exe"
};
fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("DevPilot/desktop")
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())
}
fn stable(tag: &str) -> Option<Version> {
    let v = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    (v.pre.is_empty() && v.build.is_empty()).then_some(v)
}
fn releases(list: Vec<Value>) -> Value {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let mut versions = Vec::new();
    for r in list {
        if r["prerelease"] != false || r["draft"] != false {
            continue;
        }
        let Some(tag) = r["tag_name"].as_str() else {
            continue;
        };
        let Some(v) = stable(tag) else { continue };
        let assets: Vec<_> = r["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["state"] == "uploaded")
            .map(|a| {
                json!({
                    "name": a["name"], "digest": a["digest"], "size": a["size"],
                    "browser_download_url": a["browser_download_url"]
                })
            })
            .collect();
        let target = assets.iter().find(|a| a["name"] == ASSET);
        let digest = target
            .and_then(|a| a["digest"].as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|d| d.len() == 64 && d.bytes().all(|c| c.is_ascii_hexdigit()));
        let size = target
            .and_then(|a| a["size"].as_u64())
            .filter(|n| (1..=150_000_000).contains(n));
        versions.push((
            v.clone(),
            json!({
                "version": tag, "newer": v > current, "assets": assets,
                "digest": digest, "size": size, "notes": r["body"]
            }),
        ));
    }
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    Value::Array(versions.into_iter().map(|(_, v)| v).collect())
}
pub fn versions() -> Result<Value, String> {
    if cfg!(feature = "smoke") {
        return Ok(json!([]));
    }
    let list = client()?
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases?per_page=20"
        ))
        .timeout(Duration::from_secs(15))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| format!("无法检查 GitHub 更新，请检查网络或稍后重试 · {e}"))?;
    Ok(releases(list))
}
fn download(
    mut input: impl Read,
    mut file: impl Write,
    size: u64,
    expected: &str,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut old = 0;
    let mut buf = [0u8; 65536];
    loop {
        let n = input.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > size {
            return Err("下载内容超出预期大小".into());
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        let pct = count * 100 / size;
        if pct > old {
            progress(pct);
            old = pct;
        }
    }
    if count != size || !expected.eq_ignore_ascii_case(&format!("{:x}", hash.finalize())) {
        return Err("安装包大小或 SHA-256 不一致，已取消更新".into());
    }
    Ok(())
}
fn stage(window: &tauri::WebviewWindow, tag: &str, expected: &str) -> Result<(), String> {
    // The UI can confirm a version but cannot supply the download URL or destination.
    let latest = &versions()?[0];
    if latest["newer"] != true || latest["version"] != tag || latest["digest"] != expected {
        return Err("发布信息变化，请重新检查更新".into());
    }
    let size = latest["size"].as_u64().ok_or("没有可核验的安装包")?;
    let exe = dunce::canonicalize(std::env::current_exe().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let exe = exe
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|x| x == "app"))
        .ok_or("请先将 DevPilot.app 放入可写的应用程序目录")?
        .to_owned();
    let parent = exe.parent().ok_or("程序目录不可用")?;
    let dir = parent.join(format!(
        ".devpilot-update-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&dir).map_err(|e| format!("程序目录不可写，请手动下载 · {e}"))?;
    let file = dir.join(ASSET);
    let attempt = (|| {
        let response = client()?
            .get(format!(
                "https://github.com/{REPO}/releases/download/{tag}/{ASSET}"
            ))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("无法下载安装包 · {}", e.without_url()))?;
        let out = fs::File::create_new(&file).map_err(|e| e.to_string())?;
        download(response, out, size, expected, |pct| {
            let _ = window.emit("update-progress", pct);
        })?;
        let mut cmd = prepare(&dir, &file)?;
        cmd.env("DP_PARENT", std::process::id().to_string())
            .env("DP_TARGET", exe)
            .env("DP_HASH", expected);
        window
            .state::<crate::Shared>()
            .lock()
            .unwrap()
            .begin_upgrade(|| {
                cmd.spawn().map_err(|e| format!("无法启动更新程序 · {e}"))?;
                Ok(())
            })
    })();
    if attempt.is_err() {
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&dir);
    }
    attempt
}
#[cfg(windows)]
fn prepare(_dir: &Path, file: &Path) -> Result<Command, String> {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(
        Path::new(&std::env::var_os("SystemRoot").ok_or("找不到系统目录")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    );
    cmd.creation_flags(0x08000000)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("../../scripts/apply-update.ps1"),
        ])
        .env("DP_NEXT", file);
    Ok(cmd)
}
#[cfg(target_os = "macos")]
fn prepare(dir: &Path, file: &Path) -> Result<Command, String> {
    let unpack = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(file)
        .arg(dir)
        .status()
        .map_err(|e| e.to_string())?;
    let app = dir.join("DevPilot.app");
    if !unpack.success()
        || app.is_symlink()
        || !app.join("Contents/MacOS/devpilot").is_file()
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&app)
            .status()
            .is_ok_and(|s| s.success())
    {
        return Err("应用包解压或校验失败".into());
    }
    let _ = fs::remove_file(file);
    let mut cmd = Command::new("/bin/bash");
    cmd.args(["-c", include_str!("../../scripts/apply-update.sh")])
        .env("DP_NEXT", dir);
    Ok(cmd)
}
#[cfg(not(any(windows, target_os = "macos")))]
fn prepare(_: &Path, _: &Path) -> Result<Command, String> {
    Err("此平台请手动更新".into())
}
#[tauri::command]
pub async fn install_update(
    window: tauri::WebviewWindow,
    tag: String,
    digest: String,
) -> Result<(), String> {
    if window.label() != "main" || cfg!(any(debug_assertions, feature = "smoke")) {
        return Err("仅正式版主窗口可更新".into());
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || stage(&window, &tag, &digest))
        .await
        .map_err(|e| e.to_string())??;
    crate::desktop::quit(&app);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn semver_filters_and_digest_required() {
        let rows = releases(vec![
            json!({"tag_name":"v9.10.0","prerelease":false,"draft":false,"assets":[{"name":ASSET,"state":"uploaded","digest":"sha256:bad"}]}),
            json!({"tag_name":"v9.9.0","prerelease":false,"draft":false}),
            json!({"tag_name":"v99.0.0-beta","prerelease":false,"draft":false}),
            json!({"tag_name":"v99.0.0","prerelease":false,"draft":true}),
        ]);
        assert_eq!(rows.as_array().unwrap().len(), 2);
        assert_eq!(rows[0]["version"], "v9.10.0");
        assert_eq!(rows[0]["newer"], true);
        assert!(rows[0]["digest"].is_null());
    }
    #[test]
    fn reject_invalid_download() {
        let hash = format!("{:x}", Sha256::digest(b"abc"));
        for content in ["ab", "abd", "abcd", "abc"] {
            assert_eq!(
                download(content.as_bytes(), Vec::new(), 3, &hash, |_| {}).is_ok(),
                content == "abc"
            );
        }
    }
}
