//! Reads the fake scans in tests/fixtures/scans/, which scripts/make-fixtures.py draws.
//!
//! Needs the files from scripts/fetch-ocr.py and scripts/fetch-pdfium.js.

mod common;

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use extraction::{Page, PdfReader};
use ocr::{Care, Line, MAX_IMAGE_SIDE, OcrError, PageImage, Reader};

/// The size of every fixture page, in points.
const WIDTH: f32 = 612.0;
const HEIGHT: f32 = 792.0;

static READER: LazyLock<Reader> =
    LazyLock::new(|| Reader::load(&ocr_files()).expect("run fetch-ocr.py"));

static PDF_READER: LazyLock<PdfReader> = LazyLock::new(|| {
    let library = if cfg!(windows) {
        "pdfium/bin/pdfium.dll"
    } else {
        "pdfium/lib/libpdfium.dylib"
    };
    PdfReader::load(&repository().join("src-tauri").join(library)).expect("run fetch-pdfium.js")
});

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn ocr_files() -> PathBuf {
    repository().join("src-tauri/ocr-files")
}

fn read_scan(name: &str) -> Vec<Line> {
    let path = repository().join(format!("tests/fixtures/scans/{name}.png"));
    READER
        .read(&common::open(&path).unwrap(), WIDTH, HEIGHT)
        .unwrap()
}

/// A page of a fixture, counted from zero. Its text has every clinical value, and tests of the
/// `extraction` crate check it.
fn source_page(document: &str, page: usize) -> Page {
    let pdf = std::fs::read(repository().join(format!("tests/fixtures/{document}.pdf"))).unwrap();
    PDF_READER.read(&pdf).unwrap().swap_remove(page)
}

/// A known mistake: the printed text, what the engine read, and the mark that it must have.
type Mistake = (&'static str, &'static str, fn(&Care) -> bool);

/// Checks that each line has exactly the printed text, in the printed order, except for the known
/// mistakes. Each of those must have its mark.
fn check(document: &str, page: usize, damage: &str, mistakes: &[Mistake]) {
    let lines = read_scan(&format!("{document}-{}-{damage}", page + 1));
    let mut left: Vec<&Mistake> = mistakes.iter().collect();
    let mut expected = Vec::new();
    for (number, line) in source_page(document, page).lines.iter().enumerate() {
        let mut text = line.text();
        left.retain(|(printed, read, has_mark)| {
            if !text.contains(printed) {
                return true;
            }
            text = text.replacen(printed, read, 1);
            let pieces = &lines[number].pieces;
            assert!(pieces.iter().any(|p| has_mark(&p.care)), "no mark: {text}");
            false
        });
        expected.push(text);
    }
    assert!(left.is_empty(), "a known mistake is not in the source");
    let actual: Vec<String> = lines.iter().map(Line::text).collect();
    assert_eq!(actual, expected);
}

const POUNDS: Mistake = ("10 lb", "10 Ib", |care| care.letter_for_digit);

#[test]
fn clean_discharge_summary() {
    check("discharge-summary", 0, "clean", &[]);
    check("discharge-summary", 1, "clean", &[POUNDS]);
}

#[test]
fn tilted_discharge_summary() {
    check("discharge-summary", 0, "tilted", &[]);
    check("discharge-summary", 1, "tilted", &[]);
}

#[test]
fn noisy_discharge_summary() {
    let joined: Mistake = ("03/04/2026 Dis", "03/04/2026Dis", |c| c.unusual_number);
    check("discharge-summary", 0, "noisy", &[joined]);
    check("discharge-summary", 1, "noisy", &[POUNDS]);
}

#[test]
fn clean_lab_report() {
    check("lab-report", 0, "clean", &[]);
}

#[test]
fn tilted_lab_report() {
    check("lab-report", 0, "tilted", &[]);
}

#[test]
fn noisy_lab_report() {
    let lost_flag: Mistake = ("35.2 L", "35.2 -", |care| care.low_confidence);
    check("lab-report", 0, "noisy", &[lost_flag]);
}

#[test]
fn every_flag_in_the_lab_report_is_marked() {
    let lines = read_scan("lab-report-1-clean");
    let flags = lines.iter().flat_map(|line| &line.pieces);
    let flags: Vec<&str> = flags
        .filter(|p| p.care.flag && p.text.len() == 1)
        .map(|p| p.text.as_str())
        .collect();
    assert_eq!(flags, ["H", "L", "L", "H", "L"]);
}

#[test]
fn positions_match_the_text_layer() {
    let lines = read_scan("lab-report-1-clean");
    let source = source_page("lab-report", 0);
    assert_eq!(lines.len(), source.lines.len());
    for (line, source) in lines.iter().zip(&source.lines) {
        let area = line.bounds();
        for token in &source.tokens {
            let (x, y) = (
                (token.bounds.left + token.bounds.right) / 2.0,
                (token.bounds.bottom + token.bounds.top) / 2.0,
            );
            assert!(area.left < x && x < area.right, "{}", token.text);
            assert!(area.bottom < y && y < area.top, "{}", token.text);
        }
        let (first, last) = (&source.tokens[0], &source.tokens[source.tokens.len() - 1]);
        assert!(
            (area.left - first.bounds.left).abs() < 6.0,
            "{}",
            first.text
        );
        assert!(
            (area.right - last.bounds.right).abs() < 6.0,
            "{}",
            last.text
        );
        assert!(area.top - area.bottom < 30.0, "{}", first.text);
    }
}

#[test]
fn a_page_without_text_has_no_lines() {
    assert!(read_scan("blank").is_empty());
}

fn white(width: u32, height: u32) -> PageImage {
    PageImage {
        width,
        height,
        rgba: vec![255; width as usize * height as usize * 4],
    }
}

fn error(image: &PageImage) -> Option<OcrError> {
    READER.read(image, WIDTH, HEIGHT).err()
}

#[test]
fn unusable_images_are_refused() {
    assert_eq!(error(&white(0, 100)), Some(OcrError::BadImage));
    let mut short = white(100, 100);
    short.rgba.pop();
    assert_eq!(error(&short), Some(OcrError::BadImage));

    // The size alone is enough to refuse an image, so these have no pixels.
    for (width, height) in [
        (MAX_IMAGE_SIDE + 1, 1),
        (5_001, 5_000),
        (u32::MAX, u32::MAX),
    ] {
        let image = PageImage {
            width,
            height,
            rgba: Vec::new(),
        };
        assert_eq!(error(&image), Some(OcrError::ImageTooLarge));
    }
}

#[test]
fn odd_shapes_do_not_stop_the_reader() {
    for (width, height) in [(1, 1), (1, 3_000), (3_000, 1), (MAX_IMAGE_SIDE, 20), (7, 5)] {
        assert_eq!(error(&white(width, height)), None, "{width}x{height}");
    }
}

#[test]
fn transparent_pixels_count_as_white_paper() {
    let mut image = white(400, 300);
    image.rgba.fill(0);
    assert!(READER.read(&image, WIDTH, HEIGHT).unwrap().is_empty());
}

#[test]
fn missing_or_damaged_files_are_an_error() {
    let missing = Reader::load(&repository().join("no-such-folder"));
    assert_eq!(missing.err(), Some(OcrError::EngineUnavailable));

    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("damaged-models");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["find-text.onnx", "read-text.onnx", "characters.txt"] {
        std::fs::write(folder.join(name), "This is not a model.").unwrap();
    }
    let damaged = Reader::load(&folder);
    assert_eq!(damaged.err(), Some(OcrError::EngineUnavailable));
}

#[test]
fn the_reader_can_be_unloaded_and_loaded_again() {
    for _ in 0..2 {
        let reader = Reader::load(&ocr_files()).unwrap();
        assert!(reader.read(&white(200, 100), WIDTH, HEIGHT).is_ok());
    }
}

/// Draws a page of a development document, and reads it. This gives the text of each row with more
/// than one piece, and whether all pieces after the first one have the mark for another column.
fn rows_with_gaps(document: &str, page: usize) -> Vec<(String, bool)> {
    let path = repository().join(format!("tests/development/{document}.pdf"));
    let image = PDF_READER
        .draw(&std::fs::read(path).unwrap(), page)
        .unwrap();
    let lines = READER.read(&image, WIDTH, HEIGHT).unwrap();
    let rows = lines.iter().filter(|line| line.pieces.len() > 1);
    rows.map(|line| {
        let is_marked = line.pieces[1..].iter().all(|piece| piece.may_be_apart);
        (line.text(), is_marked)
    })
    .collect()
}

#[test]
fn marks_rows_that_join_two_columns() {
    for (document, page, count) in [("summary-columns", 0, 13), ("summary-columns", 1, 6)] {
        let rows = rows_with_gaps(document, page);
        assert_eq!(rows.len(), count, "{rows:#?}");
        assert!(rows.iter().all(|(_, is_marked)| *is_marked), "{rows:#?}");
    }
    // Two results stand beside each other.
    let rows = rows_with_gaps("portal-results", 0);
    let results = rows.iter().find(|(text, _)| text == "12.9 High 9.8 Low");
    assert!(
        results.is_some_and(|(_, is_marked)| *is_marked),
        "{rows:#?}"
    );
}

#[test]
fn does_not_mark_the_rows_of_a_lab_table() {
    for (document, page) in [("lab-table", 0), ("lab-table", 1), ("lab-fixed-width", 0)] {
        let rows = rows_with_gaps(document, page);
        assert!(rows.len() > 5, "{rows:#?}");
        assert!(rows.iter().all(|(_, is_marked)| !is_marked), "{rows:#?}");
    }
}
