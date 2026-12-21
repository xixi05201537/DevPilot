use crate::{
    live_java::{Image, Watch},
    local_listener::{AutoProbe, ResultState},
    platform::Tree,
    readiness::Readiness,
    runtime::source_id,
    scan::{artifact, Service},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Task {
    Run,
    Build,
    Install,
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    #[test]
    #[ignore = "requires local Go toolchain"]
    fn go_automatic_readiness() {
        let root = tempfile::tempdir().unwrap();
        // A different process initially owns the exact same port.
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = other.local_addr().unwrap().port();
        std::fs::write(root.path().join("go.mod"), "module localfixture\ngo 1.19\n").unwrap();
        std::fs::write(
            root.path().join("main.go"),
            r#"package main
import ("log"; "net"; "time"; "os")
func main() {
  log.Printf("Misaki Shop starting on :PORT")
  for { if _,err:=os.Stat("continue"); err==nil { break }; time.Sleep(50*time.Millisecond) }
  l,err:=net.Listen("tcp", ":PORT"); if err!=nil {log.Fatal(err)}
  go func(){
    for { if _,err:=os.Stat("pause"); err==nil { l.Close(); return }; time.Sleep(50*time.Millisecond) }
  }()
  for { c,err:=l.Accept(); if err!=nil {time.Sleep(30*time.Second);return}; c.Close() }
}"#
            .replace("PORT", &port.to_string()),
        )
        .unwrap();
        let project = crate::scan::scan(root.path().to_string_lossy().into_owned()).unwrap();
        let mut spec = Spec {
            root: project.root,
            service: project.services[0].clone(),
            jdk: String::new(),
            args: vec![],
        };
        let id = spec.id();
        let mut manager = Manager::default();
        let wait = |manager: &mut Manager, expected: &str| {
            let start = Instant::now();
            loop {
                manager.tick();
                let (states, logs) = manager.snapshot(id.clone(), 0);
                let st = &states[&id];
                if st.health.contains(expected) {
                    println!("{} {}", st.phase, st.health);
                    return st.clone();
                }
                assert!(
                    st.phase != "running" && st.phase != "failed" && start.elapsed().as_secs() < 60,
                    "{} {:?}",
                    st.phase,
                    logs.iter().map(|l| &l.text).collect::<Vec<_>>()
                );
                thread::sleep(Duration::from_millis(80));
            }
        };
        manager.action(spec.clone(), "start").unwrap();
        assert_eq!(wait(&mut manager, "其他进程").phase, "starting");
        drop(other);
        assert_eq!(wait(&mut manager, "TCP ").phase, "starting");
        std::fs::write(root.path().join("continue"), "").unwrap();
        let st = wait(&mut manager, "已连通");
        assert_eq!(st.phase, "running");
        assert_eq!(st.detected_port, Some(port));
        std::fs::write(root.path().join("pause"), "").unwrap();
        let since = Instant::now();
        while manager.slots[&id].state.phase == "running" {
            assert!(since.elapsed().as_secs() < 12);
            thread::sleep(Duration::from_millis(100));
            manager.tick();
        }
        assert_eq!(manager.slots[&id].state.phase, "unconfirmed");
        manager.action(spec.clone(), "stop").unwrap();
        std::fs::remove_file(root.path().join("pause")).unwrap();
        assert_eq!(manager.slots[&id].state.detected_port, None);
        let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let unused = reserved.local_addr().unwrap().port();
        drop(reserved);
        spec.service.runtime = serde_json::json!({"health":"tcp","port":unused});
        manager.action(spec.clone(), "start").unwrap();
        let start = Instant::now();
        loop {
            manager.tick();
            let st = &manager.slots[&id].state;
            assert_ne!(st.phase, "running");
            assert!(st.detected_port.is_none());
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() && st.health == "未通过"
            {
                break;
            }
            assert!(start.elapsed().as_secs() < 12);
            thread::sleep(Duration::from_millis(100));
        }
        manager.action(spec, "stop").unwrap();
    }
    #[test]
    fn restart_rechecks_an_occupied_port_once() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let spec: Spec = serde_json::from_value(serde_json::json!({
            "root": std::env::temp_dir(), "jdk":"", "args":[],
            "service":{"dir":"@manual/port", "name":"test", "module":"", "kind":"manual", "class":"", "profile":"",
                "port":listener.local_addr().unwrap().port(),"manual":{"command":"echo ready", "ready":""}}
        })).unwrap();
        let id = spec.id();
        let mut manager = Manager::default();
        manager.action(spec, "restart").unwrap();
        assert_eq!(manager.slots[&id].state.phase, "retrying");
        assert!(manager
            .begin_upgrade(|| panic!("must not hand off while retrying"))
            .is_err());
        manager
            .slots
            .get_mut(&id)
            .unwrap()
            .retry
            .as_mut()
            .unwrap()
            .0 = Instant::now();
        manager.tick();
        assert_eq!(manager.slots[&id].state.phase, "failed");
        assert!(manager.slots[&id].retry.is_none());
        assert!(manager.slots[&id].failure.contains("端口冲突"));
    }
    #[test]
    fn queued_service_can_be_cancelled_without_running() {
        let spec: Spec = serde_json::from_value(serde_json::json!({
            "root": std::env::temp_dir(), "jdk":"", "args":[],
            "service": {"dir":"@manual/queued", "name":"queued", "module":"", "kind":"manual",
                "class":"", "profile":"", "manual":{"command":"exit 0","ready":""}}
        }))
        .unwrap();
        let mut manager = Manager::default();
        manager.parallel = 1;
        manager
            .slots
            .entry("in-progress".to_string())
            .or_default()
            .state
            .phase = "starting".into();
        let id = spec.id();
        manager.action(spec.clone(), "start").unwrap();
        assert!(manager.snapshot(String::new(), 0).0[&id].queued);
        assert!(manager.action(spec.clone(), "restart").is_err());
        assert!(manager.begin_edit(&id).is_err());
        manager.action(spec, "stop").unwrap();
        manager.slots.remove("in-progress");
        manager.tick();
        assert!(manager.queue.is_empty() && manager.slots[&id].proc.is_none());
        assert_eq!(manager.slots[&id].state.phase, "stopped");
    }
    #[test]
    fn crash_retries_have_a_limit_and_can_be_cancelled() {
        let spec: Spec = serde_json::from_value(serde_json::json!({
            "root": std::env::temp_dir(), "jdk":"", "args":[],
            "service": {"dir":"@manual/retry", "name":"retry", "module":"", "kind":"manual",
                "class":"", "profile":"", "manual":{"command":if cfg!(windows){"exit /b 7"}else{"exit 7"},"ready":""},
                "runtime":{"retries":2,"delay":1}}
        })).unwrap();
        let mut manager = Manager::default();
        let id = spec.id();
        manager.action(spec.clone(), "start").unwrap();
        let wait_for_exit = |manager: &mut Manager| {
            manager
                .slots
                .get_mut(&id)
                .unwrap()
                .proc
                .as_mut()
                .unwrap()
                .child
                .wait()
                .unwrap();
            manager.tick();
        };
        for count in 1..=2 {
            wait_for_exit(&mut manager);
            let slot = manager.slots.get_mut(&id).unwrap();
            assert_eq!(slot.state.phase, "retrying");
            assert_eq!(slot.attempts, count);
            let retry = slot.retry.as_mut().unwrap();
            assert!(retry.0 > Instant::now());
            retry.0 = Instant::now();
            manager.tick();
        }
        wait_for_exit(&mut manager);
        assert_eq!(manager.slots[&id].state.phase, "failed");
        assert!(manager.slots[&id].retry.is_none());
        manager.action(spec.clone(), "start").unwrap();
        wait_for_exit(&mut manager);
        assert!(manager.slots[&id].retry.is_some());
        manager.action(spec, "stop").unwrap();
        assert!(manager.slots[&id].retry.is_none());
        assert_eq!(manager.slots[&id].state.phase, "stopped");
    }
}

fn shell(line: &str) -> Result<Command, String> {
    if line.trim().is_empty() || line.contains(['\r', '\n', '\0']) {
        return Err("请填写单行启动命令".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("cmd.exe");
        // /S removes the outer pair only. Preserve quotes around paths and arguments.
        cmd.args(["/D", "/S", "/C"]).raw_arg(format!("\"{line}\""));
        Ok(cmd)
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(if cfg!(target_os = "macos") {
            "/bin/zsh"
        } else {
            "/bin/sh"
        });
        cmd.args(["-c", line]);
        Ok(cmd)
    }
}

#[derive(Clone, Deserialize)]
pub struct Spec {
    pub root: String,
    pub service: Service,
    pub jdk: String,
    pub args: Vec<String>,
}
impl Spec {
    pub fn rt(&self) -> crate::runtime::Runtime {
        serde_json::from_value(self.service.runtime.clone()).unwrap_or_default()
    }
    pub fn id(&self) -> String {
        format!("{}|{}", self.root, self.service.dir)
    }
    fn java(&self) -> bool {
        self.service.manual.is_none() && self.service.dir != "@web"
    }
    #[cfg(target_os = "macos")]
    pub fn uses_jdk(&self) -> bool {
        self.java()
            || self.service.kind == "Java"
            || self.service.manual.as_ref().is_some_and(|m| {
                matches!(
                    m.command.split_whitespace().next(),
                    Some("java" | "javac" | "mvn" | "./mvnw" | "gradle" | "./gradlew")
                )
            })
    }
    #[cfg(target_os = "macos")]
    fn resolve_jdk(mut self) -> Result<Self, String> {
        if !self.uses_jdk() {
            return Ok(self);
        }
        let rt = self.rt();
        let home = if self.jdk.is_empty() && rt.env.contains_key("JAVA_HOME") {
            Some(crate::studio::resolve(
                &self.root,
                &rt.profile,
                &rt.env,
                "JAVA_HOME",
                &mut vec![],
            )?)
        } else {
            None
        };
        self.jdk = crate::mac_jdk::select(&self.jdk, home.as_deref())?;
        Ok(self)
    }
    fn command(&self, task: Task) -> Result<(Command, String, Option<Image>), String> {
        let mut image = None;
        let root = Path::new(&self.root);
        let s = &self.service;
        let rt = self.rt();
        let dir = root.join(s.module_dir.as_deref().unwrap_or(&s.dir));
        let mut cmd;
        let msg;
        if let Some(manual) = &s.manual {
            if task != Task::Run
                || !s.dir.starts_with("@manual/")
                || !root.is_absolute()
                || !root.is_dir()
            {
                return Err("请检查自定义服务的工作目录和启动配置".into());
            }
            cmd = shell(&manual.command)?;
            msg = format!("启动自定义服务 · {}", s.name);
        } else if s.dir == "@web" {
            if !["npm", "pnpm", "yarn"].contains(&s.kind.as_str())
                || !["dev", "serve", "start"].contains(&s.class.as_str())
            {
                return Err("前端命令无效".into());
            }
            let name = if cfg!(windows) {
                format!("{}.cmd", s.kind)
            } else {
                s.kind.clone()
            };
            let exe = if cfg!(windows) {
                Path::new(&rt.node).join(&name)
            } else {
                Path::new(&rt.node).join("bin").join(&name)
            };
            cmd = if !rt.node.is_empty() && exe.is_file() {
                Command::new(exe)
            } else {
                Command::new(name)
            };
            if task == Task::Install {
                cmd.arg("install");
                msg = format!("正在安装依赖 · {} install", s.kind)
            } else {
                cmd.args(["run", &s.class]);
                msg = format!("{} run {}", s.kind, s.class)
            }
        } else {
            let bin = Path::new(&self.jdk).join("bin");
            if task == Task::Build && s.kind == "Maven" {
                (cmd, msg) = crate::maven::build(root, &dir, &rt.maven)?;
            } else if task == Task::Build {
                let exe = if cfg!(windows) {
                    "gradlew.bat"
                } else {
                    "gradlew"
                };
                let wrapper = root.join(exe);
                cmd = if wrapper.is_file() {
                    Command::new(wrapper)
                } else {
                    Command::new(if cfg!(windows) {
                        "gradle.bat"
                    } else {
                        "gradle"
                    })
                };
                let task = if s.dir == "." {
                    ":bootJar".into()
                } else {
                    format!(":{}:bootJar", s.dir.replace('/', ":"))
                };
                cmd.args([&task, "-x", "test", "--no-parallel", "--console=plain"]);
                msg = format!("Gradle {task}")
            } else {
                cmd = if self.jdk.is_empty() {
                    Command::new("java")
                } else {
                    Command::new(bin.join(if cfg!(windows) { "java.exe" } else { "java" }))
                };
                cmd.arg("-Dfile.encoding=UTF-8");
                if let Some(m) = s.heap {
                    cmd.arg(format!("-Xmx{m}m"));
                }
                let profile = if rt.profile.is_empty() {
                    &s.profile
                } else {
                    &rt.profile
                };
                if !profile.is_empty() {
                    cmd.arg(format!("-Dspring.profiles.active={profile}"));
                }
                if rt.debug > 0 {
                    cmd.arg(format!("-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=127.0.0.1:{}",rt.debug));
                }
                cmd.args(&self.args);
                let isolated = Image::new()?;
                if s.kind == "Maven" {
                    let cp = crate::maven::classpath(&dir, &s.class)
                        .ok_or("尚未生成 Maven 运行依赖，请选择「编译并启动」")?;
                    cmd.arg("-cp")
                        .arg(isolated.classpath(cp, crate::maven::reactor(root))?)
                        .arg(&s.class);
                    msg = format!("启动 Maven 主类 {}", s.class);
                } else {
                    let jar = artifact(&dir, &s.kind)
                        .ok_or("没有可运行的 JAR，请先选择「编译并启动」")?;
                    cmd.arg("-jar").arg(isolated.copy(&jar, 0)?);
                    msg = format!("启动 {}", jar.display());
                }
                image = Some(isolated);
            }
        }
        if rt.offline {
            if task == Task::Build {
                cmd.arg(if s.kind == "Maven" { "-o" } else { "--offline" });
            }
            cmd.env("npm_config_offline", "true")
                .env("YARN_ENABLE_NETWORK", "0")
                .env("CARGO_NET_OFFLINE", "true")
                .env("GOPROXY", "off");
        }
        #[cfg(target_os = "macos")]
        let rt = {
            let mut rt = rt;
            if self.uses_jdk() {
                // Profile interpolation and wrapper scripts must see the same JDK.
                rt.env.insert("JAVA_HOME".into(), self.jdk.clone());
                if let Some(path) = rt.env.get_mut("PATH") {
                    path.insert_str(0, "${JAVA_HOME}/bin:");
                }
            }
            rt
        };
        rt.prepare(&mut cmd, &self.jdk)?;
        crate::studio::inject(&mut cmd, &self.root, &rt)?;
        if cmd.get_current_dir().is_none() {
            cmd.current_dir(root);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok((cmd, msg, image))
    }
}
#[derive(Serialize, Clone)]
pub struct Line {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_key: Option<String>,
    pub seq: u64,
    pub time: String,
    pub kind: String,
    pub text: String,
}
#[derive(Default, Clone)]
struct Logs(Arc<Mutex<LogBuffer>>);
#[derive(Default)]
struct LogBuffer {
    sink: Option<crate::archive::Sink>,
    lines: VecDeque<Line>,
    bytes: usize,
    hint: String,
}
// One sequence across all pipes orders simultaneous output, including across midnight.
static LOG_SEQ: AtomicU64 = AtomicU64::new(0);
impl Logs {
    fn add(&self, kind: &str, msg: &str) {
        let mut g = self.0.lock().unwrap();
        if let Some(h) = crate::runtime::diagnose(msg) {
            g.hint = h.into()
        }
        let now = chrono::Local::now();
        let time = now.format("%H:%M:%S%.3f").to_string();
        if let Some(sink) = &g.sink {
            sink.write(
                now.format("%Y-%m-%d").to_string(),
                format!("{time} [{}] {msg}\n", kind.to_ascii_uppercase()),
            );
        }
        if let Some(last) = g.lines.back() {
            if last.kind == kind && msg.starts_with("Build finished at ") && last.text == msg {
                return;
            }
            if kind == "progress" && last.kind == "progress" {
                let old = g.lines.pop_back().unwrap();
                g.bytes -= old.text.len();
            }
        }
        let line = Line {
            archive_key: None,
            seq: LOG_SEQ.fetch_add(1, Ordering::SeqCst) + 1,
            time,
            kind: kind.into(),
            text: msg.into(),
        };
        while g.lines.len() >= 1200 || g.bytes + line.text.len() > 4 * 1024 * 1024 {
            let Some(old) = g.lines.pop_front() else {
                break;
            };
            g.bytes -= old.text.len();
        }
        g.bytes += line.text.len();
        g.lines.push_back(line);
    }
    fn pipe(
        &self,
        stream: impl Read + Send + 'static,
        kind: &'static str,
        monitor: Option<Arc<Readiness>>,
    ) {
        let log = self.clone();
        thread::spawn(move || {
            if let Err(e) = crate::terminal::decode(stream, |msg, redraw| {
                log.add(crate::terminal::category(kind, msg, redraw), msg);
                if let Some(m) = &monitor {
                    m.observe(msg);
                }
            }) {
                log.add("err", &format!("日志读取中断：{e}"))
            }
        });
    }
}
#[derive(Default, Clone, Serialize)]
pub struct Status {
    #[cfg(target_os = "macos")]
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jdk: String,
    pub launch_seq: u64,
    pub edits: usize,
    pub tasks: Vec<(String, i64)>,
    pub validation: String,
    pub changed: bool,
    pub rebuilding: bool,
    pub build_error: String,
    pub phase: String,
    pub pid: Option<u32>,
    pub seconds: u64,
    pub memory: Option<u64>,
    pub cpu: Option<f64>,
    pub health: String,
    pub detected_port: Option<u16>,
    pub startup_ms: u64,
    pub processes: Vec<crate::resources::Process>,
    pub changes: Vec<String>,
    pub queued: bool,
    pub available_mb: u64,
    pub last_failure: String,
    pub hint: String,
    pub started: i64,
}
struct Compilation {
    child: Child,
    tree: Tree,
    spec: Spec,
    input: String,
    since: Instant,
}
struct Running {
    child: Child,
    launch_cmd: Command,
    image: Option<Image>,
    watch: Option<Watch>,
    tree: Tree,
    since: Instant,
    prev: Option<(Instant, f64)>,
    spec: Spec,
    task: Task,
    monitor: Option<Arc<Readiness>>,
    probe: Option<Arc<std::sync::atomic::AtomicU8>>,
    automatic: Option<AutoProbe>,
}
#[derive(Default)]
struct Slot {
    proc: Option<Running>,
    build: Option<Compilation>,
    edits: HashMap<String, (String, i64)>,
    validating: bool,
    retry: Option<(Instant, Spec)>,
    retry_input: Option<String>,
    attempts: u8,
    log_start: u64,
    fallback: Option<(Spec, Command, Image, Watch)>,
    last_startup: u64,
    failure: String,
    crashes: VecDeque<Instant>,
    state: Status,
    logs: Logs,
}
fn occupied_port(spec: &Spec) -> Option<u16> {
    spec.service
        .port
        .filter(|&port| port != 0 && std::net::TcpListener::bind(("127.0.0.1", port)).is_err())
}
impl Slot {
    fn start(&mut self, spec: Spec, task: Task) -> Result<(), String> {
        self.logs.0.lock().unwrap().hint.clear();
        if task == Task::Run {
            if let Some(port) = occupied_port(&spec) {
                return Err(format!(
                    "端口冲突 · {port} 仍被占用或不可绑定，请在端口中心核对旧进程后重试"
                ));
            }
        }
        let input = (task == Task::Build).then(|| source_id(&spec, false));
        let baseline = (task == Task::Run && spec.java()).then(|| source_id(&spec, true));
        let (cmd, msg, image) = spec.command(task)?;
        self.launch(spec, task, cmd, msg, image, baseline, input)
    }
    #[allow(clippy::too_many_arguments)]
    fn launch(
        &mut self,
        spec: Spec,
        task: Task,
        mut cmd: Command,
        msg: String,
        image: Option<Image>,
        baseline: Option<String>,
        input: Option<String>,
    ) -> Result<(), String> {
        self.log_start = LOG_SEQ.load(Ordering::SeqCst);
        self.logs.add("system", &msg);
        let (mut child, tree) = Tree::launch(&mut cmd).map_err(|e| {
            format!(
                "无法启动 {}，请检查路径和工具安装。{e}",
                cmd.get_program().to_string_lossy()
            )
        })?;
        // Never reuse a monitor. Pipes from a stopped process can drain after restart.
        let monitor = (task == Task::Run).then(|| {
            if let Some(manual) = &spec.service.manual {
                return Arc::new(Readiness::manual(&manual.ready));
            }
            if spec.service.kind == "Maven" && spec.service.module == "Java" {
                return Arc::new(Readiness::manual(""));
            }
            Arc::new(Readiness::new(
                spec.service.dir == "@web",
                &spec.service.class,
            ))
        });
        self.logs
            .pipe(child.stdout.take().unwrap(), "out", monitor.clone());
        self.logs
            .pipe(child.stderr.take().unwrap(), "err", monitor.clone());
        if let Some(input) = input {
            self.state.build_error.clear();
            if self.proc.is_some() {
                self.logs.add("system", "正在编译新版本，当前服务继续运行");
            } else {
                self.state = Status {
                    phase: "building".into(),
                    pid: Some(child.id()),
                    started: chrono::Utc::now().timestamp_millis(),
                    ..Default::default()
                };
            }
            self.build = Some(Compilation {
                child,
                tree,
                spec,
                input,
                since: Instant::now(),
            });
            return Ok(());
        }
        self.state = Status {
            launch_seq: self.log_start,
            #[cfg(target_os = "macos")]
            jdk: spec.jdk.clone(),
            phase: match task {
                Task::Build => "building",
                Task::Run => "starting",
                Task::Install => "installing",
            }
            .into(),
            started: chrono::Utc::now().timestamp_millis(),
            pid: Some(child.id()),
            ..Default::default()
        };
        let probe = if task == Task::Run {
            spec.rt().probe()
        } else {
            None
        };
        self.proc = Some(Running {
            watch: baseline.map(|s| Watch::new(&spec, s)),
            image,
            launch_cmd: cmd,
            probe,
            automatic: None,
            child,
            tree,
            since: Instant::now(),
            prev: None,
            spec,
            task,
            monitor,
        });
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        self.fallback = None;
        if let Some(b) = &mut self.build {
            b.tree.stop(&mut b.child).map_err(|e| e.to_string())?;
            self.logs.add("system", "已取消编译");
            self.build = None;
        }
        self.retry = None;
        self.attempts = 0;
        if let Some(p) = &mut self.proc {
            let rt = p.spec.rt();
            if !rt.graceful.is_empty() && p.task == Task::Run {
                if let Some(port) = self
                    .state
                    .detected_port
                    .or(p.spec.service.port)
                    .or_else(|| (rt.port > 0).then_some(rt.port))
                {
                    if crate::local_listener::shutdown(&p.tree, port, &rt.graceful) {
                        let until = Instant::now()
                            + Duration::from_millis(if rt.grace_ms == 0 {
                                2000
                            } else {
                                rt.grace_ms.clamp(200, 5000)
                            });
                        while Instant::now() < until && p.child.try_wait().ok().flatten().is_none()
                        {
                            thread::sleep(Duration::from_millis(40));
                        }
                    }
                }
            }
            p.tree.stop(&mut p.child).map_err(|e| e.to_string())?;
            self.logs.add(
                "system",
                if p.task == Task::Install {
                    "已取消依赖安装"
                } else {
                    "已停止服务进程"
                },
            )
        }
        self.proc = None;
        self.state = Status {
            phase: "stopped".into(),
            ..Default::default()
        };
        Ok(())
    }
    fn fail(&mut self, err: &str) {
        self.failure = err.into();
        self.logs.add("err", err);
        if self.proc.is_none() {
            self.state = Status {
                phase: "failed".into(),
                ..Default::default()
            }
        }
    }
    fn promote(&mut self, build: Compilation) -> Result<(), String> {
        let spec = build.spec;
        drop(build.tree);
        let baseline = source_id(&spec, true);
        // Validate and stage the new artifact before touching the old process.
        let (cmd, msg, image) = spec.command(Task::Run)?;
        if !self.edits.is_empty()
            || source_id(&spec, false) != build.input
            || source_id(&spec, true) != baseline
        {
            return Err("编译期间源码再次变化，已取消切换，请确认后重新编译".into());
        }
        crate::runtime::save_stamp(&spec);
        if source_id(&spec, true) != baseline {
            return Err("编译期间源码再次变化，已取消切换，请确认后重新编译".into());
        }
        self.logs.add("system", "编译成功，准备启动新版本");
        let backup = if self.state.phase == "running" {
            self.proc.as_mut().and_then(|p| {
                Some((
                    p.spec.clone(),
                    std::mem::replace(&mut p.launch_cmd, Command::new("java")),
                    p.image.take()?,
                    p.watch.take()?,
                ))
            })
        } else {
            None
        };
        self.stop()?;
        self.fallback = backup;
        if occupied_port(&spec).is_some() {
            self.state.phase = "retrying".into();
            self.logs.add("system", "等待端口释放，1 秒后重检");
            self.retry_input = Some(baseline);
            self.retry = Some((Instant::now() + Duration::from_secs(1), spec));
            return Ok(());
        }
        self.launch(spec, Task::Run, cmd, msg, image, Some(baseline), None)
    }
    fn recover(&mut self, reason: String) {
        let Some((spec, mut cmd, image, watch)) = self.fallback.take() else {
            return;
        };
        if let Err(e) = self.stop() {
            self.fail(&e);
            return;
        }
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        let msg = format!("{reason}，正在恢复上一次可用的运行副本");
        if let Err(e) = self.launch(spec, Task::Run, cmd, msg, Some(image), None, None) {
            self.fail(&format!("回滚失败 · {e}"));
            return;
        }
        self.proc.as_mut().unwrap().watch = Some(watch);
        self.failure = reason.clone();
        self.state.build_error = format!("{reason} · 已回滚到原服务，请检查就绪状态");
    }
    fn update_build(&mut self) {
        let Some(b) = &mut self.build else { return };
        if self.proc.is_none() {
            self.state.seconds = b.since.elapsed().as_secs();
        }
        let result = match b.child.try_wait() {
            Ok(None) => return,
            Ok(Some(code)) => {
                let build = self.build.take().unwrap();
                if self.validating {
                    self.validating = false;
                    if code.success() && source_id(&build.spec, false) == build.input {
                        if self.proc.is_none() {
                            self.state = Status {
                                phase: "stopped".into(),
                                ..Default::default()
                            }
                        }
                        self.state.validation = "passed".into();
                        self.logs.add("system", "编译验证通过，未切换服务");
                        return;
                    }
                    self.state.validation = "failed".into();
                    Err(format!("编译验证失败或源码再次更改 · {code}"))
                } else if code.success() {
                    self.promote(build)
                } else {
                    Err(format!("编译失败 · {code}"))
                }
            }
            Err(e) => {
                self.logs.add("err", &e.to_string());
                return;
            }
        };
        if let Err(e) = result {
            let reason = if self.proc.is_some() {
                format!("{e} · 已保留原服务")
            } else {
                e
            };
            self.fail(&reason);
            if self.state.validation.is_empty()
                && !self.validating
                && reason.starts_with("编译验证")
            {
                self.state.validation = "failed".into()
            }
            self.state.build_error = reason;
        }
    }
    fn update(&mut self) {
        self.update_build();
        if self.fallback.is_some()
            && self.retry.is_none()
            && (self.proc.is_none()
                || matches!(self.state.phase.as_str(), "failed" | "unconfirmed"))
        {
            self.recover("新版本启动失败或超时".into());
            return;
        }
        let Some(p) = &mut self.proc else { return };
        match p.child.try_wait() {
            Ok(Some(code)) => {
                let proc = self.proc.take().unwrap();
                let task = proc.task;
                let changed = proc
                    .watch
                    .as_ref()
                    .is_some_and(|watch| watch.changed_now(&proc.spec));
                let spec = proc.spec;
                drop(proc.tree);
                self.state = Status {
                    phase: "stopped".into(),
                    ..Default::default()
                };
                if self.fallback.is_some() {
                    self.recover(format!("新版本在就绪前退出 · {code}"));
                    return;
                }
                if !code.success() {
                    if spec.service.dir.starts_with("@manual/auto-")
                        && matches!(code.code(), Some(9009 | 127 | 1))
                    {
                        self.logs.add("system", &format!("请核对 {} 的启动命令和依赖。若提示找不到命令，可在「启动配置」中填写工具的完整路径。", spec.service.kind));
                    }
                    self.fail(&format!(
                        "{}异常结束 · {code}",
                        match task {
                            Task::Build => "编译",
                            Task::Run => "服务",
                            Task::Install => "安装依赖",
                        }
                    ));
                    if task == Task::Run {
                        let rt = spec.rt();
                        if rt.notify {
                            crate::system::notify(&spec.service.name);
                        }
                        self.crashes.retain(|t| t.elapsed().as_secs() < 60);
                        self.crashes.push_back(Instant::now());
                        if rt.retries > 0 && self.crashes.len() >= 5 {
                            self.fail(
                                "一分钟内异常退出 5 次，已暂停自动重启，请检查日志后手动启动",
                            );
                        } else if self.build.is_some() || changed || !self.edits.is_empty() {
                            if rt.retries > 0 {
                                self.logs
                                    .add("system", "编辑、编译或源码变更期间已暂停异常重启");
                            }
                        } else if self.attempts < rt.retries.min(10) {
                            self.attempts += 1;
                            let delay = rt.delay.clamp(1, 300);
                            self.logs.add(
                                "system",
                                &format!(
                                    "异常退出，将在 {delay} 秒后进行第 {} 次重启",
                                    self.attempts
                                ),
                            );
                            self.state.phase = "retrying".into();
                            self.retry_input = spec.java().then(|| source_id(&spec, true));
                            self.retry = Some((Instant::now() + Duration::from_secs(delay), spec));
                        }
                    }
                } else if task == Task::Install {
                    self.logs.add("system", "依赖安装完成，可以点击「启动」");
                } else {
                    self.logs.add("system", "服务已退出")
                }
            }
            Ok(None) => {
                self.state.seconds = p.since.elapsed().as_secs();
                if let Some(m) = &p.monitor {
                    let mut phase = m.phase(self.state.seconds);
                    if let Some(check) = &p.probe {
                        let value = check.load(Ordering::Relaxed);
                        self.state.health = match value {
                            1 => "健康",
                            2 => "未通过",
                            _ => "检测中",
                        }
                        .into();
                        if phase != "failed" {
                            phase = if value == 1 {
                                "running"
                            } else if self.state.seconds >= 180 {
                                "unconfirmed"
                            } else {
                                "starting"
                            };
                        }
                    } else if let Some(port) = m.candidate() {
                        if p.automatic.as_ref().is_none_or(|probe| probe.port != port) {
                            p.automatic = Some(AutoProbe::start(&p.tree, port));
                        }
                        self.state.detected_port = Some(port);
                        let result = p.automatic.as_ref().unwrap().result();
                        self.state.health = match result {
                            ResultState::Connected => {
                                if self.state.phase != "running" {
                                    self.logs.add("system", &format!("启动成功 · 已确认本服务监听端口 {port}，本机 TCP 连接正常"));
                                }
                                phase = "running";
                                format!("TCP {port} 已连通")
                            }
                            ResultState::OtherProcess => format!("{port} 由其他进程监听"),
                            ResultState::Unavailable => format!("无法核实端口 {port} 归属"),
                            ResultState::Waiting => format!("TCP {port}"),
                        };
                        if phase != "running" && self.state.startup_ms > 0 {
                            phase = "unconfirmed";
                        }
                    } else {
                        p.automatic = None;
                        self.state.detected_port = None;
                        self.state.health.clear();
                    }
                    if phase == "running" {
                        self.fallback = None;
                    }
                    if phase == "running" && self.state.startup_ms == 0 {
                        self.last_startup = p.since.elapsed().as_millis() as u64;
                        self.state.startup_ms = self.last_startup;
                    }
                    if phase == "failed" && self.state.phase != "failed" {
                        self.failure = "启动或编译失败，请查看本次日志".into();
                    }
                    if phase != self.state.phase {
                        self.state.phase = phase.into();
                        if phase == "unconfirmed" {
                            self.logs.add(
                                "system",
                                "当前无法确认服务就绪，仍会继续检测。请查看服务日志及健康检查配置。",
                            );
                        }
                    }
                }
                if p.prev
                    .is_none_or(|(t, _)| t.elapsed() >= Duration::from_millis(950))
                {
                    let mut tree = crate::resources::tree(p.child.id());
                    if let Some(b) = &self.build {
                        tree.extend(crate::resources::tree(b.child.id()));
                    }
                    if !tree.is_empty() {
                        self.state.memory = Some(tree.iter().map(|p| p.memory).sum());
                        self.state.cpu = Some(tree.iter().map(|p| p.cpu).sum());
                        self.state.processes = tree;
                        p.prev = Some((Instant::now(), 0.));
                    } else if let Some((memory, cpu)) = Tree::metrics(&p.child) {
                        self.state.memory = Some(memory);
                        if let Some((time, prev)) = p.prev {
                            let ratio = (cpu - prev).max(0.) / time.elapsed().as_secs_f64();
                            self.state.cpu = Some((ratio * 1000.).round() / 10.);
                        }
                        p.prev = Some((Instant::now(), cpu))
                    }
                }
            }
            Err(e) => self.logs.add("err", &e.to_string()),
        }
    }
}
struct Waiting {
    spec: Spec,
    needs: Vec<String>,
    deadline: Instant,
    restart: bool,
    input: Option<String>,
}

fn schedule(ids: &[String], deps: &HashMap<String, Vec<String>>) -> Result<Vec<usize>, String> {
    let mut order = Vec::new();
    let mut done = std::collections::HashSet::new();
    while order.len() < ids.len() {
        let before = order.len();
        for (i, id) in ids.iter().enumerate() {
            if !done.contains(id)
                && deps
                    .get(id)
                    .is_none_or(|ds| ds.iter().all(|d| done.contains(d)))
            {
                done.insert(id.clone());
                order.push(i);
            }
        }
        if order.len() == before {
            return Err("组合包含循环依赖、重复成员或缺失的依赖".into());
        }
    }
    Ok(order)
}
#[derive(Default)]
pub struct Manager {
    waiting: HashMap<String, Waiting>,
    pub archive: Option<crate::archive::Archive>,
    slots: HashMap<String, Slot>,
    closing: bool,
    queue: VecDeque<(Spec, String, Option<String>, bool)>,
    pub parallel: usize,
    pub builds: usize,
    pub budget: u64,
}
impl Manager {
    /// Resolve credential scope from the launched JVM, never from the scrape request.
    pub fn metrics_service(&self, pid: u32) -> Option<(String, String)> {
        self.slots
            .values()
            .filter_map(|slot| slot.proc.as_ref())
            .find(|p| p.child.id() == pid && p.task == Task::Run && p.spec.java())
            .map(|p| (p.spec.root.clone(), p.spec.service.dir.clone()))
    }

    #[cfg(test)]
    pub fn begin_edit(&mut self, id: &str) -> Result<String, String> {
        self.register_edit(id, "MCP")
    }
    pub fn register_edit(&mut self, id: &str, agent: &str) -> Result<String, String> {
        if self.closing
            || self.waiting.contains_key(id)
            || self.queue.iter().any(|x| x.0.id() == id)
        {
            return Err("正在退出或等待依赖，暂时无法锁定".into());
        }
        let slot = self.slots.entry(id.to_owned()).or_default();
        if slot.fallback.is_some()
            || slot.build.is_some()
            || slot.proc.as_ref().is_some_and(|p| p.task == Task::Install)
        {
            return Err("正在编译或安装依赖，请稍后登记编辑".into());
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let task = format!("{:032x}", u128::from_le_bytes(bytes));
        if slot.retry.take().is_some() {
            slot.state.phase = "stopped".into();
            slot.logs.add("system", "已取消排队重启");
        }
        slot.edits.insert(
            task.clone(),
            (
                agent.chars().filter(|c| !c.is_control()).take(64).collect(),
                chrono::Utc::now().timestamp_millis(),
            ),
        );
        slot.logs
            .add("system", "MCP 已登记编辑任务，暂停启动和重启");
        Ok(task)
    }
    pub fn end_edit(&mut self, id: &str, task: Option<&str>) -> Result<usize, String> {
        let slot = self.slots.get_mut(id).ok_or("找不到编辑任务")?;
        if let Some(task) = task {
            if slot.edits.remove(task).is_none() {
                return Err("编辑任务不存在或已结束".into());
            }
        } else {
            slot.edits.clear()
        }
        if slot.edits.is_empty() {
            slot.logs.add(
                "system",
                "编辑锁已解除，未自动重启，请确认后手动或通过 MCP 重启",
            );
        }
        Ok(slot.edits.len())
    }
    fn check_edit(&self, id: &str) -> Result<(), String> {
        if let Some(slot) = self.slots.get(id) {
            if !slot.edits.is_empty() {
                return Err(format!(
                    "仍有 {} 个 MCP 编辑任务，请先结束编辑",
                    slot.edits.len()
                ));
            }
            if slot.build.is_some() {
                return Err("已有编译任务，请等待完成".into());
            }
        }
        Ok(())
    }
    fn capacity(&self, spec: &Spec, build: bool) -> bool {
        let free = crate::resources::free();
        let used: u64 = self.slots.values().filter_map(|s| s.state.memory).sum();
        let starts = self
            .slots
            .values()
            .filter(|s| s.build.is_some() || s.state.phase == "starting")
            .count();
        let builds = self
            .slots
            .values()
            .filter_map(|s| s.build.as_ref())
            .collect::<Vec<_>>();
        if build
            && (builds.len() >= self.builds.max(1)
                || builds.iter().any(|b| b.spec.root == spec.root))
        {
            return false;
        }
        let max = if self.parallel == 0 { 3 } else { self.parallel };
        let tight = (free > 0 && free < 2048)
            || (self.budget > 0 && used + spec.service.heap.unwrap_or(512) as u64 > self.budget);
        starts < if tight { 1 } else { max }
    }
    pub fn action(&mut self, spec: Spec, op: &str) -> Result<(), String> {
        if self.closing {
            return Err("正在退出".into());
        }
        let id = spec.id();
        if op == "stop" {
            self.queue.retain(|x| x.0.id() != id);
        } else if self.queue.iter().any(|x| x.0.id() == id) {
            return Err("该服务正在排队".into());
        }
        if op != "stop" {
            self.check_edit(&id)?;
        }
        if self.waiting.contains_key(&id) {
            if op == "stop" {
                self.waiting.remove(&id);
                self.slots[&id].logs.add("system", "已取消等待依赖");
            } else {
                return Err("正在等待组合依赖，请先取消等待".into());
            }
        }
        if !matches!(op, "stop" | "install") {
            let wanted = [spec.service.port, spec.service.extra]
                .into_iter()
                .flatten()
                .chain(spec.service.ports.values().copied())
                .filter(|port| *port != 0)
                .collect::<Vec<_>>();
            for (id, other) in &self.slots {
                if let Some(p) = &other.proc {
                    if *id == spec.id() || p.task == Task::Install {
                        continue;
                    }
                    for n in [p.spec.service.port, p.spec.service.extra]
                        .into_iter()
                        .flatten()
                        .chain(p.spec.service.ports.values().copied())
                    {
                        if wanted.contains(&n) {
                            return Err(format!("端口 {n} 与 {} 的配置冲突", p.spec.service.name));
                        }
                    }
                }
            }
        }
        let slot = self.slots.entry(spec.id()).or_default();
        if let Some(archive) = &self.archive {
            slot.logs.0.lock().unwrap().sink =
                Some(archive.sink(&spec.root, &spec.service.dir, &spec.service.name));
        }
        // Stopping a finished build must not first transition it into a live server.
        if op == "stop" {
            return slot.stop();
        }
        slot.update();
        if op == "start" && slot.proc.as_ref().is_some_and(|p| p.task == Task::Run) {
            return Ok(());
        }
        if slot.build.is_some() || slot.fallback.is_some() {
            return Err("正在编译或验证新版本，请稍后重试".into());
        }
        // Pin the same JDK for the build fingerprint, wrapper and subsequent launch.
        #[cfg(target_os = "macos")]
        let spec = spec.resolve_jdk().inspect_err(|err| {
            slot.fail(err);
            if op == "validate" {
                slot.state.validation = "failed".into();
            }
        })?;
        let web = spec.service.dir == "@web";
        let task = match op {
            "start" | "restart" if slot.proc.is_none() || op == "restart" => {
                if crate::runtime::should_build(&spec)
                    || (spec.java()
                        && spec.rt().smart != Some(false)
                        && !slot.state.build_error.is_empty())
                {
                    slot.logs
                        .add("system", "智能编译 · 缺少运行产物或源码、构建配置有更新");
                    Task::Build
                } else {
                    Task::Run
                }
            }
            "start" => Task::Run,
            "build" | "validate" if !web && spec.service.manual.is_none() => Task::Build,
            "install" if web => Task::Install,
            _ => return Err("该项目不支持此操作".into()),
        };
        if task != Task::Install && !self.capacity(&spec, task == Task::Build) {
            let input = spec.java().then(|| source_id(&spec, true));
            let slot = self.slots.get_mut(&id).unwrap();
            slot.logs.add("system", "已排队 · 等待编译或启动名额");
            self.queue
                .push_back((spec, op.into(), input, task == Task::Build));
            return Ok(());
        }
        let slot = self.slots.get_mut(&id).unwrap();
        if let Some(p) = &slot.proc {
            if p.task == Task::Install {
                return Err("正在安装依赖，请等安装完成后再启动".into());
            }
            if task == Task::Install {
                return Err("请先停止前端服务，再安装依赖".into());
            }
        }
        if slot.proc.is_some() {
            if op == "start" {
                return Ok(());
            }
            if task != Task::Build {
                slot.stop()?
            }
        }
        slot.retry = None;
        slot.attempts = 0;
        // Give a stopped process one tick to release its port without blocking the manager.
        if op == "restart" && task == Task::Run && occupied_port(&spec).is_some() {
            slot.logs
                .add("system", "等待原进程释放端口，1 秒后重新检测");
            slot.state.phase = "retrying".into();
            slot.retry_input = spec.java().then(|| source_id(&spec, true));
            slot.retry = Some((Instant::now() + Duration::from_secs(1), spec));
            return Ok(());
        }
        slot.validating = op == "validate";
        let result = slot.start(spec, task);
        if slot.validating {
            slot.state.validation = if result.is_ok() { "checking" } else { "failed" }.into()
        }
        if let Err(e) = &result {
            slot.fail(e);
            if task == Task::Build {
                slot.state.build_error = e.clone()
            }
        }
        result
    }
    pub fn group(
        &mut self,
        specs: Vec<Spec>,
        group: &crate::scan::Group,
        op: &str,
    ) -> Result<(), String> {
        if self.closing || specs.is_empty() || !matches!(op, "start" | "restart" | "stop") {
            return Err("组合不可用".into());
        }
        let ids: Vec<_> = specs.iter().map(Spec::id).collect();
        let mut deps = group.depends.clone();
        if op == "stop" {
            for list in deps.values_mut() {
                list.retain(|d| ids.contains(d));
            }
        }
        let order = schedule(&ids, &deps)?;
        if op != "stop" {
            let mut ports = HashMap::new();
            for (i, spec) in specs.iter().enumerate() {
                self.check_edit(&ids[i])
                    .map_err(|e| format!("{} · {e}", spec.service.name))?;
                if self
                    .slots
                    .get(&ids[i])
                    .is_some_and(|s| s.state.phase == "installing")
                {
                    return Err(format!("{} 正在安装依赖", spec.service.name));
                }
                if self.queue.iter().any(|x| x.0.id() == ids[i])
                    || self
                        .slots
                        .get(&ids[i])
                        .is_some_and(|s| s.fallback.is_some())
                {
                    return Err(format!("{} 已排队或正在验证新版", spec.service.name));
                }
                if self.waiting.contains_key(&ids[i]) {
                    return Err(format!("{} 已在等待依赖", spec.service.name));
                }
                let s = &spec.service;
                for port in [s.port, s.extra]
                    .into_iter()
                    .flatten()
                    .chain(s.ports.values().copied())
                {
                    if port == 0 {
                        continue;
                    }
                    if let Some(j) = ports.insert(port, i) {
                        if i != j {
                            return Err(format!(
                                "端口 {port} 冲突，{} 和 {}",
                                specs[j].service.name, s.name
                            ));
                        }
                    }
                }
            }
        }
        let mut errors = vec![];
        if op != "start" {
            for &i in order.iter().rev() {
                // Keep live JVMs until their own replacement build has passed.
                if op == "restart"
                    && specs[i].java()
                    && self.slots.get(&ids[i]).is_some_and(|s| s.proc.is_some())
                    && !self.waiting.contains_key(&ids[i])
                {
                    continue;
                }
                if let Err(e) = self.action(specs[i].clone(), "stop") {
                    errors.push(e)
                }
            }
            if !errors.is_empty() {
                return Err(errors.join("；"));
            }
            if op == "stop" {
                return Ok(());
            }
        }
        for i in order {
            let spec = specs[i].clone();
            let id = ids[i].clone();
            let slot = self.slots.entry(id.clone()).or_default();
            slot.update();
            if op == "start" && (slot.proc.is_some() || slot.retry.is_some()) {
                continue;
            }
            let needs = group.depends.get(&id).cloned().unwrap_or_default();
            if needs.is_empty() {
                if let Err(e) = self.action(spec.clone(), op) {
                    let slot = self.slots.get_mut(&id).unwrap();
                    if slot.state.phase != "failed" {
                        slot.fail(&e)
                    }
                    errors.push(format!("{} · {e}", spec.service.name));
                }
            } else {
                let seconds = group
                    .timeouts
                    .get(&id)
                    .copied()
                    .unwrap_or(180)
                    .clamp(1, 3600);
                if let Some(archive) = &self.archive {
                    slot.logs.0.lock().unwrap().sink =
                        Some(archive.sink(&spec.root, &spec.service.dir, &spec.service.name));
                }
                slot.logs.add(
                    "system",
                    &format!("等待 {} 个依赖就绪，超时 {seconds} 秒", needs.len()),
                );
                if slot.proc.is_none() {
                    slot.state = Status {
                        phase: "waiting".into(),
                        ..Default::default()
                    };
                }
                slot.state.build_error.clear();
                self.waiting.insert(
                    id,
                    Waiting {
                        spec,
                        needs,
                        deadline: Instant::now() + Duration::from_secs(seconds),
                        restart: op == "restart",
                        input: specs[i].java().then(|| source_id(&specs[i], true)),
                    },
                );
            }
        }
        self.advance();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("；"))
        }
    }
    fn advance(&mut self) {
        for id in self.waiting.keys().cloned().collect::<Vec<_>>() {
            let w = &self.waiting[&id];
            let mut ready = true;
            let mut error = None;
            for dep in &w.needs {
                if self.waiting.contains_key(dep)
                    || self.queue.iter().any(|x| x.0.id() == *dep)
                    || self.slots.get(dep).is_some_and(|s| s.build.is_some())
                {
                    ready = false;
                    continue;
                }
                if self
                    .slots
                    .get(dep)
                    .is_some_and(|s| !s.state.build_error.is_empty())
                {
                    error = Some(format!("依赖的新版本未就绪，取消本次启动 · {dep}"));
                    break;
                }
                match self.slots.get(dep).map(|s| s.state.phase.as_str()) {
                    Some("running") => (),
                    Some(
                        "starting" | "building" | "retrying" | "waiting" | "active" | "unconfirmed",
                    ) => ready = false,
                    _ => {
                        error = Some(format!("依赖已停止或失败，未启动此服务 · {dep}"));
                        break;
                    }
                }
            }
            if !ready && error.is_none() {
                if Instant::now() < w.deadline {
                    continue;
                }
                error = Some(
                    "等待依赖超时，未启动此服务。请检查上游日志和启动成功关键词。".to_string(),
                );
            }
            if error.is_none()
                && w.input
                    .as_ref()
                    .is_some_and(|input| source_id(&w.spec, true) != *input)
            {
                error = Some("等待依赖期间源码发生变化，请重新确认启动".into());
            }
            let task = self.waiting.remove(&id).unwrap();
            if let Some(e) = error {
                let slot = self.slots.get_mut(&id).unwrap();
                slot.fail(&e);
                if slot.proc.is_some() {
                    slot.state.build_error = e;
                }
            } else if let Err(e) =
                self.action(task.spec, if task.restart { "restart" } else { "start" })
            {
                let slot = self.slots.get_mut(&id).unwrap();
                if slot.state.phase != "failed" {
                    slot.fail(&e)
                }
            }
        }
    }
    pub fn tick(&mut self) {
        for slot in self.slots.values_mut() {
            slot.update()
        }
        for _ in 0..self.queue.len() {
            let Some((spec, op, input, build)) = self.queue.pop_front() else {
                break;
            };
            if !self.capacity(&spec, build) {
                self.queue.push_back((spec, op, input, build));
                continue;
            }
            let id = spec.id();
            let result = if input.is_some_and(|s| s != source_id(&spec, true)) {
                Err("排队期间源码发生变化，请重新确认".into())
            } else {
                self.action(spec, &op)
            };
            if let Err(e) = result {
                let s = self.slots.get_mut(&id).unwrap();
                s.fail(&e);
                s.state.build_error = e;
            }
        }
        let mut jobs = vec![];
        for slot in self.slots.values_mut() {
            if slot
                .retry
                .as_ref()
                .is_some_and(|(deadline, _)| Instant::now() >= *deadline)
            {
                let spec = slot.retry.take().unwrap().1;
                if slot
                    .retry_input
                    .take()
                    .is_some_and(|input| source_id(&spec, true) != input)
                {
                    slot.fail("等待重启时源码有变化，请手动确认重启");
                    continue;
                }
                if slot.fallback.is_some() {
                    if let Err(e) = slot.start(spec, Task::Run) {
                        slot.recover(e)
                    }
                    continue;
                }
                jobs.push((spec, slot.attempts));
            }
        }
        for (spec, count) in jobs {
            let id = spec.id();
            let result = self.action(spec, "start");
            if let Some(slot) = self.slots.get_mut(&id) {
                slot.attempts = count;
                if let Err(e) = result {
                    if slot.state.phase != "failed" {
                        slot.fail(&e)
                    }
                }
            }
        }
        self.advance();
    }
    pub fn recent_errors(&self, id: &str) -> Vec<String> {
        let Some(slot) = self.slots.get(id) else {
            return vec![];
        };
        let buffer = slot.logs.0.lock().unwrap();
        let mut rows: Vec<_> = buffer
            .lines
            .iter()
            .rev()
            .take_while(|x| x.seq > slot.log_start)
            .filter(|x| x.kind == "err" || x.text.contains("ERROR") || x.text.contains("Exception"))
            .take(4)
            .map(|x| x.text.clone())
            .collect();
        rows.reverse();
        rows
    }
    pub fn merged_logs(&self, ids: &[String], after: u64) -> Vec<(String, Line)> {
        // Take a high-water mark before reading individual buffers. New writes belong to the next poll.
        let until = LOG_SEQ.load(Ordering::SeqCst);
        let mut out = Vec::new();
        for id in ids {
            if let Some(slot) = self.slots.get(id) {
                let buf = slot.logs.0.lock().unwrap();
                out.extend(
                    buf.lines
                        .iter()
                        .rev()
                        .take_while(|l| l.seq > after)
                        .filter(|l| l.seq <= until)
                        .map(|l| (id.clone(), l.clone())),
                );
                if out.len() > 1200 {
                    out.sort_unstable_by_key(|(_, l)| std::cmp::Reverse(l.seq));
                    out.truncate(1200)
                }
            }
        }
        out.sort_unstable_by_key(|(_, l)| l.seq);
        out
    }
    pub fn snapshot(&self, id: String, after: u64) -> (HashMap<String, Status>, Vec<Line>) {
        let lines = self
            .slots
            .get(&id)
            .map(|s| {
                s.logs
                    .0
                    .lock()
                    .unwrap()
                    .lines
                    .iter()
                    .filter(|x| x.seq > after)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        (
            self.slots
                .iter()
                .map(|(k, s)| {
                    let mut st = s.state.clone();
                    st.startup_ms = s.last_startup;
                    st.available_mb = crate::resources::free();
                    st.changes = s
                        .proc
                        .as_ref()
                        .and_then(|p| p.watch.as_ref())
                        .map(Watch::changes)
                        .unwrap_or_default();
                    st.edits = s.edits.len();
                    st.tasks = s.edits.values().cloned().collect();
                    st.changed = s
                        .proc
                        .as_ref()
                        .and_then(|p| p.watch.as_ref())
                        .is_some_and(Watch::dirty);
                    st.rebuilding = s.build.is_some() && s.proc.is_some();
                    st.queued = self.queue.iter().any(|x| x.0.id() == *k);
                    if st.queued || self.waiting.contains_key(k) {
                        st.phase = "waiting".into();
                    }
                    st.last_failure = s.failure.clone();
                    st.hint = s.logs.0.lock().unwrap().hint.clone();
                    (k.clone(), st)
                })
                .collect(),
            lines,
        )
    }
    pub fn begin_upgrade(
        &mut self,
        handoff: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.closing
            || !self.waiting.is_empty()
            || !self.queue.is_empty()
            || self.slots.values().any(|s| {
                s.proc.is_some() || s.retry.is_some() || s.build.is_some() || !s.edits.is_empty()
            })
        {
            return Err("仍有服务、编辑、编译或等待任务，请先停止后再更新".into());
        }
        handoff()?;
        self.closing = true;
        Ok(())
    }
    pub fn shutdown(&mut self) {
        self.closing = true;
        self.waiting.clear();
        self.queue.clear();
        for s in self.slots.values_mut() {
            let _ = s.stop();
        }
        self.archive.take();
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.shutdown()
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use std::{env, fs};

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_gradle_and_launch_use_the_same_validated_jdk() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let jdk = root.join("test jdk");
        fs::create_dir_all(jdk.join("bin")).unwrap();
        symlink("/usr/bin/true", jdk.join("bin/java")).unwrap();
        symlink("/usr/bin/true", jdk.join("bin/javac")).unwrap();
        let wrapper = root.join("gradlew");
        fs::write(
            &wrapper,
            r#"#!/bin/sh
test "$1" = ":services:gateway:bootJar" &&
test "$JAVA_HOME" = "$PWD/test jdk" &&
test "$(command -v java)" = "$JAVA_HOME/bin/java"
"#,
        )
        .unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
        let spec: Spec = serde_json::from_value(serde_json::json!({
            "root":root, "jdk":"", "args":[],
            "service":{"dir":"services/gateway","name":"gateway","kind":"Gradle",
                "class":"Gateway","module":"Java","profile":"",
                "runtime":{"env":{"JAVA_HOME":jdk,"PATH":"/usr/bin:/bin"}}}
        }))
        .unwrap();
        let mut spec = spec.resolve_jdk().unwrap();
        let (mut build, _, _) = spec.command(Task::Build).unwrap();
        assert!(build.status().unwrap().success());
        let libs = root.join("services/gateway/build/libs");
        fs::create_dir_all(&libs).unwrap();
        fs::write(libs.join("gateway.jar"), "").unwrap();
        let (run, _, _) = spec.command(Task::Run).unwrap();
        assert_eq!(run.get_program(), jdk.join("bin/java"));

        spec.jdk = "/usr".into();
        let mut manager = Manager::default();
        let id = spec.id();
        assert!(manager.action(spec, "build").unwrap_err().contains("JDK"));
        assert!(manager.slots[&id].build.is_none());
    }

    #[test]
    fn dependency_order() {
        let ids = vec!["front".to_owned(), "api".to_owned(), "auth".to_owned()];
        let mut deps = HashMap::from([
            (
                "front".to_owned(),
                vec!["api".to_owned(), "auth".to_owned()],
            ),
            ("api".to_owned(), vec!["auth".to_owned()]),
        ]);
        assert_eq!(schedule(&ids, &deps).unwrap(), vec![2, 1, 0]);
        deps.insert("auth".to_owned(), vec!["front".to_owned()]);
        assert!(schedule(&ids, &deps).is_err());
        deps.insert("auth".to_owned(), vec!["missing".to_owned()]);
        assert!(schedule(&ids, &deps).is_err());
    }
    #[test]
    fn restart_group_waits_for_port_and_can_cancel() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let spec: Spec = serde_json::from_value(serde_json::json!({"root":"demo","jdk":"","args":[],
            "service":{"dir":"@web","name":"demo","kind":"npm","class":"dev","module":"Web","profile":"","port":port}})).unwrap();
        let group = crate::scan::Group {
            name: "web".into(),
            members: vec![spec.id()],
            depends: HashMap::new(),
            timeouts: HashMap::new(),
        };
        let mut manager = Manager::default();
        manager
            .group(vec![spec.clone()], &group, "restart")
            .unwrap();
        assert_eq!(manager.slots[&spec.id()].state.phase, "retrying");
        manager.action(spec.clone(), "stop").unwrap();
        assert!(manager.slots[&spec.id()].retry.is_none());
    }
    #[test]
    fn editing_blocks_launch_until_last_task_and_does_not_autostart() {
        let spec:Spec=serde_json::from_value(serde_json::json!({"root":"demo","jdk":"","args":[],"service":{"dir":"api","name":"api","kind":"Maven","class":"Api","module":"Java","profile":""}})).unwrap();
        let id = spec.id();
        let mut m = Manager::default();
        let a = m.begin_edit(&id).unwrap();
        let b = m.begin_edit(&id).unwrap();
        assert_ne!(a, b);
        assert_eq!(m.end_edit(&id, Some(&a)).unwrap(), 1);
        assert!(m.end_edit(&id, Some(&a)).is_err());
        for op in ["start", "restart", "build"] {
            assert!(m.action(spec.clone(), op).unwrap_err().contains("编辑任务"))
        }
        assert_eq!(m.end_edit(&id, None).unwrap(), 0);
        m.tick();
        assert!(m.end_edit(&id, Some(&b)).is_err());
        assert!(m.slots[&id].proc.is_none() && m.slots[&id].build.is_none());
    }
    #[test]
    fn merged_output_is_incremental() {
        let mut m = Manager::default();
        let ids = vec!["a|@web".to_owned(), "b|@web".to_owned()];
        for i in [1, 0, 1] {
            m.slots
                .entry(ids[i].clone())
                .or_default()
                .logs
                .add("out", "same");
        }
        let lines = m.merged_logs(&ids, 0);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].0, ids[1]);
        assert_eq!(lines[1].0, ids[0]);
        assert_eq!(m.merged_logs(&ids, lines[1].1.seq).len(), 1);
    }
    #[test]
    #[ignore = "requires the local Maven samples and H2 test driver"]
    fn maven_samples() {
        let project = crate::scan::scan(env::var("DP_MAVEN_SAMPLE").unwrap()).unwrap();
        assert!(Path::new(&env::var("DP_H2").unwrap()).is_file());
        assert_eq!(project.services.len(), 2);
        for service in project.services {
            let name = service.name.clone();
            assert!(matches!(name.as_str(), "sample-basic" | "sample-extension"));
            let args = vec![
                "-Dserver.address=127.0.0.1".into(),
                "-Dserver.port=0".into(),
                "-Dspring.sql.init.mode=never".into(),
                "-Dspring.datasource.driver-class-name=org.h2.Driver".into(),
                "-Dspring.datasource.url=jdbc:h2:mem:dp;MODE=MySQL".into(),
                "-Dspring.datasource.username=sa".into(),
                "-Dspring.datasource.password=".into(),
            ];
            let spec = Spec {
                root: project.root.clone(),
                service,
                jdk: project.jdk.clone(),
                args,
            };
            let mut manager = Manager::default();
            manager.action(spec.clone(), "build").unwrap();
            let start = Instant::now();
            loop {
                manager.tick();
                let (states, lines) = manager.snapshot(spec.id(), 0);
                let phase = &states[&spec.id()].phase;
                if phase == "running" {
                    break;
                }
                if matches!(phase.as_str(), "failed" | "stopped") || start.elapsed().as_secs() > 80
                {
                    for l in lines
                        .iter()
                        .filter(|l| {
                            l.text.contains("[ERROR]")
                                || l.text.contains("Caused by:")
                                || l.kind == "system"
                        })
                        .take(10)
                    {
                        println!("{}", l.text);
                    }
                    panic!("{name}: {phase}");
                }
                thread::sleep(Duration::from_millis(200));
            }
            manager.action(spec.clone(), "stop").unwrap();
            println!("{name} built, started with H2, stopped");
        }
    }

    #[test]
    #[ignore = "requires installed runtimes"]
    fn launch_examples() {
        let root = env::temp_dir().join(format!("dp language fixtures {}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let cases = [
            ("Go","main.go","package main\nimport (\"fmt\"; \"time\")\nfunc main() {fmt.Println(\"FIXTURE_READY\");time.Sleep(60*time.Second)}"),
            ("Python","app.py","import time\nprint('FIXTURE_READY')\ntime.sleep(60)"),
            ("Java","Demo.java","class Demo {public static void main(String[] args)throws Exception{System.out.println(\"FIXTURE_READY\");Thread.sleep(60000);}}"),
            ("Rust","src/main.rs","fn main() { println!(\"FIXTURE_READY\");std::thread::sleep(std::time::Duration::from_secs(60));}"),
            ("PHP","main.php","<?php echo \"FIXTURE_READY\\n\";sleep(60);")
        ];
        for (kind, file, code) in cases {
            if !env::var("DP_RUNTIMES")
                .unwrap_or_default()
                .split(',')
                .any(|s| s == kind)
            {
                continue;
            }
            let path = root.join(kind);
            fs::create_dir_all(path.join(file).parent().unwrap()).unwrap();
            fs::write(path.join(file), code).unwrap();
            if kind == "Rust" {
                fs::write(
                    path.join("Cargo.toml"),
                    "[package]\nname='fixture'\nversion='0.1.0'\nedition='2021'\n[workspace]",
                )
                .unwrap();
            }
            let project = crate::scan::scan(path.to_string_lossy().into_owned()).unwrap();
            let mut service = project
                .services
                .into_iter()
                .find(|s| s.kind == kind)
                .unwrap();
            service.manual.as_mut().unwrap().ready = "FIXTURE_READY".into();
            let spec = Spec {
                root: project.root,
                service,
                jdk: String::new(),
                args: vec![],
            };
            let mut m = Manager::default();
            m.action(spec.clone(), "start").unwrap();
            let start = Instant::now();
            loop {
                m.tick();
                let (states, logs) = m.snapshot(spec.id(), 0);
                let phase = &states[&spec.id()].phase;
                if phase == "running" {
                    break;
                }
                assert!(
                    !matches!(phase.as_str(), "failed" | "stopped")
                        && start.elapsed().as_secs() < 60,
                    "{kind} {:?}",
                    logs.iter().map(|l| &l.text).collect::<Vec<_>>()
                );
                thread::sleep(Duration::from_millis(100));
            }
            m.action(spec.clone(), "stop").unwrap();
            assert_eq!(m.snapshot(spec.id(), 0).0[&spec.id()].phase, "stopped");
            println!("{kind} ready and stopped");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
