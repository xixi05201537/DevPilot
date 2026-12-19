#[path = "../src/scan.rs"]
mod scan;
use std::{env, fs};
#[test]
fn language_entries() {
    let root = env::temp_dir().join(format!("dp-scan-extra-{}", std::process::id()));
    for dir in ["cmd/api", "src", "public"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    for (file, text) in [
        ("go.mod", "module example"),
        ("cmd/api/main.go", "package main\nfunc main() {}"),
        ("main.py", "app = FastAPI()"),
        ("public/index.php", "<?php"),
        (
            "Hello.java",
            "class Hello { public static void main(String[] a) {} }",
        ),
        ("src/main.rs", "fn main() {}"),
        ("Cargo.toml", "[package]"),
    ] {
        fs::write(root.join(file), text).unwrap();
    }
    let p = scan::scan(root.to_string_lossy().into_owned()).unwrap();
    let cmds = p
        .services
        .iter()
        .map(|s| s.manual.as_ref().unwrap().command.as_str())
        .collect::<Vec<_>>();
    for part in [
        "go run \"./cmd/api\"",
        "uvicorn main:app",
        "php -S 127.0.0.1:8000 -t public",
        "java \"Hello.java\"",
        "cargo run",
    ] {
        assert!(cmds.iter().any(|s| s.contains(part)), "missing {part}");
    }
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn project_scan() {
    let root = env::temp_dir().join(format!("dp-scan-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let src = root.join("core/api/src/main/java");
    fs::create_dir_all(&src).unwrap();
    fs::write(root.join("settings.gradle"), "include ':core:api'").unwrap();
    fs::write(src.join("Demo.java"),"package org.example;\n@SpringBootApplication class Demo { public static void main(String[] args){} }").unwrap();
    let libs = root.join("core/api/build/libs");
    fs::create_dir_all(&libs).unwrap();
    fs::write(libs.join("demo-plain.jar"), "").unwrap();
    fs::write(root.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
    let p = scan::scan(root.to_string_lossy().into_owned()).unwrap();
    assert_eq!(p.services.len(), 2);
    let s = p.services.iter().find(|s| s.kind == "Gradle").unwrap();
    assert!(s.jar.is_none());
    assert_eq!(s.class, "org.example.Demo");
    assert!(p
        .services
        .iter()
        .any(|s| s.kind == "npm" && s.class == "dev"));
    fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore = "requires local sa-server checkout"]
fn sa_server() {
    let p = scan::scan(env::var("DP_SAMPLE").unwrap()).unwrap();
    if let Ok(file) = env::var("DP_EXPORT") {
        fs::write(file, serde_json::to_string(&p).unwrap()).unwrap();
    }
    assert_eq!(p.services.len(), 22);
    assert_eq!(
        p.groups.iter().map(|g| g.members.len()).collect::<Vec<_>>(),
        [3, 2, 3]
    );
    assert!(p
        .services
        .iter()
        .all(|s| s.port.is_some() && s.heap.is_some()));
    let admin = p.services.iter().find(|s| s.name == "sa-admin").unwrap();
    assert_eq!(
        (admin.port, admin.extra, admin.heap),
        (Some(9301), Some(9801), Some(2048))
    );
    assert!(p.services.iter().all(|s| s.name != "api-gate"));
    println!(
        "{} services, {} built, {} groups. JDK {}",
        p.services.len(),
        p.services.iter().filter(|s| s.jar.is_some()).count(),
        p.groups.len(),
        p.jdk
    );
}
