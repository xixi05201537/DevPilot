use std::{fs, path::PathBuf, time::Duration};
use tauri::{AppHandle, Manager};

pub fn report() -> PathBuf {
    PathBuf::from(std::env::var_os("DP_TEST_ROOT").expect("set DP_TEST_ROOT")).join("result.txt")
}

#[tauri::command]
pub fn done(app: AppHandle, text: String) {
    fs::write(report(), text).unwrap();
    app.exit(0)
}
pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let window = app.get_webview_window("main").unwrap();
    window.hide()?;
    let root = report().parent().unwrap().to_owned();
    assert!(root.join("alpha/build/libs/app.jar").is_file());
    let model = std::net::TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/v1", model.local_addr()?);
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Read, Write};
        for request in 0..3 {
            let (mut stream, _) = model.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let headers = headers.to_lowercase();
            assert!(headers.starts_with("post /v1/responses "));
            assert!(headers.contains("authorization: bearer dp-test-only"));
            let len = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut buf = vec![0; len];
            reader.read_exact(&mut buf).unwrap();
            let body = String::from_utf8(buf).unwrap();
            assert_eq!(body.contains("DEV_PILOT_OK"), request == 1);
            assert_eq!(body.contains("STDERR_OK"), request == 2);
            assert!(!body.contains("ENV_ok"));
            if request == 1 {
                assert!(!body.contains("DEV_PILOT_OK "));
            }
            let reply = r#"{"output":[{"type":"message","content":[{"type":"output_text","text":"MODEL_OK"}]}]}"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",reply.len()).unwrap();
        }
    });
    let js = include_str!("../tests/ui.js")
        .replace("__TEST_PATH__", &serde_json::to_string(&root)?)
        .replace("__MODEL_URL__", &serde_json::to_string(&url)?);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        window.eval(js).unwrap();
    });
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(260));
        done(handle, "TIMEOUT".into());
    });
    Ok(())
}

#[tauri::command]
pub fn mini_check(app: AppHandle) -> Result<(), String> {
    use tauri::Emitter;
    if !crate::desktop::HAS_TRAY.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("tray not registered".into());
    }
    if app
        .state::<crate::desktop::Shortcut>()
        .0
        .lock()
        .unwrap()
        .is_empty()
    {
        return Err("global shortcut registration failed".into());
    }
    let mini = app
        .get_webview_window("mini")
        .ok_or("missing mini window")?;
    mini.emit("mini-open", ()).map_err(|e| e.to_string())?;
    mini.eval(r#"setTimeout(()=>{
   const row=[...document.querySelectorAll('.quick-row')].find(r=>r.querySelector('b').textContent==='alpha')
   if(row){localStorage.setItem('mini-check','ok');row.querySelector('[title="启动"]').click()}
 },300)"#).map_err(|e|e.to_string())
}

#[tauri::command]
pub async fn probe(app: AppHandle, stage: String) -> Result<(), String> {
    if matches!(
        stage.as_str(),
        "crash" | "uncrash" | "broken" | "repair" | "change_again" | "source"
    ) {
        let file = report()
            .parent()
            .unwrap()
            .join("alpha/src/main/java/DemoApplication.java");
        let code = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let next = match stage.as_str() {
            "crash" => code.replace(
                r#"System.out.println("Starting DemoApplication");"#,
                r#"if(System.currentTimeMillis()>0) throw new RuntimeException("INTENTIONAL");"#,
            ),
            "uncrash" => code.replace(
                r#"if(System.currentTimeMillis()>0) throw new RuntimeException("INTENTIONAL");"#,
                r#"System.out.println("Starting DemoApplication");"#,
            ),
            "broken" => format!("{code}\nBROKEN_JAVA\n"),
            "repair" => code
                .replace("BROKEN_JAVA", "// repaired")
                .replace("SMART_REBUILD_OK", "LIVE_REBUILD_OK"),
            "change_again" => format!("{code}\n// new edit during build\n"),
            _ => code.replace("STDERR_OK", "SMART_REBUILD_OK"),
        };
        return fs::write(file, next).map_err(|e| e.to_string());
    }
    if stage == "detached" {
        let log = app
            .webview_windows()
            .into_iter()
            .find(|(key, _)| key.starts_with("log-"))
            .ok_or("missing detached window")?
            .1;
        log.eval(
            r#"const checkLog = setInterval(()=>{
            if(document.querySelector('.standalone .output')?.innerText.includes('DEV_PILOT_OK')){
                clearInterval(checkLog); localStorage.setItem('log-check','ok');
            }
        },100)"#,
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    if stage == "close_log" {
        let (label, log) = app
            .webview_windows()
            .into_iter()
            .find(|(key, _)| key.starts_with("log-"))
            .ok_or("missing detached window")?;
        log.close().map_err(|e| e.to_string())?;
        return tauri::async_runtime::spawn_blocking(move || {
            for _ in 0..50 {
                if app.get_webview_window(&label).is_none() {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err("detached window still exists".into())
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    tauri::async_runtime::spawn_blocking(move || test_mcp(&stage).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
fn test_mcp(stage: &str) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::{json, Value};
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };
    let root = report().parent().unwrap().to_path_buf();
    let key = fs::read_to_string(root.join("mcp.key"))?;
    let post = |body: Value,
                auth: &str,
                origin: &str,
                expected: u16|
     -> Result<Value, Box<dyn std::error::Error>> {
        let mut stream = TcpStream::connect("127.0.0.1:47834")?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let b = body.to_string();
        write!(stream,"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:47834\r\nAuthorization: Bearer {auth}\r\n{origin}Accept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",b.len())?;
        let mut res = String::new();
        stream.read_to_string(&mut res)?;
        let (status, payload) = res.split_once("\r\n\r\n").ok_or("bad HTTP")?;
        if !status.starts_with(&format!("HTTP/1.1 {expected} ")) {
            return Err(format!("unexpected HTTP status: {:?}", status.lines().next()).into());
        }
        if expected != 200 {
            return Ok(Value::Null);
        }
        let v: Value = serde_json::from_str(payload)?;
        Ok(v["result"].clone())
    };
    let call = |name: &str, args: Value| {
        post(
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":name,"arguments":args}}),
            &key,
            "",
            200,
        )
    };
    let args = json!({"project":root,"service":"alpha"});
    if stage == "empty" {
        let result = call("list_projects", json!({}))?;
        if result["structuredContent"]["projects"] != json!([])
            || call("start_service", args)?["isError"] != true
        {
            return Err("project grant bypass".into());
        }
    } else if stage == "control" {
        post(json!({}), "invalid", "", 401)?;
        post(json!({}), &key, "Origin: https://example.org\r\n", 403)?;
        let init = post(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
            &key,
            "",
            200,
        )?;
        if init["protocolVersion"] != "2025-06-18" {
            return Err("handshake failed".into());
        }
        post(
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            &key,
            "",
            202,
        )?;
        let tools = post(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            &key,
            "",
            200,
        )?;
        if tools["tools"].as_array().map(Vec::len) != Some(19) {
            return Err("tool discovery failed".into());
        }
        if call("list_directory", json!({"project":root,"path":"../"}))?["isError"] != true {
            return Err("invalid directory accepted".into());
        }
        if call("list_directory", json!({"project":root,"path":"alpha"}))?["isError"] != false {
            return Err("directory failed".into());
        }
        if call("list_services", json!({"project":root}))?["structuredContent"]["services"]
            .as_array()
            .map(Vec::len)
            != Some(2)
        {
            return Err("service discovery failed".into());
        }
        for (tool, params) in [
            (
                "create_group",
                json!({"project":root,"group":"mcp demo","members":"[\"alpha\"]"}),
            ),
            (
                "edit_group",
                json!({"project":root,"group":"mcp demo","title":"mcp renamed","members":"[\"beta\"]"}),
            ),
            (
                "delete_group",
                json!({"project":root,"group":"mcp renamed"}),
            ),
            ("analyze_logs", json!({"project":root,"service":"alpha"})),
        ] {
            let result = call(tool, params)?;
            if result["isError"] != false {
                return Err(format!("{tool} {result}").into());
            }
        }
        if call("start_service", args)?["structuredContent"]["status"]["phase"] != "starting" {
            return Err("MCP start failed".into());
        }
    } else {
        let state = call("service_status", args.clone())?;
        if state["structuredContent"]["status"]["phase"] != "running" {
            return Err("MCP missed service readiness".into());
        }
        let before = state["structuredContent"]["status"]["pid"].clone();
        let logs = call(
            "read_logs",
            json!({"project":root,"service":"alpha","keyword":"DEV_PILOT_OK","limit":1}),
        )?;
        if !logs["structuredContent"]["lines"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains(&before.to_string())
        {
            return Err("logs missing".into());
        }
        if call("wait_ready", args.clone())?["structuredContent"]["ready"] != true
            || call("verify_services", json!({"project":root}))?["structuredContent"]["services"]
                .as_array()
                .is_none()
        {
            return Err("Batch readiness missing".into());
        }
        let first = call("begin_edit", args.clone())?["structuredContent"]["task"].clone();
        let second = call("begin_edit", args.clone())?["structuredContent"]["task"].clone();
        if first == second
            || call("restart_service", args.clone())?["isError"] != true
            || call(
                "control_group",
                json!({"project":root,"group":"new name","action":"restart"}),
            )?["isError"]
                != true
        {
            return Err("edit lock bypass".into());
        }
        for (n, task) in [(1, first), (0, second)] {
            let end = call(
                "end_edit",
                json!({"project":root,"service":"alpha","task":task}),
            )?;
            if end["structuredContent"]["edits"] != n
                || call("service_status", args.clone())?["structuredContent"]["status"]["pid"]
                    != before
            {
                return Err("unexpected unlock or restart".into());
            }
            if n == 1 && call("restart_service", args.clone())?["isError"] != true {
                return Err("second lock lost".into());
            }
        }
        let after =
            call("restart_service", args.clone())?["structuredContent"]["status"]["pid"].clone();
        if before == after || after.is_null() {
            return Err("restart failed".into());
        }
        if call("stop_service", args)?["structuredContent"]["status"]["phase"] != "stopped" {
            return Err("MCP stop failed".into());
        }
        for (action, state) in [("start", "starting"), ("stop", "stopped")] {
            let v = call(
                "control_group",
                json!({"project":root,"group":"new name","action":action}),
            )?;
            let entries = v["structuredContent"]["results"]
                .as_array()
                .ok_or("group command failed")?;
            if entries.len() != 2 || !entries.iter().all(|s| s["status"]["phase"] == state) {
                return Err("group status mismatch".into());
            }
        }
    }
    Ok(())
}
