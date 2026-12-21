//! Fetch only from the JVM's own loopback listener on a blocking worker.
use reqwest::header::{HeaderValue, AUTHORIZATION};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io::Read, net::SocketAddr, time::Duration};

fn account(root: &str, dir: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{root}\0{dir}")))
}

fn vault(root: &str, dir: &str) -> Result<keyring::Entry, String> {
    if root.is_empty()
        || dir.is_empty()
        || root.contains('\0')
        || dir.contains('\0')
        || dir == "@web"
        || dir.starts_with("@manual/")
    {
        return Err("请选择 Java 服务".into());
    }
    keyring::Entry::new("dev.local.devpilot.metrics", &account(root, dir))
        .map_err(|_| "无法打开系统凭据库".into())
}

fn token(raw: &str) -> Result<&str, String> {
    let raw = raw.trim_matches(' ');
    let value = match raw.split_once(' ') {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("Bearer") => {
            rest.trim_start_matches(' ')
        }
        _ => raw,
    };
    let body = value.trim_end_matches('=');
    if body.is_empty()
        || value.eq_ignore_ascii_case("Bearer")
        || !body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
    {
        return Err("请填写有效的指标令牌，不含换行或其他请求头".into());
    }
    Ok(value)
}

// Prior versions stored bare tokens for Bearer. A colon cannot occur in a
// validated token, so the mode and token can share one atomic keyring write.
const RAW_PREFIX: &str = "raw:";
struct Credential {
    raw: bool,
    value: String,
}
impl Credential {
    fn mode(&self) -> &'static str {
        if self.raw {
            "raw"
        } else {
            "bearer"
        }
    }
    fn header(&self) -> Result<HeaderValue, String> {
        let mut header = if self.raw {
            HeaderValue::from_str(&self.value)
        } else {
            HeaderValue::from_str(&format!("Bearer {}", self.value))
        }
        .map_err(|_| "指标令牌格式无效，请重新配置")?;
        header.set_sensitive(true);
        Ok(header)
    }
}

fn load(entry: &keyring::Entry) -> Result<Option<Credential>, String> {
    match entry.get_password() {
        Ok(saved) => {
            let raw = saved.strip_prefix(RAW_PREFIX);
            Ok(Some(Credential {
                raw: raw.is_some(),
                value: token(raw.unwrap_or(&saved))?.to_owned(),
            }))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法从系统凭据库读取指标令牌".into()),
    }
}

// Only the mode crosses back to the settings page.
pub fn auth(root: &str, dir: &str, op: &str, args: &Value) -> Result<Value, String> {
    if !cfg!(any(windows, target_os = "macos")) {
        return Err("此平台暂不支持保存指标令牌".into());
    }
    configure(&vault(root, dir)?, op, args).map(|mode| json!(mode))
}

fn configure(entry: &keyring::Entry, op: &str, args: &Value) -> Result<&'static str, String> {
    match op {
        "metrics_auth_status" => Ok(load(entry)?.as_ref().map_or("none", Credential::mode)),
        "metrics_auth_save" => {
            let raw = match args["mode"].as_str() {
                Some("raw") => true,
                Some("bearer") => false,
                _ => return Err("请选择指标认证方式".into()),
            };
            let value = match args.get("token") {
                Some(v) => token(v.as_str().unwrap_or_default())?.to_owned(),
                None => load(entry)?.ok_or("请填写指标令牌")?.value,
            };
            let saved = if raw {
                format!("{RAW_PREFIX}{value}")
            } else {
                value
            };
            entry
                .set_password(&saved)
                .map_err(|_| "无法将指标令牌保存到系统凭据库")?;
            Ok(if raw { "raw" } else { "bearer" })
        }
        "metrics_auth_clear" => match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok("none"),
            Err(_) => Err("无法从系统凭据库清除指标令牌".into()),
        },
        _ => Err("无效的指标认证操作".into()),
    }
}

pub fn read(pid: u32, port: u16, root: &str, dir: &str) -> Result<Value, String> {
    let saved = if cfg!(any(windows, target_os = "macos")) {
        load(&vault(root, dir)?)?
    } else {
        None
    };
    fetch(pid, port, saved.as_ref())
}

fn fetch(pid: u32, port: u16, auth: Option<&Credential>) -> Result<Value, String> {
    let ip = crate::local_listener::metrics_address(port, pid)
        .ok_or("无法确认此端口属于当前 JVM，请核对服务策略中的监控端口")?;
    let url = format!("http://{}/actuator/prometheus", SocketAddr::new(ip, port));
    let authorization = auth.map(Credential::header).transpose()?;
    let response = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .and_then(|c| {
            let mut request = c.get(url).header("Accept", "text/plain; version=0.0.4");
            if let Some(header) = authorization {
                request = request.header(AUTHORIZATION, header);
            }
            request.send()
        })
        .map_err(|_| "无法读取本机指标，请检查管理端口及服务状态")?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let hint = match status {
            401 | 403 if auth.is_none() => "请在「服务策略」中配置指标接口认证",
            401 => "请检查「服务策略」中的指标认证方式及令牌是否已过期",
            403 => "请确认当前令牌有权读取指标端点",
            _ => "请核对指标端点及访问权限",
        };
        return Err(format!("HTTP {status}，{hint}"));
    }
    const MAX: u64 = 4 * 1024 * 1024;
    let mut body = String::new();
    response
        .take(MAX + 1)
        .read_to_string(&mut body)
        .map_err(|_| "无法读取指标文本")?;
    if body.len() as u64 > MAX {
        return Err("指标响应超过 4 MB，已停止本次采集".into());
    }
    let lines: Vec<_> = body
        .lines()
        .filter(|l| {
            [
                "http_server_requests_seconds_",
                "hikaricp_",
                "jdbc_connections_",
                "druid_",
                "jvm_buffer_memory_used_bytes",
                "jdbc_query_seconds_",
                "mybatis_mapper_seconds_",
                "sql_execution_seconds_",
            ]
            .iter()
            .any(|prefix| l.starts_with(prefix))
                && !l.split('{').next().unwrap_or_default().ends_with("_bucket")
                && !auth.is_some_and(|c| l.contains(&c.value))
        })
        .collect();
    if lines.is_empty()
        && !body
            .lines()
            .any(|l| l.starts_with("# HELP ") || l.starts_with("# TYPE "))
    {
        return Err("未收到 Prometheus 文本，请确认已开放指标端点".into());
    }
    Ok(json!(lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn credentials_are_scoped_and_never_returned_by_settings() {
        assert_ne!(account("/a", "app"), account("/b", "app"));
        assert_ne!(account("/a", "app"), account("/a", "admin"));
        assert_ne!(account("/a", "bc"), account("/ab", "c"));
        let entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let status = || configure(&entry, "metrics_auth_status", &Value::Null).unwrap();
        let save = |s: &str| {
            configure(
                &entry,
                "metrics_auth_save",
                &json!({"mode":"bearer", "token":s}),
            )
        };
        let switch = |mode: &str| configure(&entry, "metrics_auth_save", &json!({"mode":mode}));
        assert_eq!(status(), "none");
        assert!(switch("raw").is_err());
        entry.set_password("legacy-token").unwrap();
        assert_eq!(status(), "bearer");
        assert_eq!(switch("raw").unwrap(), "raw");
        assert_eq!(status(), "raw");
        let header = load(&entry).unwrap().unwrap().header().unwrap();
        assert!(header.is_sensitive());
        assert_eq!(header, "legacy-token");
        assert!(switch("unsupported").is_err());
        assert_eq!(switch("bearer").unwrap(), "bearer");
        assert_eq!(
            load(&entry).unwrap().unwrap().header().unwrap(),
            "Bearer legacy-token"
        );
        assert_eq!(save("  bEaReR   demo.a_b-9~+/== ").unwrap(), "bearer");
        for raw in [
            "",
            "Bearer ",
            "Bearer Bearer demo",
            "demo\r\nX: bad",
            "demo two",
            "=abc",
        ] {
            assert!(!save(raw).unwrap_err().contains("demo"));
        }
        assert_eq!(load(&entry).unwrap().unwrap().value, "demo.a_b-9~+/==");
        assert_eq!(
            configure(
                &entry,
                "metrics_auth_save",
                &json!({"mode":"raw","token":"Bearer replacement"})
            )
            .unwrap(),
            "raw"
        );
        assert_eq!(
            load(&entry).unwrap().unwrap().header().unwrap(),
            "replacement"
        );
        for _ in 0..2 {
            assert_eq!(
                configure(&entry, "metrics_auth_clear", &Value::Null).unwrap(),
                "none"
            );
            assert_eq!(status(), "none");
        }
    }

    #[test]
    fn local_prometheus_is_owned_and_never_redirected() {
        let saved = Some(false);
        let raw = Some(true);
        for (status, mode, hint) in [
            ("200 OK", None, ""),
            ("200 OK", saved, ""),
            ("200 OK", raw, ""),
            ("302 Found", raw, "HTTP 302"),
            ("302 Found", saved, "HTTP 302"),
            ("401 Unauthorized", None, "请在「服务策略」"),
            ("401 Unauthorized", saved, "已过期"),
            ("403 Forbidden", saved, "有权读取"),
            ("404 Not Found", None, "HTTP 404"),
        ] {
            let credential = mode.map(|raw| Credential {
                raw,
                value: "dp-example-only".into(),
            });
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = socket.local_addr().unwrap().port();
            let pid = std::process::id();
            assert!(fetch(pid + 1, port, credential.as_ref()).is_err());
            let worker = std::thread::spawn(move || {
                let mut s = socket.accept().unwrap().0;
                let mut headers = BufReader::new(&s).lines().map(Result::unwrap);
                assert!(headers
                    .next()
                    .unwrap()
                    .starts_with("GET /actuator/prometheus "));
                let auth: Vec<_> = headers
                    .take_while(|l| !l.is_empty())
                    .filter(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                    .collect();
                if let Some(raw) = mode {
                    assert_eq!(auth.len(), 1);
                    assert!(auth[0].ends_with(if raw {
                        ": dp-example-only"
                    } else {
                        ": Bearer dp-example-only"
                    }));
                } else {
                    assert!(auth.is_empty());
                }
                let mut data = String::from("hikaricp_connections_active 5\nother_metric 9\n");
                if mode.is_some() {
                    let value = "dp-example-only";
                    data.push_str(&format!("jdbc_connections_max{{label=\"{value}\"}} 2\n"));
                }
                write!(
                    s,
                    "HTTP/1.1 {status}\r\nLocation: /login\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
            });
            let result = fetch(pid, port, credential.as_ref());
            if status.starts_with('2') {
                assert_eq!(result.unwrap(), json!(["hikaricp_connections_active 5"]));
            } else {
                let message = result.unwrap_err();
                assert!(message.contains(&status[..3]) && message.contains(hint));
                assert!(!message.contains("dp-example-only"));
            }
            worker.join().unwrap();
        }
    }
}
