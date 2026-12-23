//! Needs the PDFium library. Run `node scripts/fetch-pdfium.js` first.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use extraction::{Line, Page, PdfError, PdfReader, UNKNOWN_CHARACTER};
use serde_json::Value;

static READER: LazyLock<PdfReader> = LazyLock::new(|| {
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

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(repository().join("tests/fixtures").join(name)).unwrap()
}

fn read(pdf: &[u8]) -> Vec<Page> {
    READER.read(pdf).unwrap()
}

/// Every line with its page number, in order.
fn lines(pages: &[Page]) -> Vec<(u64, &Line)> {
    (1..)
        .zip(pages)
        .flat_map(|(number, page)| page.lines.iter().map(move |line| (number, line)))
        .collect()
}

fn check_fixture(name: &str) {
    let pages = read(&fixture(&format!("{name}.pdf")));
    let found = lines(&pages);

    // Wide gaps in the source become one space, because tokens hold no spaces.
    let text = String::from_utf8(fixture(&format!("{name}.txt"))).unwrap();
    let expected: Vec<String> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let actual: Vec<String> = found.iter().map(|(_, line)| line.text()).collect();
    assert_eq!(actual, expected);

    let answers: Value = serde_json::from_slice(&fixture(&format!("{name}.json"))).unwrap();
    let values = answers["values"].as_array().unwrap();
    assert!(!values.is_empty());
    for value in values {
        let (page, line) = &found[value["line"].as_u64().unwrap() as usize - 1];
        assert_eq!(*page, value["page"], "{value}");
        assert!(
            line.text().contains(value["text"].as_str().unwrap()),
            "{value}"
        );
    }
    assert!(
        found
            .iter()
            .all(|(_, l)| l.tokens.iter().all(|t| !t.hidden))
    );
}

#[test]
fn reads_the_discharge_summary_exactly() {
    check_fixture("discharge-summary");
}

#[test]
fn reads_the_lab_report_exactly() {
    check_fixture("lab-report");
}

#[test]
fn reports_where_each_lab_value_is() {
    let pages = read(&fixture("lab-report.pdf"));
    let found = lines(&pages);
    let answers: Value = serde_json::from_slice(&fixture("lab-report.json")).unwrap();
    let results = answers["lab_results"].as_array().unwrap();
    assert_eq!(results.len(), 16);
    for result in results {
        let (_, line) = found[result["line"].as_u64().unwrap() as usize - 1];
        let value = result["value"].as_str().unwrap();
        // scripts/make-fixtures.py starts the result column 230 points from the left.
        let token = line
            .tokens
            .iter()
            .find(|t| (t.bounds.left - 230.0).abs() < 1.0);
        let token = token.unwrap_or_else(|| panic!("nothing in the result column: {result}"));
        assert_eq!(token.text, value);
        assert!(token.bounds.right > token.bounds.left && token.bounds.right < 300.0);
        assert!(token.bounds.bottom > 0.0 && token.bounds.top < pages[0].height);
    }
}

/// A one-page PDF with the given drawing commands. PDFium rebuilds the missing file index.
fn small_pdf(commands: &str) -> Vec<u8> {
    let length = commands.len();
    format!(
        "%PDF-1.4
1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj
2 0 obj <</Type/Pages/Kids[3 0 R]/Count 1>> endobj
3 0 obj <</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1 5 0 R/F2 6 0 R>>>>>> endobj
4 0 obj <</Length {length}>> stream
{commands}
endstream endobj
5 0 obj <</Type/Font/Subtype/Type1/BaseFont/Helvetica>> endobj
6 0 obj <</Type/Font/Subtype/Type3/FontBBox[0 0 750 750]/FontMatrix[.001 0 0 .001 0 0]/FirstChar 65/LastChar 65/Widths[1000]/CharProcs<</shape 7 0 R>>/Encoding<</Type/Encoding/Differences[65/shape]>>/Resources<<>>>> endobj
7 0 obj <</Length 38>> stream
1000 0 0 0 750 750 d1 0 0 750 750 re f
endstream endobj
trailer <</Root 1 0 R>>
"
    )
    .into_bytes()
}

fn text_of(pages: &[Page]) -> Vec<String> {
    lines(pages).iter().map(|(_, line)| line.text()).collect()
}

#[test]
fn keeps_a_hyphen_at_the_end_of_a_line() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (Take twice-) Tj 0 -15 Td (daily. Range 4.0-) Tj 0 -15 Td (11.0) Tj ET",
    ));
    assert_eq!(
        text_of(&pages),
        ["Take twice-", "daily. Range 4.0-", "11.0"]
    );
}

#[test]
fn marks_text_that_the_page_does_not_show() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (5 mg) Tj 0 -15 Td 3 Tr (50 mg) Tj ET",
    ));
    let hidden: Vec<(String, bool)> = lines(&pages)
        .iter()
        .flat_map(|(_, line)| line.tokens.iter().map(|t| (t.text.clone(), t.hidden)))
        .collect();
    let expected = [("5", false), ("mg", false), ("50", true), ("mg", true)];
    assert_eq!(
        hidden,
        expected.map(|(text, hidden)| (text.to_string(), hidden))
    );
}

#[test]
fn marks_a_character_that_the_pdf_does_not_identify() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (Take 5) Tj /F2 10 Tf (A) Tj /F1 10 Tf ( mg) Tj ET",
    ));
    assert_eq!(text_of(&pages), [format!("Take 5{UNKNOWN_CHARACTER} mg")]);
}

#[test]
fn returns_a_page_without_text_as_empty() {
    let pages = read(&small_pdf("0 0 100 100 re f"));
    assert_eq!(pages.len(), 1);
    assert!(pages[0].lines.is_empty());
}

#[test]
fn explains_files_it_cannot_open() {
    assert_eq!(READER.read(b"not a pdf").err(), Some(PdfError::NotAPdf));
    assert_eq!(READER.read(b"").err(), Some(PdfError::NotAPdf));
}
