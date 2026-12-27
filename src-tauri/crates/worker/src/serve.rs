//! The worker's side: get ready, then answer requests until the app closes the pipe.

use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::thread;

use extraction::{PdfError, PdfReader};

use crate::protocol::{Request, Response};

/// Loads PDFium and starts the sandbox, in that order, because the sandbox of macOS blocks the
/// library file. On Windows, the app has already started this process in its sandbox.
/// Tells the app and exits if either step fails.
pub fn prepare(library: &Path) -> PdfReader {
    hide_panics();
    let reader = PdfReader::load(library).unwrap_or_else(|error| refuse(Response::Failed(error)));
    if !is_sandboxed() {
        refuse(Response::SandboxFailed);
    }
    reader
}

/// The usual panic message could contain document text.
pub(crate) fn hide_panics() {
    std::panic::set_hook(Box::new(|panic| {
        let place = panic.location().map(|l| (l.file(), l.line()));
        eprintln!("the worker panicked at {place:?}");
    }));
}

/// Starts the sandbox on a Mac.
#[cfg(target_os = "macos")]
pub(crate) fn is_sandboxed() -> bool {
    crate::sandbox::start()
}

#[cfg(windows)]
pub(crate) fn is_sandboxed() -> bool {
    crate::process::is_in_container()
}

/// Ends this process at once. Unlike `exit`, it runs no cleanup code while PDFium or the
/// model works.
pub(crate) fn stop() -> ! {
    #[cfg(target_os = "macos")]
    // SAFETY: always safe to call.
    unsafe {
        libc::_exit(0)
    }
    #[cfg(windows)]
    crate::process::stop()
}

pub fn refuse(reason: Response) -> ! {
    // The app may be gone already. Exit in any case.
    let _ = reason.write(&mut io::stdout());
    std::process::exit(1);
}

pub fn run(reader: &PdfReader) -> io::Result<()> {
    Response::Ready.write(&mut io::stdout())?;
    let mut open = Vec::new();
    for request in requests() {
        answer(reader, request, &mut open).write(&mut io::stdout())?;
    }
    Ok(())
}

/// Reads requests on another thread, so that a closed pipe stops the worker even while PDFium is
/// busy. The pipe closes when the app drops the worker, and also when the app dies.
fn requests() -> mpsc::Receiver<Request> {
    let (sender, receiver) = mpsc::sync_channel(0);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(request)) = Request::read(&mut input) {
            if sender.send(request).is_err() {
                break;
            }
        }
        stop()
    });
    receiver
}

pub fn answer(reader: &PdfReader, request: Request, open: &mut Vec<u8>) -> Response {
    let result = match request {
        Request::Open(pdf) => {
            *open = pdf;
            reader.read(open).map(Response::Pages)
        }
        Request::Draw(page) => usize::try_from(page)
            .map_err(|_| PdfError::Unreadable)
            .and_then(|page| reader.draw(open, page))
            .map(Response::Image),
    };
    result.unwrap_or_else(Response::Failed)
}
