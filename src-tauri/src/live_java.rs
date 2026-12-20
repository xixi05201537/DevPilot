//! A running JVM must not read partial output from a later build.
use crate::{manager::Spec, runtime::source_id};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

pub struct Image(tempfile::TempDir);
impl Image {
    pub fn new() -> Result<Self, String> {
        tempfile::Builder::new()
            .prefix("devpilot-java-")
            .tempdir()
            .map(Self)
            .map_err(|e| format!("无法创建 Java 运行目录 · {e}"))
    }
    pub fn copy(&self, path: &Path, index: usize) -> Result<PathBuf, String> {
        let target = self
            .0
            .path()
            .join(index.to_string())
            .join(path.file_name().ok_or("运行产物路径无效")?);
        copy_tree(path, &target)
            .map_err(|e| format!("无法隔离运行产物 {} · {e}", path.display()))?;
        Ok(target)
    }
    pub fn classpath(&self, cp: OsString, root: &Path) -> Result<OsString, String> {
        let mut paths = Vec::new();
        for (i, path) in env::split_paths(&cp).enumerate() {
            // Project outputs are mutable. External dependencies in .m2 are shared.
            paths.push(if i == 0 || path.starts_with(root) {
                self.copy(&path, i)?
            } else {
                path
            });
        }
        env::join_paths(paths).map_err(|e| e.to_string())
    }
}
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let ty = from.symlink_metadata()?.file_type();
    if ty.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if ty.is_file() {
        fs::create_dir_all(to.parent().unwrap())?;
        fs::copy(from, to)?;
    } else {
        return Err(io::Error::other("不支持链接或特殊文件"));
    }
    Ok(())
}

use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    sync::{mpsc, LazyLock, Mutex, Weak},
};
struct Subscription {
    dirty: AtomicBool,
    changed: Mutex<Vec<String>>,
    spec: Spec,
    baseline: String,
}
type Pool = Mutex<Vec<Weak<Subscription>>>;
static ROOTS: LazyLock<Mutex<HashMap<String, Weak<Pool>>>> = LazyLock::new(Default::default);
pub struct Watch {
    state: Arc<Subscription>,
    _root: Arc<Pool>,
}
fn monitor(root: PathBuf, pool: Weak<Pool>) {
    let (tx, rx) = mpsc::sync_channel(512);
    let overflow = Arc::new(AtomicBool::new(false));
    let flag = overflow.clone();
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.as_ref().is_ok_and(|e| e.kind.is_access()) {
            return;
        }
        if tx.try_send(event).is_err() {
            flag.store(true, Ordering::Relaxed)
        }
    })
    .and_then(|mut w| {
        w.watch(&root, RecursiveMode::Recursive)?;
        Ok(w)
    });
    let mut elapsed = std::time::Instant::now();
    let mut first = true;
    while pool.strong_count() > 0 {
        std::thread::sleep(Duration::from_millis(450));
        let mut paths = Vec::new();
        let mut full = first
            || overflow.swap(false, Ordering::Relaxed)
            || elapsed.elapsed().as_secs() >= if watcher.is_ok() { 60 } else { 4 };
        first = false;
        for event in rx.try_iter() {
            match event {
                Ok(e) if !e.need_rescan() => {
                    for p in e.paths {
                        if let Ok(rel) = p.strip_prefix(&root) {
                            if !rel.components().any(|c| {
                                matches!(
                                    c.as_os_str().to_str(),
                                    Some(
                                        "build"
                                            | "target"
                                            | ".gradle"
                                            | "node_modules"
                                            | "logs"
                                            | ".idea"
                                            | "dist"
                                    )
                                )
                            }) && (!rel.starts_with(".git") || rel == Path::new(".git/HEAD"))
                            {
                                paths.push(p)
                            }
                        }
                    }
                }
                _ => full = true,
            }
        }
        if !full && paths.is_empty() {
            continue;
        }
        if full {
            elapsed = std::time::Instant::now()
        }
        let Some(pool) = pool.upgrade() else { break };
        let active = {
            let mut subs = pool.lock().unwrap();
            subs.retain(|x| x.strong_count() > 0);
            subs.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()
        };
        for sub in active {
            let s = &sub.spec.service;
            let relevant =
                crate::runtime::related(&root, &root.join(s.module_dir.as_ref().unwrap_or(&s.dir)));
            let hits = paths
                .iter()
                .filter(|p| {
                    p.parent() == Some(root.as_path())
                        || p.starts_with(root.join(".git"))
                        || relevant
                            .iter()
                            .any(|d| p.starts_with(d.join("src/main")) || p.parent() == Some(d))
                })
                .collect::<Vec<_>>();
            if !full && hits.is_empty() {
                continue;
            }
            let dirty = source_id(&sub.spec, true) != sub.baseline;
            sub.dirty.store(dirty, Ordering::Relaxed);
            let mut changed = sub.changed.lock().unwrap();
            if !dirty {
                changed.clear()
            } else {
                for p in hits {
                    let name = p.strip_prefix(&root).unwrap_or(p).display().to_string();
                    if changed.len() < 40 && !changed.contains(&name) {
                        changed.push(name)
                    }
                }
            }
        }
    }
}
impl Watch {
    pub fn new(spec: &Spec, baseline: String) -> Self {
        let state = Arc::new(Subscription {
            dirty: AtomicBool::new(false),
            changed: Mutex::default(),
            spec: spec.clone(),
            baseline,
        });
        let mut roots = ROOTS.lock().unwrap();
        roots.retain(|_, v| v.strong_count() > 0);
        let pool = roots
            .get(&spec.root)
            .and_then(Weak::upgrade)
            .unwrap_or_else(|| {
                let p = Arc::new(Pool::default());
                let weak = Arc::downgrade(&p);
                roots.insert(spec.root.clone(), weak.clone());
                let root = PathBuf::from(&spec.root);
                std::thread::spawn(move || monitor(root, weak));
                p
            });
        pool.lock().unwrap().push(Arc::downgrade(&state));
        Self { state, _root: pool }
    }
    pub fn dirty(&self) -> bool {
        self.state.dirty.load(Ordering::Relaxed)
    }
    pub fn changes(&self) -> Vec<String> {
        self.state.changed.lock().unwrap().clone()
    }
    pub fn changed_now(&self, spec: &Spec) -> bool {
        source_id(spec, true) != self.state.baseline
    }
}
