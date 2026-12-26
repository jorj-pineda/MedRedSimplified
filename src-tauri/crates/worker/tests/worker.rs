//! Compares the worker with direct calls to the `extraction` crate, and stops it in several ways.
#![cfg(target_os = "macos")]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use extraction::{Page, PageImage, PdfError, PdfReader};
use worker::client::{Worker, WorkerError};
use worker::protocol::{MAX_LINES, MAX_TEXT_BYTES, MAX_TOKENS, Request, Response};
use worker::sandbox;

const WORKER: &str = env!("CARGO_BIN_EXE_medred-worker");
/// How long a test lets PDFium work on `slow_pdf` before it stops the worker.
const BUSY: Duration = Duration::from_millis(500);

static DIRECT: LazyLock<PdfReader> = LazyLock::new(|| PdfReader::load(&library()).unwrap());

fn start() -> Worker {
    Worker::start(Path::new(WORKER), &library()).unwrap()
}

/// Every field of every page, with positions as exact bits.
fn all_fields(pages: &[Page]) -> Vec<String> {
    let mut fields = Vec::new();
    for page in pages {
        let size = (page.width.to_bits(), page.height.to_bits());
        fields.push(format!("page {size:?}"));
        for line in &page.lines {
            fields.push(format!("line {}", line.quarter_turns));
            for token in &line.tokens {
                let b = token.bounds;
                let bounds = [b.left, b.bottom, b.right, b.top].map(f32::to_bits);
                let marks = [token.hidden, token.is_bold, token.may_be_apart];
                fields.push(format!("{} {bounds:?} {marks:?}", token.text));
            }
        }
        for b in &page.unread {
            let bounds = [b.left, b.bottom, b.right, b.top].map(f32::to_bits);
            fields.push(format!("unread {bounds:?}"));
        }
    }
    fields
}

fn same_image(a: &PageImage, b: &PageImage) -> bool {
    (a.width, a.height) == (b.width, b.height) && a.rgba == b.rgba
}

fn is_running(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn stops_within(pid: u32, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if !is_running(pid) {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn returns_exactly_what_a_direct_call_returns() {
    for name in FIXTURES {
        let pdf = fixture(&format!("{name}.pdf"));
        let mut worker = start();
        let pages = worker.open(pdf.clone()).unwrap();
        assert!(all_fields(&pages) == all_fields(&DIRECT.read(&pdf).unwrap()));

        let found: Vec<String> = pages
            .iter()
            .flat_map(|p| &p.lines)
            .map(|l| l.text())
            .collect();
        let text = String::from_utf8(fixture(&format!("{name}.txt"))).unwrap();
        let expected: Vec<String> = text
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(found, expected);

        for page in 0..pages.len() {
            let image = worker.draw(page as u32).unwrap();
            assert!(same_image(&image, &DIRECT.draw(&pdf, page).unwrap()));
        }
        assert!(worker.finish().unwrap().success());
    }
}

/// Also shows that the app's checks accept every position that PDFium really reports.
#[test]
fn accepts_unusual_positions() {
    let pdf = pdf_with_unusual_positions();
    let pages = start().open(pdf.clone()).unwrap();
    assert!(pages[0].lines.len() > 5);
    let direct = Unchecked::start("none", "fork", "").open(pdf);
    assert!(all_fields(&pages) == all_fields(&direct));
}

#[test]
fn accepts_unusual_form_fields() {
    let pdf = pdf_with_unusual_fields();
    let pages = start().open(pdf.clone()).unwrap();
    assert!(all_fields(&pages) == all_fields(&DIRECT.read(&pdf).unwrap()));
    let lines: Vec<String> = pages[0].lines.iter().map(|line| line.text()).collect();
    assert_eq!(lines, ["a\u{FFFD}b", "Invented 5 mg"]);
}

#[test]
fn keeps_every_mark_of_the_reader() {
    let pdf = pdf_with_marks();
    let pages = start().open(pdf.clone()).unwrap();
    assert!(all_fields(&pages) == all_fields(&DIRECT.read(&pdf).unwrap()));
    let page = &pages[0];
    let tokens = || page.lines.iter().flat_map(|line| &line.tokens);
    assert!(!page.unread.is_empty());
    assert!(page.lines.iter().any(|line| line.quarter_turns != 0));
    assert!(tokens().any(|token| token.is_bold));
    assert!(tokens().any(|token| token.may_be_apart));
}

/// The numbers are in the README.
#[test]
fn a_long_dense_document_stays_far_below_the_limits() {
    let pdf = dense_pdf();
    let mut worker = start();
    let pages = worker.open(pdf.clone()).unwrap();
    // The worker frees the text after it answers, so this also shows that it still works.
    assert!(worker.draw(199).is_ok());
    assert!(worker.finish().unwrap().success());
    let lines: Vec<_> = pages.iter().flat_map(|page| &page.lines).collect();
    let tokens: Vec<_> = lines.iter().flat_map(|line| &line.tokens).collect();
    let text: usize = tokens.iter().map(|token| token.text.len()).sum();
    eprintln!(
        "{} pages, {} lines, {} tokens, {text} bytes",
        pages.len(),
        lines.len(),
        tokens.len()
    );
    assert_eq!(pages.len(), extraction::MAX_PAGES);
    assert_eq!((lines.len(), tokens.len()), (22_000, 440_000));
    assert!(lines.len() * 2 < MAX_LINES);
    assert!(tokens.len() * 2 < MAX_TOKENS);
    assert!(text * 2 < MAX_TEXT_BYTES);
    assert!(all_fields(&pages) == all_fields(&DIRECT.read(&pdf).unwrap()));
}

/// PDFium remembers fonts between documents, so each result here comes from a new process.
#[test]
fn the_sandbox_does_not_change_fonts() {
    let read = |profile: &str, pdf: &[u8]| {
        if profile == sandbox::PROFILE {
            let mut worker = start();
            let fields = all_fields(&worker.open(pdf.to_vec()).unwrap());
            return (fields, worker.draw(0).unwrap());
        }
        let mut worker = Unchecked::start(profile, "fork", "");
        let fields = all_fields(&worker.open(pdf.to_vec()));
        (fields, worker.draw(0))
    };
    let documents = [
        pdf_with_font("Helvetica"),
        pdf_with_font("TimesNewRomanPSMT"),
        pdf_with_font("CourierNew"),
        pdf_with_font("Georgia"),
        pdf_with_font("NoSuchFont"),
        pdf_with_chinese_font(),
        pdf_with_unusual_positions(),
    ];
    for (number, pdf) in documents.iter().enumerate() {
        let (free, sandboxed) = (read("none", pdf), read(sandbox::PROFILE, pdf));
        assert!(free.0 == sandboxed.0, "text of document {number}");
        assert!(same_image(&free.1, &sandboxed.1), "image {number}");
    }

    // Without the font rules, the Chinese page is blank. This also shows that the check works.
    let bare = read("(version 1)(deny default)", &documents[5]).1;
    assert!(bare.rgba.iter().all(|byte| *byte == 255));
    let allowed = read(sandbox::PROFILE, &documents[5]).1;
    assert!(allowed.rgba.iter().any(|byte| *byte != 255));
}

#[test]
fn reports_a_worker_that_is_killed_in_the_middle_of_a_document() {
    let mut worker = start();
    let pid = worker.pid;
    let start_time = Instant::now();
    let killer = thread::spawn(move || {
        thread::sleep(BUSY);
        // SAFETY: the test has not waited for this worker yet, so the number is still its own.
        unsafe { libc::kill(pid as i32, libc::SIGKILL) }
    });
    let result = worker.open(slow_pdf()).err();
    assert!(start_time.elapsed() >= BUSY, "the document was too fast");
    assert_eq!(result, Some(WorkerError::Stopped));
    assert_eq!(killer.join().unwrap(), 0);
    let again = worker.open(fixture("lab-report.pdf")).err();
    assert_eq!(again, Some(WorkerError::Stopped));
    assert!(start().open(fixture("lab-report.pdf")).is_ok());
}

#[test]
fn cancels_a_document() {
    let mut worker = start();
    let (pid, canceller) = (worker.pid, worker.canceller());
    let start_time = Instant::now();
    let cancelled = thread::spawn(move || {
        thread::sleep(BUSY);
        let time = Instant::now();
        canceller.cancel();
        time
    });
    let result = worker.open(slow_pdf()).err();
    let returned = Instant::now();
    assert!(start_time.elapsed() >= BUSY, "the document was too fast");
    assert_eq!(result, Some(WorkerError::Stopped));
    let delay = returned - cancelled.join().unwrap();
    eprintln!("cancelling took {delay:?}");
    assert!(delay < Duration::from_secs(1));
    drop(worker);
    assert!(!is_running(pid));
}

#[test]
fn survives_damaged_pdfs() {
    let good = fixture("discharge-summary.pdf");
    let find = |mark: &[u8]| good.windows(mark.len()).position(|w| w == mark).unwrap();
    let damage = |start: usize, length: usize| {
        let mut pdf = good.clone();
        pdf[start..start + length].fill(b'x');
        pdf
    };
    let mut worker = start();
    for pdf in [
        Vec::new(),
        b"not a PDF".to_vec(),
        good[..good.len() / 2].to_vec(),
        damage(find(b"startxref"), 20),
        damage(find(b"stream") + 40, 200),
    ] {
        let direct = DIRECT.read(&pdf).map(|pages| all_fields(&pages));
        let result = worker.open(pdf).map(|pages| all_fields(&pages));
        eprintln!("damaged PDF: {:?}", result.as_ref().map(Vec::len));
        assert!(result == direct.map_err(WorkerError::Pdf));
    }
    assert_eq!(
        worker.open(b"not a PDF".to_vec()).err(),
        Some(WorkerError::Pdf(PdfError::NotAPdf))
    );
    assert!(worker.open(good).is_ok());
    assert_eq!(
        worker.draw(99).err(),
        Some(WorkerError::Pdf(PdfError::Unreadable))
    );
}

#[test]
fn stops_when_the_app_dies() {
    let mut parent = Command::new(env!("CARGO_BIN_EXE_parent"))
        .arg(WORKER)
        .arg(library())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    parent.stdin.take().unwrap().write_all(&slow_pdf()).unwrap();
    let mut lines = BufReader::new(parent.stdout.take().unwrap()).lines();
    let pid: u32 = lines.next().unwrap().unwrap().parse().unwrap();
    thread::sleep(BUSY);
    assert!(is_running(pid));

    parent.kill().unwrap();
    parent.wait().unwrap();
    let stopped = stops_within(pid, Duration::from_secs(2));
    if !stopped {
        // SAFETY: the worker still runs, so the number is still its own.
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    }
    assert!(stopped, "the worker outlived the app");
    assert!(lines.next().is_none(), "the document was too fast");
}

/// `Worker::start_command` fails here, so the app never holds a worker that it could send a PDF to.
#[test]
fn refuses_to_start_without_a_working_sandbox() {
    for profile in ["", "(version 1)(deny", "(version 1)(allow default)"] {
        let result = start_probe(profile, "fork", "");
        assert_eq!(result.err(), Some(WorkerError::SandboxFailed), "{profile}");
    }
    let result = Worker::start(Path::new(WORKER), Path::new("/no/library")).err();
    assert_eq!(result, Some(WorkerError::Pdf(PdfError::LibraryUnavailable)));
    let result = Worker::start(Path::new("/no/worker"), &library()).err();
    assert_eq!(result, Some(WorkerError::CannotStart));
}

#[test]
fn does_not_inherit_other_files() {
    let file = std::fs::File::open(fixture_path("lab-report.txt")).unwrap();
    // SAFETY: `dup` only copies the file number. The copy stays open in new programs.
    let copy = unsafe { libc::dup(file.as_raw_fd()) }.to_string();
    let control = probe("none", "inherited-file", &copy)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(control.code(), WORKED);
    let worker = start_probe(sandbox::PROFILE, "inherited-file", &copy).unwrap();
    assert_eq!(worker.finish().unwrap().code(), FAILED);
}

#[test]
fn prints_nothing() {
    let mut worker = Command::new(WORKER)
        .arg(library())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = worker.stdout.take().unwrap();
    let mut input = worker.stdin.take().unwrap();
    assert!(matches!(
        Response::read(&mut output),
        Ok(Some(Response::Ready))
    ));
    for pdf in [
        fixture("lab-report.pdf"),
        fixture("lab-report.pdf")[..900].to_vec(),
    ] {
        Request::Open(pdf).write(&mut input).unwrap();
        assert!(Response::read(&mut output).unwrap().is_some());
    }
    drop(input);
    let result = worker.wait_with_output().unwrap();
    assert!(result.status.success() && result.stderr.is_empty());
}
