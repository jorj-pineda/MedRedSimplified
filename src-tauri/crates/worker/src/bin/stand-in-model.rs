//! Test program: a process that answers like the one with the language model, without a model.
//! Its argument says how it starts, and each text says what to do.

use std::io::Write;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

#[cfg(target_os = "macos")]
static SERVICES: AtomicU32 = AtomicU32::new(0);

fn main() -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            static bootstrap_port: u32;
        }
        // SAFETY: Apple's library sets this number before `main`.
        SERVICES.store(unsafe { bootstrap_port }, Ordering::SeqCst);
    }
    let start = std::env::args().nth(1).unwrap_or_default();
    let load = || match start.as_str() {
        "works" => Ok(()),
        "never loads" => loop {
            thread::park();
        },
        _ => Err(7),
    };
    worker::model::serve(load, |(), text, second_try, is_wanted| match text {
        "wait" => {
            while is_wanted() {
                thread::sleep(Duration::from_millis(5));
            }
            None
        }
        "ignore" => loop {
            thread::park();
        },
        "read a file" => Some(match std::fs::read("/etc/hosts") {
            Ok(_) => "worked".to_string(),
            Err(error) => format!("{:?}", error.kind()),
        }),
        #[cfg(target_os = "macos")]
        "look up a service" => Some(look_up().to_string()),
        "crash" => std::process::abort(),
        "wrong message" => {
            // `Ready` again.
            std::io::stdout().write_all(&[1, 0, 0, 0, 0]).unwrap();
            None
        }
        "too long" => Some("a".repeat(100_000)),
        _ => is_wanted().then(|| format!("{text} {second_try}")),
    })
}

/// Asks for the clipboard service without sending it anything. Returns the error of the system.
#[cfg(target_os = "macos")]
fn look_up() -> i32 {
    unsafe extern "C" {
        fn bootstrap_look_up(from: u32, name: *const std::ffi::c_char, service: *mut u32) -> i32;
    }
    // The number of the port before the program lost it.
    let port = SERVICES.load(Ordering::SeqCst);
    let mut service = 0;
    // SAFETY: both pointers are valid during the call.
    unsafe { bootstrap_look_up(port, c"com.apple.pasteboard.1".as_ptr(), &mut service) }
}
