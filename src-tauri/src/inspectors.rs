use crate::{manager::Spec, runtime::related};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};
fn executable(home: &str, name: &str) -> bool {
    let check = |p: &Path| {
        ["", ".exe", ".cmd", ".bat"]
            .iter()
            .any(|ext| p.join(format!("{name}{ext}")).is_file())
    };
    if !home.is_empty() {
        let p = Path::new(home);
        return check(&p.join("bin")) || check(p);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| check(&p))
}
pub fn check(spec: &Spec, paths: &[String]) -> Value {
    let rt = spec.rt();
    let s = &spec.service;
    let root = Path::new(&spec.root);
    let dir = root.join(s.module_dir.as_ref().unwrap_or(&s.dir));
    let mut issues = Vec::new();
    let mut affected = vec![];
    if s.manual.is_some() || s.dir == "@web" {
        affected.extend(paths.iter().take(300));
    }
    if !root.is_dir() {
        issues.push("项目目录不存在".to_string());
    }
    #[cfg(target_os = "macos")]
    if spec.uses_jdk()
        && crate::mac_jdk::candidates(&spec.jdk, rt.env.get("JAVA_HOME").map(String::as_str))
            .is_empty()
    {
        issues.push("未找到可用 JDK，请在「运行环境」检查 JDK 目录".into());
    }
    if s.dir == "@web" {
        if !executable(&rt.node, "node") {
            issues.push("找不到 Node.js".into())
        }
        if !executable(&rt.node, &s.kind) && !executable("", &s.kind) {
            issues.push(format!("找不到 {}", s.kind))
        }
        let pkg: Value = fs::read_to_string(root.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if !pkg["scripts"][&s.class].is_string() {
            issues.push("缺少前端启动脚本".into())
        }
        for key in ["dependencies", "devDependencies"] {
            for name in pkg[key].as_object().into_iter().flat_map(|m| m.keys()) {
                if !root.join("node_modules").join(name).exists() && issues.len() < 14 {
                    issues.push(format!("未在本地 node_modules 找到 {name}"))
                }
            }
        }
    } else if let Some(m) = &s.manual {
        if m.command.trim().is_empty() {
            issues.push("启动命令为空".into())
        } else if let Some(tool) = m.command.split_whitespace().next() {
            if matches!(
                tool,
                "go" | "python" | "python3" | "php" | "cargo" | "node" | "java"
            ) && !(cfg!(target_os = "macos") && tool == "java")
                && !executable("", tool)
            {
                issues.push(format!("PATH 未找到 {tool}"))
            }
        }
    } else {
        #[cfg(not(target_os = "macos"))]
        if !executable(&spec.jdk, "java") {
            issues.push("找不到 Java 运行环境".into())
        }
        if s.kind == "Maven" {
            if !dir.join("pom.xml").is_file() {
                issues.push("缺少 pom.xml".into())
            }
            if crate::maven::executable(root, &crate::maven::reactor(root)).is_err()
                && !executable(&rt.maven, "mvn")
            {
                issues.push("找不到 Maven".into())
            }
        } else if !root
            .join(if cfg!(windows) {
                "gradlew.bat"
            } else {
                "gradlew"
            })
            .is_file()
            && !executable("", "gradle")
        {
            issues.push("找不到 Gradle".into())
        }
        let modules = related(root, &dir);
        for path in paths {
            let full = root.join(path);
            if full.parent() == Some(root)
                || modules
                    .iter()
                    .any(|d| full.starts_with(d.join("src/main")) || full.parent() == Some(d))
            {
                if affected.len() < 300 {
                    affected.push(path)
                }
            }
        }
    }
    for port in [s.port, s.extra]
        .into_iter()
        .flatten()
        .chain(s.ports.values().copied())
    {
        if port > 0 && std::net::TcpListener::bind(("127.0.0.1", port)).is_err() {
            issues.push(format!("端口 {port} 正在使用或不可绑定"))
        }
    }
    json!({"issues":issues,"affected":affected,"free":crate::resources::free()})
}
pub fn git_files(root: &Path) -> Vec<String> {
    let mut c = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let Ok(out) = c
        .current_dir(root)
        .args([
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "-uall",
            "--no-renames",
            "--",
            ".",
        ])
        .output()
    else {
        return vec![];
    };
    String::from_utf8_lossy(&out.stdout)
        .split(char::from(0))
        .filter_map(|f| f.get(3..).map(str::to_string))
        .collect()
}
#[tauri::command]
pub async fn preflight(specs: Vec<Spec>, changes: Option<Vec<String>>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut cache = std::collections::HashMap::new();
        Value::Array(
            specs
                .iter()
                .map(|spec| {
                    let paths = changes.as_ref().unwrap_or_else(|| {
                        cache
                            .entry(&spec.root)
                            .or_insert_with(|| git_files(Path::new(&spec.root)))
                    });
                    check(spec, paths)
                })
                .collect(),
        )
    })
    .await
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn limits(state: tauri::State<crate::Shared>, parallel: usize, builds: usize, budget: u64) {
    let mut m = state.lock().unwrap();
    m.parallel = parallel.clamp(1, 12);
    m.builds = builds.clamp(1, 6);
    m.budget = budget;
}
