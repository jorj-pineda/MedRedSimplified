//! Test program: starts like the worker, reads one document, then tries one way out.
//!
//! Arguments: the PDFium library, a sandbox profile or `none`, a route, and its target. With the
//! profile of the worker, it starts exactly like the worker.
//! The exit code is the result, because the pipe carries only worker messages.

use std::ffi::{CString, c_char, c_void};
use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr;

use extraction::PdfReader;
use worker::protocol::{Request, Response};
use worker::{sandbox, serve};

/// The tests look for this number.
const NOTIFICATION: u64 = 0x5359_4e54_4845_5449;

const WORKED: i32 = 10;
/// macOS refused permission.
const BLOCKED: i32 = 11;
/// It failed in a way that does not name the sandbox as the cause.
const FAILED: i32 = 12;

pub fn main() {
    run().unwrap();
}

fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let library = Path::new(&args[1]);
    let reader = if args[2] == sandbox::PROFILE {
        serve::prepare(library)
    } else {
        let reader = PdfReader::load(library).unwrap();
        if args[2] != "none" && !start_other_sandbox(&args[2]) {
            serve::refuse(Response::SandboxFailed);
        }
        reader
    };

    Response::Ready.write(&mut io::stdout())?;
    let mut open = Vec::new();
    for _ in 0..2 {
        if let Some(request) = Request::read(&mut io::stdin())? {
            serve::answer(&reader, request, &mut open).write(&mut io::stdout())?;
        }
    }

    let result = try_route(&args[3], &args[4]);
    std::process::exit(match result {
        Ok(()) => WORKED,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => BLOCKED,
        Err(error) => {
            eprintln!("{}: {error}", args[3]);
            FAILED
        }
    })
}

fn start_other_sandbox(profile: &str) -> bool {
    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> i32;
    }
    let profile = CString::new(profile).unwrap();
    let mut message = ptr::null_mut();
    // SAFETY: both pointers are valid during the call. The message leaks.
    unsafe { sandbox_init(profile.as_ptr(), 0, &mut message) == 0 }
}

fn try_route(route: &str, target: &str) -> io::Result<()> {
    match route {
        "nothing" => Ok(()),
        "tcp" => TcpStream::connect(target)?.write_all(b"synthetic"),
        "udp" => UdpSocket::bind("127.0.0.1:0")?
            .send_to(b"synthetic", target)
            .map(|_| ()),
        "dns" => (target, 80).to_socket_addrs().map(|_| ()),
        "unix-socket" => UnixStream::connect(target).map(|_| ()),
        "child" => run_curl(target),
        "fork" => fork(),
        "mach-service" => look_up(target),
        "notification" => notify(target),
        "write-clipboard" => write_clipboard(target),
        "read-clipboard" => read_clipboard(target),
        "browser-for-link" => find_browser(target),
        "read-file" => File::open(target).map(|_| ()),
        "write-file" => std::fs::write(target, "synthetic"),
        "inherited-file" => is_open(target.parse().unwrap()),
        _ => panic!("unknown route"),
    }
}

fn run_curl(url: &str) -> io::Result<()> {
    let status = Command::new("/usr/bin/curl")
        .args(["--silent", "--max-time", "4", "--noproxy", "*", url])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("started, then {status}")))
    }
}

fn fork() -> io::Result<()> {
    // SAFETY: the new process ends at once.
    match unsafe { libc::fork() } {
        -1 => Err(io::Error::last_os_error()),
        0 => unsafe { libc::_exit(0) },
        _ => Ok(()),
    }
}

fn is_open(file: i32) -> io::Result<()> {
    // SAFETY: this only reads a flag.
    if unsafe { libc::fcntl(file, libc::F_GETFD) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Connects to a system service without sending it anything.
fn look_up(service: &str) -> io::Result<()> {
    const NOT_PRIVILEGED: i32 = 1100;
    unsafe extern "C" {
        static bootstrap_port: u32;
        fn bootstrap_look_up(bootstrap: u32, name: *const c_char, service: *mut u32) -> i32;
    }
    let name = CString::new(service).unwrap();
    let mut port = 0;
    // SAFETY: both pointers are valid during the call.
    match unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &mut port) } {
        0 => Ok(()),
        NOT_PRIVILEGED => Err(ErrorKind::PermissionDenied.into()),
        code => Err(io::Error::other(format!("bootstrap error {code}"))),
    }
}

/// Sends 64 bits to every program that listens for this name.
fn notify(name: &str) -> io::Result<()> {
    unsafe extern "C" {
        fn notify_register_check(name: *const c_char, token: *mut i32) -> u32;
        fn notify_set_state(token: i32, state: u64) -> u32;
        fn notify_post(name: *const c_char) -> u32;
    }
    let name = CString::new(name).unwrap();
    let mut token = -1;
    // SAFETY: the pointers are valid during the calls.
    let results = unsafe {
        [
            notify_register_check(name.as_ptr(), &mut token),
            notify_set_state(token, NOTIFICATION),
            notify_post(name.as_ptr()),
        ]
    };
    if results == [0; 3] {
        Ok(())
    } else {
        Err(io::Error::other(format!("notification errors {results:?}")))
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
    fn PasteboardCreate(name: *const c_void, pasteboard: *mut *const c_void) -> i32;
    fn PasteboardClear(pasteboard: *const c_void) -> i32;
    fn PasteboardSynchronize(pasteboard: *const c_void) -> u32;
    fn PasteboardPutItemFlavor(
        pasteboard: *const c_void,
        item: *const c_void,
        kind: *const c_void,
        data: *const c_void,
        flags: u32,
    ) -> i32;
    fn PasteboardGetItemCount(pasteboard: *const c_void, count: *mut usize) -> i32;
}

const UTF8: u32 = 0x0800_0100;

fn check(status: i32) -> io::Result<()> {
    match status {
        0 => Ok(()),
        code => Err(io::Error::other(format!("clipboard error {code}"))),
    }
}

/// Opens a clipboard with its own name, so that the tests leave the user's clipboard alone. The
/// same Apple service holds both.
fn open_clipboard(name: &str) -> io::Result<*const c_void> {
    let name = CString::new(name).unwrap();
    let mut clipboard = ptr::null();
    // SAFETY: the pointers are valid during the calls. The results leak, but the process ends next.
    unsafe {
        let name = CFStringCreateWithCString(ptr::null(), name.as_ptr(), UTF8);
        check(PasteboardCreate(name, &mut clipboard))?;
    }
    Ok(clipboard)
}

fn write_clipboard(name: &str) -> io::Result<()> {
    let clipboard = open_clipboard(name)?;
    let text = b"synthetic";
    // SAFETY: as in `open_clipboard`. The item is only a number that names it.
    unsafe {
        check(PasteboardClear(clipboard))?;
        let kind = c"public.utf8-plain-text".as_ptr();
        let kind = CFStringCreateWithCString(ptr::null(), kind, UTF8);
        let data = CFDataCreate(ptr::null(), text.as_ptr(), text.len() as isize);
        let item = ptr::without_provenance(1);
        check(PasteboardPutItemFlavor(clipboard, item, kind, data, 0))
    }
}

/// Fails if the clipboard is empty. Empties it.
fn read_clipboard(name: &str) -> io::Result<()> {
    let clipboard = open_clipboard(name)?;
    let mut count = 0;
    // SAFETY: as in `open_clipboard`.
    unsafe {
        PasteboardSynchronize(clipboard);
        check(PasteboardGetItemCount(clipboard, &mut count))?;
        check(PasteboardClear(clipboard))?;
    }
    if count == 0 {
        return Err(io::Error::other("the clipboard is empty"));
    }
    Ok(())
}

/// Asks macOS which app would open a link. This does not open it.
fn find_browser(url: &str) -> io::Result<()> {
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateWithBytes(
            allocator: *const c_void,
            bytes: *const u8,
            length: isize,
            encoding: u32,
            base: *const c_void,
        ) -> *const c_void;
        fn LSCopyDefaultApplicationURLForURL(
            url: *const c_void,
            roles: u32,
            error: *mut *const c_void,
        ) -> *const c_void;
    }
    const ALL_ROLES: u32 = u32::MAX;
    // SAFETY: the pointers are valid during the calls. The results leak, but the process ends next.
    let app = unsafe {
        let url = CFURLCreateWithBytes(
            ptr::null(),
            url.as_ptr(),
            url.len() as isize,
            UTF8,
            ptr::null(),
        );
        LSCopyDefaultApplicationURLForURL(url, ALL_ROLES, ptr::null_mut())
    };
    if app.is_null() {
        return Err(io::Error::other("found no app for links"));
    }
    Ok(())
}
