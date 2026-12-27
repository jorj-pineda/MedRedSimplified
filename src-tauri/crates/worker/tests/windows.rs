//! Tries ways out of the worker on Windows after it read a document. Each one must work without
//! the sandbox, or the test fails. Nothing here contacts another computer or opens a browser, so
//! there is no test for DNS: Windows answers for its own name even in the sandbox.
#![cfg(windows)]

mod common;

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::net::{TcpListener, UdpSocket};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

use common::*;
use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
use worker::client::Worker;

/// Long enough for a message that was sent on this computer to arrive.
const ARRIVAL: Duration = Duration::from_secs(2);

/// Starting a worker goes through the settings of the container. That can fail while a test deletes
/// some of them.
static SETTINGS: RwLock<()> = RwLock::new(());

fn try_route(profile: &str, route: &str, target: &str) -> ExitStatus {
    let pdf = fixture("discharge-summary.pdf");
    if profile == SANDBOX {
        let mut worker = {
            let _unchanged = SETTINGS.read();
            start_probe(profile, route, target).unwrap()
        };
        assert!(!worker.open(pdf).unwrap()[0].lines.is_empty());
        worker.draw(0).unwrap();
        return worker.finish().unwrap();
    }
    let mut probe = Unchecked::start(profile, route, target);
    assert!(!probe.open(pdf)[0].lines.is_empty());
    probe.draw(0);
    probe.finish().unwrap()
}

fn works_without_sandbox(route: &str, target: &str) {
    let code = try_route("none", route, target).code();
    assert_eq!(code, WORKED, "control: {route} {target}");
}

fn is_blocked(route: &str, target: &str) {
    let code = try_route(SANDBOX, route, target).code();
    assert_eq!(code, BLOCKED, "sandbox: {route} {target}");
}

/// The error does not name the sandbox, so the test must also show that nothing arrived.
fn fails(route: &str, target: &str) {
    let code = try_route(SANDBOX, route, target).code();
    eprintln!("in the sandbox: {route} ended with {code:?}");
    assert!(code == BLOCKED || code == FAILED, "{route}: {code:?}");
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

/// The control must arrive once, and the sandboxed try must not.
fn arrives_only_without_sandbox(route: &str, target: &str, count: &AtomicUsize, code: Option<i32>) {
    works_without_sandbox(route, target);
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 1, "control: {route}");
    assert_eq!(
        try_route(SANDBOX, route, target).code(),
        code,
        "sandbox: {route}"
    );
    thread::sleep(ARRIVAL);
    assert_eq!(count.load(Ordering::SeqCst), 1, "sandbox: {route}");
}

#[test]
fn the_probe_works_in_the_sandbox() {
    assert_eq!(try_route(SANDBOX, "nothing", "").code(), WORKED);
}

#[test]
fn tcp() {
    let (address, count) = server();
    // The connection never gets an answer, so the error does not name the sandbox.
    arrives_only_without_sandbox("tcp", &address, &count, FAILED);
}

#[test]
fn child_process() {
    let (address, count) = server();
    arrives_only_without_sandbox("child", &format!("http://{address}/"), &count, BLOCKED);
}

#[test]
fn shell() {
    let (address, count) = server();
    arrives_only_without_sandbox("shell", &format!("http://{address}/"), &count, BLOCKED);
}

#[test]
fn udp() {
    let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
    receiver.set_read_timeout(Some(ARRIVAL)).unwrap();
    let address = receiver.local_addr().unwrap().to_string();
    works_without_sandbox("udp", &address);
    assert_eq!(receiver.recv(&mut [0; 64]).unwrap(), 9);
    // Windows may report success for a message that it drops.
    let code = try_route(SANDBOX, "udp", &address).code();
    eprintln!("in the sandbox: udp ended with {code:?}");
    assert!(receiver.recv(&mut [0; 64]).is_err());
}

/// Many programs let new processes inherit their open files.
#[test]
fn does_not_inherit_other_files() {
    let file = File::open(fixture_path("lab-report.txt")).unwrap();
    let handle = file.as_raw_handle();
    // SAFETY: the handle is valid.
    let changed = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    assert_ne!(changed, 0);
    let number = (handle as usize).to_string();
    works_without_sandbox("inherited-file", &number);
    file.try_clone().unwrap().rewind().unwrap();
    fails("inherited-file", &number);
}

#[test]
fn clipboard() {
    works_without_sandbox("clipboard", "");
    is_blocked("clipboard", "");
}

/// Text in these places would stay on the computer after the worker ends.
#[test]
fn own_storage() {
    is_blocked("own-folder", "");
    works_without_sandbox("own-folder", "");
    let file = std::env::var("LOCALAPPDATA").unwrap() + r"\medred-worker-test";
    std::fs::remove_file(file).expect("the control wrote no file");

    let key = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppContainer\Storage\io.github.jorj-pineda.medred-simplified.worker\test";
    is_blocked("own-settings", key);
    let _changing = SETTINGS.write();
    works_without_sandbox("own-settings", key);
    let name: Vec<u16> = key.encode_utf16().chain([0]).collect();
    // SAFETY: the name ends in a zero.
    assert_eq!(
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr()) },
        0
    );
}

/// A rule for "Everyone" does not include containers.
#[test]
fn starts_from_a_folder_that_only_names_everyone() {
    let folder = std::env::temp_dir().join(format!("medred-worker-folder-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let copies = [Path::new(env!("CARGO_BIN_EXE_medred-worker")), &library()].map(|file| {
        let copy = folder.join(file.file_name().unwrap());
        std::fs::copy(file, &copy).unwrap();
        let user = std::env::var("USERNAME").unwrap() + ":F";
        let mut command = Command::new("icacls");
        command
            .arg(&copy)
            .args(["/inheritance:r", "/grant", "*S-1-1-0:RX", &user]);
        let result = command.output().unwrap();
        assert!(result.status.success(), "{result:?}");
        copy
    });
    let mut worker = Worker::start(&copies[0], &copies[1]).unwrap();
    assert!(!worker.open(fixture("lab-report.pdf")).unwrap().is_empty());
    worker.finish().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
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

/// The model file needs this rule. A program or a library needs the right to run it as well.
#[test]
fn can_get_the_right_to_read_a_file_but_not_to_run_it() {
    let path = std::env::temp_dir().join(format!("medred-readable-{}", std::process::id()));
    std::fs::write(&path, "Invented").unwrap();
    let target = path.to_str().unwrap();
    is_blocked("read-file", target);
    worker::let_worker_read(&path).unwrap();
    assert_eq!(try_route(SANDBOX, "read-file", target).code(), WORKED);

    let result = Command::new("icacls").arg(&path).output().unwrap();
    let rules = String::from_utf8_lossy(&result.stdout).into_owned();
    // "(I)" marks the rules that the file got from its folder.
    let new: Vec<_> = rules
        .lines()
        .filter(|line| line.contains(":(") && !line.contains("(I)"))
        .collect();
    assert!(
        new.len() == 1 && new[0].trim_end().ends_with(":(R)"),
        "{rules}"
    );
    std::fs::remove_file(path).unwrap();
}
