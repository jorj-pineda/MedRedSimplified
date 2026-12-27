//! The worker process on macOS. It starts the sandbox for itself, and the app checks it.

use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::NSString;

use crate::client::WorkerError;
use crate::sandbox;

pub type Input = ChildStdin;
pub type Output = ChildStdout;

/// A worker can go above the memory limit for this long.
const MEMORY_CHECK: Duration = Duration::from_millis(100);

/// Whether the worker program starts with a way to reach system services.
#[derive(PartialEq)]
pub enum Services {
    Cut,
    /// The worker must cut it itself, before it says that it is ready.
    Keep,
}

#[derive(Clone)]
pub struct Process(Arc<Mutex<Child>>);

impl Process {
    pub fn start(
        mut command: Command,
        services: Services,
    ) -> Result<(Self, Input, Output), WorkerError> {
        command
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // A harmful PDF could make the worker print document text.
            .stderr(Stdio::null());
        // SAFETY: both functions only make system calls and use no heap memory.
        unsafe {
            command.pre_exec(close_other_files_on_exec);
            if services == Services::Cut {
                command.pre_exec(disconnect_from_services);
            }
        }
        let mut child = command.spawn().map_err(|_| WorkerError::CannotStart)?;
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let process = Self(Arc::new(Mutex::new(child)));
        if do_not_block(&input).is_err() {
            process.kill_and_wait();
            return Err(WorkerError::CannotStart);
        }
        Ok((process, input, output))
    }

    pub fn id(&self) -> u32 {
        self.0.lock().unwrap().id()
    }

    /// Call this once, after the worker is ready. Nothing has waited for the child before, so its
    /// number cannot belong to another process. The sandbox check comes first, because a sandboxed
    /// worker cannot start a child later.
    pub fn confine(&self, memory: u64) -> Result<(), WorkerError> {
        let pid = self.id();
        if !sandbox::confines(pid) || !has_no_children(pid) {
            return Err(WorkerError::SandboxFailed);
        }
        stop_above(memory, self.0.clone()).map_err(|_| WorkerError::CannotStart)
    }

    pub fn kill(&self) {
        // This fails only when the process has already ended.
        let _ = self.0.lock().unwrap().kill();
    }

    pub fn kill_and_wait(&self) {
        let mut child = self.0.lock().unwrap();
        // Both fail only when the process has already ended.
        let _ = child.kill();
        let _ = child.wait();
    }

    pub fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        self.0.lock().unwrap().try_wait()
    }
}

/// One end of a pipe, and the moment when reading and writing must stop.
pub struct Timed<'a, P>(&'a mut P, Instant);

impl<'a, P> Timed<'a, P> {
    pub fn new(pipe: &'a mut P, deadline: Instant, _: &Process) -> Self {
        Self(pipe, deadline)
    }
}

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

/// Takes away the port that leads to all system services. For PDFs, this runs in the new process
/// before the worker program starts, and the program inherits the result.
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

/// Does the same in a program that already runs, which has its own copy of the port. This closes no
/// connection that is already open.
pub fn disconnect_running_program_from_services() -> io::Result<()> {
    unsafe extern "C" {
        static mach_task_self_: u32;
        static mut bootstrap_port: u32;
        fn mach_port_get_refs(task: u32, port: u32, right: u32, count: *mut u32) -> i32;
        fn mach_port_mod_refs(task: u32, port: u32, right: u32, change: i32) -> i32;
    }
    const SEND: u32 = 0;
    disconnect_from_services()?;
    let mut count = 0;
    // SAFETY: the pointer is valid during the call. All copies of the port in one program share a
    // number, so this ends them all. Apple's libraries then get an error when they use it.
    let results = unsafe {
        let port = bootstrap_port;
        bootstrap_port = 0;
        [
            mach_port_get_refs(mach_task_self_, port, SEND, &mut count),
            mach_port_mod_refs(mach_task_self_, port, SEND, -(count as i32)),
        ]
    };
    if results == [0; 2] {
        Ok(())
    } else {
        Err(ErrorKind::Other.into())
    }
}

/// Compiles a tiny program for the GPU, so that this process has a connection to Apple's compiler.
///
/// macOS compiles each program for the GPU when the model first needs it, and keeps it for the next
/// time. If it had every program up to now, there is no connection, and `sandbox` allows no new one.
/// llama.cpp then ends the process at the first program that is missing. Which ones the model needs
/// depends on the length of the text and on the chip.
pub fn connect_to_gpu_compiler() -> Option<()> {
    #[link(name = "Metal", kind = "framework")]
    unsafe extern "C" {
        fn MTLCreateSystemDefaultDevice() -> *mut AnyObject;
    }
    // macOS must not know this program yet.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let source = format!(
        "kernel void start(device uint *out [[buffer(0)]]) {{ out[0] = {}u; out[1] = {}u; }}",
        now.as_secs() as u32,
        now.subsec_nanos()
    );
    let none = null_mut::<AnyObject>();
    let no_error = null_mut::<*mut AnyObject>();
    // SAFETY: the types are those of Apple's headers. Each call returns a new object or nothing.
    unsafe {
        let gpu = Retained::from_raw(MTLCreateSystemDefaultDevice())?;
        let source = NSString::from_str(&source);
        let library: Option<Retained<AnyObject>> =
            msg_send![&*gpu, newLibraryWithSource: &*source, options: none, error: no_error];
        let library = library?;
        let name = NSString::from_str("start");
        let function: Option<Retained<AnyObject>> =
            msg_send![&*library, newFunctionWithName: &*name];
        let function = function?;
        let program: Option<Retained<AnyObject>> = msg_send![
            &*gpu, newComputePipelineStateWithFunction: &*function, error: no_error];
        program.map(|_| ())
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
