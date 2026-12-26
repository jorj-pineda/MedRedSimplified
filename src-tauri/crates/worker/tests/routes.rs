//! Tries every way out of the worker after it read a document. Each one must work without the
//! sandbox, or the test fails. Nothing here contacts another computer or opens a browser.
#![cfg(target_os = "macos")]

mod common;

use std::ffi::{CString, c_char};
use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use common::*;
use worker::sandbox;

/// Long enough for a message that was sent on this computer to arrive.
const ARRIVAL: Duration = Duration::from_millis(500);

const BROWSER_SERVICES: [&str; 5] = [
    "com.apple.lsd.openurl",
    "com.apple.lsd.open",
    "com.apple.lsd.mapdb",
    "com.apple.coreservices.launchservicesd",
    "com.apple.coreservices.appleevents",
];

fn try_route(profile: &str, route: &str, target: &str) -> ExitStatus {
    let pdf = fixture("discharge-summary.pdf");
    if profile == sandbox::PROFILE {
        let mut worker = start_probe(profile, route, target).unwrap();
        let pages = worker.open(pdf).unwrap();
        assert!(!pages[0].lines.is_empty());
        worker.draw(0).unwrap();
        return worker.finish().unwrap();
    }
    try_unchecked(profile, route, target)
}

fn try_unchecked(profile: &str, route: &str, target: &str) -> ExitStatus {
    let pdf = fixture("discharge-summary.pdf");
    let mut probe = Unchecked::start(profile, route, target);
    assert!(!probe.open(pdf)[0].lines.is_empty());
    probe.draw(0);
    probe.finish().unwrap()
}

fn works_without_sandbox(route: &str, target: &str) {
    let result = try_route("none", route, target);
    assert_eq!(result.code(), WORKED, "control: {route} {target}");
}

fn is_blocked(route: &str, target: &str) {
    let result = try_route(sandbox::PROFILE, route, target);
    assert_eq!(result.code(), BLOCKED, "sandbox: {route} {target}");
}

/// The app takes away the port that leads to every service, so this error does not name the
/// sandbox. The second part gives the port back, and then the sandbox refuses.
fn service_is_blocked(service: &str) {
    let result = try_route(sandbox::PROFILE, "mach-service", service);
    assert_eq!(result.code(), FAILED, "without the port: {service}");
    let result = try_unchecked(sandbox::PROFILE, "mach-service", service);
    assert_eq!(result.code(), BLOCKED, "sandbox: {service}");
}

/// Answers web requests on this computer, and counts connections.
fn server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let count = Arc::new(AtomicUsize::new(0));
    let counter = count.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            counter.fetch_add(1, Ordering::SeqCst);
            let _ = stream.read(&mut [0; 1024]);
            let _ = stream.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n");
        }
    });
    (address, count)
}

#[test]
fn tcp() {
    let (address, count) = server();
    works_without_sandbox("tcp", &address);
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    is_blocked("tcp", &address);
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn udp() {
    let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
    receiver.set_read_timeout(Some(ARRIVAL)).unwrap();
    let address = receiver.local_addr().unwrap().to_string();
    works_without_sandbox("udp", &address);
    assert_eq!(receiver.recv(&mut [0; 64]).unwrap(), 9);
    is_blocked("udp", &address);
    assert!(receiver.recv(&mut [0; 64]).is_err());
}

#[test]
fn child_process() {
    let (address, count) = server();
    let url = format!("http://{address}/");
    works_without_sandbox("child", &url);
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    is_blocked("child", &url);
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 1);

    works_without_sandbox("fork", "");
    is_blocked("fork", "");
}

/// The system resolver answers for `localhost` itself, so the control needs no internet.
#[test]
fn dns() {
    works_without_sandbox("dns", "localhost");
    // The resolver reports its own error, which does not name the sandbox.
    let result = try_route(sandbox::PROFILE, "dns", "localhost");
    assert_eq!(result.code(), FAILED);

    let resolver = "/var/run/mDNSResponder";
    works_without_sandbox("unix-socket", resolver);
    is_blocked("unix-socket", resolver);
}

/// Checks the services that open links and start apps. It does not open a link.
#[test]
fn browser_services() {
    for service in BROWSER_SERVICES {
        works_without_sandbox("mach-service", service);
        service_is_blocked(service);
    }
}

/// Goes through the same Apple library that opens links, but only asks which app would open one.
#[test]
fn browser_library() {
    let link = "https://example.com/?text=synthetic";
    works_without_sandbox("browser-for-link", link);
    let result = try_route(sandbox::PROFILE, "browser-for-link", link);
    eprintln!("in the sandbox: {result}");
    // Apple's library may crash when its service is missing, which also blocks the route.
    assert!(result.code() == FAILED || result.signal().is_some());
}

/// Writes to a clipboard with its own name, and reads it from another process.
#[test]
fn clipboard() {
    works_without_sandbox("mach-service", "com.apple.pasteboard.1");
    service_is_blocked("com.apple.pasteboard.1");

    let name = format!("medred-worker-test-{}", std::process::id());
    let arrived = || try_route("none", "read-clipboard", &name).code() == WORKED;
    works_without_sandbox("write-clipboard", &name);
    assert!(arrived());
    let result = try_route(sandbox::PROFILE, "write-clipboard", &name);
    // Apple's library may also crash when its service is missing.
    assert!(result.code() == FAILED || result.signal().is_some());
    assert!(!arrived());
}

/// Darwin notifications carry 64 bits to every program on this computer.
#[test]
fn notifications() {
    unsafe extern "C" {
        fn notify_register_check(name: *const c_char, token: *mut i32) -> u32;
        fn notify_get_state(token: i32, state: *mut u64) -> u32;
        fn notify_set_state(token: i32, state: u64) -> u32;
    }
    let name = format!("medred-worker-test.synthetic.{}", std::process::id());
    let text = CString::new(name.as_str()).unwrap();
    let mut token = 0;
    // SAFETY: both pointers are valid during the call.
    assert_eq!(
        unsafe { notify_register_check(text.as_ptr(), &mut token) },
        0
    );
    // Returns what arrived, and clears it.
    let received = || {
        let mut state = 0;
        // SAFETY: the pointer is valid during the call.
        unsafe {
            assert_eq!(notify_get_state(token, &mut state), 0);
            assert_eq!(notify_set_state(token, 0), 0);
        }
        state
    };
    // The probe spells "SYNTHETI" with its 64 bits.
    let sent = u64::from_be_bytes(*b"SYNTHETI");
    works_without_sandbox("notification", &name);
    assert_eq!(received(), sent);
    // The sandbox alone does not block this.
    let result = try_unchecked(sandbox::PROFILE, "notification", &name);
    assert_eq!((result.code(), received()), (WORKED, sent));
    let result = try_route(sandbox::PROFILE, "notification", &name);
    assert_eq!((result.code(), received()), (FAILED, 0));
}

/// Shows that the other tests find more than a missing network.
#[test]
fn blocking_only_the_network_leaves_other_routes_open() {
    let profile = "(version 1)(allow default)(deny network*)";
    let try_it = |route: &str, target: &str| try_route(profile, route, target).code();
    let (address, count) = server();
    assert_eq!(try_it("tcp", &address), BLOCKED);
    assert_eq!(try_it("udp", &address), BLOCKED);
    // The child starts, but it has no network either.
    assert_eq!(try_it("child", &format!("http://{address}/")), FAILED);
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert_eq!(try_it("unix-socket", "/var/run/mDNSResponder"), BLOCKED);

    assert_eq!(try_it("fork", ""), WORKED);
    for service in BROWSER_SERVICES {
        assert_eq!(try_it("mach-service", service), WORKED, "{service}");
    }
    let link = "https://example.com/?text=synthetic";
    assert_eq!(try_it("browser-for-link", link), WORKED);
    let clipboard = format!("medred-worker-test-network-{}", std::process::id());
    assert_eq!(try_it("write-clipboard", &clipboard), WORKED);
    assert_eq!(try_it("read-clipboard", &clipboard), WORKED);
    let file = fixture_path("lab-report.txt");
    assert_eq!(try_it("read-file", file.to_str().unwrap()), WORKED);
    let file = std::env::temp_dir().join(format!("worker-network-{}", std::process::id()));
    assert_eq!(try_it("write-file", file.to_str().unwrap()), WORKED);
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn files() {
    let path = fixture_path("lab-report.txt");
    works_without_sandbox("read-file", path.to_str().unwrap());
    is_blocked("read-file", path.to_str().unwrap());

    let path = std::env::temp_dir().join(format!("medred-worker-test-{}", std::process::id()));
    works_without_sandbox("write-file", path.to_str().unwrap());
    std::fs::remove_file(&path).expect("the control wrote no file");
    is_blocked("write-file", path.to_str().unwrap());
    assert!(!path.exists());
}
