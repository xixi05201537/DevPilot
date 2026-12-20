use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};
fn command(bin: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}
fn output(c: &mut Command) -> Result<String, String> {
    let out = c
        .output()
        .map_err(|e| format!("{} · {e}", c.get_program().to_string_lossy()))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .chars()
            .take(400)
            .collect::<String>()
            + " · 命令未成功，请检查安装和运行状态");
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
pub fn notify(name: &str) {
    let name = name.to_owned();
    std::thread::spawn(move || {
        #[cfg(windows)] let _=command("powershell.exe").env("DP_NAME",name).args(["-NoProfile","-NonInteractive","-Command",r#"Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $n=New-Object System.Windows.Forms.NotifyIcon; $n.Icon=[System.Drawing.SystemIcons]::Warning; $n.Visible=$true; $n.ShowBalloonTip(5000,'DevPilot',($env:DP_NAME + ' exited unexpectedly'),[System.Windows.Forms.ToolTipIcon]::Warning); Start-Sleep -Seconds 6; $n.Dispose()"#]).status();
        #[cfg(target_os="macos")] let _=command("osascript").env("DP_NAME",name).args(["-e",r#"display notification (system attribute "DP_NAME") & " 异常退出" with title "DevPilot""#]).status();
    });
}
#[cfg(windows)]
fn ports() -> Result<Vec<Value>, String> {
    let names = output(command("tasklist").args(["/fo", "csv", "/nh"]))?;
    let map: std::collections::HashMap<_, _> = names
        .lines()
        .filter_map(|line| {
            let mut f = line.trim_matches('"').split("\",\"");
            let name = f.next()?;
            Some((f.next()?, name))
        })
        .collect();
    let data = output(command("netstat").args(["-ano"]))?;
    Ok(data
        .lines()
        .filter_map(|line| {
            let f: Vec<_> = line.split_whitespace().collect();
            if f.len() != 5 || f[3] != "LISTENING" {
                return None;
            }
            let pid = f[4].parse::<u32>().ok()?;
            Some(json!({"pid":pid,"address":f[1],"name":map.get(f[4]).unwrap_or(&"未知进程")}))
        })
        .collect())
}
#[cfg(not(windows))]
fn ports() -> Result<Vec<Value>, String> {
    let data = output(command("lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"]))?;
    let (mut pid, mut name) = (0u32, "");
    let mut rows = vec![];
    for line in data.lines() {
        if let Some(v) = line.strip_prefix('p') {
            pid = v.parse().unwrap_or(0)
        } else if let Some(v) = line.strip_prefix('c') {
            name = v
        } else if let Some(v) = line.strip_prefix('n') {
            rows.push(json!({"pid":pid,"name":name,"address":v}))
        }
    }
    Ok(rows)
}
fn jvm(home: &str, pid: u32) -> Result<Value, String> {
    let tool = |n: &str| {
        if home.is_empty() {
            n.to_owned()
        } else {
            Path::new(home)
                .join("bin")
                .join(n)
                .to_string_lossy()
                .into_owned()
        }
    };
    let data = output(command(&tool("jstat")).args(["-gc", &pid.to_string()]))?;
    let mut lines = data.lines();
    let keys = lines.next().ok_or("没有 GC 数据")?.split_whitespace();
    let values = keys
        .zip(lines.next().unwrap_or("").split_whitespace())
        .collect::<std::collections::HashMap<_, _>>();
    let get = |key: &str| {
        values
            .get(key)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or_default()
    };
    let threads = output(command(&tool("jcmd")).args([&pid.to_string(), "Thread.print"]))?
        .lines()
        .filter(|s| s.starts_with('"'))
        .count();
    Ok(
        json!({"heap":((get("S0U")+get("S1U")+get("EU")+get("OU"))/1024.).round(),"threads":threads,"young":get("YGC"),"full":get("FGC"),"seconds":get("GCT")}),
    )
}
fn path(v: &str) -> Result<PathBuf, String> {
    let dir = PathBuf::from(v);
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("目录无效".into());
    }
    Ok(dir)
}
fn run(op: &str, a: Value) -> Result<Value, String> {
    let root = a["root"].as_str().unwrap_or("");
    let pid = u32::try_from(a["pid"].as_u64().unwrap_or(0)).unwrap_or(0);
    match op {
        "goto" => {
            let base = path(root)?;
            let file = a["file"].as_str().ok_or("缺少文件名")?;
            let line = a["line"]
                .as_u64()
                .filter(|n| *n > 0 && *n < 10_000_000)
                .ok_or("无效行号")?;
            if !file
                .chars()
                .all(|c| c.is_alphanumeric() || "_.-$".contains(c))
            {
                return Err("文件名无效".into());
            }
            fn find(p: &Path, file: &str, v: &mut Vec<PathBuf>, depth: usize) {
                if depth > 25 || v.len() > 1 {
                    return;
                }
                for item in fs::read_dir(p).into_iter().flatten().flatten() {
                    let Ok(ty) = item.file_type() else { continue };
                    let name = item.file_name();
                    if ty.is_dir()
                        && !matches!(
                            name.to_str(),
                            Some(
                                ".git"
                                    | "node_modules"
                                    | "build"
                                    | "target"
                                    | "dist"
                                    | ".gradle"
                                    | ".venv"
                            )
                        )
                    {
                        find(&item.path(), file, v, depth + 1)
                    } else if ty.is_file() && name == file {
                        v.push(item.path())
                    }
                }
            }
            let mut found = vec![];
            find(&base, file, &mut found, 0);
            let [src] = found.as_slice() else {
                return Err("未找到唯一源码文件，请核对文件名".into());
            };
            let src = dunce::canonicalize(src).map_err(|e| e.to_string())?;
            if !src.starts_with(dunce::canonicalize(&base).map_err(|e| e.to_string())?) {
                return Err("文件不在项目中".into());
            }
            let target = format!("{}:{line}", src.display());
            #[cfg(windows)]
            let mut c = {
                if target.contains(['&', '|', '%', '^', '!', '<', '>']) {
                    return Err("路径含特殊字符".into());
                }
                command("code.cmd")
            };
            #[cfg(not(windows))]
            let mut c = command(
                if Path::new("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code")
                    .is_file()
                {
                    "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"
                } else {
                    "code"
                },
            );
            c.args(["--goto", &target])
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "ports" => Ok(json!(ports()?)),
        "terminate" => {
            if pid <= 4
                || pid == std::process::id()
                || !ports()?.iter().any(|p| {
                    p["pid"] == pid && p["name"] == a["name"] && p["address"] == a["address"]
                })
            {
                return Err("进程已变化或不允许结束，请刷新列表".into());
            }
            #[cfg(windows)]
            output(command("taskkill").args(["/pid", &pid.to_string(), "/f"]))?;
            #[cfg(not(windows))]
            output(command("kill").args(["-TERM", &pid.to_string()]))?;
            Ok(Value::Null)
        }
        "team_save" | "team_load" => {
            let file = path(root)?.join(".devpilot.json");
            if op == "team_save" {
                let data = serde_json::to_vec_pretty(&a["config"]).map_err(|e| e.to_string())?;
                if data.len() > 262144 {
                    return Err("配置超过 256 KB".into());
                }
                let mut f = fs::File::create_new(file)
                    .map_err(|e| format!("无法新建 .devpilot.json，已有文件不会覆盖 · {e}"))?;
                f.write_all(&data).map_err(|e| e.to_string())?;
                return Ok(Value::Null);
            }
            let meta = fs::symlink_metadata(&file).map_err(|_| "项目下未找到 .devpilot.json")?;
            if !meta.is_file() || meta.len() > 262144 {
                return Err("仅支持 256 KB 以内的普通配置文件".into());
            }
            use std::io::Read;
            let f = fs::File::open(file).map_err(|e| e.to_string())?;
            serde_json::from_reader(f.take(262145)).map_err(|e| e.to_string())
        }
        "local_check" => {
            let ports = a["ports"].as_array().ok_or("缺少端口")?;
            let mut results = vec![];
            for v in ports.iter().take(8) {
                let port = u16::try_from(v.as_u64().unwrap_or_default())
                    .ok()
                    .filter(|x| *x > 0)
                    .ok_or("端口必须为 1 到 65535")?;
                let start = std::time::Instant::now();
                let ok = std::net::TcpStream::connect_timeout(
                    &([127, 0, 0, 1], port).into(),
                    std::time::Duration::from_millis(350),
                )
                .is_ok();
                results.push(json!({"ok":ok,"ms":start.elapsed().as_millis(),"port":port}));
            }
            Ok(json!(results))
        }
        "git_diff" => {
            let dir = path(root)?;
            let hash = |k: &str| {
                a[k].as_str()
                    .filter(|s| {
                        matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .ok_or("无效版本号")
            };
            let result = output(command("git").current_dir(dir).args([
                "diff",
                "--name-only",
                "--no-renames",
                "--relative",
                "-z",
                hash("from")?,
                hash("to")?,
                "--",
                ".",
            ]))?;
            Ok(json!(result
                .split_terminator(char::from(0))
                .take(2000)
                .collect::<Vec<_>>()))
        }
        "git" => {
            let dir = path(root)?;
            let result = output(command("git").current_dir(dir).args([
                "--no-optional-locks",
                "status",
                "--porcelain",
                "--branch",
                "-uno",
            ]))?;
            let head =
                output(
                    command("git")
                        .current_dir(root)
                        .args(["rev-parse", "--verify", "HEAD"]),
                )
                .unwrap_or_default();
            Ok(
                json!({"head":head.trim(),"branch":result.lines().next().unwrap_or("").trim_start_matches("## ").split("...").next(),"changed":result.lines().skip(1).count()}),
            )
        }
        "jvm" if pid > 4 => jvm(root, pid),
        "save" | "load" | "peek" => {
            let target = path(root)?.join(if a["portable"] == true {
                "DevPilot-sync.json"
            } else {
                "DevPilot-backup.json"
            });
            if target.is_symlink() {
                return Err("配置路径不能是链接".into());
            }
            if op == "peek" && !target.exists() {
                return Ok(Value::Null);
            }
            if op != "save" {
                let buf = fs::read(&target).map_err(|e| e.to_string())?;
                return serde_json::from_slice(&buf).map_err(|e| e.to_string());
            }
            let buf = serde_json::to_vec_pretty(&a["data"]).map_err(|e| e.to_string())?;
            let temp = target.with_extension(format!("{}.tmp", std::process::id()));
            let mut f = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
            f.write_all(&buf)
                .and_then(|_| f.sync_all())
                .map_err(|e| e.to_string())?;
            drop(f);
            fs::rename(&temp, &target).map_err(|e| e.to_string())?;
            Ok(json!(target))
        }
        "folder" | "code" | "terminal" | "browser" => {
            let dir = path(root)?;
            let port = a["port"].as_u64().filter(|p| *p > 0 && *p <= 65535);
            let url = format!("http://127.0.0.1:{}", port.unwrap_or(0));
            if op == "browser" && port.is_none() {
                return Err("未配置端口".into());
            }
            #[cfg(windows)]
            let mut cmd = match op {
                "folder" | "browser" => {
                    let mut c = command("explorer.exe");
                    if op == "folder" {
                        c.arg(&dir);
                    } else {
                        c.arg(url);
                    }
                    c
                }
                "code" => {
                    let mut c = command("code.cmd");
                    c.current_dir(&dir).arg(".");
                    c
                }
                _ => {
                    use std::os::windows::process::CommandExt;
                    let mut c = Command::new("cmd.exe");
                    c.current_dir(&dir).creation_flags(0x10);
                    c
                }
            };
            #[cfg(not(windows))]
            let mut cmd = {
                let mut c = command("open");
                match op {
                    "code" => {
                        c.args(["-a", "Visual Studio Code"]).arg(dir);
                    }
                    "terminal" => {
                        c.args(["-a", "Terminal"]).arg(dir);
                    }
                    "browser" => {
                        c.arg(url);
                    }
                    _ => {
                        c.arg(dir);
                    }
                }
                c
            };
            cmd.spawn().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        _ => Err("无效操作".into()),
    }
}
#[tauri::command]
pub async fn utility(
    window: tauri::WebviewWindow,
    op: String,
    args: Value,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("仅主窗口可操作".into());
    }
    tauri::async_runtime::spawn_blocking(move || run(&op, args))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn log_window(app: AppHandle, id: String, title: String) -> Result<(), String> {
    let label = format!(
        "log-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
    );
    let data = serde_json::to_string(&json!({"id":id,"title":title})).unwrap();
    WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html?logs=1".into()))
        .initialization_script(format!("window.__logSource={data};"))
        .title(format!("DevPilot · {title}"))
        .inner_size(1080., 690.)
        .min_inner_size(720., 400.)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
