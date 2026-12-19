use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const MVN: &str = if cfg!(windows) { "mvn.cmd" } else { "mvn" };
const WRAPPER: &str = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };

// Only climb through actual aggregators that list this directory as a module.
pub fn reactor(dir: &Path) -> &Path {
    let mut current = dir;
    let modules = regex::Regex::new(r"<module>\s*([^<]+?)\s*</module>").unwrap();
    while let Some(parent) = current.parent() {
        let Ok(pom) = fs::read_to_string(parent.join("pom.xml")) else {
            break;
        };
        if !modules
            .captures_iter(&pom)
            .any(|c| parent.join(c[1].trim()) == current)
        {
            break;
        }
        current = parent;
    }
    current
}

fn cached(cache: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for version in fs::read_dir(cache).ok()?.flatten() {
        let name = version.file_name();
        let Some(suffix) = name.to_str()?.strip_prefix("apache-maven-") else {
            continue;
        };
        let digits = suffix.trim_end_matches("-bin");
        let Ok(key) = digits
            .split('.')
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
        else {
            continue;
        };
        let Ok(hashes) = fs::read_dir(version.path()) else {
            continue;
        };
        for hash in hashes.flatten() {
            for home in [
                hash.path(),
                hash.path().join(format!("apache-maven-{digits}")),
            ] {
                let exe = home.join("bin").join(MVN);
                if exe.is_file() {
                    candidates.push((key.clone(), exe));
                }
            }
        }
    }
    candidates.into_iter().max().map(|(_, p)| p)
}

pub fn executable(root: &Path, base: &Path) -> Result<PathBuf, String> {
    for path in [root.join(WRAPPER), base.join(WRAPPER)] {
        if path.is_file() {
            return Ok(path);
        }
    }
    for var in ["MAVEN_HOME", "M2_HOME"] {
        if let Some(home) = env::var_os(var) {
            let path = PathBuf::from(home).join("bin").join(MVN);
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    for folder in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        let path = folder.join(MVN);
        if path.is_absolute() && path.is_file() {
            return Ok(path);
        }
    }
    if cfg!(target_os = "macos") {
        for folder in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let path = Path::new(folder).join(MVN);
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    env::home_dir().and_then(|p|cached(&p.join(".m2/wrapper/dists")))
        .ok_or_else(||"未找到 Maven。请使用 Maven Wrapper，或安装 Maven 并设置 MAVEN_HOME 或 PATH 后重启 DevPilot。".into())
}

pub fn build(root: &Path, dir: &Path, home: &str) -> Result<(Command, String), String> {
    let base = reactor(root);
    let exe = if home.is_empty() {
        executable(root, base)?
    } else {
        Path::new(home).join("bin").join(MVN)
    };
    let mut cmd = Command::new(&exe);
    cmd.current_dir(base);
    let module = dir
        .strip_prefix(base)
        .map_err(|_| "无效的模块路径")?
        .to_string_lossy()
        .replace('\\', "/");
    if !module.is_empty() {
        cmd.args(["-pl", &module, "-am"]);
    }
    cmd.args([
        "-B",
        "-ntp",
        "package",
        "-DskipTests",
        "org.apache.maven.plugins:maven-dependency-plugin:3.7.0:build-classpath",
        "-Dmdep.outputFile=target/devpilot-classpath.txt",
        "-DincludeScope=runtime",
    ]);
    Ok((
        cmd,
        format!(
            "Maven package · {} · {} · {}",
            base.display(),
            module,
            exe.display()
        ),
    ))
}

pub fn classpath(dir: &Path, main: &str) -> Option<std::ffi::OsString> {
    let classes = dir.join("target/classes");
    if !classes.join(main.replace('.', "/") + ".class").is_file() {
        return None;
    }
    let dependencies = fs::read_to_string(dir.join("target/devpilot-classpath.txt")).ok()?;
    let mut paths = vec![classes];
    for p in env::split_paths(dependencies.trim()).filter(|p| !p.as_os_str().is_empty()) {
        if !p.is_absolute() || !p.exists() {
            return None;
        }
        paths.push(p);
    }
    #[cfg(test)]
    if let Some(h2) = env::var_os("DP_H2") {
        paths.push(h2.into());
    }
    env::join_paths(paths).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_module_and_wrapper_cache() {
        let root = env::temp_dir().join(format!("dp-mvn-{}", std::process::id()));
        let dir = root.join("samples/demo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(root.join("pom.xml"), "<module>samples</module>").unwrap();
        fs::write(root.join("samples/pom.xml"), "<module>demo</module>").unwrap();
        assert_eq!(reactor(&dir), root);
        for v in ["3.9.9", "3.9.16"] {
            let bin = root.join(format!("apache-maven-{v}-bin/hash/apache-maven-{v}/bin"));
            fs::create_dir_all(&bin).unwrap();
            fs::write(bin.join(MVN), "").unwrap();
        }
        assert!(cached(&root).unwrap().to_string_lossy().contains("3.9.16"));
        fs::remove_dir_all(root).unwrap();
    }
}
