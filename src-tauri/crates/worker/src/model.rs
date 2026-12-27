//! Runs the language model in a process of its own. `ModelWorker` runs in the app, and `serve` in
//! the worker.
//!
//! The worker gets text whose values are already locked, and returns what the model wrote. The app
//! checks that text as before, so a harmful document that took over the worker still could not show
//! a translation that fails a check.

use std::io::{self, Read, Write};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::client::{WorkerError, stop_reason};
use crate::process::{Input, Output, Process, Services, Timed};
use crate::protocol::{Malformed, invalid, read_frame, write_frame};
use crate::serve::{hide_panics, is_sandboxed, stop};

/// Much more than the longest prompt and the longest answer of the model.
const MAX_TEXT: usize = 64 * 1024;

/// How often the app looks if the reader still wants the translation.
const CHECK: Duration = Duration::from_millis(50);

/// The longest time for each step, and the most memory in bytes.
#[derive(Clone, Copy)]
pub struct Limits {
    pub load: Duration,
    pub answer: Duration,
    /// From the message to stop until the answer. The model stops at its next word, but it reads the
    /// whole prompt first.
    pub stop: Duration,
    pub memory: u64,
}

/// Guesses with a wide margin. On an M1 Pro, loading took 7 to 14 seconds and one answer less
/// than a second. A computer without a GPU needs much longer, and can need a second copy of the model,
/// which has 5.2 GB.
pub const LIMITS: Limits = Limits {
    load: Duration::from_secs(600),
    answer: Duration::from_secs(600),
    stop: Duration::from_secs(30),
    memory: 8_000_000_000,
};

enum Request {
    Write {
        second_try: bool,
        text: String,
    },
    /// Ends the current answer early. Does nothing if there is none.
    Stop,
}

enum Response {
    /// The model is loaded and the sandbox works, so the app may send text.
    Ready,
    SandboxFailed,
    /// The number says why. `load` in the worker chooses it.
    CannotLoad(u8),
    /// Nothing if the model did not finish.
    Answer(Option<String>),
}

#[derive(Debug, PartialEq)]
pub enum ModelWorkerError {
    /// The number that `load` in the worker returned.
    CannotLoad(u8),
    /// The reader did not want the model any more.
    NotWanted,
    Worker(WorkerError),
}

impl Request {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        match self {
            Request::Write { second_try, text } => {
                let payload = [&[u8::from(*second_try)], text.as_bytes()].concat();
                write_frame(output, 1, &payload)
            }
            Request::Stop => write_frame(output, 2, &[]),
        }
    }

    /// Returns nothing when the app has closed the pipe.
    fn read(input: &mut impl Read) -> io::Result<Option<Self>> {
        let limit = |kind| if kind == 1 { 1 + MAX_TEXT as u32 } else { 0 };
        let Some((kind, payload)) = read_frame(input, limit)? else {
            return Ok(None);
        };
        let request = match (kind, payload.as_slice()) {
            (1, [second_try @ (0 | 1), text @ ..]) => Request::Write {
                second_try: *second_try == 1,
                text: as_text(text)?,
            },
            (2, []) => Request::Stop,
            _ => return Err(invalid(Malformed)),
        };
        Ok(Some(request))
    }
}

impl Response {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        match self {
            Response::Ready => write_frame(output, 1, &[]),
            Response::SandboxFailed => write_frame(output, 2, &[]),
            Response::CannotLoad(reason) => write_frame(output, 3, &[*reason]),
            Response::Answer(Some(text)) => write_frame(output, 4, text.as_bytes()),
            Response::Answer(None) => write_frame(output, 5, &[]),
        }
    }

    /// Returns nothing when the worker has stopped.
    fn read(input: &mut impl Read) -> io::Result<Option<Self>> {
        let limit = |kind| match kind {
            3 => 1,
            4 => MAX_TEXT as u32,
            _ => 0,
        };
        let Some((kind, payload)) = read_frame(input, limit)? else {
            return Ok(None);
        };
        let response = match (kind, payload.as_slice()) {
            (1, []) => Response::Ready,
            (2, []) => Response::SandboxFailed,
            (3, [reason]) => Response::CannotLoad(*reason),
            (4, text) => Response::Answer(Some(as_text(text)?)),
            (5, []) => Response::Answer(None),
            _ => return Err(invalid(Malformed)),
        };
        Ok(Some(response))
    }
}

fn as_text(bytes: &[u8]) -> io::Result<String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| invalid(Malformed))
}

/// A process with a loaded model. Dropping it kills the process, which frees the memory.
pub struct ModelWorker {
    process: Process,
    /// Empty until the worker is ready, and after an error.
    input: Option<Input>,
    output: Output,
    limits: Limits,
    pub pid: u32,
}

impl ModelWorker {
    /// Returns once the model is loaded and the system confirms that the sandbox works. Kills the
    /// process as soon as `is_wanted` returns false.
    pub fn start(
        command: Command,
        limits: Limits,
        is_wanted: impl Fn() -> bool + Sync,
    ) -> Result<Self, ModelWorkerError> {
        // On a Mac, the driver of the GPU needs system services while the model loads.
        let (process, input, output) =
            Process::start(command, Services::Keep).map_err(ModelWorkerError::Worker)?;
        // From here on, every early return drops the worker, which kills the process.
        let mut worker = Self {
            pid: process.id(),
            process,
            input: None,
            output,
            limits,
        };
        let process = worker.process.clone();
        let deadline = Instant::now() + limits.load;
        let ready = watch(
            |done| {
                while is_waiting(&done) {
                    if !is_wanted() {
                        return process.kill();
                    }
                }
            },
            || worker.receive(deadline),
        );
        match ready {
            _ if !is_wanted() => return Err(ModelWorkerError::NotWanted),
            Ok(Response::Ready) => {}
            Ok(Response::CannotLoad(reason)) => return Err(ModelWorkerError::CannotLoad(reason)),
            Ok(Response::SandboxFailed) => return Err(WorkerError::SandboxFailed.into()),
            Ok(Response::Answer(_)) => return Err(WorkerError::Stopped.into()),
            Err(error) => return Err(error.into()),
        }
        worker.process.confine(limits.memory)?;
        // Without this pipe, nothing can send text.
        worker.input = Some(input);
        Ok(worker)
    }

    /// Gives locked text to the model and returns what it wrote, or nothing if it did not finish.
    /// Stops early when `is_wanted` returns false. After an error, drop the worker.
    /// It gives no more answers.
    pub fn write(
        &mut self,
        text: &str,
        second_try: bool,
        is_wanted: impl Fn() -> bool + Sync,
    ) -> Result<Option<String>, WorkerError> {
        if text.len() > MAX_TEXT {
            return Ok(None);
        }
        let limits = self.limits;
        let deadline = Instant::now() + limits.answer;
        let process = self.process.clone();
        let mut input = self.input.take().ok_or(WorkerError::Stopped)?;
        let request = Request::Write {
            second_try,
            text: text.to_string(),
        };
        let sent = request.write(&mut Timed::new(&mut input, deadline, &process));
        sent.map_err(|error| stop_reason(&error))?;
        let stop_if_not_wanted = |done: mpsc::Receiver<()>| {
            while is_waiting(&done) {
                if !is_wanted() {
                    let deadline = Instant::now() + limits.stop;
                    let stop = Request::Stop;
                    let sent = stop.write(&mut Timed::new(&mut input, deadline, &process));
                    let left = deadline.saturating_duration_since(Instant::now());
                    if sent.is_err() || done.recv_timeout(left) == Err(RecvTimeoutError::Timeout) {
                        process.kill();
                    }
                    return;
                }
            }
        };
        let answer = watch(stop_if_not_wanted, || self.receive(deadline))?;
        let Response::Answer(text) = answer else {
            return Err(WorkerError::Stopped);
        };
        self.input = Some(input);
        Ok(text)
    }

    /// False after an error. Every later answer would be an error too.
    pub fn is_alive(&self) -> bool {
        self.input.is_some()
    }

    fn receive(&mut self, deadline: Instant) -> Result<Response, WorkerError> {
        match Response::read(&mut Timed::new(&mut self.output, deadline, &self.process)) {
            Ok(response) => response.ok_or(WorkerError::Stopped),
            Err(error) => Err(stop_reason(&error)),
        }
    }
}

impl Drop for ModelWorker {
    fn drop(&mut self) {
        self.process.kill_and_wait();
    }
}

impl From<WorkerError> for ModelWorkerError {
    fn from(error: WorkerError) -> Self {
        Self::Worker(error)
    }
}

/// Runs `watcher` on another thread during `wait`. The channel closes when `wait` returns.
fn watch<T>(watcher: impl FnOnce(mpsc::Receiver<()>) + Send, wait: impl FnOnce() -> T) -> T {
    let (done, is_done) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(move || watcher(is_done));
        let result = wait();
        drop(done);
        result
    })
}

fn is_waiting(done: &mpsc::Receiver<()>) -> bool {
    done.recv_timeout(CHECK) == Err(RecvTimeoutError::Timeout)
}

/// Loads the model, starts the sandbox, and answers until the app closes the pipe. The app sends
/// nothing before it has checked the sandbox.
///
/// `load` returns a number that says why it failed. `write` gets the text, whether this is the second
/// try, and a function that returns false when it should stop early.
pub fn serve<M>(
    load: impl FnOnce() -> Result<M, u8>,
    write: impl Fn(&M, &str, bool, &dyn Fn() -> bool) -> Option<String>,
) -> io::Result<()> {
    hide_panics();
    let model = match load() {
        Ok(model) => model,
        Err(reason) => return Response::CannotLoad(reason).write(&mut io::stdout()),
    };
    // The driver of the GPU needs no more services after this. If it fails, there is no GPU, or the
    // model may still find every program that it needs.
    #[cfg(target_os = "macos")]
    let _ = crate::process::connect_to_gpu_compiler();
    #[cfg(target_os = "macos")]
    let is_cut_off = crate::process::disconnect_running_program_from_services().is_ok();
    #[cfg(windows)]
    let is_cut_off = true;
    if !is_cut_off || !is_sandboxed() {
        return Response::SandboxFailed.write(&mut io::stdout());
    }
    Response::Ready.write(&mut io::stdout())?;

    static WANTED: AtomicBool = AtomicBool::new(false);
    let (sender, requests) = mpsc::channel();
    // Another thread reads, so that a message or a closed pipe can stop the model while it works.
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(request)) = Request::read(&mut input) {
            match request {
                Request::Write { second_try, text } => {
                    WANTED.store(true, Ordering::SeqCst);
                    if sender.send((second_try, text)).is_err() {
                        break;
                    }
                }
                Request::Stop => WANTED.store(false, Ordering::SeqCst),
            }
        }
        // llama.cpp can crash if its cleanup code runs while a model is loaded.
        stop()
    });
    for (second_try, text) in requests {
        let is_wanted = || WANTED.load(Ordering::SeqCst);
        let answer = write(&model, &text, second_try, &is_wanted);
        let answer = answer.filter(|text| text.len() <= MAX_TEXT);
        Response::Answer(answer).write(&mut io::stdout())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_malformed_messages() {
        let frame = |kind: u8, length: u32, payload: &[u8]| {
            let mut bytes = vec![kind];
            bytes.extend(length.to_le_bytes());
            bytes.extend(payload);
            bytes
        };
        for bytes in [
            frame(0, 0, &[]),
            frame(1, 1, &[0]),
            frame(3, 0, &[]),
            frame(3, 2, &[1, 1]),
            // Not text, too long, and cut short.
            frame(4, 2, &[0xFF, 0xFE]),
            frame(4, MAX_TEXT as u32 + 1, &vec![b'a'; MAX_TEXT + 1]),
            frame(4, 5, b"abc"),
            frame(5, 1, &[0]),
            frame(6, 0, &[]),
        ] {
            assert!(Response::read(&mut bytes.as_slice()).is_err());
        }
        for bytes in [
            frame(1, 0, &[]),
            frame(1, 1, &[2]),
            frame(1, 3, &[0, 0xFF, 0xFE]),
            frame(2, 1, &[0]),
            frame(3, 0, &[]),
        ] {
            assert!(Request::read(&mut bytes.as_slice()).is_err());
        }
        assert!(matches!(Response::read(&mut [].as_slice()), Ok(None)));
    }
}
