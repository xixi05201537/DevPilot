//! Automatic checks are limited to loopback and the current launch's process tree.
use crate::platform::Tree;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ResultState {
    Waiting,
    OtherProcess,
    Unavailable,
    Connected,
}

pub struct AutoProbe {
    pub port: u16,
    state: Arc<Mutex<ResultState>>,
}

impl AutoProbe {
    pub fn start(tree: &Tree, port: u16) -> Self {
        let state = Arc::new(Mutex::new(ResultState::Waiting));
        let weak = Arc::downgrade(&state);
        let belongs = tree.membership();
        std::thread::spawn(move || {
            let mut attempts = 0;
            while weak.strong_count() > 0 {
                let result = check(port, &belongs);
                let Some(state) = weak.upgrade() else { break };
                *state.lock().unwrap() = result;
                drop(state);
                attempts += 1;
                let delay = if result == ResultState::Connected || attempts > 24 {
                    5000
                } else {
                    400
                };
                std::thread::sleep(Duration::from_millis(delay));
            }
        });
        Self { port, state }
    }
    pub fn result(&self) -> ResultState {
        *self.state.lock().unwrap()
    }
}

pub fn shutdown(tree: &Tree, port: u16, path: &str) -> bool {
    if !path.starts_with('/') || path.starts_with("//") || path.chars().any(char::is_whitespace) {
        return false;
    }
    let owner = tree.membership();
    let Some(rows) = listeners(port) else {
        return false;
    };
    let mut local = rows
        .iter()
        .filter(|(a, _)| a.is_ipv4() && (a.is_unspecified() || a.is_loopback()))
        .peekable();
    if local.peek().is_none() || !local.all(|(_, pid)| owner(*pid)) {
        return false;
    }
    reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(700))
        .build()
        .and_then(|c| c.post(format!("http://127.0.0.1:{port}{path}")).send())
        .is_ok_and(|r| r.status().is_success())
}
pub fn metrics_address(port: u16, pid: u32) -> Option<IpAddr> {
    let rows = listeners(port)?;
    [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ]
    .into_iter()
    .find(|ip| {
        let mut matched = rows
            .iter()
            .filter(|(addr, _)| {
                addr == ip || addr.is_unspecified() && addr.is_ipv4() == ip.is_ipv4()
            })
            .peekable();
        matched.peek().is_some() && matched.all(|(_, owner)| *owner == pid)
    })
}

fn check(port: u16, belongs: &impl Fn(u32) -> bool) -> ResultState {
    let Some(rows) = listeners(port) else {
        return ResultState::Unavailable;
    };
    let mut result = ResultState::Waiting;
    for ip in [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ] {
        let mut owners = rows
            .iter()
            .filter(|(addr, _)| {
                *addr == ip || addr.is_unspecified() && addr.is_ipv4() == ip.is_ipv4()
            })
            .peekable();
        if owners.peek().is_none() {
            continue;
        }
        // Never connect to a different app, even if the right port is occupied.
        if !owners.all(|(_, pid)| belongs(*pid)) {
            result = ResultState::OtherProcess;
            continue;
        }
        if TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(400)).is_ok() {
            return ResultState::Connected;
        }
    }
    result
}

#[cfg(windows)]
fn listeners(port: u16) -> Option<Vec<(IpAddr, u32)>> {
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
            TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };
    // MIB_TCPTABLE_OWNER_PID and its IPv6 counterpart contain a DWORD count
    // followed by DWORD-aligned, fixed-size rows. Retry if the table grew.
    let mut rows = Vec::new();
    let mut available = false;
    for family in [AF_INET, AF_INET6] {
        let mut buffer = vec![0u32; 1024];
        for _ in 0..3 {
            let mut bytes = std::mem::size_of_val(buffer.as_slice()) as u32;
            let error = unsafe {
                GetExtendedTcpTable(
                    buffer.as_mut_ptr().cast(),
                    &mut bytes,
                    0,
                    family.into(),
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if error == ERROR_INSUFFICIENT_BUFFER {
                buffer.resize((bytes as usize).div_ceil(4), 0);
                continue;
            }
            if error != NO_ERROR {
                break;
            }
            available = true;
            let count = buffer[0] as usize;
            if family == AF_INET {
                for chunk in buffer[1..]
                    .chunks_exact(size_of::<MIB_TCPROW_OWNER_PID>() / 4)
                    .take(count)
                {
                    let row = unsafe {
                        std::ptr::read_unaligned(chunk.as_ptr().cast::<MIB_TCPROW_OWNER_PID>())
                    };
                    if u16::from_be(row.dwLocalPort as u16) == port {
                        rows.push((IpAddr::from(row.dwLocalAddr.to_ne_bytes()), row.dwOwningPid));
                    }
                }
            } else {
                for chunk in buffer[1..]
                    .chunks_exact(size_of::<MIB_TCP6ROW_OWNER_PID>() / 4)
                    .take(count)
                {
                    let row = unsafe {
                        std::ptr::read_unaligned(chunk.as_ptr().cast::<MIB_TCP6ROW_OWNER_PID>())
                    };
                    if u16::from_be(row.dwLocalPort as u16) == port {
                        rows.push((IpAddr::from(row.ucLocalAddr), row.dwOwningPid));
                    }
                }
            }
            break;
        }
    }
    available.then_some(rows)
}

#[cfg(unix)]
fn listeners(port: u16) -> Option<Vec<(IpAddr, u32)>> {
    let bin = if cfg!(target_os = "macos") {
        "/usr/sbin/lsof"
    } else {
        "lsof"
    };
    let out = std::process::Command::new(bin)
        .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fptn"])
        .output()
        .ok()?;
    parse_lsof(&String::from_utf8_lossy(&out.stdout), port)
}

#[cfg(any(unix, test))]
fn parse_lsof(text: &str, port: u16) -> Option<Vec<(IpAddr, u32)>> {
    let mut rows = Vec::new();
    let mut pid = 0;
    let mut v6 = false;
    for line in text.lines() {
        if let Some(id) = line.strip_prefix('p') {
            pid = id.parse().ok()?;
        } else if let Some(family) = line.strip_prefix('t') {
            v6 = family == "IPv6";
        } else if let Some(endpoint) = line.strip_prefix('n') {
            let (host, num) = endpoint.rsplit_once(':')?;
            if num.parse::<u16>().ok()? != port {
                continue;
            }
            let addr = match host {
                "*" if v6 => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
                "*" => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                _ => host.trim_matches(['[', ']']).parse().ok()?,
            };
            rows.push((addr, pid));
        }
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_darwin_listeners_by_family_and_exact_port() {
        let sample="p123\nf4\ntIPv6\nn*:8080\np234\nf5\ntIPv4\nn127.0.0.1:8080\np345\nf6\ntIPv6\nn[::1]:8080\np456\nf7\ntIPv4\nn*:18080\n";
        assert_eq!(
            parse_lsof(sample, 8080).unwrap(),
            vec![
                (IpAddr::V6(Ipv6Addr::UNSPECIFIED), 123),
                (IpAddr::V4(Ipv4Addr::LOCALHOST), 234),
                (IpAddr::V6(Ipv6Addr::LOCALHOST), 345),
            ]
        );
    }

    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn must_check_ownership_before_connecting() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        server.set_nonblocking(true).unwrap();
        assert_eq!(check(port, &|_| false), ResultState::OtherProcess);
        assert_eq!(
            server.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(
            check(port, &|pid| pid == std::process::id()),
            ResultState::Connected
        );
        drop(server);
        assert_ne!(check(port, &|_| true), ResultState::Connected);
    }
}
