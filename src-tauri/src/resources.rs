use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};
#[derive(Clone, Serialize, Default, Debug)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub cpu: f64,
    pub memory: u64,
}
#[derive(Default)]
struct Sample {
    processes: HashMap<u32, Process>,
    available: u64,
}
static SAMPLE: LazyLock<Mutex<Sample>> = LazyLock::new(Default::default);
pub fn sample() {
    std::thread::spawn(|| {
        let mut sys = sysinfo::System::new();
        loop {
            sys.refresh_memory();
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::All,
                true,
                sysinfo::ProcessRefreshKind::nothing()
                    .with_cpu()
                    .with_memory(),
            );
            let processes = sys
                .processes()
                .iter()
                .map(|(id, p)| {
                    (
                        id.as_u32(),
                        Process {
                            pid: id.as_u32(),
                            parent: p.parent().map_or(0, |x| x.as_u32()),
                            name: p.name().to_string_lossy().to_string(),
                            cpu: ((p.cpu_usage() as f64) * 10.).round() / 10.,
                            memory: p.memory() / 1048576,
                        },
                    )
                })
                .collect();
            *SAMPLE.lock().unwrap() = Sample {
                processes,
                available: sys.available_memory() / 1048576,
            };
            std::thread::sleep(Duration::from_millis(1200))
        }
    });
}
pub fn free() -> u64 {
    SAMPLE.lock().unwrap().available
}
pub fn tree(root: u32) -> Vec<Process> {
    descendants(&SAMPLE.lock().unwrap().processes, root)
}
fn descendants(items: &HashMap<u32, Process>, root: u32) -> Vec<Process> {
    let Some(p) = items.get(&root) else {
        return vec![];
    };
    let mut out = vec![p.clone()];
    let mut i = 0;
    while i < out.len() {
        let id = out[i].pid;
        for child in items.values().filter(|p| p.parent == id) {
            if !out.iter().any(|p| p.pid == child.pid) {
                out.push(child.clone())
            }
        }
        i += 1
    }
    out
}
#[test]
fn includes_grandchildren_only() {
    let items = [(1, 0), (2, 1), (3, 2), (4, 0)]
        .into_iter()
        .map(|(pid, parent)| {
            (
                pid,
                Process {
                    pid,
                    parent,
                    ..Default::default()
                },
            )
        })
        .collect();
    assert_eq!(descendants(&items, 1).len(), 3);
}
