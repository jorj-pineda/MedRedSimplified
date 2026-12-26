//! The app's side: start a worker, check its sandbox, send it one document, and stop it.

use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use extraction::{Page, PageImage, PdfError};

use crate::protocol::{Request, Response};
use crate::sandbox;

#[derive(Debug, PartialEq)]
pub enum WorkerError {
    CannotStart,
    /// The worker has no sandbox, or macOS did not confirm that it blocks every route.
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

/// A worker can go above the memory limit for this long.
const MEMORY_CHECK: Duration = Duration::from_millis(100);

/// One worker process for one document. Dropping it kills the process.
pub struct Worker {
    child: Arc<Mutex<Child>>,
    /// Empty once the pipe is closed.
    input: Option<ChildStdin>,
    output: ChildStdout,
    limits: Limits,
    pub pid: u32,
}

/// Stops the worker from another thread. PDFium cannot stop in the middle of a page, so this kills
/// the process.
#[derive(Clone)]
pub struct Canceller(Arc<Mutex<Child>>);

impl Canceller {
    pub fn cancel(&self) {
        // This fails only when the process has already ended.
        let _ = self.0.lock().unwrap().kill();
    }
}

impl Worker {
    pub fn start(program: &Path, library: &Path) -> Result<Self, WorkerError> {
        let mut command = Command::new(program);
        command.arg(library);
        Self::start_command(command, LIMITS)
    }

    /// Returns once macOS confirms that the sandbox of the worker works.
    pub fn start_command(mut command: Command, limits: Limits) -> Result<Self, WorkerError> {
        command
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // A harmful PDF could make the worker print document text.
            .stderr(Stdio::null());
        // SAFETY: both functions only make system calls and use no heap memory.
        unsafe {
            command.pre_exec(close_other_files_on_exec);
            command.pre_exec(disconnect_from_services);
        }
        let mut child = command.spawn().map_err(|_| WorkerError::CannotStart)?;
        let input = child.stdin.take().unwrap();
        // From here on, every early return drops the worker, which kills the process.
        let mut worker = Self {
            output: child.stdout.take().unwrap(),
            pid: child.id(),
            child: Arc::new(Mutex::new(child)),
            input: None,
            limits,
        };
        do_not_block(&input).map_err(|_| WorkerError::CannotStart)?;
        match worker.receive(Instant::now() + limits.start)? {
            Response::Ready => {}
            Response::SandboxFailed => return Err(WorkerError::SandboxFailed),
            Response::Failed(error) => return Err(WorkerError::Pdf(error)),
            _ => return Err(WorkerError::Stopped),
        }
        // Nothing has waited for the child yet, so its number cannot belong to another process.
        // The sandbox check comes first, because a sandboxed worker cannot start a child later.
        if !sandbox::confines(worker.pid) || !has_no_children(worker.pid) {
            return Err(WorkerError::SandboxFailed);
        }
        stop_above(limits.memory, worker.child.clone()).map_err(|_| WorkerError::CannotStart)?;
        // Without this pipe, nothing can send a document.
        worker.input = Some(input);
        Ok(worker)
    }

    pub fn canceller(&self) -> Canceller {
        Canceller(self.child.clone())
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
            if let Some(status) = self.child.lock().unwrap().try_wait()? {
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
        let sent = request.write(&mut Timed(input, deadline));
        let result = sent
            .map_err(|error| stop_reason(&error))
            .and_then(|()| self.receive(deadline));
        if result.is_err() {
            self.kill();
        }
        result
    }

    fn receive(&mut self, deadline: Instant) -> Result<Response, WorkerError> {
        match Response::read(&mut Timed(&mut self.output, deadline)) {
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
        let mut child = self.child.lock().unwrap();
        // Both fail only when the process has already ended.
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Watches the worker until it ends, and kills it above the limit. The app measures this itself, so
/// that a harmful PDF cannot turn it off.
fn stop_above(limit: u64, child: Arc<Mutex<Child>>) -> io::Result<()> {
    let watch = move || {
        loop {
            thread::sleep(MEMORY_CHECK);
            let mut child = child.lock().unwrap();
            // While this says that the worker runs, its number cannot belong to another process.
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            if memory(child.id()).is_none_or(|used| used > limit) {
                // This fails only when the process has already ended.
                let _ = child.kill();
                return;
            }
        }
    };
    thread::Builder::new().spawn(watch).map(|_| ())
}

/// The "Memory" that Activity Monitor shows, in bytes.
fn memory(pid: u32) -> Option<u64> {
    // SAFETY: the structure holds only numbers, and the pointer is valid during the call.
    unsafe {
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        let pointer = (&raw mut usage).cast();
        let result = libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, pointer);
        (result == 0).then_some(usage.ri_phys_footprint)
    }
}

fn stop_reason(error: &io::Error) -> WorkerError {
    match error.kind() {
        ErrorKind::TimedOut => WorkerError::TimedOut,
        _ => WorkerError::Stopped,
    }
}

/// One end of a pipe, and the moment when reading and writing must stop.
struct Timed<'a, P>(&'a mut P, Instant);

impl<P: AsRawFd> Timed<'_, P> {
    fn wait_for(&self, events: i16) -> io::Result<()> {
        loop {
            let left = self.1.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            let mut pipe = libc::pollfd {
                fd: self.0.as_raw_fd(),
                events,
                revents: 0,
            };
            let milliseconds = i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX);
            // SAFETY: the pointer describes one valid entry.
            match unsafe { libc::poll(&mut pipe, 1, milliseconds) } {
                0 => {}
                -1 => {
                    let error = io::Error::last_os_error();
                    if error.kind() != ErrorKind::Interrupted {
                        return Err(error);
                    }
                }
                _ => return Ok(()),
            }
        }
    }
}

impl<P: AsRawFd + Read> Read for Timed<'_, P> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.wait_for(libc::POLLIN)?;
        self.0.read(buffer)
    }
}

impl<P: AsRawFd + Write> Write for Timed<'_, P> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        loop {
            self.wait_for(libc::POLLOUT)?;
            match self.0.write(buffer) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                result => return result,
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Without this, writing more than the pipe has room for would wait for the worker to read. It
/// changes only the app's end of the pipe.
fn do_not_block(pipe: &ChildStdin) -> io::Result<()> {
    // SAFETY: this only changes a flag of an open file.
    if unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A child from before the sandbox would have no sandbox, but it could read from the same pipe.
fn has_no_children(pid: u32) -> bool {
    let mut children = [0; 16];
    let size = size_of_val(&children) as i32;
    // SAFETY: the pointer and the size describe `children`.
    unsafe { libc::proc_listchildpids(pid as i32, children.as_mut_ptr().cast(), size) == 0 }
}

/// Takes away the port that leads to all system services. This runs in the new process before the
/// worker program starts, and the program inherits the result.
///
/// Otherwise every program starts with open connections to some services, which the sandbox does
/// not close. One of them passes 64 bits at a time to any program on this Mac.
fn disconnect_from_services() -> io::Result<()> {
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_set_special_port(task: u32, which: i32, port: u32) -> i32;
        fn mach_ports_register(task: u32, ports: *const u32, count: u32) -> i32;
    }
    const BOOTSTRAP_PORT: i32 = 4;
    const NO_PORT: u32 = 0;
    // SAFETY: these change only the new process. macOS keeps a second copy of the port in a list,
    // which the second call empties.
    let results = unsafe {
        [
            task_set_special_port(mach_task_self_, BOOTSTRAP_PORT, NO_PORT),
            mach_ports_register(mach_task_self_, std::ptr::null(), 0),
        ]
    };
    if results == [0; 2] {
        Ok(())
    } else {
        Err(ErrorKind::Other.into())
    }
}

/// Rust closes its own files when a new program starts, but files that other libraries opened stay
/// open. This runs in the new process before the worker program starts, and marks all of them.
fn close_other_files_on_exec() -> io::Result<()> {
    const MAX_FILES: usize = 4096;
    const SIZE: usize = size_of::<libc::proc_fdinfo>();
    // SAFETY: `proc_fdinfo` holds only numbers, so zeros are valid.
    let mut files: [libc::proc_fdinfo; MAX_FILES] = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer and the size describe `files`.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDLISTFDS,
            0,
            files.as_mut_ptr().cast(),
            (SIZE * MAX_FILES) as i32,
        )
    };
    let count = usize::try_from(written).unwrap_or(0) / SIZE;
    // A full list may leave some out.
    if count == 0 || count == MAX_FILES {
        return Err(io::ErrorKind::Other.into());
    }
    for file in files[..count].iter().filter(|file| file.proc_fd > 2) {
        // SAFETY: this only changes a flag of an open file.
        if unsafe { libc::fcntl(file.proc_fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
