//! Reads and draws PDFs in a second process of this app, which has no access to the user's files or
//! the network. The `worker` crate holds the details.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

#[cfg(target_os = "macos")]
use extraction::PdfError;
use extraction::{Page, PageImage};
pub use worker::client::Canceller;
use worker::client::{LIMITS, Worker, WorkerError};
#[cfg(target_os = "macos")]
use worker::protocol::Response;
use worker::serve;

use crate::document::OpenError;
#[cfg(target_os = "macos")]
use crate::document::library_name;

/// The first argument of the second process. The path of the PDFium library follows it.
const READ_PDFS: &str = "--read-pdfs";

/// Answers the app until it closes the pipe, if this process is the second one. This must come
/// before anything else in `main`.
pub fn serve_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == READ_PDFS) {
        let library = arguments.next().unwrap_or_default();
        #[cfg(target_os = "macos")]
        let library = own_library_at(Path::new(&library))
            .unwrap_or_else(|| serve::refuse(Response::Failed(PdfError::LibraryUnavailable)));
        let served = serve::run(&serve::prepare(Path::new(&library)));
        std::process::exit(i32::from(served.is_err()));
    }
}

/// `entitlements.plist` lets this app load any library. So it must not load one for another program
/// that starts it. Returns the path that the app found itself, because a link in the other one can
/// change later.
#[cfg(target_os = "macos")]
fn own_library_at(library: &Path) -> Option<PathBuf> {
    let library = library.canonicalize().ok()?;
    own_library().ok().filter(|own| *own == library)
}

/// Where the library of this app is. Tauri does not say when a folder in the path of the app is a
/// symbolic link, and the app would end at the start.
#[cfg(target_os = "macos")]
pub fn own_library() -> std::io::Result<PathBuf> {
    let program = std::env::current_exe()?.canonicalize()?;
    let folder = program.parent().unwrap_or(&program);
    let resources = if folder.ends_with("Contents/MacOS") {
        folder.with_file_name("Resources")
    } else {
        folder.to_path_buf()
    };
    Ok(resources.join(library_name()))
}

impl From<WorkerError> for OpenError {
    fn from(error: WorkerError) -> Self {
        match error {
            WorkerError::CannotStart => OpenError::ReaderUnavailable,
            WorkerError::SandboxFailed => OpenError::NotProtected,
            WorkerError::Stopped => OpenError::Unreadable,
            WorkerError::TimedOut => OpenError::TooSlow,
            WorkerError::Pdf(error) => error.into(),
        }
    }
}

pub struct Reader {
    program: PathBuf,
    library: PathBuf,
}

impl Reader {
    pub fn new(program: PathBuf, library: PathBuf) -> Self {
        Self { program, library }
    }

    /// Starts a process for this document only, because PDFium remembers fonts between documents.
    /// Never reads the document in this process instead.
    pub fn start(&self) -> Result<Process, OpenError> {
        // On Windows, the sandbox applies before the process reads its own program. This changes
        // nothing in "Program Files", or after the first time.
        #[cfg(windows)]
        for file in [&self.program, &self.library] {
            // If this fails and the process needed it, the start fails too.
            let _ = worker::let_worker_run(file);
        }
        let mut command = Command::new(&self.program);
        command.arg(READ_PDFS).arg(&self.library);
        Ok(Process(Worker::start_command(command, LIMITS)?))
    }
}

/// A process that has no document yet.
pub struct Process(Worker);

impl Process {
    /// Stops the process at once, even while it works for another thread.
    pub fn canceller(&self) -> Canceller {
        self.0.canceller()
    }

    pub fn open(self, pdf: Vec<u8>) -> Result<(Vec<Page>, OpenPdf), OpenError> {
        let canceller = self.canceller();
        let mut worker = self.0;
        let pages = worker.open(pdf)?;
        let worker = Mutex::new(worker);
        Ok((pages, OpenPdf { worker, canceller }))
    }
}

/// One document and its process. Dropping it stops the process.
pub struct OpenPdf {
    worker: Mutex<Worker>,
    canceller: Canceller,
}

impl OpenPdf {
    /// Draws one page, counted from zero. If the process ends or takes too long, every later page
    /// fails too, until someone opens the document again.
    pub fn draw(&self, page: usize) -> Result<PageImage, OpenError> {
        let page = u32::try_from(page).map_err(|_| OpenError::Unreadable)?;
        Ok(self.worker.lock().unwrap().draw(page)?)
    }

    /// Stops the process at once, even while it draws for another thread.
    pub fn stop(&self) {
        self.canceller.cancel();
    }
}
