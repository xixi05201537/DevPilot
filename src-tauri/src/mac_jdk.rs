//! Finder launches do not usually inherit SDKMAN's shell environment.
use std::{
    collections::HashSet,
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    paths.reverse();
    paths
}

fn installed(sdk: Option<&Path>, brew: &[&Path], system: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths = vec![];
    if let Some(dir) = sdk {
        paths.push(dir.join("current"));
        paths.extend(children(dir));
    }
    for opt in brew {
        let mut formulas = vec![opt.join("openjdk")];
        formulas.extend(children(opt).into_iter().filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("openjdk@"))
        }));
        for formula in formulas {
            paths.push(formula.join("libexec/openjdk.jdk/Contents/Home"));
            paths.push(formula);
        }
    }
    for dir in system {
        paths.extend(children(dir).into_iter().map(|p| p.join("Contents/Home")));
    }
    paths
}

// /usr/bin/java and javac are macOS launchers even on machines without Java.
// Check file identity to reject aliases and symlinks to the launchers as well.
fn executable(path: &Path) -> Option<(u64, u64)> {
    let m = path.metadata().ok()?;
    (m.is_file() && m.mode() & 0o111 != 0).then_some((m.dev(), m.ino()))
}

fn valid_homes(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let stub = executable(Path::new("/usr/bin/java"));
    let compiler_stub = executable(Path::new("/usr/bin/javac"));
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|home| {
            if !home.is_absolute() {
                return false;
            }
            let Some(java) = executable(&home.join("bin/java")) else {
                return false;
            };
            let javac = executable(&home.join("bin/javac"));
            Some(java) != stub && javac.is_some() && javac != compiler_stub && seen.insert(java)
        })
        .collect()
}

// Listing tools and inspecting projects must never execute project-supplied binaries.
pub fn candidates(configured: &str, java_home: Option<&str>) -> Vec<PathBuf> {
    if !configured.trim().is_empty() {
        return valid_homes(vec![PathBuf::from(configured.trim())]);
    }
    let mut paths: Vec<_> = java_home.map(PathBuf::from).into_iter().collect();
    paths.extend(env::var_os("JAVA_HOME").map(PathBuf::from));
    let home = env::home_dir();
    let sdk = env::var_os("SDKMAN_DIR")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|p| p.join(".sdkman")))
        .map(|p| p.join("candidates/java"));
    let mut brew = [Path::new("/opt/homebrew/opt"), Path::new("/usr/local/opt")];
    if cfg!(target_arch = "x86_64") {
        brew.reverse();
    }
    let mut system = vec![PathBuf::from("/Library/Java/JavaVirtualMachines")];
    if let Some(home) = &home {
        system.push(home.join("Library/Java/JavaVirtualMachines"));
    }
    paths.extend(installed(sdk.as_deref(), &brew, &system));
    if let Some(home) = home {
        paths.extend(children(&home.join(".jdks")));
    }
    // Retain support for other JDKs on PATH, never the system placeholder.
    paths.extend(
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|dir| dir.ends_with("bin"))
            .filter_map(|dir| dir.parent().map(Path::to_owned)),
    );
    valid_homes(paths)
}

fn runs(home: &Path) -> bool {
    let Ok(mut child) = Command::new(home.join("bin/java"))
        .arg("-version")
        .env("JAVA_HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(3) => {
                thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn first_runnable(homes: Vec<PathBuf>) -> Option<PathBuf> {
    homes
        .into_iter()
        .filter_map(|p| p.canonicalize().ok())
        .find(|home| runs(home))
}

pub fn select(configured: &str, java_home: Option<&str>) -> Result<String, String> {
    first_runnable(candidates(configured, java_home))
        .map(|home| home.to_string_lossy().into_owned())
        .ok_or_else(|| if configured.trim().is_empty() {
            "未找到可用 JDK。请在「运行环境」选择含 bin/java 和 bin/javac 的 JDK 目录。".into()
        } else {
            format!("JDK 目录无效或 java -version 执行失败 · {configured}。请在「运行环境」更正或留空自动查找。")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn fake_jdk(home: &Path, success: bool) {
        let bin = home.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let script = if success {
            r#"[ "$1" = "-version" ]"#
        } else {
            "exit 1"
        };
        fs::write(bin.join("java"), format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(bin.join("java"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("java", bin.join("javac")).unwrap();
    }

    #[test]
    fn sdkman_current_then_brew_then_system_without_aliases() {
        let temp = tempfile::tempdir().unwrap();
        let sdk = temp.path().join("sdkman/candidates/java");
        let brew = temp.path().join("opt");
        let system = temp.path().join("JavaVirtualMachines");
        let versioned = brew.join("openjdk@17/libexec/openjdk.jdk/Contents/Home");
        let bundle = system.join("test.jdk/Contents/Home");
        for home in [
            sdk.join("11"),
            sdk.join("21"),
            versioned.clone(),
            bundle.clone(),
        ] {
            fake_jdk(&home, true);
        }
        symlink("11", sdk.join("current")).unwrap();
        let paths = installed(Some(&sdk), &[&brew], &[system]);
        assert_eq!(
            valid_homes(paths),
            [sdk.join("current"), sdk.join("21"), versioned, bundle]
        );
    }

    #[test]
    fn automatic_selection_skips_a_java_that_fails_to_start() {
        let temp = tempfile::tempdir().unwrap();
        let broken = temp.path().join("broken");
        let working = temp.path().join("working");
        fake_jdk(&broken, false);
        fake_jdk(&working, true);
        assert_eq!(
            first_runnable(valid_homes(vec![broken, working.clone()])),
            Some(working.canonicalize().unwrap())
        );
    }

    #[test]
    fn explicit_jdk_is_pinned_and_failed_probe_does_not_override_it() {
        let temp = tempfile::tempdir().unwrap();
        let pinned = temp.path().join("pinned");
        let other = temp.path().join("other");
        fake_jdk(&pinned, true);
        fake_jdk(&other, true);
        let configured = pinned.to_str().unwrap();
        assert_eq!(
            PathBuf::from(select(configured, other.to_str()).unwrap()),
            pinned.canonicalize().unwrap()
        );
        assert_eq!(
            PathBuf::from(select("", other.to_str()).unwrap()),
            other.canonicalize().unwrap()
        );
        fs::write(pinned.join("bin/java"), "#!/bin/sh\nexit 1\n").unwrap();
        assert!(select(configured, other.to_str()).is_err());
    }

    #[test]
    fn rejects_system_launchers_aliases_and_incomplete_jdks() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        fs::create_dir(&bin).unwrap();
        symlink("/usr/bin/java", bin.join("java")).unwrap();
        symlink("/usr/bin/true", bin.join("javac")).unwrap();
        assert!(candidates("/usr", None).is_empty());
        assert!(candidates(temp.path().to_str().unwrap(), None).is_empty());
        fs::remove_file(bin.join("java")).unwrap();
        fs::remove_file(bin.join("javac")).unwrap();
        symlink("/usr/bin/true", bin.join("java")).unwrap();
        assert!(candidates(temp.path().to_str().unwrap(), None).is_empty());
    }
}
