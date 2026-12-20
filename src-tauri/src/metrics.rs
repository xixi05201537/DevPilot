//! Fetch only from the JVM's own loopback listener on a blocking worker.
use serde_json::{json, Value};
use std::{io::Read, net::SocketAddr, time::Duration};

pub fn read(pid: u32, port: u16) -> Result<Value, String> {
    let ip = crate::local_listener::metrics_address(port, pid)
        .ok_or("无法确认此端口属于当前 JVM，请核对服务策略中的监控端口")?;
    let url = format!("http://{}/actuator/prometheus", SocketAddr::new(ip, port));
    let response = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .and_then(|c| {
            c.get(url)
                .header("Accept", "text/plain; version=0.0.4")
                .send()
        })
        .map_err(|_| "无法读取本机指标，请检查管理端口及服务状态")?;
    if !response.status().is_success() {
        return Err(format!(
            "HTTP {}，请核对指标端点及访问权限",
            response.status().as_u16()
        ));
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
    use std::{io::Write, net::TcpListener};
    #[test]
    fn local_prometheus_is_owned_and_never_redirected() {
        for status in ["200 OK", "302 Found", "403 Forbidden"] {
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = socket.local_addr().unwrap().port();
            let pid = std::process::id();
            assert!(read(pid + 1, port).is_err());
            let worker = std::thread::spawn(move || {
                let mut s = socket.accept().unwrap().0;
                let mut buf = [0; 4096];
                let n = s.read(&mut buf).unwrap();
                assert!(buf[..n].starts_with(b"GET /actuator/prometheus "));
                let data = "hikaricp_connections_active 5\nother_metric 9\n";
                write!(
                    s,
                    "HTTP/1.1 {status}\r\nLocation: /login\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
            });
            let result = read(pid, port);
            if status.starts_with('2') {
                assert_eq!(result.unwrap(), json!(["hikaricp_connections_active 5"]));
            } else {
                assert!(result.unwrap_err().contains(&status[..3]));
            }
            worker.join().unwrap();
        }
    }
}
