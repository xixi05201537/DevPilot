use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manual {
    pub command: String,
    pub ready: String,
    #[serde(default)]
    pub mcp: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Service {
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub runtime: Value,
    pub dir: String,
    pub name: String,
    pub module: String,
    pub kind: String,
    pub class: String,
    pub port: Option<u16>,
    pub extra: Option<u16>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ports: std::collections::BTreeMap<String, u16>,
    pub profile: String,
    pub heap: Option<u32>,
    pub jar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual: Option<Manual>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Group {
    pub name: String,
    pub members: Vec<String>,
    #[serde(default)]
    pub depends: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub timeouts: HashMap<String, u64>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Project {
    #[serde(default)]
    pub permissions: Value,
    pub root: String,
    pub name: String,
    pub jdk: String,
    pub services: Vec<Service>,
    pub groups: Vec<Group>,
    #[serde(default)]
    pub custom: Vec<Group>,
}

fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p)
        .unwrap_or_default()
        .trim_start_matches('\u{feff}')
        .to_owned()
}
fn json(p: impl AsRef<Path>) -> Value {
    serde_json::from_str(&read(p)).unwrap_or_default()
}
fn value(text: &str, re: &str) -> String {
    Regex::new(re)
        .unwrap()
        .captures(text)
        .map(|m| m[1].to_string())
        .unwrap_or_default()
}
pub fn artifact(dir: &Path, kind: &str) -> Option<PathBuf> {
    let folder = if kind == "Maven" {
        "target"
    } else {
        "build/libs"
    };
    fs::read_dir(dir.join(folder))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.ends_with(".jar")
                && !["-plain.jar", "-sources.jar", "-javadoc.jar", "-tests.jar"]
                    .iter()
                    .any(|s| n.ends_with(s))
        })
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}
fn main_class(dir: &Path, depth: usize, spring: bool) -> Option<String> {
    if depth > 22 {
        return None;
    }
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            if let Some(c) = main_class(&path, depth + 1, spring) {
                return Some(c);
            }
        } else if ft.is_file() && path.extension().is_some_and(|e| e == "java") {
            let s = read(&path);
            if (spring && !s.contains("@SpringBootApplication")) || !java_main(&s) {
                continue;
            }
            let pkg = value(&s, r"(?m)^\s*package\s+([\w.]+)\s*;");
            let name = path.file_stem()?.to_str()?;
            return Some(if pkg.is_empty() {
                name.into()
            } else {
                format!("{pkg}.{name}")
            });
        }
    }
    None
}
fn java_main(text: &str) -> bool {
    static MAIN: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"\b(?:public\s+static|static\s+public)\s+void\s+main\s*\(").unwrap()
    });
    MAIN.is_match(text)
}

fn maven_modules(root: &Path, path: &Path, result: &mut Vec<(String, String)>, depth: u8) {
    if depth > 12 || result.len() > 512 {
        return;
    }
    let re = Regex::new(r"<module>\s*([\w./-]+)\s*</module>").unwrap();
    for cap in re.captures_iter(&read(path.join("pom.xml"))) {
        if cap[1].split('/').any(|s| matches!(s, "" | "." | "..")) {
            continue;
        }
        let child = path.join(&cap[1]);
        if !child.join("pom.xml").is_file()
            || !dunce::canonicalize(&child).is_ok_and(|c| c.starts_with(root))
        {
            continue;
        }
        let dir = child
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if !result.iter().any(|(d, _)| *d == dir) {
            result.push((dir, "Maven".into()));
            maven_modules(root, &child, result, depth + 1);
        }
    }
}
fn directories(root: &Path) -> Vec<(String, String)> {
    let settings = ["settings.gradle", "settings.gradle.kts"]
        .map(|f| read(root.join(f)))
        .join("\n");
    let mut result = vec![];
    let quoted = Regex::new(r#"['"](:?[\w.:-]+)['"]"#).unwrap();
    for line in settings
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("include ") || l.starts_with("include("))
    {
        for c in quoted.captures_iter(line.split("//").next().unwrap_or_default()) {
            let d = c[1].trim_start_matches(':').replace(':', "/");
            if !d.split('/').any(|x| x == ".." || x == "." || x.is_empty()) {
                result.push((d, "Gradle".into()))
            }
        }
    }
    if root.join("build.gradle").exists() || root.join("build.gradle.kts").exists() {
        result.push((".".into(), "Gradle".into()))
    }
    if root.join("pom.xml").exists() {
        result.push((".".into(), "Maven".into()));
        maven_modules(root, root, &mut result, 0);
    }
    result.sort();
    result.dedup();
    result
}
// Keep inferred commands editable, and do not grant MCP access on import.
fn discover(root: &Path, name: &str, services: &mut Vec<Service>) {
    let has = |file: &str| root.join(file).is_file();
    let java_build = services
        .iter()
        .any(|s| s.kind == "Gradle" || s.kind == "Maven");
    let mut add = |kind: &str, id: &str, command: String, port: Option<u16>| {
        let title = if id.is_empty() {
            name.to_owned()
        } else {
            id.to_owned()
        };
        services.push(Service {
            runtime: Value::Null,
            dir: format!("@manual/auto-{kind}-{id}"),
            name: title,
            module: kind.into(),
            kind: kind.into(),
            class: kind.into(),
            port,
            extra: None,
            ports: Default::default(),
            profile: String::new(),
            heap: None,
            jar: None,
            args: None,
            manual: Some(Manual {
                command,
                ready: String::new(),
                mcp: false,
            }),
        });
    };
    // File names interpolated into shell commands must be safe on CMD and zsh.
    let entries = |folder: &Path| {
        let mut files = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|s| {
                !s.starts_with(['.', '-'])
                    && s.chars().all(|c| c.is_alphanumeric() || "_- .".contains(c))
            })
            .collect::<Vec<_>>();
        files.sort();
        files
    };
    let files = entries(root);
    let go_main = |dir: &Path, files: &[String]| {
        files.iter().any(|f| {
            f.ends_with(".go") && !f.ends_with("_test.go") && {
                let text = read(dir.join(f));
                text.contains("package main") && text.contains("func main(")
            }
        })
    };
    if go_main(root, &files) {
        if has("go.mod") {
            add("Go", "", "go run .".into(), None);
        } else if has("main.go") {
            add("Go", "", "go run main.go".into(), None);
        }
    }
    if has("go.mod") {
        for sub in entries(&root.join("cmd")) {
            let dir = root.join("cmd").join(&sub);
            if dir.is_dir() && go_main(&dir, &entries(&dir)) {
                add("Go", &sub, format!("go run \"./cmd/{sub}\""), None);
            }
        }
    }
    let python = if cfg!(windows) && has(".venv/Scripts/python.exe") {
        r".venv\Scripts\python.exe"
    } else if !cfg!(windows) && has(".venv/bin/python") {
        ".venv/bin/python"
    } else if cfg!(windows) {
        "python"
    } else {
        "python3"
    };
    if has("manage.py") && read(root.join("manage.py")).contains("django") {
        add(
            "Python",
            "",
            format!("{python} -u manage.py runserver 127.0.0.1:8000 --noreload"),
            Some(8000),
        );
    } else if let Some(file) = ["main.py", "app.py", "server.py", "run.py", "__main__.py"]
        .into_iter()
        .find(|s| has(s))
    {
        let code = read(root.join(file));
        let module = file.trim_end_matches(".py");
        if code.contains("app = FastAPI(") || code.contains("app=FastAPI(") {
            add(
                "Python",
                "",
                format!("{python} -m uvicorn {module}:app --host 127.0.0.1 --port 8000"),
                Some(8000),
            );
        } else if code.contains("app = Flask(") || code.contains("app=Flask(") {
            add(
                "Python",
                "",
                format!("{python} -m flask --app {module} run --host 127.0.0.1 --port 5000"),
                Some(5000),
            );
        } else {
            add("Python", "", format!("{python} -u {file}"), None);
        }
    }
    if has("artisan") {
        add(
            "PHP",
            "",
            "php artisan serve --host=127.0.0.1 --port=8000".into(),
            Some(8000),
        );
    } else if has("public/index.php") || has("index.php") {
        let folder = if has("public/index.php") {
            "public"
        } else {
            "."
        };
        add(
            "PHP",
            "",
            format!("php -S 127.0.0.1:8000 -t {folder}"),
            Some(8000),
        );
    } else if has("main.php") {
        add("PHP", "", "php main.php".into(), None);
    }
    if has("Cargo.toml") && has("src/main.rs") {
        add("Rust", "", "cargo run".into(), None);
    }
    if !java_build && !has("pom.xml") {
        if has("build.gradle") || has("build.gradle.kts") {
            let script = read(root.join("build.gradle")) + &read(root.join("build.gradle.kts"));
            if script.contains("application")
                && main_class(&root.join("src/main/java"), 0, false).is_some()
            {
                let tool = if cfg!(windows) && has("gradlew.bat") {
                    "gradlew.bat"
                } else if !cfg!(windows) && has("gradlew") {
                    "./gradlew"
                } else {
                    "gradle"
                };
                add("Java", "", format!("{tool} run"), None);
            }
        } else {
            for file in files.iter().filter(|s| s.ends_with(".java")) {
                if java_main(&read(root.join(file))) {
                    add(
                        "Java",
                        file.trim_end_matches(".java"),
                        format!("java \"{file}\""),
                        None,
                    );
                }
            }
        }
    }
}

// Read literal listening ports only. Do not turn remote client destinations
// (database, cache, message broker, etc.) into service listeners.
fn listeners(conf: &str) -> std::collections::BTreeMap<String, u16> {
    let mut parents: Vec<(usize, String)> = Vec::new();
    let mut result = std::collections::BTreeMap::new();
    for raw in conf.lines() {
        let line = raw.split('#').next().unwrap_or("").trim_end();
        if line.is_empty() || line.trim_start().starts_with('!') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        while parents.last().is_some_and(|(n, _)| *n >= indent) {
            parents.pop();
        }
        let Some((key, value)) = line.trim().split_once([':', '=']) else {
            continue;
        };
        let key = key.trim().trim_matches(['\'', '"']).to_ascii_lowercase();
        if key.is_empty()
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        {
            continue;
        }
        if value.trim().is_empty() {
            parents.push((indent, key));
            continue;
        }
        let value = value.trim().trim_matches(['\'', '"']);
        let Ok(port) = value.parse::<u16>() else {
            continue;
        };
        if port == 0 {
            continue;
        }
        let key = parents
            .iter()
            .map(|(_, s)| s.as_str())
            .chain([key.as_str()])
            .collect::<Vec<_>>()
            .join(".");
        let name = match key.as_str() {
            "server.port" => "HTTP",
            "sa.xxl.executor.port" | "xxl.job.executor.port" | "xxl.executor.port" => "XXL-JOB",
            "management.server.port" | "management.port" => "Actuator",
            "grpc.server.port" | "grpc.port" | "spring.grpc.server.port" => "gRPC",
            "dubbo.protocol.port" => "Dubbo",
            "netty.server.port" | "netty.port" => "Netty",
            "websocket.server.port" | "websocket.port" => "WebSocket",
            "spring.rsocket.server.port" => "RSocket",
            "spring.jmx.port" | "jmx.port" => "JMX",
            k if (k.ends_with(".server.port")
                || k.ends_with(".listen.port")
                || k.ends_with(".executor.port")
                || k.ends_with(".listener.port"))
                && !k.contains(".client.") =>
            {
                k.trim_end_matches(".port")
            }
            _ => continue,
        };
        result.insert(name.to_string(), port);
    }
    result
}

pub fn scan(path: String) -> Result<Project, String> {
    let root = dunce::canonicalize(path.trim().trim_matches('"'))
        .map_err(|_| "找不到项目，请拖入文件夹或检查路径")?;
    if !root.is_dir() {
        return Err("请选择项目根目录".into());
    }
    let vs = json(root.join(".vscode/launch.json"));
    let settings = read(root.join(".vscode/settings.json"));
    let home = value(
        &settings,
        r#""(?:java.import.gradle.java.home|JAVA_HOME)"\s*:\s*"([^"]+)""#,
    )
    .replace("\\\\", "\\");
    let jdk = if !home.is_empty() && Path::new(&home).is_dir() {
        home
    } else {
        std::env::var("JAVA_HOME").unwrap_or_default()
    };
    let mut services = vec![];
    let mut names = HashMap::new();
    for (dir, kind) in directories(&root) {
        let folder = root.join(&dir);
        let build = read(folder.join("build.gradle"));
        let declared = value(&build, r#"container\.mainClass\s*=\s*["']([\w.]+)"#);
        let src = folder.join("src/main/java");
        let mut plain = false;
        let class =
            if !declared.is_empty() && src.join(declared.replace('.', "/") + ".java").is_file() {
                declared
            } else if let Some(c) = main_class(&src, 0, true) {
                c
            } else if kind == "Maven" {
                let Some(c) = main_class(&src, 0, false) else {
                    continue;
                };
                plain = true;
                c
            } else {
                continue;
            };
        let conf = [
            "bootstrap.yml",
            "application.yml",
            "bootstrap.yaml",
            "application.yaml",
            "application.properties",
        ]
        .map(|s| read(folder.join("src/main/resources").join(s)))
        .join("\n---\n");
        let mut ports = listeners(&conf);
        let port = ports.remove("HTTP");
        let extra = ports.remove("XXL-JOB");
        let profile = value(
            &conf,
            r#"(?m)^(?:[ \t]+active:|spring\.profiles\.active\s*[:=])\s*["']?([\w-]+)"#,
        );
        let name = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let module = if plain {
            "Java".to_owned()
        } else {
            dir.split_once('/')
                .map(|p| p.0)
                .unwrap_or("应用")
                .to_owned()
        };
        let mut heap = None;
        for v in vs["configurations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["mainClass"] == class)
        {
            let x = value(v["vmArgs"].as_str().unwrap_or_default(), r"(?i)-Xmx(\d+)m");
            heap = x.parse().ok();
            if let Some(label) = v["name"].as_str() {
                names.insert(label, dir.clone());
            }
        }
        let jar = artifact(&folder, &kind).map(|p| p.to_string_lossy().into_owned());
        services.push(Service {
            runtime: Value::Null,
            dir,
            kind,
            name,
            module,
            class,
            port,
            extra,
            ports,
            profile,
            heap,
            jar,
            args: None,
            manual: None,
        })
    }
    let mut groups = vec![];
    for g in vs["compounds"].as_array().into_iter().flatten() {
        let members: Vec<String> = g["configurations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| names.get(v.as_str()?).cloned())
            .collect();
        if !members.is_empty() {
            groups.push(Group {
                name: g["name"].as_str().unwrap_or("组合").to_owned(),
                members,
                depends: HashMap::new(),
                timeouts: HashMap::new(),
            })
        }
    }
    let name = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let pkg = json(root.join("package.json"));
    if let Some(script) = ["dev", "serve", "start"]
        .into_iter()
        .find(|k| pkg["scripts"][k].is_string())
    {
        let pm = if root.join("pnpm-lock.yaml").exists() {
            "pnpm"
        } else if root.join("yarn.lock").exists() {
            "yarn"
        } else {
            "npm"
        };
        services.push(Service {
            runtime: Value::Null,
            dir: "@web".into(),
            name: pkg["name"].as_str().unwrap_or(&name).into(),
            module: "前端".into(),
            kind: pm.into(),
            class: script.into(),
            port: None,
            extra: None,
            ports: Default::default(),
            profile: String::new(),
            heap: None,
            jar: None,
            args: None,
            manual: None,
        })
    }
    discover(&root, &name, &mut services);
    if services.is_empty() {
        return Err("未找到常见启动入口。可切换到「手动添加」，指定工作目录和命令。".into());
    }
    let order = ["support", "ns", "admin", "data", "api"];
    services.sort_by_key(|s| {
        (
            order.iter().position(|x| x == &s.module).unwrap_or(9),
            match s.name.as_str() {
                "sa-uaa" => 0,
                "sa-gateway" => 1,
                _ => 2,
            },
            s.port,
        )
    });
    Ok(Project {
        permissions: Value::Null,
        root: root.to_string_lossy().into_owned(),
        name,
        jdk,
        services,
        groups,
        custom: vec![],
    })
}

#[cfg(test)]
#[test]
fn listener_types() {
    let config = "server:\n  port: 8080\nmanagement:\n  server:\n    port: '8081'\ngrpc.server.port=9090\ndubbo.protocol.port=20880\nspring.redis.port=6379\ncustom.listen.port=9011\nxxl.job.executor.port=9801\n";
    let ports = listeners(config);
    assert_eq!(ports.len(), 6);
    assert_eq!(ports["Actuator"], 8081);
    assert_eq!(ports["custom.listen"], 9011);
    assert_eq!(ports["XXL-JOB"], 9801);
    assert!(!listeners("server.port=8080").contains_key("XXL-JOB"));
}
