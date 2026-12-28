//! Starts the real app program as the process that reads PDFs. The tests of the `worker` crate use
//! a smaller program with the same code.

use std::path::{Path, PathBuf};
use std::process::Command;

use worker::client::{LIMITS, Worker};

#[test]
fn the_app_program_reads_a_document_in_a_sandbox() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let built = Path::new(env!("CARGO_BIN_EXE_medred-simplified"));
    let library = folder.join(if cfg!(windows) {
        "pdfium/bin/pdfium.dll"
    } else {
        "pdfium/lib/libpdfium.dylib"
    });
    // The release workflow tests the app that people download instead.
    let from_download = |name| std::env::var_os(name).map(PathBuf::from);
    let program = &from_download("MEDRED_PROGRAM").unwrap_or(built.to_path_buf());
    let library = from_download("MEDRED_PDFIUM").unwrap_or(library);
    #[cfg(windows)]
    for file in [program, &library] {
        worker::let_worker_run(file).unwrap();
    }
    let mut command = Command::new(program);
    command.arg("--read-pdfs").arg(library);
    // This fails unless the system confirms the sandbox.
    let mut worker = Worker::start_command(command, LIMITS).unwrap();
    let pdf = std::fs::read(folder.join("../tests/fixtures/lab-report.pdf")).unwrap();
    let pages = worker.open(pdf).unwrap();
    assert!(!pages[0].lines.is_empty());
    assert!(worker.draw(0).is_ok());
    assert!(worker.finish().unwrap().success());
}
