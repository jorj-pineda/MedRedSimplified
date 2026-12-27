//! The app's side: start a worker, check its sandbox, send it one document, and stop it.

use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use extraction::{Page, PageImage, PdfError};

use crate::process::{Input, Output, Process, Services, Timed};
use crate::protocol::{Request, Response};

#[derive(Debug, PartialEq)]
pub enum WorkerError {
    CannotStart,
    /// The worker has no sandbox, or the system did not confirm that it blocks every route.
    SandboxFailed,
    /// The worker crashed, was cancelled, used too much memory, or sent a message that makes no sense.
    Stopped,
    TimedOut,
    Pdf(PdfError),
}

/// The longest time for each step, including sending the request and receiving the whole answer, and
/// the most memory in bytes.
#[derive(Clone, Copy)]
pub struct Limits {
    pub start: Duration,
    pub open: Duration,
    pub draw: Duration,
    pub finish: Duration,
    pub memory: u64,
}

/// Guesses with a wide margin: 200 dense pages opened in 8 seconds and 102 MB on an M1 Pro, and the
/// slowest invented document in about 18 seconds.
pub const LIMITS: Limits = Limits {
    start: Duration::from_secs(10),
    open: Duration::from_secs(180),
    draw: Duration::from_secs(20),
    finish: Duration::from_secs(2),
    memory: 1_000_000_000,
};

/// One worker process for one document. Dropping it kills the process.
pub struct Worker {
    process: Process,
    /// Empty once the pipe is closed.
    input: Option<Input>,
    output: Output,
    limits: Limits,
    pub pid: u32,
}

/// Stops the worker from another thread. PDFium cannot stop in the middle of a page, so this kills
/// the process.
#[derive(Clone)]
pub struct Canceller(Process);

impl Canceller {
    pub fn cancel(&self) {
        self.0.kill();
    }
}

impl Worker {
    pub fn start(program: &Path, library: &Path) -> Result<Self, WorkerError> {
        #[cfg(windows)]
        for file in [program, library] {
            // If this fails and the worker needed it, the start fails too.
            let _ = crate::let_worker_read(file);
        }
        let mut command = Command::new(program);
        command.arg(library);
        Self::start_command(command, LIMITS)
    }

    /// Returns once the system confirms that the sandbox of the worker works.
    pub fn start_command(command: Command, limits: Limits) -> Result<Self, WorkerError> {
        let (process, input, output) = Process::start(command, Services::Cut)?;
        // From here on, every early return drops the worker, which kills the process.
        let mut worker = Self {
            pid: process.id(),
            process,
            input: None,
            output,
            limits,
        };
        match worker.receive(Instant::now() + limits.start)? {
            Response::Ready => {}
            Response::SandboxFailed => return Err(WorkerError::SandboxFailed),
            Response::Failed(error) => return Err(WorkerError::Pdf(error)),
            _ => return Err(WorkerError::Stopped),
        }
        worker.process.confine(limits.memory)?;
        // Without this pipe, nothing can send a document.
        worker.input = Some(input);
        Ok(worker)
    }

    pub fn canceller(&self) -> Canceller {
        Canceller(self.process.clone())
    }

    pub fn open(&mut self, pdf: Vec<u8>) -> Result<Vec<Page>, WorkerError> {
        match self.ask(Request::Open(pdf), self.limits.open)? {
            Response::Pages(pages) => Ok(pages),
            other => Err(self.refuse(other)),
        }
    }

    pub fn draw(&mut self, page: u32) -> Result<PageImage, WorkerError> {
        match self.ask(Request::Draw(page), self.limits.draw)? {
            Response::Image(image) => Ok(image),
            other => Err(self.refuse(other)),
        }
    }

    /// Closes the pipe and waits for the worker to end by itself. Kills it if that takes too long.
    pub fn finish(mut self) -> io::Result<ExitStatus> {
        self.input = None;
        let deadline = Instant::now() + self.limits.finish;
        while Instant::now() < deadline {
            // This does not hold the lock while it waits, so that `cancel` still works.
            if let Some(status) = self.process.try_wait()? {
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(2));
        }
        Err(ErrorKind::TimedOut.into())
    }

    /// Any error here leaves the worker dead, because its next answer could belong to this request.
    fn ask(&mut self, request: Request, limit: Duration) -> Result<Response, WorkerError> {
        let deadline = Instant::now() + limit;
        let input = self.input.as_mut().ok_or(WorkerError::Stopped)?;
        let sent = request.write(&mut Timed::new(input, deadline, &self.process));
        let result = sent
            .map_err(|error| stop_reason(&error))
            .and_then(|()| self.receive(deadline));
        if result.is_err() {
            self.kill();
        }
        result
    }

    fn receive(&mut self, deadline: Instant) -> Result<Response, WorkerError> {
        match Response::read(&mut Timed::new(&mut self.output, deadline, &self.process)) {
            Ok(response) => response.ok_or(WorkerError::Stopped),
            Err(error) => Err(stop_reason(&error)),
        }
    }

    /// A PDF error is a normal answer. Any other kind is not, so the worker cannot be trusted.
    fn refuse(&mut self, response: Response) -> WorkerError {
        if let Response::Failed(error) = response {
            return WorkerError::Pdf(error);
        }
        self.kill();
        WorkerError::Stopped
    }

    fn kill(&mut self) {
        self.input = None;
        self.process.kill_and_wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.kill();
    }
}

pub(crate) fn stop_reason(error: &io::Error) -> WorkerError {
    match error.kind() {
        ErrorKind::TimedOut => WorkerError::TimedOut,
        _ => WorkerError::Stopped,
    }
}
