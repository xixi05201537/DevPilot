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

pub struct Watch {
    baseline: String,
    dirty: Arc<AtomicBool>,
}
impl Watch {
    pub fn new(spec: &Spec, baseline: String) -> Self {
        let dirty = Arc::new(AtomicBool::new(false));
        let flag = Arc::downgrade(&dirty);
        let spec = spec.clone();
        let snapshot = baseline.clone();
        std::thread::spawn(move || {
            while flag.strong_count() != 0 {
                std::thread::sleep(Duration::from_secs(4));
                let Some(current) = flag.upgrade() else { break };
                current.store(source_id(&spec, true) != snapshot, Ordering::Relaxed);
            }
        });
        Self { baseline, dirty }
    }
    pub fn dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }
    pub fn changed_now(&self, spec: &Spec) -> bool {
        source_id(spec, true) != self.baseline
    }
}
