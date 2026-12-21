use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn vault(root: &str, profile: &str, key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(
        "dev.local.devpilot.environment",
        &digest(&format!("{root}\0{profile}\0{key}")),
    )
    .map_err(|_| "无法打开系统凭据库".into())
}
pub(crate) fn resolve(
    root: &str,
    profile: &str,
    env: &HashMap<String, String>,
    key: &str,
    stack: &mut Vec<String>,
) -> Result<String, String> {
    if stack.len() > 16 || stack.iter().any(|k| k == key) {
        return Err(format!("变量循环引用 · {key}"));
    }
    stack.push(key.into());
    let raw = env
        .get(key)
        .cloned()
        .or_else(|| std::env::var(key).ok())
        .ok_or_else(|| format!("变量不存在 · {key}"))?;
    let mut rest = raw.as_str();
    let mut result = String::new();
    while let Some((prefix, tail)) = rest.split_once('$') {
        result.push_str(prefix);
        if let Some((name, after)) = tail.strip_prefix('{').and_then(|t| t.split_once('}')) {
            let part = if let Some(id) = name.strip_prefix("secret:") {
                vault(root, profile, id)?
                    .get_password()
                    .map_err(|_| format!("请重新设置安全变量 {id}"))?
            } else {
                resolve(root, profile, env, name, stack)?
            };
            result.push_str(&part);
            rest = after;
        } else {
            result.push('$');
            rest = tail;
        }
        if result.len() > 131072 {
            return Err("变量展开过长".into());
        }
    }
    result.push_str(rest);
    stack.pop();
    Ok(result)
}
pub fn inject(cmd: &mut Command, root: &str, rt: &crate::runtime::Runtime) -> Result<(), String> {
    for k in rt.env.keys() {
        cmd.env(k, resolve(root, &rt.profile, &rt.env, k, &mut vec![])?);
    }
    Ok(())
}
fn tools(root: &Path) -> Value {
    let read = |n: &str| {
        fs::read_to_string(root.join(n))
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let pkg: Value = serde_json::from_str(&read("package.json")).unwrap_or_default();
    let java = read(".java-version");
    let mut node = read(".nvmrc");
    if let Some(s) = pkg["volta"]["node"].as_str() {
        node = s.into()
    }
    let mut paths = HashMap::new();
    for (name, var, bin, ver) in [
        ("jdk", "JAVA_HOME", "java", &java),
        ("node", "NODE_HOME", "node", &node),
        ("maven", "MAVEN_HOME", "mvn", &String::new()),
    ] {
        #[cfg(target_os = "macos")]
        if name == "jdk" {
            paths.insert(name, crate::mac_jdk::candidates("", None));
            continue;
        }
        let mut candidates = vec![];
        if let Some(v) = std::env::var_os(var) {
            candidates.push(PathBuf::from(v))
        }
        if let Some(home) = std::env::home_dir() {
            for path in match name {
                "jdk" => vec![".jdks", ".sdkman/candidates/java"],
                "node" => vec![
                    ".nvm/versions/node",
                    ".volta/tools/image/node",
                    "AppData/Local/Volta/tools/image/node",
                    "AppData/Local/nvm",
                ],
                _ => vec![".sdkman/candidates/maven"],
            } {
                candidates.extend(
                    fs::read_dir(home.join(path))
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path()),
                );
            }
        }
        if name == "jdk" {
            for p in [
                "C:/Program Files/Java",
                "C:/Program Files/Eclipse Adoptium",
                "/Library/Java/JavaVirtualMachines",
            ] {
                candidates.extend(
                    fs::read_dir(p)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path()),
                );
            }
        }
        let flat = cfg!(windows) && name == "node";
        candidates.extend(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter_map(|p| {
                if flat {
                    Some(p)
                } else {
                    p.parent().map(Path::to_owned)
                }
            }),
        );
        candidates.retain(|p| {
            p.is_absolute()
                && p.join(if flat { "" } else { "bin" })
                    .join(format!(
                        "{bin}{}",
                        if cfg!(windows) {
                            if name == "maven" {
                                ".cmd"
                            } else {
                                ".exe"
                            }
                        } else {
                            ""
                        }
                    ))
                    .is_file()
        });
        candidates.sort();
        candidates.dedup();
        candidates.sort_by_key(|p| !p.to_string_lossy().contains(ver.trim_start_matches('v')));
        paths.insert(name, candidates);
    }
    let wrappers = ["gradlew", "gradlew.bat", "mvnw", "mvnw.cmd"]
        .into_iter()
        .filter(|n| root.join(n).is_file())
        .collect::<Vec<_>>();
    json!({"java":java,"node":node,"volta":pkg["volta"],"wrappers":wrappers,"paths":paths})
}
fn run(op: &str, a: Value) -> Result<Value, String> {
    let root = a["root"].as_str().unwrap_or_default();
    let dir = Path::new(root);
    if op == "safe" {
        return Ok(json!(crate::tools::sanitize_lines(
            a["text"].as_str().unwrap_or_default()
        )));
    }
    if op == "audit" {
        return Ok(crate::mcp::audit_rows());
    }
    if op == "versions" {
        return crate::update::versions();
    }
    if op == "verify" {
        return verify(&a);
    }
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("请选择有效项目目录".into());
    }
    match op {
        "tools" => Ok(tools(dir)),
        "dotenv" => {
            let filename = match a["mode"].as_str() {
                Some("local") => ".env.local",
                Some("dev") => ".env.dev",
                Some("test") => ".env.test",
                _ => ".env",
            };
            let file = dir.join(filename);
            if file.is_symlink()
                || !file.is_file()
                || file.metadata().map_or(true, |m| m.len() > 256000)
            {
                return Err(format!("无法读取 {filename}，请确认文件存在且小于 256 KB"));
            }
            let data = fs::read_to_string(file).map_err(|e| e.to_string())?;
            let mut vars = HashMap::new();
            for line in data.trim_start_matches('\u{feff}').lines() {
                let s = line.trim();
                if s.is_empty() || s.starts_with('#') {
                    continue;
                }
                let (k, v) = s
                    .strip_prefix("export ")
                    .unwrap_or(s)
                    .split_once('=')
                    .ok_or("仅支持每行一个变量")?;
                let v = v.trim();
                let val = if v.len() >= 2
                    && ((v.starts_with('"') && v.ends_with('"'))
                        || (v.starts_with('\'') && v.ends_with('\'')))
                {
                    &v[1..v.len() - 1]
                } else {
                    v
                };
                vars.insert(k.trim(), val);
            }
            Ok(json!(vars))
        }
        "secure" => {
            let key = a["key"].as_str().ok_or("缺少名称")?;
            let entry = vault(root, a["profile"].as_str().unwrap_or_default(), key)?;
            if let Some(v) = a["value"].as_str() {
                entry.set_password(v)
            } else {
                entry.delete_credential()
            }
            .map_err(|_| "系统凭据库写入或删除失败")?;
            Ok(Value::Null)
        }
        "export" => {
            let path = dir.join(format!(
                "DevPilot-{}.log",
                chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
            ));
            let mut f = fs::File::create_new(&path).map_err(|e| e.to_string())?;
            f.write_all(a["text"].as_str().unwrap_or_default().as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(json!(path))
        }
        _ => Err("不支持的操作".into()),
    }
}
#[tauri::command]
pub async fn studio(
    window: tauri::WebviewWindow,
    op: String,
    args: Value,
) -> Result<Value, String> {
    if window.label() != "main"
        && !(window.label().starts_with("log-") && matches!(op.as_str(), "safe" | "export"))
    {
        return Err("窗口不可用".into());
    }
    tauri::async_runtime::spawn_blocking(move || run(&op, args))
        .await
        .map_err(|e| e.to_string())?
}
fn verify(a: &Value) -> Result<Value, String> {
    let file = PathBuf::from(a["file"].as_str().unwrap_or_default());
    if !file.is_absolute() || !file.is_file() {
        return Err("请输入下载文件的完整路径".into());
    }
    let mut h = Sha256::new();
    std::io::copy(
        &mut fs::File::open(file).map_err(|e| e.to_string())?,
        &mut h,
    )
    .map_err(|e| e.to_string())?;
    Ok(json!(format!("{:x}", h.finalize())))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolation_preserves_literals_and_detects_cycles() {
        let vars = HashMap::from([
            ("HOST".into(), "localhost".into()),
            ("URL".into(), "http://${HOST}:8080/$5/${HOST}".into()),
            ("A".into(), "${B}".into()),
            ("B".into(), "${A}".into()),
        ]);
        assert_eq!(
            resolve("", "", &vars, "URL", &mut vec![]).unwrap(),
            "http://localhost:8080/$5/localhost"
        );
        assert!(resolve("", "", &vars, "A", &mut vec![])
            .unwrap_err()
            .contains("循环"));
    }
}
