//! Needs the PDFium library. Run `node scripts/fetch-pdfium.js` first.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use extraction::{Line, MAX_PAGES, Page, PdfError, PdfReader, UNKNOWN_CHARACTER};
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
        // The box must cover every character. These are Helvetica widths at 10 points.
        let width: f32 = value
            .chars()
            .map(|c| match c {
                '0'..='9' => 5.56,
                '.' => 2.78,
                '<' | '>' => 5.84,
                _ => panic!("add the width of {c}"),
            })
            .sum();
        let found_width = token.bounds.right - token.bounds.left;
        assert!((found_width - width).abs() < 0.1, "{found_width}: {result}");
        assert!(token.bounds.bottom > 0.0 && token.bounds.top < pages[0].height);
    }
}

/// In font F3, "X" means a bold digit five above U+FFFF, "Y" a control character,
/// and "Z" the first half of a pair with no second half.
const MAP: &str = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap
/CMapName /Test def /CMapType 2 def
1 begincodespacerange <00> <FF> endcodespacerange
3 beginbfchar <58> <D835DFD3> <59> <0002> <5A> <D835> endbfchar
endcmap end end";

/// A one-page PDF with the given drawing commands. PDFium rebuilds the missing file index.
fn small_pdf(commands: &str) -> Vec<u8> {
    let length = commands.len();
    let map_length = MAP.len();
    format!(
        "%PDF-1.4
1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj
2 0 obj <</Type/Pages/Kids[3 0 R]/Count 1>> endobj
3 0 obj <</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1 5 0 R/F2 6 0 R/F3 8 0 R>>/ExtGState<</Clear 10 0 R>>>>>> endobj
4 0 obj <</Length {length}>> stream
{commands}
endstream endobj
5 0 obj <</Type/Font/Subtype/Type1/BaseFont/Helvetica>> endobj
6 0 obj <</Type/Font/Subtype/Type3/FontBBox[0 0 750 750]/FontMatrix[.001 0 0 .001 0 0]/FirstChar 65/LastChar 65/Widths[1000]/CharProcs<</shape 7 0 R>>/Encoding<</Type/Encoding/Differences[65/shape]>>/Resources<<>>>> endobj
7 0 obj <</Length 38>> stream
1000 0 0 0 750 750 d1 0 0 750 750 re f
endstream endobj
8 0 obj <</Type/Font/Subtype/Type1/BaseFont/Helvetica/ToUnicode 9 0 R>> endobj
9 0 obj <</Length {map_length}>> stream
{MAP}
endstream endobj
10 0 obj <</Type/ExtGState/ca 0/CA 1>> endobj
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
fn separates_hidden_digits_from_the_digits_that_the_page_shows() {
    // Each page shows "5 mg". The zero is there but has no ink.
    let hidden_zero = [
        "3 Tr (0) Tj 0 Tr",
        "7 Tr (0) Tj 0 Tr",
        "q /Clear gs (0) Tj Q",
    ];
    for zero in hidden_zero {
        let pages = read(&small_pdf(&format!(
            "BT /F1 10 Tf 54 700 Td (5) Tj {zero} ( mg) Tj ET"
        )));
        let tokens: Vec<(String, bool)> = lines(&pages)
            .iter()
            .flat_map(|(_, line)| line.tokens.iter().map(|t| (t.text.clone(), t.hidden)))
            .collect();
        let expected = [("5", false), ("0", true), ("mg", false)];
        assert_eq!(
            tokens,
            expected.map(|(text, hidden)| (text.to_string(), hidden)),
            "{zero}"
        );
    }
}

#[test]
fn keeps_outlined_text_visible_when_only_its_fill_is_clear() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td /Clear gs 1 Tr (5 mg) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["5 mg"]);
    assert!(pages[0].lines[0].tokens.iter().all(|t| !t.hidden));
}

#[test]
fn keeps_a_digit_that_pdfium_splits_in_two() {
    let pages = read(&small_pdf("BT /F3 10 Tf 54 700 Td (1X5 mg) Tj ET"));
    assert_eq!(text_of(&pages), ["1\u{1D7D3}5 mg"]);
}

#[test]
fn marks_control_characters_and_half_characters_as_unknown() {
    let pages = read(&small_pdf(
        "BT /F3 10 Tf 54 700 Td (1Y5 mg) Tj 0 -15 Td (1Z5 mg) Tj ET",
    ));
    let expected = format!("1{UNKNOWN_CHARACTER}5 mg");
    assert_eq!(text_of(&pages), [expected.clone(), expected]);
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
fn draws_a_page_the_right_way_up_in_its_own_colors() {
    // A red box in the top-left corner of a 612 by 792 page.
    let image = READER
        .draw(&small_pdf("1 0 0 rg 0 692 100 100 re f"), 0)
        .unwrap();
    let ratio = image.width as f32 / image.height as f32;
    assert!((ratio - 612.0 / 792.0).abs() < 0.01);
    assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
    assert_eq!(image.rgba[..4], [255, 0, 0, 255]);
    assert_eq!(image.rgba[image.rgba.len() - 4..], [255, 255, 255, 255]);
}

#[test]
fn draws_a_rotated_page_the_way_a_reader_sees_it() {
    // A quarter turn clockwise moves the red box from the top-left corner to the top-right.
    let page = String::from_utf8(small_pdf("1 0 0 rg 0 692 100 100 re f")).unwrap();
    let rotated = page.replace("/MediaBox", "/Rotate 90/MediaBox");
    let image = READER.draw(rotated.as_bytes(), 0).unwrap();
    assert!(image.width > image.height);
    let top_right = (image.width as usize - 1) * 4;
    assert_eq!(image.rgba[..4], [255, 255, 255, 255]);
    assert_eq!(image.rgba[top_right..top_right + 4], [255, 0, 0, 255]);
}

#[test]
fn draws_very_long_and_very_wide_pages_in_a_small_image() {
    let page = String::from_utf8(small_pdf("")).unwrap();
    for size in ["100 14000", "1 14000", "14000 1"] {
        let page = page.replace("[0 0 612 792]", &format!("[0 0 {size}]"));
        let image = READER.draw(page.as_bytes(), 0).unwrap();
        assert!((1..=1600).contains(&image.width), "{size}");
        assert!((1..=2400).contains(&image.height), "{size}");
    }
}

#[test]
fn does_not_draw_a_page_that_is_not_there() {
    let result = READER.draw(&small_pdf(""), 1);
    assert_eq!(result.err(), Some(PdfError::Unreadable));
}

#[test]
fn limits_the_number_of_pages() {
    let one_page = String::from_utf8(small_pdf("")).unwrap();
    let with_pages = |count: usize| {
        let kids = "3 0 R ".repeat(count);
        one_page.replace(
            "/Kids[3 0 R]/Count 1",
            &format!("/Kids[{kids}]/Count {count}"),
        )
    };
    let most = READER.read(with_pages(MAX_PAGES).as_bytes());
    assert_eq!(most.map(|pages| pages.len()), Ok(MAX_PAGES));
    let too_many = READER.read(with_pages(MAX_PAGES + 1).as_bytes());
    assert_eq!(too_many.err(), Some(PdfError::TooManyPages));
}

#[test]
fn explains_files_it_cannot_open() {
    assert_eq!(READER.read(b"not a pdf").err(), Some(PdfError::NotAPdf));
    assert_eq!(READER.read(b"").err(), Some(PdfError::NotAPdf));
}
