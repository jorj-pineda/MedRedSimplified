//! Starts the real app program as the process that reads PDFs. The tests of the `worker` crate use
//! a smaller program with the same code.
#![cfg(target_os = "macos")]

use std::path::Path;
use std::process::Command;

use worker::client::{LIMITS, Worker};

#[test]
fn the_app_program_reads_a_document_in_a_sandbox() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_medred-simplified"));
    command
        .arg("--read-pdfs")
        .arg(folder.join("pdfium/lib/libpdfium.dylib"));
    // This fails unless macOS says that the sandbox blocks every route.
    let mut worker = Worker::start_command(command, LIMITS).unwrap();
    let pdf = std::fs::read(folder.join("../tests/fixtures/lab-report.pdf")).unwrap();
    let pages = worker.open(pdf).unwrap();
    assert!(!pages[0].lines.is_empty());
    assert!(worker.draw(0).is_ok());
    assert!(worker.finish().unwrap().success());
}
