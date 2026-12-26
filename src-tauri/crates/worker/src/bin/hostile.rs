//! Test program: a worker that a harmful PDF has taken over, or one that was built wrong.
//! Its only argument says what it does.

use std::io::{self, Read, Write};
use std::thread;
use std::time::Duration;

use extraction::PageImage;
use worker::protocol::Response;

fn main() {
    let action = std::env::args().nth(1).unwrap();
    #[cfg(target_os = "macos")]
    if action == "gives its pipes to a child" {
        // SAFETY: the child only waits. It ends when the test closes the pipe.
        if unsafe { libc::fork() } == 0 {
            let _ = io::stdin().read(&mut [0]);
            return;
        }
    }
    // On Windows, the app starts this program in the sandbox.
    #[cfg(target_os = "macos")]
    assert!(worker::sandbox::start());
    if action == "never gets ready" {
        wait_forever();
    }
    Response::Ready.write(&mut io::stdout()).unwrap();
    match action.as_str() {
        "gives its pipes to a child" | "reads nothing" => {}
        "answers slowly" => {
            // An answer of 100 bytes that would take 10 seconds.
            read_header();
            send(&[3, 100, 0, 0, 0]);
            for _ in 0..100 {
                thread::sleep(Duration::from_millis(100));
                send(&[0]);
            }
        }
        "sends an unknown answer" => {
            read_header();
            send(&[9, 0, 0, 0, 0]);
        }
        "sends the wrong answer" => {
            read_header();
            let image = PageImage {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            };
            Response::Image(image).write(&mut io::stdout()).unwrap();
        }
        "fills its memory" => {
            // It stops at 1 GB, so that a broken limit does not slow the computer down.
            let mut blocks = Vec::new();
            for _ in 0..100 {
                blocks.push(std::hint::black_box(vec![1u8; 10_000_000]));
            }
            wait_forever();
        }
        "writes to stderr" => {
            read_header();
            eprintln!("SYNTHETIC DOCUMENT TEXT");
            return;
        }
        _ => panic!("unknown action"),
    }
    wait_forever();
}

fn read_header() {
    io::stdin().read_exact(&mut [0; 5]).unwrap();
}

fn send(bytes: &[u8]) {
    let mut output = io::stdout();
    if output
        .write_all(bytes)
        .and_then(|()| output.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}

fn wait_forever() -> ! {
    loop {
        thread::park();
    }
}
