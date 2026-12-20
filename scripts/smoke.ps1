# Run from the repository root with pwsh -File scripts/smoke.ps1
$ErrorActionPreference = 'Stop'
node --check src-tauri/tests/ui.js
if($LASTEXITCODE) { throw 'Invalid desktop test script' }
$gradle = Get-ChildItem "$HOME\.gradle\wrapper\dists\gradle-8.7-bin\*\gradle-8.7\bin\gradle.bat" | Select-Object -First 1
if (!$gradle) { $gradle = Get-Item (Get-Command gradle.bat).Source }
$base = Join-Path (Get-Location) ('src-tauri\target\smoke ' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $base | Out-Null
$env:DP_TEST_ROOT = $base
$env:npm_config_audit='false'
$env:npm_config_offline='true'
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $base 'profile'
foreach ($port in 47831,47832,47833,47834,47835) {
    $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$port)
    try { $listener.Start() } finally { $listener.Stop() }
}
Push-Location $base
try {
    "include 'alpha','beta'" | Set-Content -Encoding ascii settings.gradle
    ('@call "' + $gradle.FullName + '" --offline --no-daemon %*') | Set-Content -Encoding ascii gradlew.bat
    @"
subprojects {
    apply plugin: 'java'
    tasks.register('bootJar', Jar) {
        from sourceSets.main.output
        archiveFileName = 'app.jar'
        manifest { attributes('Main-Class': 'DemoApplication') }
    }
}
"@ | Set-Content -Encoding ascii build.gradle
    foreach ($name in 'alpha','beta') {
        New-Item -Type Directory "$name\src\main\java" | Out-Null
        @"
import java.net.*;
@interface SpringBootApplication {}
@SpringBootApplication
public class DemoApplication {
    public static void main(String[] args) throws Exception {
        var server = com.sun.net.httpserver.HttpServer.create(new InetSocketAddress("127.0.0.1",Integer.getInteger("dp.port")),2);
        server.createContext("/actuator/prometheus", exchange -> {
            byte[] data = ("http_server_requests_seconds_count{method=\"GET\",uri=\"/demo\",status=\"200\"} 2\n"
                + "http_server_requests_seconds_sum{method=\"GET\",uri=\"/demo\",status=\"200\"} 0.75\n"
                + "hikaricp_connections_active{pool=\"test-db\"} 9\nhikaricp_connections_max{pool=\"test-db\"} 10\n").getBytes();
            exchange.sendResponseHeaders(200,data.length);
            try(var out = exchange.getResponseBody()){out.write(data);}
        });
        try {
            System.out.println("Starting DemoApplication");
            server.start();
            System.out.println("slow sql 405 millis. SELECT * FROM demo WHERE id=1234");
            System.out.println("ENV_" + System.getenv("DP_ENV"));
            Thread.sleep(1650);
            System.out.println("INFO DemoApplication -Started DemoApplication in 1.65 seconds (process running for 1.8)");
            System.out.println("DEV_PILOT_OK " + ProcessHandle.current().pid());
            System.err.println("STDERR_OK");
            while(true){System.out.println("heartbeat");Thread.sleep(1000);}
        } finally { server.stop(0); }
    }
}
"@ | Set-Content -Encoding ascii "$name\src\main\java\DemoApplication.java"
    }
    New-Item -Type Directory web | Out-Null
    'class DemoUtil { public static void main(String[] args) {} }' | Set-Content -Encoding ascii web/DemoUtil.java
    New-Item -Type Directory 'custom service' | Out-Null
    'console.log(process.argv[2]);setTimeout(()=>console.log("CUSTOM_READY"),1250);if(process.argv[2]==="after edit"){setTimeout(()=>console.error("2026/12/20 14:57:02 Misaki Shop starting on :47835"),3500);setTimeout(async()=>(await import("node:net")).createServer(s=>s.end()).listen(47835,"127.0.0.1"),5300)}setInterval(()=>{},1000)' | Set-Content -Encoding ascii 'custom service/local server.js'
    '{"name":"local-web","scripts":{"dev":"node server.js"}}' | Set-Content -Encoding ascii web/package.json
    @'
console.log('\x1b[2K\x1b[1A\x1b[G[8%] setup')
console.log('\x1b[2K\x1b[G[51%] building')
console.log('WARN [main] {"orderId":9223372036854775807,"items":["<b>literal</b>",{}]}')
console.error('2026/12/20 14:43:05 Misaki Shop starting on :8080')
console.log('LONG_LINE_'+'x'.repeat(1024))
require('http').createServer((q,s)=>s.end('ok')).listen(47833,'127.0.0.1',()=>{
  setTimeout(()=>console.log('ERROR  Failed to compile with 2 errors'),1400)
  setTimeout(()=>console.log('  App running at:\nWEB_READY'),3100)
})
'@ | Set-Content -Encoding ascii web/server.js
    .\gradlew.bat :alpha:bootJar :beta:bootJar
    if($LASTEXITCODE) { throw 'Fixture build failed' }
} finally { Pop-Location }
npm.cmd run build
if($LASTEXITCODE) { throw 'UI build failed' }
cargo run --manifest-path src-tauri/Cargo.toml --release --features smoke
if($LASTEXITCODE) { throw 'Desktop test failed' }
$result = Get-Content -Raw (Join-Path $base result.txt)
$result
if(!$result.Trim().EndsWith("PASS")) { throw 'Desktop checks did not pass' }
$javaLogs = Get-ChildItem -Path "$base/override-logs" -Recurse -File -Filter '*.log'
$webLogs = Get-ChildItem -Path "$base/global-logs" -Recurse -File -Filter '*.log'
if (!($javaLogs | Select-String -SimpleMatch 'DEV_PILOT_OK') -or !($webLogs | Select-String -SimpleMatch 'WEB_READY')) {throw 'Missing log files'}
if (($webLogs | Select-String -SimpleMatch 'DEV_PILOT_OK') -or ($javaLogs | Select-String -SimpleMatch 'WEB_READY')) {throw 'Wrong log destination'}
Write-Output 'Global and per-project disk logs verified'
foreach ($port in 47831,47832,47833,47834,47835) {
    $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$port)
    try { $listener.Start(); Write-Output "Released $port" } finally { $listener.Stop() }
}
cargo build --manifest-path src-tauri/Cargo.toml --release

