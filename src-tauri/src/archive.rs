use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, SyncSender},
        Arc,
    },
    thread,
};
use tauri::{Emitter, State};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    enabled: bool,
    directory: PathBuf,
    projects: HashMap<String, PathBuf>,
    max_mb: u64,
    #[serde(default)]
    project_max_mb: HashMap<String, u64>,
    #[serde(default = "default_retention")]
    retention_days: u32,
}
fn default_retention() -> u32 {
    30
}
impl Settings {
    fn limit(&self, root: &str) -> u64 {
        self.project_max_mb
            .get(root)
            .copied()
            .unwrap_or(self.max_mb)
            .clamp(1, 10240)
            * 1024
            * 1024
    }
    fn load(base: &Path) -> io::Result<Self> {
        let path = base.join("log-settings.json");
        if path.is_file() {
            return Ok(serde_json::from_slice(&fs::read(path)?)?);
        }
        Ok(Self {
            enabled: true,
            directory: base.join("logs"),
            projects: HashMap::new(),
            max_mb: 5,
            project_max_mb: HashMap::new(),
            retention_days: default_retention(),
        })
    }
    fn save(&self, base: &Path) -> io::Result<()> {
        if self.retention_days > 36500 {
            return Err(io::Error::other("保留天数须为 0 至 36500 天"));
        }
        if !(1..=10240).contains(&self.max_mb)
            || self
                .project_max_mb
                .values()
                .any(|n| !(1..=10240).contains(n))
        {
            return Err(io::Error::other("单个文件大小须为 1 至 10240 MB"));
        }
        if self.enabled {
            for path in std::iter::once(&self.directory).chain(self.projects.values()) {
                if !path.is_absolute() {
                    return Err(io::Error::other("请输入完整的日志目录路径"));
                }
                fs::create_dir_all(path)?;
                let probe = path.join(format!(
                    ".devpilot-write-{}-{}",
                    std::process::id(),
                    chrono::Utc::now().timestamp_micros()
                ));
                drop(File::create_new(&probe)?);
                fs::remove_file(probe)?;
            }
        }
        fs::create_dir_all(base)?;
        let temp = base.join("log-settings.new");
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, base.join("log-settings.json"))
    }
}

// Only inspect DevPilot's fixed-depth layout, including v0.6 archives. Never recurse
// into links or junctions, and only unlink numbered files with a log header.
fn regular(entry: &fs::DirEntry, dir: bool) -> bool {
    let Ok(meta) = entry.metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    if dir {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}
fn archive_dirs(path: &Path) -> io::Result<impl Iterator<Item = PathBuf>> {
    Ok(fs::read_dir(path)?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            name.to_str()
                .and_then(|s| s.rsplit_once('-'))
                .is_some_and(|(_, suffix)| {
                    suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
                })
                && regular(e, true)
        })
        .map(|e| e.path()))
}
fn expired_volume(e: &fs::DirEntry) -> bool {
    use std::io::Read;
    let name = e.file_name();
    let Some(number) = name
        .to_str()
        .and_then(|n| n.strip_suffix(".log"))
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return false;
    };
    if number == 0 || name != format!("{number:03}.log").as_str() || !regular(e, false) {
        return false;
    }
    let mut buf = [0u8; 32];
    let Ok(n) = File::open(e.path()).and_then(|mut f| f.read(&mut buf)) else {
        return false;
    };
    static HEADER: std::sync::LazyLock<regex::bytes::Regex> = std::sync::LazyLock::new(|| {
        regex::bytes::Regex::new(
            r"^\d{2}:\d{2}:\d{2}\.\d{3} \[(OUT|ERR|INFO|WARN|SYSTEM|PROGRESS)\] ",
        )
        .unwrap()
    });
    HEADER.is_match(&buf[..n])
}
fn cleanup(config: &Settings, today: chrono::NaiveDate) -> io::Result<()> {
    if !config.enabled || config.retention_days == 0 {
        return Ok(());
    }
    let roots: std::collections::HashSet<_> = std::iter::once(&config.directory)
        .chain(config.projects.values())
        .collect();
    let mut failure = None;
    for root in roots {
        if !root.is_absolute() || !root.is_dir() || root.is_symlink() {
            continue;
        }
        let clean_root = || -> io::Result<()> {
            for project in archive_dirs(root)? {
                for module in archive_dirs(&project)? {
                    for entry in fs::read_dir(module)?.flatten() {
                        if !regular(&entry, true) {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().into_owned();
                        let Ok(day) = chrono::NaiveDate::parse_from_str(&name, "%Y-%m-%d") else {
                            continue;
                        };
                        if day.to_string() != name
                            || (today - day).num_days() < i64::from(config.retention_days)
                        {
                            continue;
                        }
                        let mut removed = false;
                        for file in fs::read_dir(entry.path())?.flatten().filter(expired_volume) {
                            fs::remove_file(file.path())?;
                            removed = true;
                        }
                        if removed {
                            let _ = fs::remove_dir(entry.path());
                        }
                    }
                }
            }
            Ok(())
        };
        if let Err(e) = clean_root() {
            failure = Some(e);
        }
    }
    failure.map_or(Ok(()), Err)
}

// Append only to our numbered files. The suffix separates same-named checkouts and modules.
fn segment(label: &str, key: &str) -> String {
    let clean: String = label
        .chars()
        .take(52)
        .map(|c| {
            if c.is_alphanumeric() || "-_. ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let id = key
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    format!("{}-{id:08x}", clean.trim_matches([' ', '.']))
}
struct Target {
    root: String,
    subdir: PathBuf,
}
impl Target {
    fn new(root: &str, dir: &str, name: &str) -> Self {
        let project = Path::new(root)
            .file_name()
            .and_then(|p| p.to_str())
            .unwrap_or("project");
        Self {
            root: root.into(),
            subdir: PathBuf::from(segment(project, root)).join(segment(name, dir)),
        }
    }
}
struct Volume {
    day: String,
    index: u64,
    file: File,
    bytes: u64,
}
impl Volume {
    fn open(folder: &Path, day: &str, index: Option<u64>) -> io::Result<Self> {
        let folder = folder.join(day);
        fs::create_dir_all(&folder)?;
        let index = match index {
            Some(n) => n,
            None => fs::read_dir(&folder)?
                .flatten()
                .filter_map(|e| {
                    e.file_name()
                        .to_str()?
                        .strip_suffix(".log")?
                        .parse::<u64>()
                        .ok()
                })
                .max()
                .unwrap_or(1),
        };
        let path = folder.join(format!("{index:03}.log"));
        if path.is_symlink() {
            return Err(io::Error::other("不能向符号链接追加日志"));
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let bytes = file.metadata()?.len();
        Ok(Self {
            day: day.into(),
            index,
            file,
            bytes,
        })
    }
    fn append(&mut self, folder: &Path, day: &str, text: &str, limit: u64) -> io::Result<()> {
        if self.day != day {
            *self = Self::open(folder, day, None)?;
        }
        if self.bytes > 0 && self.bytes + text.len() as u64 > limit {
            *self = Self::open(
                folder,
                day,
                Some(
                    self.index
                        .checked_add(1)
                        .ok_or_else(|| io::Error::other("日志分卷编号超出范围"))?,
                ),
            )?;
        }
        self.file.write_all(text.as_bytes())?;
        self.bytes += text.len() as u64;
        Ok(())
    }
}
enum Message {
    Record(Arc<Target>, String, String),
    Configure(Settings),
    Stop,
}
#[derive(Clone)]
pub struct Sink {
    tx: SyncSender<Message>,
    target: Arc<Target>,
}
impl Sink {
    pub fn write(&self, day: String, text: String) {
        let _ = self
            .tx
            .send(Message::Record(self.target.clone(), day, text));
    }
}
pub struct Archive {
    base: PathBuf,
    settings: Settings,
    tx: SyncSender<Message>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Archive {
    pub fn start(base: PathBuf, app: tauri::AppHandle) -> Self {
        let settings = Settings::load(&base).unwrap_or_else(|_| Settings {
            enabled: false,
            directory: base.join("logs"),
            projects: HashMap::new(),
            max_mb: 5,
            project_max_mb: HashMap::new(),
            retention_days: default_retention(),
        });
        let mut config = settings.clone();
        let (tx, rx) = mpsc::sync_channel(1024);
        let worker = thread::spawn(move || {
            let mut files: HashMap<PathBuf, Volume> = HashMap::new();
            let mut errors = std::collections::HashSet::new();
            let mut last_day = None;
            loop {
                let today = chrono::Local::now().date_naive();
                if last_day != Some(today) {
                    files.clear();
                    if let Err(e) = cleanup(&config, today) {
                        let _ = app.emit("archive-error", format!("过期日志清理失败 · {e}"));
                    }
                    last_day = Some(today);
                }
                let event = match rx.recv_timeout(std::time::Duration::from_secs(60)) {
                    Ok(event) => event,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                match event {
                    Message::Stop => break,
                    Message::Configure(new) => {
                        config = new;
                        last_day = None;
                        files.clear();
                        errors.clear();
                    }
                    Message::Record(target, day, text) => {
                        if !config.enabled {
                            continue;
                        }
                        let folder = config
                            .projects
                            .get(&target.root)
                            .unwrap_or(&config.directory)
                            .join(&target.subdir);
                        let result = (|| -> io::Result<()> {
                            let volume = match files.entry(folder.clone()) {
                                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                                std::collections::hash_map::Entry::Vacant(e) => {
                                    e.insert(Volume::open(&folder, &day, None)?)
                                }
                            };
                            volume.append(&folder, &day, &text, config.limit(&target.root))
                        })();
                        if let Err(e) = result {
                            files.remove(&folder);
                            if errors.insert(folder.clone()) {
                                let _ = app.emit(
                                    "archive-error",
                                    format!("日志保存失败 · {} · {e}", folder.display()),
                                );
                            }
                        } else {
                            errors.remove(&folder);
                        }
                    }
                }
            }
        });
        Self {
            base,
            settings,
            tx,
            worker: Some(worker),
        }
    }
    pub fn sink(&self, root: &str, dir: &str, name: &str) -> Sink {
        Sink {
            tx: self.tx.clone(),
            target: Arc::new(Target::new(root, dir, name)),
        }
    }
}
impl Drop for Archive {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
#[tauri::command]
pub async fn log_settings(
    state: State<'_, crate::Shared>,
    settings: Option<Settings>,
) -> Result<Settings, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut manager = state.lock().unwrap();
        let a = manager.archive.as_mut().ok_or("日志服务尚未初始化")?;
        if let Some(new) = settings {
            new.save(&a.base)
                .map_err(|e| format!("无法保存日志设置 · {e}"))?;
            a.tx.send(Message::Configure(new.clone()))
                .map_err(|_| "日志线程已停止")?;
            a.settings = new;
        }
        Ok(a.settings.clone())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_keeps_long_matches_and_identity_after_rename() {
        let base = std::env::temp_dir().join(format!(
            "dp-history-{}",
            chrono::Utc::now().timestamp_micros()
        ));
        let cfg = Settings::load(&base).unwrap();
        let date = "2026-12-19";
        let folder = cfg
            .directory
            .join(Target::new("project", "demo", "before").subdir)
            .join(date);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("001.log"),
            format!(
                "12:00:00.000 [OUT] first\n12:00:00.001 [OUT] {}tail\n12:00:00.002 [ERR] 2026/12/19 12:00:00 Server starting\n12:00:00.003 [ERR] 2026/12/19 12:00:00 Server failed\n12:00:00.004 [INFO] ok\n",
                "测".repeat(9000)
            ),
        )
        .unwrap();
        let ids = vec![("project".into(), "demo".into(), "after".into())];
        let all = read_history(&cfg, ids.clone(), date, "", 0).unwrap();
        let filtered = read_history(&cfg, ids, date, "tail", 0).unwrap();
        assert_eq!(all[2].1.kind, "info");
        assert_eq!(all[3].1.kind, "err");
        assert_eq!(all[4].1.kind, "info");
        assert_eq!(filtered.len(), 1);
        assert!(filtered[0].1.text.ends_with("tail"));
        assert_eq!(filtered[0].1.archive_key, all[1].1.archive_key);
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn retention_and_overrides() {
        let base = std::env::temp_dir().join(format!("dp-retention-{}", std::process::id()));
        let mut config: Settings = serde_json::from_value(
            serde_json::json!({"directory":base,"enabled":true,"projects":{},"maxMb":5}),
        )
        .unwrap();
        assert_eq!(config.retention_days, 30);
        config.projects.insert("other".into(), base.join("logs"));
        config.project_max_mb.insert("other".into(), 2);
        assert_eq!(config.limit("other"), 2 * 1024 * 1024);
        assert_eq!(config.limit("normal"), 5 * 1024 * 1024);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        for path in [&base, &base.join("logs")] {
            let folder = path.join(Target::new("project", "demo", "app").subdir);
            for day in ["2026-12-01", "2026-12-02"] {
                let dir = folder.join(day);
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("001.log"), "12:30:01.123 [OUT] ready").unwrap();
                fs::write(dir.join("002.log"), "foreign content").unwrap();
                fs::write(dir.join("notes.txt"), "notes").unwrap();
            }
        }
        config.retention_days = 0;
        cleanup(&config, today).unwrap();
        config.retention_days = 30;
        for path in [&base, &base.join("logs")] {
            assert!(path
                .join(Target::new("project", "demo", "app").subdir)
                .join("2026-12-01/001.log")
                .exists());
        }
        cleanup(&config, today).unwrap();
        for path in [&base, &base.join("logs")] {
            let folder = path.join(Target::new("project", "demo", "app").subdir);
            assert!(!folder.join("2026-12-01/001.log").exists());
            for file in [
                "2026-12-02/001.log",
                "2026-12-01/002.log",
                "2026-12-01/notes.txt",
            ] {
                assert!(folder.join(file).exists());
            }
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn daily_rotation_reopen_and_unicode() {
        let base = std::env::temp_dir().join(format!("dp-volume-{}", std::process::id()));
        let day = "2026-12-19";
        let mut file = Volume::open(&base, day, None).unwrap();
        file.append(&base, day, "测试", 6).unwrap();
        drop(file);
        let mut file = Volume::open(&base, day, None).unwrap();
        file.append(&base, day, "new", 6).unwrap();
        file.append(&base, "2026-12-20", "next", 6).unwrap();
        drop(file);
        assert_eq!(
            fs::read_to_string(base.join(day).join("001.log")).unwrap(),
            "测试"
        );
        assert_eq!(
            fs::read_to_string(base.join(day).join("002.log")).unwrap(),
            "new"
        );
        assert_eq!(
            fs::read_to_string(base.join("2026-12-20/001.log")).unwrap(),
            "next"
        );
        let mut cfg = Settings::load(&base).unwrap();
        assert_eq!(cfg.max_mb, 5);
        cfg.projects.insert("demo".into(), base.join("override"));
        cfg.save(&base).unwrap();
        cfg.max_mb = 1;
        cfg.save(&base).unwrap();
        let cfg = Settings::load(&base).unwrap();
        assert_eq!(cfg.projects["demo"], base.join("override"));
        assert_eq!(cfg.max_mb, 1);
        fs::remove_dir_all(base).unwrap();
    }
}

#[tauri::command]
pub async fn history(
    state: State<'_, crate::Shared>,
    ids: Vec<(String, String, String)>,
    day: String,
    keyword: String,
    context: usize,
) -> Result<Vec<(String, crate::manager::Line)>, String> {
    let cfg = state
        .lock()
        .unwrap()
        .archive
        .as_ref()
        .ok_or("日志不可用")?
        .settings
        .clone();
    tauri::async_runtime::spawn_blocking(move || read_history(&cfg, ids, &day, &keyword, context))
        .await
        .map_err(|e| e.to_string())?
}

fn read_history(
    cfg: &Settings,
    ids: Vec<(String, String, String)>,
    day: &str,
    keyword: &str,
    context: usize,
) -> Result<Vec<(String, crate::manager::Line)>, String> {
    use std::io::{BufRead, BufReader};
    let date = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map_err(|_| "请选择日期")?
        .format("%Y-%m-%d")
        .to_string();
    // Keep complete records within a bounded response, including very long matching lines.
    let mut results = std::collections::BTreeMap::new();
    let mut bytes = 0;
    let mut push = |item: (String, crate::manager::Line)| {
        bytes += item.1.text.len();
        results.insert((item.1.time.clone(), item.1.seq), item);
        while results.len() > 1200 || (bytes > 12 * 1024 * 1024 && results.len() > 1) {
            bytes -= results.pop_first().unwrap().1 .1.text.len();
        }
    };
    let mut seq = 0;
    let ctx = context.min(10);
    let q = keyword.to_lowercase();
    for (root, dir, name) in ids {
        let id = format!("{root}|{dir}");
        let target = Target::new(&root, &dir, &name);
        let base = cfg.projects.get(&root).unwrap_or(&cfg.directory);
        let project = base.join(target.subdir.parent().unwrap());
        if !project.is_dir() || project.is_symlink() {
            continue;
        }
        // The module label is editable. Its directory suffix is derived from the stable service ID.
        let suffix = segment("", &dir);
        let modules = archive_dirs(&project).map_err(|e| e.to_string())?;
        let mut folders = modules
            .filter(|p| p.file_name().unwrap().to_string_lossy().ends_with(&suffix))
            .collect::<Vec<_>>();
        folders.sort();
        for folder in folders {
            let path = folder.join(&date);
            if path.is_symlink() || !path.is_dir() {
                continue;
            }
            let mut files = fs::read_dir(path)
                .map_err(|e| e.to_string())?
                .flatten()
                .filter(expired_volume)
                .collect::<Vec<_>>();
            files.sort_by_key(|e| {
                e.path()
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .parse::<usize>()
                    .unwrap_or(0)
            });
            let mut recent = std::collections::VecDeque::new();
            let mut after = 0;
            for f in files {
                let volume = format!(
                    "{}/{}/{}",
                    folder.file_name().unwrap().to_string_lossy(),
                    date,
                    f.file_name().to_string_lossy()
                );
                for (index, line) in
                    BufReader::new(fs::File::open(f.path()).map_err(|e| e.to_string())?)
                        .lines()
                        .enumerate()
                {
                    let row = line.map_err(|e| e.to_string())?;
                    let Some((time, data)) = row.split_once(" [") else {
                        continue;
                    };
                    let Some((kind, text)) = data.split_once("] ") else {
                        continue;
                    };
                    seq += 1;
                    let item = (
                        id.clone(),
                        crate::manager::Line {
                            archive_key: Some(format!("{volume}:{index}")),
                            seq,
                            time: time.into(),
                            kind: if kind == "ERR" {
                                crate::terminal::stderr_level(text).into()
                            } else {
                                kind.to_lowercase()
                            },
                            text: text.into(),
                        },
                    );
                    if q.is_empty() || row.to_lowercase().contains(&q) {
                        for prev in recent.drain(..) {
                            push(prev);
                        }
                        push(item);
                        after = ctx;
                    } else if after > 0 {
                        push(item);
                        after -= 1
                    } else if ctx > 0 {
                        recent.push_back(item);
                        if recent.len() > ctx {
                            recent.pop_front();
                        }
                    }
                }
            }
        }
    }
    let mut rows: Vec<_> = results.into_values().collect();
    for (i, (_, line)) in rows.iter_mut().enumerate() {
        line.seq = i as u64 + 1;
    }
    Ok(rows)
}
