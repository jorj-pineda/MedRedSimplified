//! Reads and draws PDFs in a second process of this app, which has no access to the user's files or
//! the network. The `worker` crate holds the details.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use extraction::{Page, PageImage};
use worker::client::{Canceller, LIMITS, Worker, WorkerError};
use worker::serve;

use crate::document::OpenError;

/// The first argument of the second process. The path of the PDFium library follows it.
const READ_PDFS: &str = "--read-pdfs";

/// Answers the app until it closes the pipe, if this process is the second one. This must come
/// before anything else in `main`.
pub fn serve_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == READ_PDFS) {
        let library = arguments.next().unwrap_or_default();
        let served = serve::run(&serve::prepare(Path::new(&library)));
        std::process::exit(i32::from(served.is_err()));
    }
}

impl From<WorkerError> for OpenError {
    fn from(error: WorkerError) -> Self {
        match error {
            WorkerError::CannotStart | WorkerError::SandboxFailed => OpenError::ReaderUnavailable,
            WorkerError::Stopped | WorkerError::TimedOut => OpenError::Unreadable,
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
    pub fn open(&self, pdf: Vec<u8>) -> Result<(Vec<Page>, OpenPdf), OpenError> {
        self.let_process_start()
            .map_err(|_| OpenError::ReaderUnavailable)?;
        let mut command = Command::new(&self.program);
        command.arg(READ_PDFS).arg(&self.library);
        let mut worker = Worker::start_command(command, LIMITS)?;
        let pages = worker.open(pdf)?;
        let open = OpenPdf {
            canceller: worker.canceller(),
            worker: Mutex::new(worker),
        };
        Ok((pages, open))
    }

    /// On Windows, the sandbox applies before the process reads its own program. This changes
    /// nothing if the app is in "Program Files", or if it ran before.
    fn let_process_start(&self) -> io::Result<()> {
        #[cfg(windows)]
        for file in [&self.program, &self.library] {
            worker::let_worker_read(file)?;
        }
        Ok(())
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
