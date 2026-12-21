use crate::manager::Spec;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    net::TcpStream,
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::{Duration, SystemTime},
};
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Runtime {
    pub node: String,
    pub maven: String,
    pub env: HashMap<String, String>,
    pub profile: String,
    pub smart: Option<bool>,
    pub offline: bool,
    pub graceful: String,
    pub grace_ms: u64,
    pub debug: u16,
    pub health: String,
    pub port: u16,
    pub path: String,
    pub retries: u8,
    pub delay: u64,
    pub notify: bool,
}
impl Runtime {
    pub fn prepare(&self, cmd: &mut Command, jdk: &str) -> Result<(), String> {
        let mut paths = vec![];
        for (home, tool, var) in [
            (jdk, "java", "JAVA_HOME"),
            (&self.maven[..], "mvn", "MAVEN_HOME"),
            (&self.node[..], "node", "NODE_HOME"),
        ] {
            if home.is_empty() {
                continue;
            }
            let base = Path::new(home);
            let bin = if tool == "node" && cfg!(windows) {
                base.to_owned()
            } else {
                base.join("bin")
            };
            let name = if cfg!(windows) {
                if tool == "mvn" {
                    "mvn.cmd".to_owned()
                } else {
                    format!("{tool}.exe")
                }
            } else {
                tool.to_owned()
            };
            if !base.is_absolute() || !bin.join(name).is_file() {
                return Err(format!("{tool} 安装目录无效 · {home}"));
            }
            cmd.env(var, base);
            paths.push(bin);
        }
        for (k, v) in &self.env {
            if k.is_empty() || k.contains(['=', '\0']) || v.contains('\0') {
                return Err("环境变量格式错误".into());
            }
            cmd.env(k, v);
        }
        if !paths.is_empty() {
            paths.extend(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            ));
            cmd.env(
                "PATH",
                std::env::join_paths(paths).map_err(|e| e.to_string())?,
            );
        }
        Ok(())
    }
    pub fn probe(&self) -> Option<Arc<AtomicU8>> {
        if self.health.is_empty() || self.port == 0 {
            return None;
        }
        let state = Arc::new(AtomicU8::new(0));
        let weak = Arc::downgrade(&state);
        let (mode, port, path) = (self.health.clone(), self.port, self.path.clone());
        std::thread::spawn(move || loop {
            let Some(result) = weak.upgrade() else { break };
            result.store(
                if check(&mode, port, &path).unwrap_or(false) {
                    1
                } else {
                    2
                },
                Ordering::Relaxed,
            );
            drop(result);
            std::thread::sleep(Duration::from_secs(5));
        });
        Some(state)
    }
}
fn check(mode: &str, port: u16, path: &str) -> std::io::Result<bool> {
    let limit = Duration::from_millis(1500);
    if mode == "tcp" {
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), limit)?;
        return Ok(true);
    }
    let path = match mode {
        "actuator" => "/actuator/health",
        "http" if path.is_empty() => "/",
        "http" if path.starts_with('/') && !path.chars().any(char::is_whitespace) => path,
        _ => return Ok(false),
    };
    // Only the requested local endpoint can confirm readiness, never a proxy or a login redirect.
    let response = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(limit)
        .build()
        .and_then(|client| client.get(format!("http://127.0.0.1:{port}{path}")).send())
        .map_err(std::io::Error::other)?;
    if !response.status().is_success() {
        return Ok(false);
    }
    if mode == "http" {
        return Ok(true);
    }
    let mut body = Vec::new();
    response.take(65537).read_to_end(&mut body)?;
    Ok(body.len() <= 65536 && actuator_up(&body))
}
fn actuator_up(body: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(body).is_ok_and(|v| v["status"] == "UP")
}
fn newer(dir: &Path, time: SystemTime) -> bool {
    let Ok(meta) = dir.symlink_metadata() else {
        return false;
    };
    if meta.is_symlink() {
        return false;
    }
    if meta.modified().is_ok_and(|t| t > time) {
        return true;
    }
    meta.is_dir()
        && fs::read_dir(dir)
            .is_ok_and(|mut files| files.any(|f| f.is_ok_and(|e| newer(&e.path(), time))))
}
fn stamp(spec: &Spec) -> (std::path::PathBuf, String) {
    fingerprint(spec, true, false)
}
// Build guards read content. Idle monitoring only stats files, outside the manager mutex.
pub fn source_id(spec: &Spec, metadata_only: bool) -> String {
    fingerprint(spec, false, metadata_only).1
}
fn fingerprint(
    spec: &Spec,
    include_output: bool,
    metadata_only: bool,
) -> (std::path::PathBuf, String) {
    use sha2::{Digest, Sha256};
    fn visit(p: &Path, hash: &mut Sha256, depth: u8, source: bool, metadata_only: bool) {
        if depth > 16 || p.is_symlink() {
            return;
        }
        if p.is_file() {
            if source
                || matches!(
                    p.file_name().and_then(|v| v.to_str()),
                    Some(
                        "HEAD"
                            | "pom.xml"
                            | "gradle.properties"
                            | "gradle.lockfile"
                            | "libs.versions.toml"
                            | "gradle-wrapper.properties"
                            | "maven-wrapper.properties"
                            | "build.gradle"
                            | "settings.gradle"
                            | "build.gradle.kts"
                            | "settings.gradle.kts"
                            | "package-lock.json"
                            | "yarn.lock"
                            | "pnpm-lock.yaml"
                    )
                )
            {
                hash.update(p.to_string_lossy().as_bytes());
                if metadata_only {
                    if let Ok(meta) = p.metadata() {
                        hash.update(meta.len().to_le_bytes());
                        if let Ok(t) = meta.modified() {
                            hash.update(
                                t.duration_since(SystemTime::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_nanos()
                                    .to_le_bytes(),
                            );
                        }
                    }
                } else if let Ok(mut file) = fs::File::open(p) {
                    let _ = std::io::copy(&mut file, hash);
                }
            }
            return;
        }
        let Ok(list) = fs::read_dir(p) else { return };
        let mut files = list.flatten().map(|f| f.path()).collect::<Vec<_>>();
        files.sort();
        for f in files {
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            if !source
                && matches!(
                    name.as_ref(),
                    ".git"
                        | "target"
                        | "node_modules"
                        | "build"
                        | ".gradle"
                        | ".idea"
                        | "dist"
                        | ".venv"
                        | "logs"
                        | "test"
                )
            {
                continue;
            }
            visit(
                &f,
                hash,
                depth + 1,
                source || f.ends_with("src/main"),
                metadata_only,
            );
        }
    }
    let root = Path::new(&spec.root);
    let mut h = Sha256::new();
    h.update(&spec.jdk);
    h.update(&spec.rt().maven);
    visit(&root.join(".git/HEAD"), &mut h, 0, false, metadata_only);
    // Follow declared local Gradle/Maven edges and common module conventions.
    let module = root.join(
        spec.service
            .module_dir
            .as_deref()
            .unwrap_or(&spec.service.dir),
    );
    let artifact = if spec.service.kind == "Maven" {
        Some(
            module
                .join("target/classes")
                .join(spec.service.class.replace('.', "/") + ".class"),
        )
    } else {
        crate::scan::artifact(&module, &spec.service.kind)
    };
    if let Some(path) = artifact.filter(|_| include_output) {
        h.update(path.to_string_lossy().as_bytes());
        if let Ok(meta) = path.metadata() {
            h.update(meta.len().to_le_bytes());
            if let Ok(time) = meta.modified().and_then(|v| {
                v.duration_since(SystemTime::UNIX_EPOCH)
                    .map_err(std::io::Error::other)
            }) {
                h.update(time.as_nanos().to_le_bytes());
            }
        }
    }
    for dir in related(root, &module) {
        for file in [
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "gradle.lockfile",
            "gradle.properties",
        ] {
            visit(&dir.join(file), &mut h, 0, false, metadata_only);
        }
        visit(&dir.join("src/main"), &mut h, 0, true, metadata_only);
    }
    for path in [
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
        "gradle.properties",
        "gradle.lockfile",
        "gradle",
        ".mvn",
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
    ] {
        visit(&root.join(path), &mut h, 0, false, metadata_only)
    }
    let path = module
        .join(if spec.service.kind == "Maven" {
            "target"
        } else {
            "build"
        })
        .join(".devpilot-inputs");
    (path, format!("{:x}", h.finalize()))
}
pub fn related(root: &Path, module: &Path) -> Vec<std::path::PathBuf> {
    let mut pending = vec![module.to_path_buf()];
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    fn modules(dir: &Path, depth: u8, out: &mut Vec<std::path::PathBuf>) {
        if depth > 5 || dir.is_symlink() {
            return;
        }
        if dir.join("src/main").exists() {
            out.push(dir.to_owned())
        }
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.')
                || matches!(
                    name.as_ref(),
                    "target" | "build" | "node_modules" | "dist" | "logs" | "src"
                )
            {
                continue;
            }
            modules(&e.path(), depth + 1, out);
        }
    }
    modules(root, 0, &mut candidates);
    candidates.sort();
    while let Some(dir) = pending.pop() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let mut declarations = String::new();
        for file in [
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "gradle.lockfile",
            "gradle.properties",
        ] {
            let path = dir.join(file);
            declarations.push_str(&fs::read_to_string(path).unwrap_or_default());
        }
        for other in &candidates {
            let name = other.file_name().unwrap_or_default().to_string_lossy();
            if !seen.contains(other)
                && (declarations.contains(name.as_ref())
                    || ["common", "shared", "core", "base"]
                        .iter()
                        .any(|part| name.contains(part)))
            {
                pending.push(other.clone())
            }
        }
    }
    let mut paths = seen.into_iter().collect::<Vec<_>>();
    paths.sort();
    paths
}
pub fn save_stamp(spec: &Spec) {
    let (path, digest) = stamp(spec);
    let _ = fs::write(path, digest);
}
pub fn should_build(spec: &Spec) -> bool {
    let s = &spec.service;
    if s.manual.is_some() || s.dir == "@web" || spec.rt().smart == Some(false) {
        return false;
    }
    let root = Path::new(&spec.root);
    let dir = root.join(s.module_dir.as_deref().unwrap_or(&s.dir));
    let artifact = if s.kind == "Maven" {
        if crate::maven::classpath(&dir, &s.class).is_none() {
            return true;
        }
        dir.join("target/classes")
            .join(s.class.replace('.', "/") + ".class")
    } else if let Some(jar) = crate::scan::artifact(&dir, &s.kind) {
        jar
    } else {
        return true;
    };
    let Ok(time) = artifact.metadata().and_then(|m| m.modified()) else {
        return true;
    };
    let (cache, digest) = stamp(spec);
    if let Ok(previous) = fs::read_to_string(&cache) {
        return previous != digest;
    }
    let stale = newer(&dir.join("src/main"), time)
        || [root, dir.as_path()].iter().any(|d| {
            [
                "build.gradle",
                "build.gradle.kts",
                "settings.gradle",
                "settings.gradle.kts",
                "gradle.properties",
                "pom.xml",
            ]
            .iter()
            .any(|n| newer(&d.join(n), time))
        });
    if !stale {
        let _ = fs::write(cache, digest);
    }
    stale
}
pub fn diagnose(msg: &str) -> Option<&'static str> {
    let text = msg.to_lowercase();
    for (patterns, hint) in [
        (
            &[
                "address already in use",
                "already been bound",
                "eaddrinuse",
                "was already in use",
                "端口冲突",
                "配置冲突",
                "bindexception",
            ][..],
            "端口冲突。请在端口中心核对占用进程，或修改服务端口。",
        ),
        (
            &[
                "module not found",
                "cannot find module",
                "can't resolve",
                "err_module_not_found",
            ],
            "前端模块缺失。请核对 package.json、导入路径和锁文件，再点击安装依赖。",
        ),
        (
            &[
                "could not resolve dependencies",
                "could not find artifact",
                "could not resolve all files",
                "classnotfoundexception",
                "noclassdeffounderror",
            ],
            "Java 依赖缺失。检查仓库和模块依赖，重新编译服务。",
        ),
        (
            &[
                "communications link failure",
                "jdbcconnectionexception",
                "failed to configure a datasource",
                "psqlexception",
                "cannotgetjdbcconnection",
                "access denied for user",
                "sqlnontransientconnection",
                "failed to obtain jdbc",
            ],
            "数据库连接失败。请检查当前环境的数据源、数据库状态和账号权限。",
        ),
        (
            &[
                "unsupportedclassversionerror",
                "invalid target release",
                "release version",
                "invalid source release",
                "jdk 目录",
                "java 安装目录",
                "unable to locate a java runtime",
                "未找到可用 jdk",
            ],
            "JDK 版本或路径异常。检查项目的 Java 版本和编译目标。",
        ),
        (
            &["outofmemoryerror", "heap out of memory"],
            "内存不足。查看资源趋势并调整 JVM 堆或 Node 内存限制。",
        ),
        (
            &[
                "connection refused",
                "econnrefused",
                "redisconnectionfailure",
                "unable to connect to redis",
            ],
            "依赖连接被拒绝。核对依赖进程、地址和端口。",
        ),
        (
            &["unknownhostexception", "enotfound"],
            "主机名解析失败。检查服务地址和当前网络。",
        ),
        (
            &["failed to compile", "compilation failed", "build failed"],
            "编译失败。查找最早的错误行和对应的源码位置。",
        ),
    ] {
        if patterns.iter().any(|k| text.contains(k)) {
            return Some(hint);
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fingerprints_track_dependencies_and_artifact_only_for_relevant_modules() {
        let root = std::env::temp_dir().join(format!(
            "dp-stamp-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root).unwrap();
        for module in ["api", "libfoo", "unrelated"] {
            let src = root.join(module).join("src/main");
            fs::create_dir_all(&src).unwrap();
            fs::write(src.join("File.java"), "initial").unwrap();
        }
        fs::write(root.join("api/pom.xml"), "<artifactId>libfoo</artifactId>").unwrap();
        let spec:Spec=serde_json::from_value(serde_json::json!({"root":root,"jdk":"","args":[],
            "service":{"dir":"api","name":"api","kind":"Maven","class":"Api","module":"Java","profile":""}})).unwrap();
        let initial = stamp(&spec).1;
        fs::write(root.join("unrelated/src/main/File.java"), "changed").unwrap();
        assert_eq!(initial, stamp(&spec).1);
        fs::write(root.join("libfoo/src/main/File.java"), "changed").unwrap();
        let updated = stamp(&spec).1;
        assert_ne!(initial, updated);
        fs::create_dir_all(root.join("api/target/classes")).unwrap();
        fs::write(root.join("api/target/classes/Api.class"), "artifact").unwrap();
        assert_ne!(updated, stamp(&spec).1);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn hints() {
        for msg in [
            "java.net.BindException: Address already in use",
            "Module not found: Can't resolve x",
            "Failed to obtain JDBC Connection",
        ] {
            assert!(diagnose(msg).is_some())
        }
    }
    #[test]
    fn actuator_uses_root_status_only() {
        assert!(!actuator_up(
            br#"{"status":"DOWN","components":{"db":{"status":"UP"}}}"#
        ));
        assert!(!actuator_up(br#"{"status":"UP""#));
        assert!(actuator_up(b"{\n  \"status\" : \"UP\"\n}"));
    }
    #[test]
    fn disabled_smart_build_applies_even_when_maven_output_is_missing() {
        let spec: Spec = serde_json::from_value(serde_json::json!({"root":"missing", "jdk":"", "args":[],
            "service":{"dir":"api","name":"api","kind":"Maven","class":"Api","module":"Java","profile":"","runtime":{"smart":false}}})).unwrap();
        assert!(!should_build(&spec));
    }
    #[test]
    fn probe_modes() {
        use std::io::Write;
        for mode in ["tcp", "http", "actuator"] {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                if mode != "tcp" {
                    let mut data = Vec::new();
                    let mut b = [0; 512];
                    while !data.ends_with(b"\r\n\r\n") {
                        let n = s.read(&mut b).unwrap();
                        if n == 0 {
                            break;
                        }
                        data.extend_from_slice(&b[..n]);
                    }
                    let _ = s.write_all(
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"status\":\"UP\"}",
                    );
                }
            });
            assert!(check(mode, port, "/").unwrap());
        }
    }
}
