//! Convert piped terminal output into plain UTF-8 records shared by the UI and MCP.
//! Parse bytes across reads: neither escape sequences nor multibyte characters
//! are guaranteed to arrive in the same OS pipe buffer.
use std::io::{self, Read};

#[derive(Default)]
enum Mode {
    #[default]
    Text,
    Escape,
    Csi,
    String,
    StringEscape,
    Intermediate,
}

#[derive(Default)]
struct Decoder {
    mode: Mode,
    line: Vec<u8>,
    truncated: bool,
    previous_cr: bool,
    redraw: bool,
}

impl Decoder {
    fn flush(&mut self, emit: &mut impl FnMut(&str, bool)) {
        if !self.line.is_empty() || self.truncated {
            let mut slice = self.line.as_slice();
            if self.truncated {
                if let Err(bad) = std::str::from_utf8(slice) {
                    if bad.error_len().is_none() {
                        slice = &slice[..bad.valid_up_to()]
                    }
                }
            }
            let mut text = String::from_utf8_lossy(slice);
            if self.truncated {
                text.to_mut().push_str(" … [单行超出 128 KiB，已截断]")
            }
            if !text.trim().is_empty() {
                emit(text.trim_end(), self.redraw)
            }
        }
        self.line.clear();
        self.truncated = false;
        self.redraw = false;
    }
    fn push(&mut self, b: u8, emit: &mut impl FnMut(&str, bool)) {
        use Mode::*;
        if b == b'\r' || b == b'\n' {
            if !(self.previous_cr && b == b'\n') {
                self.flush(emit)
            }
            self.previous_cr = b == b'\r';
            self.mode = Text;
            return;
        }
        self.previous_cr = false;
        self.mode = match self.mode {
            Text => match b {
                0x1b => Escape,
                8 => {
                    while self.line.pop().is_some_and(|v| v & 0xc0 == 0x80) {}
                    Text
                }
                b'\t' | 0x20..=0x7e | 0x80..=0xff => {
                    if self.line.len() < 128 * 1024 {
                        self.line.push(b)
                    } else {
                        self.truncated = true
                    }
                    Text
                }
                _ => Text,
            },
            Escape => match b {
                b'[' => Csi,
                b']' | b'P' | b'X' | b'^' | b'_' => String,
                0x20..=0x2f => Intermediate,
                0x1b => Escape,
                _ => Text,
            },
            Intermediate => {
                if (0x20..=0x2f).contains(&b) {
                    Intermediate
                } else {
                    Text
                }
            }
            Csi => match b {
                0x40..=0x7e => {
                    if matches!(b, b'K' | b'A' | b'G') {
                        self.redraw = true
                    }
                    Text
                }
                0x1b => Escape,
                _ => Csi,
            },
            String => match b {
                7 => Text,
                0x1b => StringEscape,
                _ => String,
            },
            StringEscape => {
                if b == b'\\' {
                    Text
                } else {
                    String
                }
            }
        }
    }
}
pub fn decode(mut stream: impl Read, mut emit: impl FnMut(&str, bool)) -> io::Result<()> {
    let mut decoder = Decoder::default();
    let mut buf = [0; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for &byte in &buf[..n] {
                    decoder.push(byte, &mut emit)
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    decoder.flush(&mut emit);
    Ok(())
}
pub fn category<'a>(source: &'a str, line: &str, redraw: bool) -> &'a str {
    let text = line.trim_start();
    if text.starts_with("[BABEL] Note:") {
        return "warn";
    }
    if redraw
        && text
            .strip_prefix('[')
            .and_then(|s| s.split_once("%]"))
            .is_some_and(|(percent, _)| percent.parse::<u8>().is_ok_and(|n| n <= 100))
    {
        return "progress";
    }
    if text.starts_with("Module not found:")
        || text.starts_with("ERROR ")
        || text.starts_with("error  in ")
        || text.starts_with("webpack compiled with ") && text.contains(" error")
    {
        return "err";
    }
    if source == "err" {
        return stderr_level(text);
    }
    source
}

// Go's standard log package writes all levels to stderr. Keep unfamiliar
// stderr (including compiler diagnostics and panic frames) visible as errors.
pub fn stderr_level(text: &str) -> &'static str {
    use regex::Regex;
    use std::sync::LazyLock;
    static GO_LOG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d{4}/\d{2}/\d{2} \d{2}:\d{2}:\d{2}(?:\.\d+)?\s+").unwrap());
    static ERROR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:err|error|fatal|panic|failed|failure|exception|denied|refused|timeout|cannot|unable to|address already in use|no such file|not found|invalid)\b|错误|失败|异常|超时").unwrap()
    });
    static WARNING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\[?warn(?:ing)?\b|警告").unwrap());
    static INFO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\[?(?:info|debug|trace|notice)\b").unwrap());
    let line = text.trim_start();
    let prefix = GO_LOG.find(line);
    let msg = prefix.map_or(line, |p| &line[p.end()..]);
    if WARNING.is_match(msg) {
        "warn"
    } else if ERROR.is_match(msg) {
        "err"
    } else if prefix.is_some() || INFO.is_match(msg) {
        "info"
    } else {
        "err"
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn go_standard_log_is_not_an_error_stream() {
        for msg in [
            "Database initialized successfully (journal_mode=wal, busy_timeout=5000ms)",
            "Using local file storage",
            "Passkey using local development origin (set BASE_URL for production)",
            "Misaki Shop starting on :8080",
        ] {
            assert_eq!(
                category("err", &format!("2026/12/20 14:43:05 {msg}"), false),
                "info"
            );
        }
        for msg in [
            "Server failed: listen tcp :8080: bind: address already in use",
            "panic: runtime error",
            "connection refused",
            "初始化失败",
        ] {
            assert_eq!(
                category("err", &format!("2026/12/20 14:43:05 {msg}"), false),
                "err"
            );
        }
        assert_eq!(
            category("err", "2026/12/20 14:43:05.123456 [WARN] fallback", false),
            "warn"
        );
        assert_eq!(category("err", "main.go:3: undefined: test", false), "err");
    }
    #[test]
    fn terminal_codes() {
        let data="\x1b[2K\x1b[1A\x1b[2K\x1b[G[51%] building (266/2065 modules)\r\n\x1b[?25l\x1b[31m ERROR \x1b[0m找不到模块\x1b[?25h\n\x1b]8;;https://example.org\x1b\\跳转\x1b]8;;\x07\rend";
        let mut out = vec![];
        decode(data.as_bytes(), |s, r| {
            out.push((s.to_owned(), category("out", s, r)))
        })
        .unwrap();
        assert_eq!(
            out,
            vec![
                ("[51%] building (266/2065 modules)".into(), "progress"),
                (" ERROR 找不到模块".into(), "err"),
                ("跳转".into(), "out"),
                ("end".into(), "out")
            ]
        );
    }
    #[test]
    fn long_line_split_input() {
        let s = format!("{}中\x1b[2K文件{}", "x".repeat(8191), "测".repeat(4500));
        let mut got = vec![];
        decode(s.as_bytes(), |v, _| got.push(v.to_owned())).unwrap();
        assert_eq!(got, [s.replace("\x1b[2K", "")]);
    }
}
