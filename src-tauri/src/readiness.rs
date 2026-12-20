//! Observe the current process only. Neither a PID nor a listening port means
//! Spring has finished initializing or a development build has succeeded.
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq)]
enum Signal {
    Waiting,
    Port(u16),
    Ready,
    Failed,
}

// Only consider announcements from a local server, never an arbitrary URL,
// client connection, database address, debug agent or a bind failure.
fn announced_port(line: &str) -> Option<u16> {
    use regex::Regex;
    use std::sync::LazyLock;
    static ENDPOINT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?ix)(?:\b(?:starting|started|listening|serving|running)\s+(?:for\s+\w+\s+)?(?:https?\s+)?(?:on|at)\b\s*:?\s*|\b(?:listen|listening)\s*:\s*|\bdevelopment\s+server\s*\(|(?:正在监听|监听地址|服务启动于|监听端口)\s*[:：]?\s*)(?:\[?https?://)?(?:port\s*[:=]?\s*|(?:localhost|0\.0\.0\.0|127\.0\.0\.1|\[::1?\]|\*)?\s*:\s*)?([0-9]{1,5})(?:[\s/),;\]]|\.$|$)"
    ).unwrap()
    });
    static EXCLUDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)\b(?:error|fatal|failed|failure|cannot|unable|refused|panic|debugger|debug|metrics|profiler|inspector|management|database|redis|mysql|postgres|grpc-health|pprof|jdwp)\b|address already in use|失败|错误|异常"
    ).unwrap()
    });
    let port = ENDPOINT.captures(line)?[1].parse::<u16>().ok()?;
    (port != 0 && !EXCLUDE.is_match(line)).then_some(port)
}

pub struct Readiness {
    spring_marker: Option<String>,
    custom_marker: Option<String>,
    signal: Mutex<Signal>,
}

impl Readiness {
    pub fn new(web: bool, entry: &str) -> Self {
        Self {
            custom_marker: None,
            spring_marker: (!web)
                .then(|| format!("Started {} in ", entry.rsplit('.').next().unwrap_or(entry))),
            signal: Mutex::new(Signal::Waiting),
        }
    }

    pub fn manual(keyword: &str) -> Self {
        Self {
            custom_marker: Some(keyword.trim().to_owned()),
            ..Self::new(true, "")
        }
    }

    pub fn candidate(&self) -> Option<u16> {
        match *self.signal.lock().unwrap() {
            Signal::Port(port) => Some(port),
            _ => None,
        }
    }

    pub fn phase(&self, seconds: u64) -> &'static str {
        match *self.signal.lock().unwrap() {
            Signal::Ready => "running",
            Signal::Failed => "failed",
            Signal::Port(_) if seconds >= 180 => "unconfirmed",
            Signal::Port(_) => "starting",
            Signal::Waiting if self.custom_marker.as_deref() == Some("") && seconds >= 2 => {
                "active"
            }
            Signal::Waiting if seconds >= 180 => "unconfirmed",
            Signal::Waiting => "starting",
        }
    }

    pub fn observe(&self, line: &str) {
        let line = line.trim();
        let signal = if let Some(marker) = self.custom_marker.as_ref().filter(|m| !m.is_empty()) {
            if !line.contains(marker) {
                return;
            }
            Signal::Ready
        } else if let Some(marker) = &self.spring_marker {
            if line.contains("APPLICATION FAILED TO START")
                || line.contains("Application run failed")
            {
                Signal::Failed
            } else if line.split_once(marker).is_some_and(|(_, rest)| {
                rest.starts_with(|c: char| c.is_ascii_digit()) && rest.contains(" seconds")
            }) {
                Signal::Ready
            } else {
                return;
            }
        } else if line.contains("Failed to compile")
            || line.contains("APPLICATION FAILED TO START")
            || line.contains("Application run failed")
            || line.starts_with("webpack compiled with ") && line.contains(" error")
        {
            Signal::Failed
        } else if let Some(port) = self
            .custom_marker
            .as_ref()
            .and_then(|_| announced_port(line))
        {
            let mut current = self.signal.lock().unwrap();
            if matches!(*current, Signal::Waiting | Signal::Port(_)) {
                *current = Signal::Port(port);
            }
            return;
        } else if line.starts_with("App running at:")
            || line.contains("Uvicorn running on http")
            || line.contains("Starting development server at http")
            || line.starts_with("* Running on http")
            || line.contains("Development Server (http") && line.ends_with("started")
            || line.contains("Server running on [http")
            || self.custom_marker.is_some()
                && line.contains("Started ")
                && line.contains(" in ")
                && line.contains(" seconds")
            || line.starts_with("VITE ") && line.contains(" ready in ")
            || line.starts_with("➜") && line.contains("Local:") && line.contains("http")
            || line.starts_with("✓ Ready in ")
            || line.starts_with("webpack compiled successfully")
            || line.starts_with("webpack compiled with ") && line.contains(" warning")
            || line.starts_with("DONE") && line.contains("Compiled successfully")
            || line.starts_with("WARNING")
                && line.contains("Compiled with ")
                && line.contains(" warning")
        {
            Signal::Ready
        } else {
            return;
        };
        // A webpack watcher may recover after edits without changing PID.
        *self.signal.lock().unwrap() = signal;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcement_is_only_a_candidate() {
        for msg in [
            "2026/12/20 14:57:02 Misaki Shop starting on :8080",
            "Listening on 0.0.0.0:8080",
            "Listening on http://[::1]:8080/",
            "Uvicorn running on http://127.0.0.1:8080",
            "Server running at http://localhost:8080",
            "Server listening on port 8080",
            "[Gin] Listening and serving HTTP on :8080",
            "Development Server (http://localhost:8080) started",
            "监听端口：8080",
        ] {
            let m = Readiness::manual("");
            m.observe(msg);
            assert_eq!(m.candidate(), Some(8080), "{msg}");
            assert_eq!(m.phase(5), "starting");
            assert_eq!(m.phase(181), "unconfirmed");
        }
        for msg in [
            "Server starting on :0",
            "started on :65536",
            "listen tcp :8080: bind: address already in use",
            "Debugger listening on ws://127.0.0.1:9229",
            "metrics listening on :9090",
            "Redis running at 127.0.0.1:6379",
            "GET http://localhost:8080",
            "running on 192.168.1.2:8080",
            "Server starting on :8080 failed",
        ] {
            assert_eq!(announced_port(msg), None, "{msg}");
        }
        for m in [
            Readiness::manual("confirmed"),
            Readiness::new(false, "App"),
            Readiness::new(true, "dev"),
        ] {
            m.observe("Server starting on :8080");
            assert_eq!(m.candidate(), None);
            assert_eq!(m.phase(5), "starting");
        }
    }
    #[test]
    fn manual_commands_wait_for_the_configured_signal() {
        let blank = Readiness::manual("");
        assert_eq!(blank.phase(5), "active");
        blank.observe("App running at:");
        assert_eq!(blank.phase(6), "running");
        let m = Readiness::manual("服务就绪");
        m.observe("App running at:");
        assert_eq!(m.phase(6), "starting");
        m.observe("INFO 服务就绪 123");
        assert_eq!(m.phase(7), "running");
    }

    #[test]
    fn spring_waits_for_the_actual_entry() {
        let m = Readiness::new(false, "com.sa.SaAdminApplication");
        for line in [
            "Starting SaAdminApplication",
            "Tomcat started on port 9301",
            "Started OtherApplication in 0.5 seconds",
            "Started SaAdminApplication in background",
        ] {
            m.observe(line);
            assert_eq!(m.phase(30), "starting");
        }
        assert_eq!(m.phase(180), "unconfirmed");
        m.observe("INFO com.sa.SaAdminApplication -Started SaAdminApplication in 181.123 seconds (process running for 183)");
        assert_eq!(m.phase(183), "running");
        m.observe("ERROR o.s.boot.SpringApplication - Application run failed");
        assert_eq!(m.phase(184), "failed");
    }

    #[test]
    fn web_watcher_can_recover() {
        let m = Readiness::new(true, "serve");
        m.observe("[51%] building (1033/4838 modules)");
        m.observe("Build finished at 21:19:08 by 0.000s");
        assert_eq!(m.phase(80), "starting");
        m.observe("ERROR  Failed to compile with 2 errors");
        m.observe("webpack compiled with 2 errors and 1 warning");
        assert_eq!(m.phase(81), "failed");
        m.observe("  App running at:");
        assert_eq!(m.phase(85), "running");
        m.observe("webpack compiled with 1 error");
        assert_eq!(m.phase(88), "failed");
        m.observe("webpack compiled successfully");
        assert_eq!(m.phase(90), "running");
    }

    #[test]
    fn vite_can_start_with_a_new_port() {
        let m = Readiness::new(true, "dev");
        m.observe("Port 5173 is in use, trying another one...");
        assert_eq!(m.phase(1), "starting");
        m.observe("  VITE v7.3.6  ready in 231 ms");
        assert_eq!(m.phase(2), "running");
    }
}
