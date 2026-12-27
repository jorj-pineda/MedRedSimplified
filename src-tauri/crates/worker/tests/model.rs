//! Tests the process that runs the language model, with a program that has no model.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use worker::client::WorkerError;
use worker::model::{LIMITS, Limits, ModelWorker, ModelWorkerError};

const PROGRAM: &str = env!("CARGO_BIN_EXE_stand-in-model");
/// Much longer than each step needs, and much shorter than `LIMITS`.
const SOON: Duration = Duration::from_secs(20);

fn start_with(
    program: &str,
    how: &str,
    limits: Limits,
    is_wanted: impl Fn() -> bool + Sync,
) -> Result<ModelWorker, ModelWorkerError> {
    #[cfg(windows)]
    worker::let_worker_read(Path::new(program)).unwrap();
    let mut command = Command::new(Path::new(program));
    command.arg(how);
    ModelWorker::start(command, limits, is_wanted)
}

fn start(limits: Limits) -> ModelWorker {
    start_with(PROGRAM, "works", limits, || true).unwrap()
}

/// Returns false after a short time, like a reader who leaves the page.
fn leaves_soon() -> impl Fn() -> bool + Sync {
    let start = Instant::now();
    move || start.elapsed() < Duration::from_millis(300)
}

#[test]
fn answers_one_text_after_the_other() {
    let mut model = start(LIMITS);
    let mut write = |text: &str, second| model.write(text, second, || true).unwrap();
    assert_eq!(write("Tome {1}.", false), Some("Tome {1}. false".into()));
    assert_eq!(write("año", true), Some("año true".into()));
    // The answer is too long for a real model, and the text is too long to send.
    assert_eq!(write("too long", false), None);
    assert_eq!(write(&"a".repeat(100_000), false), None);
    assert_eq!(write("again", false), Some("again false".into()));
}

#[test]
fn has_no_access_to_files() {
    let mut model = start(LIMITS);
    let answer = model.write("read a file", false, || true).unwrap().unwrap();
    // Windows has no such file, and the tests of the PDF worker cover the same container.
    let expected = if cfg!(windows) {
        "NotFound"
    } else {
        "PermissionDenied"
    };
    assert_eq!(answer, expected);
}

/// The sandbox alone would answer 1100. This error means that the connection itself is gone.
#[cfg(target_os = "macos")]
#[test]
fn has_no_way_to_system_services() {
    const BROKEN_PIPE: i32 = 32;
    let mut model = start(LIMITS);
    let answer = model.write("look up a service", false, || true);
    assert_eq!(answer, Ok(Some(BROKEN_PIPE.to_string())));
}

#[test]
fn stops_an_answer_and_stays_ready() {
    let mut model = start(LIMITS);
    let begin = Instant::now();
    assert_eq!(model.write("wait", false, leaves_soon()), Ok(None));
    assert!(begin.elapsed() < SOON);
    // The earlier stop does not end this answer.
    let next = model.write("next", false, || true);
    assert_eq!(next, Ok(Some("next false".into())));
}

#[test]
fn kills_a_model_that_does_not_stop() {
    let limits = Limits {
        stop: Duration::from_millis(300),
        ..LIMITS
    };
    let mut model = start(limits);
    let begin = Instant::now();
    let result = model.write("ignore", false, leaves_soon());
    assert_eq!(result, Err(WorkerError::Stopped));
    assert!(begin.elapsed() < SOON);
    assert!(!model.is_alive());
}

#[test]
fn gives_up_on_an_answer_that_never_comes() {
    let limits = Limits {
        answer: Duration::from_millis(300),
        ..LIMITS
    };
    let mut model = start(limits);
    let result = model.write("ignore", false, || true);
    assert_eq!(result, Err(WorkerError::TimedOut));
    assert!(!model.is_alive());
}

#[test]
fn reports_a_model_that_crashes() {
    let mut model = start(LIMITS);
    assert!(model.is_alive());
    let result = model.write("crash", false, || true);
    assert_eq!(result, Err(WorkerError::Stopped));
    assert!(!model.is_alive());
    let result = model.write("next", false, || true);
    assert_eq!(result, Err(WorkerError::Stopped));
}

#[test]
fn refuses_more_answers_after_a_wrong_message() {
    let mut model = start(LIMITS);
    let result = model.write("wrong message", false, || true);
    assert_eq!(result, Err(WorkerError::Stopped));
    assert!(!model.is_alive());
}

#[test]
fn says_why_the_model_did_not_load() {
    let result = start_with(PROGRAM, "fails", LIMITS, || true).err();
    assert_eq!(result, Some(ModelWorkerError::CannotLoad(7)));

    let limits = Limits {
        load: Duration::from_millis(300),
        ..LIMITS
    };
    let result = start_with(PROGRAM, "never loads", limits, || true).err();
    let late = ModelWorkerError::Worker(WorkerError::TimedOut);
    assert_eq!(result, Some(late));
}

#[test]
fn stops_at_once_while_the_model_loads() {
    let begin = Instant::now();
    let is_wanted = AtomicBool::new(true);
    let result = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(300));
            is_wanted.store(false, Ordering::SeqCst);
        });
        let is_wanted = || is_wanted.load(Ordering::SeqCst);
        start_with(PROGRAM, "never loads", LIMITS, is_wanted).err()
    });
    assert_eq!(result, Some(ModelWorkerError::NotWanted));
    assert!(begin.elapsed() < SOON);
}

/// This program says that it is ready, but it has no sandbox.
#[cfg(target_os = "macos")]
#[test]
fn refuses_a_model_without_a_sandbox() {
    let mut command = Command::new("/usr/bin/perl");
    command.args(["-e", r#"$| = 1; print "\x01\0\0\0\0"; sleep 60"#]);
    let result = ModelWorker::start(command, LIMITS, || true).err();
    let refused = ModelWorkerError::Worker(WorkerError::SandboxFailed);
    assert_eq!(result, Some(refused));
}
