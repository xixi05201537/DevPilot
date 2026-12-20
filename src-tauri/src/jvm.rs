use super::system::command;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

// Read concurrently so large thread dumps never block the tool on a full pipe.
fn run(home: &str, tool: &str, args: &[&str]) -> Result<String, String> {
    let bin = if home.is_empty() {
        tool.to_owned()
    } else {
        Path::new(home)
            .join("bin")
            .join(tool)
            .to_string_lossy()
            .into_owned()
    };
    let mut child = command(&bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("无法启动 {tool}，请检查项目的 JDK 配置"))?;
    let stdout = child.stdout.take().unwrap();
    let read = thread::spawn(move || {
        let mut buf = vec![];
        stdout
            .take(8 * 1024 * 1024)
            .read_to_end(&mut buf)
            .map(|_| buf)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(format!("{tool} 无法读取 JVM，请检查 JDK 版本及进程权限")),
            Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                thread::sleep(Duration::from_millis(40))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{tool} 采样超时"));
            }
        }
    }
    let data = read
        .join()
        .ok()
        .and_then(Result::ok)
        .filter(|v| v.len() < 8 * 1024 * 1024)
        .ok_or("无法读取完整 JVM 指标")?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}
fn counters(data: &str) -> Result<Value, String> {
    let values: HashMap<&str, u64> = data
        .lines()
        .filter_map(|line| {
            let (k, v) = line.trim().split_once('=')?;
            Some((k, v.parse().ok()?))
        })
        .collect();
    let threads = values
        .get("java.threads.live")
        .ok_or("当前 JVM 未提供线程指标")?;
    let heap = values
        .iter()
        .filter(|(k, _)| {
            k.starts_with("sun.gc.generation.") && k.contains(".space.") && k.ends_with(".used")
        })
        .map(|(_, n)| *n)
        .reduce(u64::saturating_add);
    let ticks = values
        .iter()
        .filter(|(k, _)| k.starts_with("sun.gc.collector.") && k.ends_with(".time"))
        .map(|(_, n)| *n)
        .reduce(u64::saturating_add);
    let seconds = ticks
        .zip(values.get("sun.os.hrt.frequency"))
        .filter(|(_, f)| **f > 0)
        .map(|(t, f)| t as f64 / *f as f64);
    // Do not identify an arbitrary concurrent collector as Full GC.
    let full = data
        .lines()
        .any(|l| {
            l.starts_with("sun.gc.collector.1.name=")
                && ["full", "old", "marksweep", "mark sweep", "msc"]
                    .iter()
                    .any(|name| l.to_ascii_lowercase().contains(name))
        })
        .then(|| values.get("sun.gc.collector.1.invocations"))
        .flatten();
    Ok(
        json!({"heap":heap.map(|v|v as f64/1048576.),"threads":threads,"young":values.get("sun.gc.collector.0.invocations"),"full":full,"seconds":seconds}),
    )
}
pub fn sample(home: &str, pid: u32, limits: bool) -> Result<Value, String> {
    let pid = pid.to_string();
    let mut v = counters(&run(
        home,
        "jstat",
        &["-J-Djstat.showUnsupported=true", "-snap", &pid],
    )?)?;
    if limits {
        let flags = run(home, "jcmd", &[&pid, "VM.flags"]).unwrap_or_default();
        v["maxHeap"] = json!(flags
            .split_whitespace()
            .find_map(|t| t.strip_prefix("-XX:MaxHeapSize=")?.parse::<u64>().ok())
            .map(|n| n / 1048576));
    }
    Ok(v)
}
fn inspect_dump(text: &str) -> Result<Value, String> {
    if !text.contains("java.lang.Thread.State:") {
        return Err("当前 JVM 未提供线程状态".into());
    }
    Ok(
        json!({"blocked":text.lines().filter(|l|l.trim_start().starts_with("java.lang.Thread.State: BLOCKED")).count(),"deadlock":text.lines().any(|l|l.starts_with("Found ")&&l.contains("deadlock"))}),
    )
}
pub fn inspect(home: &str, pid: u32) -> Result<Value, String> {
    inspect_dump(&run(home, "jcmd", &[&pid.to_string(), "Thread.print"])?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jvm_metrics_are_in_mb_and_seconds() {
        let data="java.threads.live=44\nsun.gc.generation.0.space.0.used=1048576\nsun.gc.generation.1.space.0.used=2097152\nsun.gc.collector.0.time=250\nsun.os.hrt.frequency=1000\nsun.gc.collector.1.time=250\nsun.gc.collector.1.name=G1 full collection pauses\nsun.gc.collector.1.invocations=3";
        let v = counters(data).unwrap();
        assert_eq!(v["heap"], 3.0);
        assert_eq!(v["full"], 3);
        assert_eq!(v["seconds"], 0.5);
        assert_eq!(v["threads"], 44);
        assert!(counters("java.threads.live=2").unwrap()["seconds"].is_null());
        assert!(counters("").is_err());
    }
    #[test]
    fn thread_state_summary() {
        let v=inspect_dump(" java.lang.Thread.State: BLOCKED (on object monitor)\n java.lang.Thread.State: WAITING\nFound one Java-level deadlock:").unwrap();
        assert_eq!(v["blocked"], 1);
        assert_eq!(v["deadlock"], true);
    }
}
