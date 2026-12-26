//! Runs workers that do not follow the rules. The app must refuse them, or stop them in time.
mod common;

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use worker::client::{Limits, Worker, WorkerError};

const HOSTILE: &str = env!("CARGO_BIN_EXE_hostile");
const SHORT: Duration = Duration::from_millis(500);
/// Much longer than `SHORT`, and much shorter than `PATIENT`.
const SOON: Duration = Duration::from_secs(5);

fn hostile(action: &str) -> Command {
    #[cfg(windows)]
    worker::let_worker_read(Path::new(HOSTILE)).unwrap();
    let mut command = Command::new(HOSTILE);
    command.arg(action);
    command
}

/// Gives up only on one step, so that a slow start cannot confuse a test.
fn start_hostile(action: &str, limit: impl Fn(&mut Limits)) -> Worker {
    let mut limits = PATIENT;
    limit(&mut limits);
    Worker::start_command(hostile(action), limits).unwrap()
}

/// Fails the test instead of waiting forever.
fn soon<T: Send + 'static>(action: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(action()));
    receiver
        .recv_timeout(SOON)
        .expect("the app waited too long")
}

#[cfg(target_os = "macos")]
#[test]
fn refuses_a_worker_that_only_claims_to_have_a_sandbox() {
    let result = start_probe("none", "fork", "").err();
    assert_eq!(result, Some(WorkerError::SandboxFailed));
}

#[cfg(target_os = "macos")]
#[test]
fn refuses_every_sandbox_with_a_hole() {
    let refused = |profile: &str| {
        let result = start_probe(profile, "fork", "").err();
        assert_eq!(result, Some(WorkerError::SandboxFailed), "{profile}");
    };
    // The worker's old check of itself accepted this one.
    refused(
        "(version 1)(allow default)(deny file-read-data (literal \"/private/etc/hosts\"))\
         (deny network-outbound (remote tcp \"localhost:9\"))",
    );
    refused("(version 1)(allow default)(deny network*)");
    // Only the operations that nobody thought of are open here.
    refused(
        "(version 1)(allow default)(deny file* network* mach* process*)\
         (allow file-read-data (subpath \"/System/Library/Fonts\"))",
    );
    // It answers "denied" to everything, like a check that no longer works.
    refused("(version 1)(deny default)");

    // A space makes the probe treat this as another profile, but it is the same one.
    let same = format!("{} ", SANDBOX);
    assert!(start_probe(&same, "fork", "").is_ok());
    for hole in [
        "file-read-data",
        "file-read-data (subpath \"/Users\")",
        "file-read-data (literal \"/private/etc/hosts\")",
        "file-write-data",
        "file-write-data (subpath \"/private/tmp\")",
        "file-write-create",
        "network-outbound",
        "network-inbound",
        "network-bind",
        "mach-lookup",
        "mach-lookup (global-name \"com.apple.lsd.openurl\")",
        "mach-lookup (global-name \"com.apple.pasteboard.1\")",
        "mach-lookup (global-name \"com.apple.system.notification_center\")",
        // Open, except for the examples that the app asks about.
        "file-read-data)(deny file-read-data (subpath \"/Users\") (subpath \"/private\")",
        "file-write-data)(deny file-write-data (subpath \"/private\")",
        "mach-lookup)(deny mach-lookup (global-name \"com.apple.lsd.openurl\") \
         (global-name \"com.apple.pasteboard.1\") \
         (global-name \"com.apple.system.notification_center\")",
        "process-fork",
        "process-exec*",
    ] {
        refused(&format!("{same}(allow {hole})"));
    }
}

#[cfg(target_os = "macos")]
/// The child has no sandbox, and it could read the document from the same pipe.
#[test]
fn refuses_a_worker_that_shares_its_pipes() {
    let command = hostile("gives its pipes to a child");
    let result = Worker::start_command(command, PATIENT).err();
    assert_eq!(result, Some(WorkerError::SandboxFailed));
}

#[test]
fn stops_a_worker_that_never_gets_ready() {
    let result = soon(|| {
        let limits = Limits {
            start: SHORT,
            ..PATIENT
        };
        Worker::start_command(hostile("never gets ready"), limits).err()
    });
    assert_eq!(result, Some(WorkerError::TimedOut));
}

#[test]
fn stops_a_worker_that_does_not_read_or_answer() {
    // The first PDF does not fit in a pipe, so sending it never ends. The second one fits.
    for size in [4 * 1024 * 1024, 10] {
        let mut worker = start_hostile("reads nothing", |limits| limits.open = SHORT);
        let pid = worker.pid;
        soon(move || {
            let result = worker.open(vec![0; size]).err();
            assert_eq!(result, Some(WorkerError::TimedOut));
            assert!(!is_running(pid));
            assert_eq!(worker.draw(0).err(), Some(WorkerError::Stopped));
        });
    }
    let mut worker = start_hostile("reads nothing", |limits| limits.draw = SHORT);
    let result = soon(move || worker.draw(0).err());
    assert_eq!(result, Some(WorkerError::TimedOut));
}

#[test]
fn stops_a_worker_that_uses_too_much_memory() {
    let mut worker = start_hostile("fills its memory", |limits| limits.memory = 300_000_000);
    let result = soon(move || worker.open(Vec::new()).err());
    assert_eq!(result, Some(WorkerError::Stopped));
}

/// Each byte arrives in time, but the whole answer does not.
#[test]
fn stops_a_worker_that_answers_slowly() {
    let mut worker = start_hostile("answers slowly", |limits| limits.open = SHORT);
    let result = soon(move || worker.open(Vec::new()).err());
    assert_eq!(result, Some(WorkerError::TimedOut));
}

#[test]
fn stops_a_worker_that_breaks_the_protocol() {
    for action in ["sends an unknown answer", "sends the wrong answer"] {
        let mut worker = start_hostile(action, |_| {});
        let pid = worker.pid;
        soon(move || {
            assert_eq!(worker.open(Vec::new()).err(), Some(WorkerError::Stopped));
            // The worker would wait forever, so only the app can have stopped it.
            assert!(!is_running(pid), "{action}");
            assert_eq!(worker.open(Vec::new()).err(), Some(WorkerError::Stopped));
        });
    }
}

#[test]
fn finishing_does_not_wait_for_a_worker_that_stays() {
    let worker = start_hostile("reads nothing", |limits| limits.finish = SHORT);
    let pid = worker.pid;
    let error = soon(move || worker.finish()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(!is_running(pid));
}

#[test]
fn cancelling_works_while_the_app_waits_for_the_end() {
    let worker = start_hostile("reads nothing", |_| {});
    let canceller = worker.canceller();
    let finish = thread::spawn(move || worker.finish());
    thread::sleep(SHORT);
    let time = Instant::now();
    soon(move || canceller.cancel());
    let status = soon(move || finish.join().unwrap()).unwrap();
    #[cfg(target_os = "macos")]
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&status),
        Some(libc::SIGKILL)
    );
    #[cfg(windows)]
    assert_eq!(status.code(), Some(1));
    assert!(time.elapsed() < Duration::from_secs(1));
}

#[test]
fn hides_what_the_worker_prints() {
    let run_app = |program: &str, argument: &Path| {
        Command::new(env!("CARGO_BIN_EXE_parent"))
            .arg(program)
            .arg(argument)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let output = run_app(HOSTILE, Path::new("writes to stderr"));
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(printed.ends_with("finished\n"), "the worker did not run");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}
