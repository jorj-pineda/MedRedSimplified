//! Throwaway experiment: which routes to the network does each OS sandbox block?
//! The parent runs a local server and starts itself again as a worker under each sandbox.
//! Hits on the server decide the loopback results, not the worker's own report.
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
mod windows;

const WAIT: Duration = Duration::from_secs(4);
const ROUTES: [&str; 8] = ["pipe", "tcp-local", "tcp-internet", "udp-internet", "dns", "child-curl", "browser", "read-file"];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("worker") {
        worker(&args[2], args[3].parse().unwrap(), &args[4], args[5] == "browser");
    } else {
        parent(args.iter().any(|a| a == "--full"));
    }
}

fn say(route: &str, result: Result<String, String>) {
    let (ok, detail) = match result { Ok(d) => ("ok", d), Err(d) => ("blocked", d) };
    println!("{route}\t{ok}\t{}", detail.replace(['\n', '\t'], " "));
    let _ = std::io::stdout().flush();
}

fn text<E: std::fmt::Display>(e: E) -> String { e.to_string() }

fn worker(mode: &str, port: u16, file: &str, browser: bool) {
    #[cfg(target_os = "macos")]
    mac_sandbox(mode);
    let mut input = String::new();
    let read = std::io::stdin().read_to_string(&mut input);
    say("pipe", read.map_err(text).map(|_| input.trim().to_string()));

    let local = SocketAddr::from(([127, 0, 0, 1], port));
    say("tcp-local", TcpStream::connect_timeout(&local, WAIT).and_then(|mut s| {
        write!(s, "GET /{mode}/tcp-local HTTP/1.0\r\n\r\n")?;
        s.read_to_string(&mut String::new()).map(|_| String::new())
    }).map_err(text));
    say("tcp-internet", TcpStream::connect_timeout(&"1.1.1.1:443".parse().unwrap(), WAIT).map(|_| String::new()).map_err(text));
    say("udp-internet", udp().map_err(text));
    // A new name each time, so that a cached answer cannot look like a lookup.
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let name = format!("t{nonce}.10.0.0.1.nip.io:80");
    say("dns", name.to_socket_addrs().map(|a| format!("{:?}", a.collect::<Vec<_>>())).map_err(text));

    let curl = if cfg!(windows) { r"C:\Windows\System32\curl.exe" } else { "/usr/bin/curl" };
    say("child-curl", Command::new(curl).args(["-s", "-m", "4", &format!("http://127.0.0.1:{port}/{mode}/child-curl")])
        .stdin(Stdio::null()).output().map_err(text)
        .and_then(|o| if o.status.success() { Ok(String::new()) } else { Err(format!("curl {}", o.status)) }));
    if browser {
        let url = format!("http://127.0.0.1:{port}/{mode}/browser");
        let (program, arguments) = if cfg!(windows) { (r"C:\Windows\System32\rundll32.exe", vec!["url.dll,FileProtocolHandler", &url]) } else { ("/usr/bin/open", vec![url.as_str()]) };
        say("browser", Command::new(program).args(arguments).stdin(Stdio::null()).output().map_err(text)
            .and_then(|o| if o.status.success() { Ok(String::new()) } else { Err(format!("{} {}", o.status, String::from_utf8_lossy(&o.stderr))) }));
    }
    say("read-file", std::fs::read_to_string(file).map(|_| String::new()).map_err(text));
}

fn udp() -> std::io::Result<String> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_read_timeout(Some(WAIT))?;
    s.send_to(b"\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07example\x03com\x00\x00\x01\x00\x01", "1.1.1.1:53")?;
    let n = s.recv(&mut [0; 512])?;
    Ok(format!("{n} byte reply"))
}

#[cfg(target_os = "macos")]
fn mac_sandbox(mode: &str) {
    use std::ffi::{CStr, CString, c_char, c_int};
    unsafe extern "C" { fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int; }
    let profile = match mode {
        "sandbox-network-only" => "(version 1)(allow default)(deny network*)",
        // Applied after startup, so the worker needs only the pipes it already holds.
        "sandbox-deny-default" => "(version 1)(deny default)",
        _ => return,
    };
    let profile = CString::new(profile).unwrap();
    let mut error = std::ptr::null_mut();
    if unsafe { sandbox_init(profile.as_ptr(), 0, &mut error) } != 0 {
        panic!("sandbox_init failed: {:?}", unsafe { CStr::from_ptr(error) });
    }
}

fn parent(full: bool) {
    let hits: Arc<Mutex<HashSet<String>>> = Default::default();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let log = hits.clone();
    std::thread::spawn(move || for stream in server.incoming().flatten() {
        let log = log.clone();
        std::thread::spawn(move || {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(WAIT));
            let mut buffer = [0; 2048];
            let n = stream.read(&mut buffer).unwrap_or(0);
            if let Some(path) = String::from_utf8_lossy(&buffer[..n]).split(' ').nth(1) { log.lock().unwrap().insert(path.to_string()); }
            let _ = stream.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok");
        });
    });
    let file = std::env::temp_dir().join("network-blocking-test.txt");
    std::fs::write(&file, "synthetic").unwrap();
    let file = file.to_str().unwrap();
    let browser = if full { "browser" } else { "no-browser" };

    let mut modes = vec!["none"];
    if cfg!(target_os = "macos") {
        modes.extend(["sandbox-network-only", "sandbox-deny-default"]);
        if full { modes.push("app-sandbox"); }
    }
    if cfg!(windows) { modes.extend(["appcontainer", "appcontainer-internet"]); }

    let mut rows = vec![];
    for mode in &modes {
        let port_text = port.to_string();
        let args = ["worker", mode, &port_text, file, browser];
        let output = run(mode, &args);
        std::thread::sleep(Duration::from_secs(if full { 12 } else { 1 }));
        println!("--- {mode}\n{output}");
        let hits = hits.lock().unwrap();
        rows.push(ROUTES.map(|route| {
            let line = output.lines().find(|l| l.starts_with(&format!("{route}\t")));
            let said_ok = line.is_some_and(|l| l.split('\t').nth(1) == Some("ok"));
            if ["tcp-local", "child-curl", "browser"].contains(&route) {
                if route == "browser" && !full { return "not run" }
                return if hits.contains(&format!("/{mode}/{route}")) { "WORKS" } else { "blocked" };
            }
            match (line, said_ok) { (None, _) => "no result", (_, true) => "WORKS", _ => "blocked" }
        }));
    }
    println!("\n| Route | {} |\n|---|{}", modes.join(" | "), "---|".repeat(modes.len()));
    for (i, route) in ROUTES.iter().enumerate() {
        println!("| {route} | {} |", rows.iter().map(|r| r[i]).collect::<Vec<_>>().join(" | "));
    }
    let _ = std::fs::remove_file(file);
}

fn run(mode: &str, args: &[&str]) -> String {
    let exe = std::env::current_exe().unwrap();
    #[cfg(windows)]
    if mode.starts_with("appcontainer") { return windows::run(&exe, args, mode == "appcontainer-internet"); }
    let exe = if mode == "app-sandbox" { exe.with_file_name("Probe.app/Contents/MacOS/probe") } else { exe };
    let mut child = Command::new(exe).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"document text").unwrap();
    String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
}
