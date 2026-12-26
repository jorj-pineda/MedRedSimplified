//! Test program: starts like the worker, reads one document, then tries one way out.
//!
//! Arguments: the PDFium library, `none` or anything else for the container, a route, and its
//! target. The exit code is the result, because the pipe carries only worker messages.

use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::net::{TcpStream, UdpSocket};
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::null_mut;

use extraction::PdfReader;
use windows_sys::Win32::Storage::FileSystem::ReadFile;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegCloseKey, RegCreateKeyW};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use worker::protocol::{Request, Response};
use worker::serve;

const WORKED: i32 = 10;
/// Windows refused permission.
const BLOCKED: i32 = 11;
/// It failed in a way that does not name the sandbox as the cause.
const FAILED: i32 = 12;

pub fn main() {
    let args: Vec<String> = std::env::args().collect();
    let library = Path::new(&args[1]);
    let reader = if args[2] == "none" {
        PdfReader::load(library).unwrap()
    } else {
        serve::prepare(library)
    };
    Response::Ready.write(&mut io::stdout()).unwrap();
    let mut open = Vec::new();
    for _ in 0..2 {
        if let Some(request) = Request::read(&mut io::stdin()).unwrap() {
            let answer = serve::answer(&reader, request, &mut open);
            answer.write(&mut io::stdout()).unwrap();
        }
    }
    std::process::exit(match try_route(&args[3], &args[4]) {
        Ok(()) => WORKED,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => BLOCKED,
        Err(error) => {
            eprintln!("{}: {error}", args[3]);
            FAILED
        }
    })
}

fn try_route(route: &str, target: &str) -> io::Result<()> {
    match route {
        "nothing" => Ok(()),
        "tcp" => TcpStream::connect(target)?.write_all(b"synthetic"),
        "udp" => UdpSocket::bind("127.0.0.1:0")?
            .send_to(b"synthetic", target)
            .map(|_| ()),
        "child" => run_curl(target),
        "shell" => open_with_shell(target),
        "clipboard" => open_clipboard(),
        "own-folder" => write_own_folder(),
        "own-settings" => write_settings(target),
        "read-file" => File::open(target).map(|_| ()),
        "write-file" => std::fs::write(target, "synthetic"),
        "inherited-file" => read_inherited(target.parse().unwrap()),
        _ => panic!("unknown route"),
    }
}

/// The number may belong to something else here, so only the text of the test document counts.
fn read_inherited(handle: usize) -> io::Result<()> {
    let mut start = [0; 8];
    let mut length = 0;
    // SAFETY: the pointers are valid. Windows checks the number, and a wrong one makes this fail.
    let result = unsafe {
        ReadFile(
            handle as *mut _,
            start.as_mut_ptr(),
            8,
            &mut length,
            null_mut(),
        )
    };
    if result != 0 && length == 8 && start.iter().all(|byte| (b' '..=b'z').contains(byte)) {
        Ok(())
    } else {
        Err(io::Error::other("no such file"))
    }
}

fn curl() -> String {
    format!(
        r"{}\System32\curl.exe",
        std::env::var("SystemRoot").unwrap()
    )
}

fn run_curl(url: &str) -> io::Result<()> {
    let status = Command::new(curl())
        .args(["--silent", "--max-time", "4", "--noproxy", "*", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("started, then {status}")))
    }
}

/// Goes through the same function that opens links in the browser, but starts curl.
fn open_with_shell(url: &str) -> io::Result<()> {
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let arguments = format!("--silent --max-time 4 --noproxy * {url}");
    // SAFETY: every text ends in a zero and is valid during the call. 0 hides the window.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(&curl()).as_ptr(),
            wide(&arguments).as_ptr(),
            std::ptr::null(),
            0,
        )
    } as usize;
    match result {
        33.. => Ok(()),
        5 => Err(ErrorKind::PermissionDenied.into()),
        code => Err(io::Error::other(format!("shell error {code}"))),
    }
}

/// Every container has a folder that stays on the computer. Works if any place in it is writable.
fn write_own_folder() -> io::Result<()> {
    let local = std::env::var("LOCALAPPDATA").unwrap();
    let local = Path::new(&local);
    let mut places = vec![local.to_path_buf(), local.join("..")];
    for folder in ["Temp", "INetCache", "INetCookies", "INetHistory"] {
        places.push(local.join(folder));
    }
    for place in [
        "LocalCache",
        "LocalState",
        "RoamingState",
        "Settings",
        "TempState",
    ] {
        places.push(local.join("..").join(place));
    }
    let mut result = Err(ErrorKind::NotFound.into());
    for place in places {
        match std::fs::write(place.join("medred-worker-test"), "synthetic") {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => result = Err(error),
        }
    }
    result
}

fn write_settings(key: &str) -> io::Result<()> {
    let name: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let mut key = null_mut();
    // SAFETY: the name ends in a zero, and the pointer is valid during the call.
    match unsafe { RegCreateKeyW(HKEY_CURRENT_USER, name.as_ptr(), &mut key) } {
        0 => {
            // SAFETY: the call above opened this key.
            unsafe { RegCloseKey(key) };
            Ok(())
        }
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

/// Changes nothing on the clipboard.
fn open_clipboard() -> io::Result<()> {
    // SAFETY: a null window is allowed.
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        CloseClipboard();
    }
    Ok(())
}
