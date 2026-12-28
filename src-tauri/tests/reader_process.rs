//! Starts the real app program as the process that reads PDFs. The tests of the `worker` crate use
//! a smaller program with the same code.

use std::path::{Path, PathBuf};
use std::process::Command;

use worker::client::{LIMITS, Worker, WorkerError};

/// The program and its PDFium library. The release workflow tests the app that people download
/// instead of the one that Cargo built.
fn app() -> (PathBuf, PathBuf) {
    let from_download = |name| std::env::var_os(name).map(PathBuf::from);
    let built = Path::new(env!("CARGO_BIN_EXE_medred-simplified"));
    // The build copies the library there.
    let library = built.with_file_name(if cfg!(windows) {
        "pdfium.dll"
    } else {
        "libpdfium.dylib"
    });
    (
        from_download("MEDRED_PROGRAM").unwrap_or(built.to_path_buf()),
        from_download("MEDRED_PDFIUM").unwrap_or(library),
    )
}

fn start(program: &Path, library: &Path) -> Result<Worker, WorkerError> {
    #[cfg(windows)]
    for file in [program, library] {
        worker::let_worker_run(file).unwrap();
    }
    let mut command = Command::new(program);
    command.arg("--read-pdfs").arg(library);
    // This fails unless the system confirms the sandbox.
    Worker::start_command(command, LIMITS)
}

#[test]
fn the_app_program_reads_a_document_in_a_sandbox() {
    let (program, library) = app();
    let mut worker = start(&program, &library).unwrap();
    let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/lab-report.pdf");
    let pages = worker.open(std::fs::read(pdf).unwrap()).unwrap();
    assert!(!pages[0].lines.is_empty());
    assert!(worker.draw(0).is_ok());
    assert!(worker.finish().unwrap().success());
}

/// Another program could make the app run its code otherwise.
#[test]
#[cfg(target_os = "macos")]
fn the_app_program_loads_only_its_own_library() {
    let copy = Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium/lib/libpdfium.dylib");
    assert!(copy.exists());
    let result = start(&app().0, &copy);
    let missing = extraction::PdfError::LibraryUnavailable;
    assert!(matches!(result, Err(WorkerError::Pdf(error)) if error == missing));
}
