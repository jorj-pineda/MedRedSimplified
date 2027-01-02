//! Needs the PDFium library. Run `node scripts/fetch-pdfium.js` first.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use extraction::{Bounds, Line, MAX_PAGES, Page, PdfError, PdfReader, Token, UNKNOWN_CHARACTER};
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

/// The lines that a person reads on the page.
/// Wide gaps in the source become one space, because tokens hold no spaces.
fn expected_lines(name: &str) -> Vec<String> {
    let text = String::from_utf8(fixture(&format!("{name}.txt"))).unwrap();
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

fn check_fixture(name: &str) {
    let pages = read(&fixture(&format!("{name}.pdf")));
    let found = lines(&pages);

    let expected = expected_lines(name);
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

#[test]
fn keeps_the_cells_of_a_table_apart_when_it_is_drawn_by_column() {
    let found = text_of(&read(&fixture("lab-columns.pdf")));
    let columns = [
        "Test",
        "Total cholesterol",
        "HDL cholesterol",
        "LDL cholesterol",
        "Triglycerides",
        "TSH",
        "Free T4",
        "Result",
        "212",
        "48",
        "131",
        "145",
        "0.21",
        "1.4",
        "Flag",
        "H",
        "H",
        "L",
        "Units",
        "mg/dL",
        "mg/dL",
        "mg/dL",
        "mg/dL",
        "uIU/mL",
        "ng/dL",
        "Reference range",
        "<200",
        ">39",
        "<100",
        "<150",
        "0.40-4.50",
        "0.8-1.8",
    ];
    let start = found.iter().position(|line| line == "Test").unwrap();
    assert_eq!(found[start..start + columns.len()], columns);
}

#[test]
fn does_not_split_one_test_with_two_units_into_two_tests() {
    // One row: Hemoglobin A1c is 6.5 % or 48 mmol/mol. "Hemoglobin 6.5 %" would be another test.
    check_stays_apart(&[
        (54.0, 715.0, "Test"),
        (54.0, 700.0, "Hemoglobin"),
        (54.0, 688.0, "A1c"),
        (125.0, 715.0, "Result"),
        (125.0, 700.0, "6.5"),
        (125.0, 688.0, "48"),
        (190.0, 715.0, "Units"),
        (190.0, 700.0, "%"),
        (190.0, 688.0, "mmol/mol"),
    ]);
}

#[test]
fn keeps_raised_fractions_whole_and_withholds_a_stacked_one() {
    let mut expected = expected_lines("raised-fractions");
    let stacked = expected.iter_mut().find(|l| l.starts_with("Furosemide"));
    let stacked = stacked.expect("the fixture has a stacked fraction");
    *stacked = stacked.replace("1/2", "\u{FFFD}");
    assert_eq!(text_of(&read(&fixture("raised-fractions.pdf"))), expected);
}

#[test]
fn reads_form_fields_on_lines_of_their_own() {
    // A person sees "How much: 10 mg". The reader never decides which label a value belongs to.
    let expected: Vec<String> = expected_lines("form-fields")
        .iter()
        .flat_map(|line| match line.split_once(' ') {
            Some((mark @ ("☑" | "☐"), text)) => vec![mark.to_string(), text.to_string()],
            _ => match line.split_once(": ") {
                Some((label, value)) if !line.contains("Clinic") => {
                    vec![format!("{label}:"), value.to_string()]
                }
                _ => vec![line.clone()],
            },
        })
        .collect();
    let pages = read(&fixture("form-fields.pdf"));
    assert_eq!(text_of(&pages), expected);
}

#[test]
fn draws_form_fields_the_way_they_are_filled() {
    let image = READER.draw(&fixture("form-fields.pdf"), 0).unwrap();
    let scale = image.width as f32 / 612.0;
    let has_ink = |left: f32, bottom: f32, right: f32, top: f32| {
        let pixel = |points: f32| (points * scale) as usize;
        (pixel(792.0 - top)..pixel(792.0 - bottom)).any(|y| {
            (pixel(left)..pixel(right)).any(|x| {
                let at = (y * image.width as usize + x) * 4;
                image.rgba[at..at + 3].iter().all(|&color| color < 80)
            })
        })
    };
    // Positions from scripts/make-fixtures.py. Each area stays inside the border of its field.
    for bottom in [683.0, 668.0, 653.0, 638.0] {
        assert!(has_ink(132.0, bottom + 2.0, 278.0, bottom + 9.0));
    }
    assert!(
        has_ink(57.0, 605.0, 62.0, 610.0),
        "the first box is checked"
    );
    assert!(!has_ink(57.0, 590.0, 62.0, 595.0), "the second is not");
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
3 0 obj <</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1 5 0 R/F2 6 0 R/F3 8 0 R/Bold<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold>>/TimesBold<</Type/Font/Subtype/Type1/BaseFont/Times-Bold>>/Times<</Type/Font/Subtype/Type1/BaseFont/Times-Roman>>/Courier<</Type/Font/Subtype/Type1/BaseFont/Courier>>/Arial<</Type/Font/Subtype/TrueType/BaseFont/ArialMT>>/Calibri<</Type/Font/Subtype/TrueType/BaseFont/Calibri>>>>/ExtGState<</Clear 10 0 R/Faint<</ca .05>>>>>>>> endobj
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
fn keeps_digits_raised_if_pdfium_ends_the_line_before_them() {
    // Google Docs raises a digit by a third of the text size.
    let raised = |rise: f32, x: f32, size: f32, digit: &str| {
        text_of(&read(&small_pdf(&format!(
            "BT /F1 11 Tf 54 700 Td (WBC 11.8 x 10) Tj ET BT /F1 {size} Tf {x} {} Td ({digit}) Tj ET BT /F1 11 Tf 131.7 700 Td (/uL high) Tj ET",
            700.0 + rise
        ))))
    };
    for rise in [3.0, 3.6, 4.4, 5.0] {
        assert_eq!(
            raised(rise, 128.0, 6.6, "3"),
            ["WBC 11.8 x 10³/uL high"],
            "{rise}"
        );
    }
    // The end of the line above, a digit that stands apart, and a digit of the same size.
    for (rise, x, size) in [(9.0, 128.0, 6.6), (4.4, 200.0, 6.6), (4.4, 128.0, 11.0)] {
        let lines = raised(rise, x, size, "3");
        assert!(lines.iter().all(|line| !line.contains('³')), "{lines:?}");
    }
    // Small text beside the large number of a step.
    for text in ["1/2 tablet", "1 tablet", "12.5 mg", "3, then 2"] {
        let pdf = small_pdf(&format!(
            "BT /F1 20 Tf 54 700 Td (1) Tj ET BT /F1 11 Tf 68 707 Td ({text}) Tj ET"
        ));
        assert_eq!(text_of(&read(&pdf)), ["1", text]);
    }
    // The unit is smaller and a little higher than its number.
    let pdf = small_pdf(
        "BT /F1 20 Tf 54 700 Td (1) Tj ET BT /F1 11 Tf 68 707 Td (1) Tj ET BT /F1 9 Tf 77 709 Td (mg) Tj ET",
    );
    assert_eq!(text_of(&read(&pdf)), ["1", "1 mg"]);
}

/// A large number, and smaller text beside it.
fn beside_a_large_number(text: &str, unit: &str, gap: f32, rise: f32) -> String {
    // A digit of Helvetica is 0.556 of its size wide, and a slash 0.278.
    let width = |c: char| if c == '/' { 0.278 } else { 0.556 };
    let start = 54.0 + 0.556 * 14.0 + gap;
    let end = start + 8.0 * text.chars().map(width).sum::<f32>();
    let pdf = small_pdf(&format!(
        "BT /F1 14 Tf 54 700 Td (1) Tj ET BT /F1 8 Tf {start} {0} Td ({text}) Tj ET BT /F1 8 Tf {end} {0} Td ({unit}) Tj ET",
        700.0 + rise
    ));
    text_of(&read(&pdf)).join("|")
}

#[test]
fn keeps_the_number_of_a_step_apart_from_the_dose_beside_it() {
    for rise in [0.0, 1.0, 3.0, 4.0, 6.0] {
        for gap in [0.0, 1.0, 3.0, 8.0] {
            // Without a gap, the page can also show 12 with a smaller 2.
            let is_unknown = rise < 2.0 && gap < 2.0;
            for text in ["1", "2", "12"] {
                let read = beside_a_large_number(text, " mg daily", gap, rise);
                let expected = [format!("1 {text} mg daily"), format!("1|{text} mg daily")];
                let is_right = if is_unknown {
                    read == "\u{FFFD} mg daily"
                } else {
                    expected.contains(&read)
                };
                assert!(is_right, "{read}, {gap} apart, {rise} up");
            }
            // "1 1/2 tablet" would be three times the dose.
            let read = beside_a_large_number("1/2", " tablet", gap, rise);
            let expected = if is_unknown {
                "\u{FFFD}/2 tablet"
            } else {
                "1|1/2 tablet"
            };
            assert_eq!(read, expected, "{gap} apart, {rise} up");
        }
    }
    // The number of a footnote stays with its word.
    assert_eq!(beside_a_large_number("2", "", 0.0, 3.0), "1²");
}

#[test]
fn keeps_a_mixed_number_with_a_smaller_fraction() {
    for size in [8, 9, 10] {
        let pdf = small_pdf(&format!(
            "BT /F1 12 Tf 54 700 Td (Take 1 ) Tj /F1 {size} Tf (1/2) Tj /F1 12 Tf ( tablets daily) Tj ET"
        ));
        assert_eq!(text_of(&read(&pdf)), ["Take 1 1/2 tablets daily"], "{size}");
        let pdf = small_pdf(&format!(
            "BT /F1 12 Tf 54 700 Td (Take 1 ) Tj /F1 {size} Tf (1/2) Tj /F1 12 Tf 0 -15 Td (tablets daily) Tj ET"
        ));
        assert_eq!(
            text_of(&read(&pdf)),
            ["Take 1 1/2", "tablets daily"],
            "{size}"
        );
        // Nothing else on the line, or a smaller name beside it.
        for (name, expected) in [("", "1 1/2"), ("Warfarin ", "Warfarin 1 1/2")] {
            let pdf = small_pdf(&format!(
                "BT /F1 10 Tf 54 700 Td ({name}) Tj /F1 12 Tf (1 ) Tj /F1 {size} Tf (1/2) Tj /F1 12 Tf 0 -15 Td (tablets daily) Tj ET"
            ));
            let lines = text_of(&read(&pdf));
            assert_eq!(lines, [expected, "tablets daily"], "{size}");
        }
    }
}

#[test]
fn keeps_a_range_that_starts_with_a_smaller_fraction() {
    for (small, rest) in [
        ("1/2-", "2 tablets daily"),
        ("1/2,", " then 2 tablets daily"),
    ] {
        let pdf = small_pdf(&format!(
            "BT /F1 12 Tf 54 700 Td (Take 1 ) Tj /F1 9 Tf ({small}) Tj /F1 12 Tf ({rest}) Tj ET"
        ));
        assert_eq!(text_of(&read(&pdf)), [format!("Take 1 {small}{rest}")]);
    }
}

/// A step number starts its line or its column.
#[test]
fn a_number_after_words_does_not_count_a_step() {
    for (before, small, expected) in [
        ("WBC 5 x 10", "9", "WBC 5 x 10\u{2079} cells"),
        ("Take 1", "2", "Take 1\u{00B2} cells"),
    ] {
        let pdf = small_pdf(&format!(
            "BT /F1 12 Tf 54 700 Td ({before}) Tj /F1 8 Tf 4 Ts ({small}) Tj /F1 12 Tf 3 Ts ( cells) Tj ET"
        ));
        assert_eq!(text_of(&read(&pdf)), [expected]);
    }
    let pdf = small_pdf(
        "BT /F1 12 Tf 54 700 Td (Plan) Tj ET BT /F1 14 Tf 154 700 Td (1) Tj ET BT /F1 8 Tf 162 704 Td (2 mg) Tj ET",
    );
    let text = text_of(&read(&pdf)).join("|");
    assert!(
        text.ends_with("1 2 mg") || text.ends_with("1|2 mg"),
        "{text}"
    );
}

#[test]
fn a_value_in_a_column_is_not_a_step() {
    for (cell, expected) in [
        (
            "(1 ) Tj /F1 9 Tf (1/2) Tj ET BT /F1 10 Tf 314 700 Td (daily) Tj",
            "Warfarin 1 1/2 daily",
        ),
        (
            "(10) Tj /F1 8 Tf 4 Ts (3) Tj /F1 10 Tf 2 Ts ( cells/uL) Tj",
            "Warfarin 10\u{00B3} cells/uL",
        ),
        (
            "(10) Tj /F1 8 Tf 4 Ts (3) Tj /F1 10 Tf 3 Ts ( cells/uL) Tj",
            "Warfarin 10\u{00B3} cells/uL",
        ),
        (
            "(1 ) Tj /F1 9 Tf (1/2) Tj /F1 10 Tf ( tablets) Tj",
            "Warfarin 1 1/2 tablets",
        ),
        (
            "(10) Tj /F1 8 Tf 4 Ts (3) Tj ET BT /F1 8 Tf 314 702 Td (High) Tj",
            "Warfarin 10\u{00B3} High",
        ),
        (
            "(10) Tj /F1 8 Tf 4 Ts (3) Tj /F1 9 Tf 3 Ts ( cells/uL) Tj",
            "Warfarin 10\u{00B3} cells/uL",
        ),
    ] {
        let pdf = small_pdf(&format!(
            "BT /F1 10 Tf 54 700 Td (Warfarin) Tj ET BT /F1 12 Tf 154 700 Td {cell} ET"
        ));
        assert_eq!(text_of(&read(&pdf)), [expected]);
    }
}

#[test]
fn a_small_number_does_not_count_a_step() {
    let pdf = small_pdf(
        "BT /F1 9 Tf 54 700 Td (1 ) Tj /F1 12 Tf (1/2 tablets) Tj ET BT /F1 9 Tf 54 600 Td (1) Tj /F1 12 Tf (2 mg) Tj ET",
    );
    assert_eq!(text_of(&read(&pdf)), ["1 1/2 tablets", "12 mg"]);
}

#[test]
fn keeps_an_exponent_before_a_raised_unit() {
    for rise in ["0", "1.5", "2", "3"] {
        for unit in ["/L", "/uL", "/mm"] {
            let pdf = small_pdf(&format!(
                "BT /F1 12 Tf 54 700 Td (WBC 5 x 10) Tj /F1 8 Tf 4 Ts (9) Tj /F1 12 Tf {rise} Ts ({unit}) Tj ET"
            ));
            let lines = text_of(&read(&pdf));
            assert_eq!(lines, [format!("WBC 5 x 10\u{2079}{unit}")], "{rise} up");
        }
    }
}

#[test]
fn reads_the_symbols_of_office_fonts() {
    let read_with = |font: &str, symbols: [u32; 3]| {
        let codes: String = (65..)
            .zip(symbols)
            .map(|(code, symbol)| format!("<{code:02X}><{symbol:04X}>\n"))
            .collect();
        let map = format!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap 1 begincodespacerange <00><FF> endcodespacerange 3 beginbfchar\n{codes}endbfchar endcmap end end"
        );
        let pdf = small_pdf(
            "BT /F3 12 Tf 54 700 Td (A) Tj /F1 12 Tf ( Take 5 mg if ) Tj /F3 12 Tf (B) Tj /F1 12 Tf ( 100 ) Tj /F3 12 Tf (C) Tj ET",
        );
        let pdf = String::from_utf8(pdf).unwrap();
        let pdf = pdf.replace(
            "/BaseFont/Helvetica/ToUnicode",
            &format!("/BaseFont/{font}/FirstChar 65/LastChar 67/Widths[600 600 600]/FontDescriptor<</Type/FontDescriptor/FontName/{font}/Flags 4>>/ToUnicode"),
        );
        let start = pdf.find("9 0 obj").unwrap();
        let end = start + pdf[start..].find("endobj").unwrap();
        let pdf = format!(
            "{}9 0 obj <</Length {}>> stream\n{map}\nendstream {}",
            &pdf[..start],
            map.len(),
            &pdf[end..]
        );
        text_of(&read(pdf.as_bytes())).join("|")
    };
    let symbols = [0xF0B7, 0xF0B3, 0xF0B0];
    assert_eq!(read_with("SymbolMT", symbols), "• Take 5 mg if ≥ 100 °");
    let private = "\u{F0B7} Take 5 mg if \u{F0B3} 100 \u{F0B0}";
    assert_eq!(read_with("Helvetica", symbols), private);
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

/// The objects of a PDF with three pages. The first one is the root, and the second one is the list
/// of pages. `more` goes into that list, such as `/Count 3`.
fn three_pages(more: &str) -> Vec<String> {
    let page = |text: usize| {
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents {text} 0 R
            /Resources<</Font<</F1 9 0 R>>>>>>"
        )
    };
    let text = |words: &str| {
        let commands = format!("BT /F1 10 Tf 54 700 Td ({words}) Tj ET");
        let length = commands.len();
        format!("<</Length {length}>> stream\n{commands}\nendstream")
    };
    vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        format!("<</Type/Pages/Kids[3 0 R 4 0 R 5 0 R]{more}>>"),
        page(6),
        page(7),
        page(8),
        text("Take 5 mg daily"),
        text("Stop warfarin"),
        text("Call your doctor"),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_string(),
    ]
}

/// A PDF with these objects, counted from one.
fn pdf_of(objects: &[String]) -> Vec<u8> {
    let mut pdf = "%PDF-1.5\n".to_string();
    for (number, object) in objects.iter().enumerate() {
        pdf += &format!("{} 0 obj {object} endobj\n", number + 1);
    }
    pdf += "trailer <</Root 1 0 R>>\n";
    pdf.into_bytes()
}

/// The same PDF with everything except its streams inside one stream, as many programs save it.
fn packed_pdf_of(objects: &[String]) -> Vec<u8> {
    let is_stream = |object: &String| object.ends_with("endstream");
    let mut pdf = b"%PDF-1.5\n".to_vec();
    let (mut numbers, mut inside) = (String::new(), String::new());
    let mut packed = 0;
    // For each object: in the file or in the stream, where, and its position there.
    let pack = objects.len() + 1;
    let mut table = vec![(0, 0, 0)];
    for (at, object) in objects.iter().enumerate() {
        if is_stream(object) {
            table.push((1, pdf.len(), 0));
            pdf.extend(format!("{} 0 obj {object} endobj\n", at + 1).bytes());
        } else {
            table.push((2, pack, packed));
            packed += 1;
            numbers += &format!("{} {} ", at + 1, inside.len());
            inside += object;
            inside.push(' ');
        }
    }
    table.push((1, pdf.len(), 0));
    let (first, length) = (numbers.len(), numbers.len() + inside.len());
    pdf.extend(
        format!(
            "{pack} 0 obj <</Type/ObjStm/N {packed}/First {first}/Length {length}>> stream
{numbers}{inside}
endstream endobj\n"
        )
        .bytes(),
    );
    let start = pdf.len();
    table.push((1, start, 0));
    let (size, length) = (table.len(), 4 * table.len());
    pdf.extend(
        format!(
            "{} 0 obj <</Type/XRef/Root 1 0 R/W[1 2 1]/Size {size}/Length {length}>> stream\n",
            pack + 1
        )
        .bytes(),
    );
    for (kind, place, position) in table {
        let place = u16::try_from(place).unwrap().to_be_bytes();
        pdf.extend([kind, place[0], place[1], position]);
    }
    pdf.extend(format!("\nendstream endobj\nstartxref\n{start}\n%%EOF\n").bytes());
    pdf
}

#[test]
fn refuses_a_file_that_names_fewer_pages_than_it_has() {
    let all = ["Take 5 mg daily", "Stop warfarin", "Call your doctor"];
    for (name, build) in [
        ("plain", pdf_of as fn(&[String]) -> Vec<u8>),
        ("packed", packed_pdf_of),
    ] {
        let read = |objects: &[String]| READER.read(&build(objects)).map(|pages| text_of(&pages));
        assert_eq!(
            read(&three_pages("/Count 3")),
            Ok(all.map(String::from).to_vec()),
            "{name}"
        );
        for count in [
            "/Count 1",
            "/Count 2",
            "/Count  2 ",
            "/Count 02",
            "/C#6funt 2",
        ] {
            let result = read(&three_pages(count));
            assert_eq!(result.err(), Some(PdfError::Unreadable), "{name} {count}");
        }
        // The number stands in an object of its own.
        let mut objects = three_pages("/Count 10 0 R");
        objects.push("2".to_string());
        assert_eq!(read(&objects).err(), Some(PdfError::Unreadable), "{name}");
        objects[9] = "3".to_string();
        assert_eq!(read(&objects).map(|text| text.len()), Ok(3), "{name}");
        // Pages in a list inside the list.
        let mut objects = three_pages("");
        objects[1] = "<</Type/Pages/Kids[3 0 R 10 0 R]/Count 2>>".to_string();
        objects.push("<</Type/Pages/Parent 2 0 R/Kids[4 0 R 5 0 R]/Count 1>>".to_string());
        assert_eq!(read(&objects).err(), Some(PdfError::Unreadable), "{name}");
        // The inner list says that it is a page.
        objects[9] = "<</Type/Page/Parent 2 0 R/Kids[4 0 R 5 0 R]/Count 2>>".to_string();
        assert_eq!(read(&objects).err(), Some(PdfError::Unreadable), "{name}");
        objects[1] = "<</Type/Pages/Kids[3 0 R 10 0 R]/Count 3>>".to_string();
        assert_eq!(read(&objects).map(|text| text.len()), Ok(3), "{name}");
    }
}

#[test]
fn reads_every_page_if_the_list_of_pages_gives_settings_to_all_of_them() {
    for settings in [
        "/CropBox[18 18 594 774]",
        "/MediaBox[0 0 300 300]",
        "/Rotate 90",
        "/CropBox[18 18 594 774]/Rotate 270/Resources<<>>",
        "/CropBox[1000 1000 1100 1100]",
        "/UserUnit 2",
    ] {
        let pages = READER.read(&pdf_of(&three_pages(&format!("/Count 3{settings}"))));
        assert_eq!(pages.map(|pages| pages.len()), Ok(3), "{settings}");
        let pages = READER.read(&pdf_of(&three_pages(&format!("/Count 2{settings}"))));
        assert_eq!(pages.err(), Some(PdfError::Unreadable), "{settings}");
        // The settings stand in a list inside the list.
        let mut objects = three_pages("");
        objects[1] = "<</Type/Pages/Kids[3 0 R 10 0 R]/Count 3>>".to_string();
        objects.push(format!(
            "<</Type/Pages/Parent 2 0 R/Kids[4 0 R 5 0 R]/Count 2{settings}>>"
        ));
        let pages = READER.read(&pdf_of(&objects));
        assert_eq!(pages.map(|pages| pages.len()), Ok(3), "{settings}");
    }
}

#[test]
fn refuses_a_list_of_pages_that_leads_back_to_itself() {
    // PDFium gives the first page three times.
    let mut objects = three_pages("");
    objects[1] = "<</Type/Pages/Kids[3 0 R 10 0 R]/Count 3>>".to_string();
    objects.push("<</Type/Pages/Parent 2 0 R/Kids[2 0 R]/Count 2>>".to_string());
    let result = READER.read(&pdf_of(&objects));
    assert_eq!(result.err(), Some(PdfError::Unreadable));
}

#[test]
fn reads_every_page_if_the_file_gives_no_useful_number_of_pages() {
    for count in ["", "/Count 0", "/Count -1", "/Count/x"] {
        let pages = READER.read(&pdf_of(&three_pages(count)));
        assert_eq!(pages.map(|pages| pages.len()), Ok(3), "{count}");
    }
}

/// Every PDF that the app can open among the test documents.
fn documents() -> Vec<(String, Vec<u8>)> {
    let mut documents = Vec::new();
    for folder in ["tests/fixtures", "tests/development"] {
        for file in std::fs::read_dir(repository().join(folder)).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            // This one needs a password.
            if name.ends_with(".pdf") && name != "locked.pdf" {
                documents.push((name, std::fs::read(path).unwrap()));
            }
        }
    }
    assert!(documents.len() > 10);
    documents
}

#[test]
fn never_leaves_out_text_when_zeros_replace_a_part_of_a_test_document() {
    // A bad download or a bad disk can leave zeros in a part of the file.
    let check = |(name, pdf): &(String, Vec<u8>)| {
        let whole: Vec<String> = read(pdf).iter().map(shown_words).collect();
        let mut refused = 0;
        for (size, step) in [(16, 7), (512, 10)] {
            for percent in (1..100).step_by(step) {
                let start = pdf.len() * percent / 100;
                let end = pdf.len().min(start + size);
                let mut damaged = pdf.clone();
                damaged[start..end].fill(0);
                match READER.read(&damaged) {
                    Ok(pages) => {
                        let words: Vec<String> = pages.iter().map(shown_words).collect();
                        assert!(words == whole, "{name}: {size} zeros at {percent}%");
                    }
                    Err(_) => refused += 1,
                }
            }
        }
        assert!(refused > 0, "{name}");
    };
    documents().iter().for_each(check);
}

#[test]
fn refuses_a_file_with_one_wrong_byte_in_its_text() {
    let mut pdf = fixture("discharge-summary.pdf");
    let word = b"stream";
    let start = pdf.windows(word.len()).position(|w| w == word).unwrap();
    pdf[start + 200] ^= 1;
    assert_eq!(READER.read(&pdf).err(), Some(PdfError::Unreadable));
}

#[test]
fn refuses_a_file_without_pages() {
    let one_page = String::from_utf8(small_pdf("")).unwrap();
    let pdf = one_page.replace("/Kids[3 0 R]/Count 1", "/Count 0");
    let result = READER.read(pdf.as_bytes());
    assert_eq!(result.err(), Some(PdfError::Unreadable));
}

/// Draws each piece of text at its own position, in the given order.
fn placed(pieces: &[(f32, f32, &str)]) -> Vec<String> {
    let commands: Vec<String> = pieces
        .iter()
        .map(|(x, y, text)| format!("BT /F1 10 Tf {x} {y} Td ({text}) Tj ET"))
        .collect();
    text_of(&read(&small_pdf(&commands.join("\n"))))
}

#[test]
fn keeps_other_raised_digits_raised() {
    // "5 Ts" raises text by five points. Without this, 10³ would become 103.
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (WBC 11.8 10) Tj /F1 6 Tf 5 Ts (3) Tj /F1 10 Tf 0 Ts (/uL high) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["WBC 11.8 10³/uL high"]);
}

#[test]
fn does_not_make_a_fraction_from_an_underlined_number() {
    // The line below the 1 is an underline, and the 2 is on the next line of text.
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (1) Tj 0 -11 Td (2) Tj ET 54 698 5.5 0.5 re f",
    ));
    assert_eq!(text_of(&pages), ["1", "2"]);
}

#[test]
fn withholds_a_stacked_fraction_in_a_sentence() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (Take ) Tj /F1 6 Tf 24 4.5 Td (1) Tj 0 -6.5 Td (2) Tj /F1 10 Tf 5 2 Td (tablet) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["Take \u{FFFD} tablet"]);
}

#[test]
fn does_not_join_two_columns_of_sentences() {
    let columns = [
        (54.0, 700.0, "Take 1 tablet of aspirin"),
        (54.0, 685.0, "2 times a day with food"),
        (54.0, 670.0, "until your next visit"),
        (320.0, 700.0, "Do not drive or drink"),
        (320.0, 685.0, "2 days after surgery"),
        (320.0, 670.0, "3 beers are too many"),
    ];
    assert_eq!(placed(&columns), columns.map(|(_, _, text)| text));
}

#[test]
fn does_not_join_a_short_list_beside_a_medicine() {
    let columns = [
        (54.0, 700.0, "Aspirin 81 mg"),
        (54.0, 685.0, "Metformin 500 mg"),
        (320.0, 700.0, "Chest pain"),
        (320.0, 685.0, "Trouble breathing"),
    ];
    assert_eq!(placed(&columns), columns.map(|(_, _, text)| text));
}

/// Adds annotations to a small PDF. Each one is a dictionary without its brackets.
fn pdf_with_annotations(commands: &str, annotations: &[&str]) -> Vec<u8> {
    let page = String::from_utf8(small_pdf(commands)).unwrap();
    let numbers = 20..20 + annotations.len();
    let references: String = numbers.clone().map(|n| format!("{n} 0 R ")).collect();
    let objects: String = numbers
        .zip(annotations)
        .map(|(n, body)| format!("{n} 0 obj <</Type/Annot{body}>> endobj\n"))
        .collect();
    page.replace(
        "/Pages 2 0 R",
        &format!("/Pages 2 0 R/AcroForm<</Fields[{references}]>>"),
    )
    .replace(
        "/Contents 4 0 R",
        &format!("/Annots[{references}]/Contents 4 0 R"),
    )
    .replace("trailer", &format!("{objects}trailer"))
    .into_bytes()
}

const ONE_LABEL: &str = "BT /F1 10 Tf 54 700 Td (Notes:) Tj ET";

#[test]
fn keeps_each_line_of_a_tall_form_field_apart() {
    let field = "/Subtype/Widget/FT/Tx/Ff 4096/T(a)/Rect[100 670 300 712]/V(Do not drive\\nWalk 10 minutes)";
    let pages = read(&pdf_with_annotations(ONE_LABEL, &[field]));
    assert_eq!(
        text_of(&pages),
        ["Notes:", "Do not drive", "Walk 10 minutes"]
    );
}

#[test]
fn shows_a_control_character_in_a_form_field_as_unknown() {
    let field = "/Subtype/Widget/FT/Tx/T(a)/Rect[100 696 300 712]/V<FEFF0035001F0030>";
    let pages = read(&pdf_with_annotations(ONE_LABEL, &[field]));
    assert_eq!(text_of(&pages), ["Notes:", "5\u{FFFD}0"]);
}

#[test]
fn leaves_out_fields_that_the_page_does_not_show() {
    let empty = "/Subtype/Widget/FT/Tx/T(a)/Rect[100 696 200 712]";
    let hidden = "/Subtype/Widget/FT/Tx/T(b)/F 2/Rect[100 696 200 712]/V(10 mg)";
    let pages = read(&pdf_with_annotations(ONE_LABEL, &[empty, hidden]));
    assert_eq!(text_of(&pages), ["Notes:"]);
}

#[test]
fn marks_a_typed_note_that_it_cannot_read() {
    let note = "/Subtype/FreeText/DA(/Helv 10 Tf)/Rect[54 600 200 620]/Contents(Stop aspirin)";
    let pages = read(&pdf_with_annotations(ONE_LABEL, &[note]));
    assert_eq!(text_of(&pages), ["Notes:", "\u{FFFD}"]);
}

/// These pieces must stay apart, because joining any of them would say something false.
fn check_stays_apart(pieces: &[(f32, f32, &str)]) {
    let expected: Vec<&str> = pieces.iter().map(|(_, _, text)| *text).collect();
    assert_eq!(placed(pieces), expected);
}

#[test]
fn does_not_give_a_stopped_medicine_the_dose_of_another() {
    check_stays_apart(&[
        (54.0, 715.0, "STOP taking:"),
        (54.0, 700.0, "Warfarin"),
        (54.0, 685.0, "Aspirin"),
        (320.0, 715.0, "START taking:"),
        (320.0, 700.0, "5 mg daily"),
        (320.0, 685.0, "10 mg nightly"),
    ]);
}

#[test]
fn withholds_a_stacked_fraction_that_is_alone_in_a_cell() {
    // "Warfarin 1 tablet" would double the dose.
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (Warfarin) Tj 176 0 Td (tablet) Tj ET
        BT /F1 6 Tf 180 704.5 Td (1) Tj 0 -6.5 Td (2) Tj ET 179 703 5 .5 re f",
    ));
    let text = text_of(&pages).join(" ");
    assert!(text.contains('\u{FFFD}'), "{text}");
    assert!(!text.contains(['1', '2']), "{text}");
}

#[test]
fn does_not_make_a_fraction_across_two_lines() {
    check_stays_apart(&[(54.0, 700.0, "Take 1"), (84.0, 685.0, "/2 times daily")]);
    check_stays_apart(&[(500.0, 750.0, "Page 1"), (531.0, 50.0, "/2")]);
}

#[test]
fn does_not_withhold_digits_because_of_hidden_text() {
    let pages = read(&small_pdf(
        "BT /F1 6 Tf 54 700 Td (1) Tj 0 -8 Td (2) Tj ET 54 698 3.5 0.5 re f
        BT /F1 10 Tf 3 Tr 62 696 Td (x) Tj ET",
    ));
    let found = text_of(&pages);
    assert!(found.contains(&"1".to_string()), "{found:?}");
    assert!(found.contains(&"2".to_string()), "{found:?}");
}

#[test]
fn keeps_words_whole_when_the_text_is_upside_down() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf -1 0 0 -1 300 400 Tm (Take 5 mg) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["Take 5 mg"]);
}

#[test]
fn reads_a_turned_page_like_an_upright_one() {
    // A raised fraction, a stacked one, and a form field in the row of "Notes:".
    let text = "BT /F1 10 Tf 54 300 Td (Take 1) Tj /F1 6 Tf 30 3.5 Td (1) Tj /F1 10 Tf 3.4 -3.5 Td (/) Tj
            /F1 6 Tf 2.8 0 Td (2) Tj /F1 10 Tf 6 0 Td (tablets) Tj ET
        BT /F1 10 Tf 54 270 Td (Take ) Tj /F1 6 Tf 24 4.5 Td (1) Tj 0 -6.5 Td (2) Tj /F1 10 Tf 5 2 Td (tablet) Tj ET
        BT /F1 10 Tf 54 210 Td (Notes:) Tj ET
        BT /F1 10 Tf 54 180 Td (Call the clinic.) Tj ET";
    let expected = [
        "Take 1 1/2 tablets",
        "Take \u{FFFD} tablet",
        "Notes:",
        "Take 500 mg",
        "Call the clinic.",
    ];
    // Each one turns the text and the field to the left once more.
    let directions = [
        ("1 0 0 1 0 0", "110 208 170 222"),
        ("0 1 -1 0 400 0", "178 110 192 170"),
        ("-1 0 0 -1 400 400", "230 178 290 192"),
        ("0 -1 1 0 0 400", "208 230 222 290"),
    ];
    for (matrix, area) in directions {
        let commands = format!("q {matrix} cm {text} Q");
        let field = format!("/Subtype/Widget/FT/Tx/T(a)/Rect[{area}]/V(Take 500 mg)");
        let page = String::from_utf8(pdf_with_annotations(&commands, &[&field])).unwrap();
        for rotation in ["", "/Rotate 90", "/Rotate 180", "/Rotate 270"] {
            let page = page.replace("/MediaBox", &format!("{rotation}/MediaBox"));
            let found = text_of(&read(page.as_bytes()));
            assert_eq!(found, expected, "{matrix} {rotation}");
        }
    }
}

#[test]
fn reads_each_direction_of_a_page_on_its_own() {
    // The text at the edge is longer, and it stands between the parts of a stacked fraction.
    let commands = "BT /F1 12 Tf 100 300 Td (Take 125.5 mg once daily) Tj ET
        BT /F1 10 Tf 100 270 Td (Take ) Tj /F1 6 Tf 24 4.5 Td (1) Tj 0 -6.5 Td (2) Tj ET
        BT /F1 12 Tf 0 1 -1 0 32 100 Tm (Discharge information for this visit only) Tj ET
        BT /F1 10 Tf 129 270 Td (tablet) Tj ET";
    let expected = [
        "Take 125.5 mg once daily",
        "Take \u{FFFD} tablet",
        "Discharge information for this visit only",
    ];
    for rotation in ["", "/Rotate 90", "/Rotate 180", "/Rotate 270"] {
        let page = String::from_utf8(small_pdf(commands)).unwrap();
        let page = page.replace("/MediaBox", &format!("{rotation}/MediaBox"));
        let mut found = text_of(&read(page.as_bytes()));
        // The text at the edge comes first if it is upright, or if no text is.
        if !rotation.is_empty() {
            found.rotate_left(1);
        }
        assert_eq!(found, expected, "{rotation}");
    }
}

#[test]
fn shows_a_form_field_once_on_a_page_with_any_text() {
    let field = "/Subtype/Widget/FT/Tx/T(a)/Rect[110 208 170 222]/V(500 mg)";
    let sideways = "BT /F1 12 Tf 0 1 -1 0 32 100 Tm (Side) Tj ET";
    let both = format!("BT /F1 10 Tf 54 210 Td (Dose:) Tj ET {sideways}");
    let pages = [
        ("", vec!["500 mg"]),
        (sideways, vec!["Side", "500 mg"]),
        (&both, vec!["Dose:", "500 mg", "Side"]),
    ];
    for (commands, expected) in pages {
        let found = text_of(&read(&pdf_with_annotations(commands, &[field])));
        assert_eq!(found, expected);
    }
}

#[test]
fn does_not_join_digits_around_sideways_text() {
    let pages = read(&small_pdf(
        "BT /F1 12 Tf 100 300 Td (Take 1) Tj ET BT /F1 12 Tf 0 1 -1 0 144 300 Tm (x) Tj ET
        BT /F1 12 Tf 145 300 Td (0 mg) Tj ET",
    ));
    let text = text_of(&pages);
    assert!(!text.iter().any(|line| line.contains("10")), "{text:?}");
}

#[test]
fn does_not_raise_part_of_a_dose() {
    let pages = read(&small_pdf(
        "BT /F1 12 Tf 100 300 Td (Take ) Tj /F1 9 Tf 30 4 Td (12.5 mg) Tj ET",
    ));
    assert_eq!(text_of(&pages).join(" "), "Take 12.5 mg");
    // Without a space, the dose touches the text before it.
    for (before, width) in [("Take", 27.0), ("2", 6.7)] {
        let commands =
            format!("BT /F1 12 Tf 100 300 Td ({before}) Tj /F1 9 Tf {width} 4 Td (12.5 mg) Tj ET");
        let text = text_of(&read(&small_pdf(&commands))).join(" ");
        assert_eq!(text, format!("{before} 12.5 mg"));
    }
    // The first digit leans to the right.
    let pages = read(&small_pdf(
        "BT /F1 12 Tf 1 0 0.35 1 100 300 Tm (1) Tj 1 0 0 1 107 303 Tm (2.5 mg) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["12.5 mg"]);
}

#[test]
fn reads_a_crooked_page_like_a_level_one() {
    let texts = [
        (
            "BT /F1 12 Tf (Dose:) Tj /F1 9 Tf 32.17 2 Td (25.5 mg) Tj ET",
            "Dose:25.5 mg",
        ),
        (
            "BT /F1 12 Tf (Take 1) Tj 36.7 3 Td (25.5 mg) Tj ET",
            "Take 125.5 mg",
        ),
        (
            "BT /F1 10 Tf (Take 1) Tj /F1 6 Tf 30 3.5 Td (1) Tj /F1 10 Tf 3.4 -3.5 Td (/) Tj
            /F1 6 Tf 2.8 0 Td (2) Tj /F1 10 Tf 6 0 Td (tablets) Tj ET",
            "Take 1 1/2 tablets",
        ),
        (
            "BT /F1 10 Tf (Take ) Tj /F1 6 Tf 24 4.5 Td (1) Tj 0 -6.5 Td (2) Tj
            /F1 10 Tf 5 2 Td (tablet) Tj ET",
            "Take \u{FFFD} tablet",
        ),
        (
            "BT /F1 10 Tf (Count: 10) Tj /F1 6 Tf 45 4 Td (3) Tj ET",
            "Count: 10³",
        ),
    ];
    for degrees in [-3.0, -1.0, 0.0, 1.0, 3.0] {
        let (sin, cos) = f32::to_radians(degrees).sin_cos();
        for (commands, expected) in texts {
            let commands = format!("q {cos} {sin} {} {cos} 100 300 cm {commands} Q", -sin);
            let found = text_of(&read(&small_pdf(&commands)));
            assert_eq!(found, [expected], "{degrees}");
        }
    }
}

/// Draws the commands on a slope, directly on the page or inside groups that turn and shrink.
fn sloped(commands: &str, degrees: f32, in_groups: bool) -> Vec<u8> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let commands = format!("q {cos} {sin} {} {cos} 100 500 cm {commands} Q", -sin);
    if !in_groups {
        return small_pdf(&commands);
    }
    let group = |id: u32, commands: &str| {
        format!(
            "{id} 0 obj <</Type/XObject/Subtype/Form/BBox[-2000 -2000 2000 2000]/Resources<</Font<</F1 5 0 R>>/ExtGState<</Clear 10 0 R>>/XObject<</Inner 21 0 R>>>>/Length {}>> stream\n{commands}\nendstream endobj\n",
            commands.len()
        )
    };
    let outer = group(20, "q 0 1 -1 0 0 0 cm /Inner Do Q");
    let inner = group(21, &commands);
    String::from_utf8(small_pdf("q 0 -.5 .5 0 0 400 cm /Outer Do Q"))
        .unwrap()
        .replace("/ExtGState<<", "/XObject<</Outer 20 0 R>>/ExtGState<<")
        .replace("trailer", &format!("{outer}{inner}trailer"))
        .into_bytes()
}

#[test]
fn keeps_every_line_that_repeats_the_line_above_it() {
    let directions = "Take 1 tablet twice a day";
    // Text of 10 points. The lines are close, or the page is crooked, or both.
    for (degrees, distance) in [
        (0.0, 8.0),
        (0.0, 9.5),
        (2.0, 12.0),
        (-4.0, 12.0),
        (2.0, 8.0),
    ] {
        for in_groups in [false, true] {
            // Bold text that the PDF draws twice still counts once.
            for copies in [1, 2] {
                let mut commands = String::new();
                // PDFium leaves out many lines in a row.
                for row in 0..20 {
                    for copy in 0..copies {
                        let copy = 0.3 * copy as f32;
                        let (x, y) = (copy, -distance * row as f32 - copy);
                        commands += &format!("BT /F1 10 Tf {x} {y} Td ({directions}) Tj ET ");
                    }
                }
                let found = text_of(&read(&sloped(&commands, degrees, in_groups)));
                assert_eq!(
                    found, [directions; 20],
                    "{degrees} {distance} {in_groups} {copies}"
                );
            }
        }
    }
}

/// The font size of a piece of text, its place in the row, how far it is raised, and its text.
type RowPiece = (f32, f32, f32, &'static str);

/// Draws rows of pieces and compares each row with its expected text.
fn check_rows(rows: &[(&[RowPiece], &str)]) {
    for (degrees, distance) in [(0.0, 8.0), (2.0, 12.0), (3.0, 10.0), (-2.0, 10.0)] {
        let mut commands = String::new();
        for (row, (pieces, _)) in rows.iter().enumerate() {
            for (size, x, rise, text) in *pieces {
                let y = rise - distance * row as f32;
                commands += &format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET ");
            }
        }
        let expected: Vec<&str> = rows.iter().map(|(_, text)| *text).collect();
        for in_groups in [false, true] {
            let found = text_of(&read(&sloped(&commands, degrees, in_groups)));
            assert_eq!(found, expected, "{degrees} {distance} {in_groups}");
        }
    }
}

#[test]
fn keeps_a_row_whole_when_part_of_it_repeats() {
    let directions = (10.0, 150.0, 0.0, "Take 12.5 mg twice a day");
    check_rows(&[
        (
            &[(10.0, 0.0, 0.0, "Aspirin"), directions],
            "Aspirin Take 12.5 mg twice a day",
        ),
        (
            &[(10.0, 0.0, 0.0, "Metformin"), directions],
            "Metformin Take 12.5 mg twice a day",
        ),
        (
            &[(10.0, 0.0, 0.0, "Lisinopril"), directions],
            "Lisinopril Take 12.5 mg twice a day",
        ),
    ]);
    let dose = (10.0, 5.56, 0.0, "25.5 mg twice daily");
    check_rows(&[
        (&[(10.0, 0.0, 0.0, "1"), dose], "125.5 mg twice daily"),
        (&[(10.0, 0.0, 0.0, "2"), dose], "225.5 mg twice daily"),
    ]);
    let warning = [
        (10.0, 0.0, 0.0, "Do not take "),
        (10.0, 57.0, 0.0, "warfarin 5 mg every evening"),
    ];
    check_rows(&[(&warning[..], "Do not take warfarin 5 mg every evening"); 2]);
    let count = [
        (10.0, 0.0, 0.0, "White blood cell count 10"),
        (6.0, 111.72, 4.0, "3"),
        (10.0, 115.22, 0.0, "/uL"),
    ];
    check_rows(&[(&count[..], "White blood cell count 10³/uL"); 2]);
}

#[test]
fn never_gives_a_medicine_the_dose_of_another_row() {
    let rows = [
        ["Aspirin", "81 mg", "every 6 hours", "until 01/04/2026"],
        ["Metformin", "500 mg", "every 8 hours", "until 02/04/2026"],
        [
            "Lisinopril",
            "12.5 mg",
            "every 12 hours",
            "until 03/04/2026",
        ],
        ["Warfarin", "2.5 mg", "every 24 hours", "until 04/04/2026"],
    ];
    for degrees in [-5.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 5.0] {
        for distance in [10, 12, 14, 18] {
            // The columns, and how much the slope of every second one differs from the page.
            for (columns, tilt) in [(2, 0.0), (3, 0.0), (4, 0.0), (3, 0.002), (4, -0.008)] {
                let mut commands = String::new();
                for (row, cells) in rows.iter().enumerate() {
                    for (cell, x) in cells[..columns].iter().zip([0, 70, 150, 330]) {
                        let y = distance * row;
                        let tilt = if x == 70 || x == 330 { tilt } else { 0.0 };
                        commands += &format!(
                            "BT /F1 10 Tf 1 {tilt} {} 1 {x} -{y} Tm ({cell}) Tj ET ",
                            -tilt
                        );
                    }
                }
                let expected = rows.map(|cells| cells[..columns].join(" "));
                for in_groups in [false, true] {
                    let found = text_of(&read(&sloped(&commands, degrees, in_groups)));
                    assert_eq!(found, expected, "{degrees} {distance} {columns} {tilt}");
                }
            }
        }
    }
}

#[test]
fn does_not_join_touching_numbers_of_different_sizes_on_a_crooked_page() {
    let commands = "BT /F1 6 Tf (x10) Tj 49 0 Td (3) Tj /F1 12 Tf 3.5 0 Td (3) Tj ET";
    let found = text_of(&read(&sloped(commands, -5.0, false)));
    assert_eq!(found, ["x10 3", "3"]);
}

#[test]
fn keeps_a_dose_that_cannot_join_its_row_above_the_next_row() {
    // The dose stands a little too low for its row, as in the text of a scan.
    let commands = "BT /F1 10 Tf (Aspirin) Tj ET BT /F1 10 Tf 150 -3 Td (81 mg) Tj ET
        BT /F1 10 Tf 0 -12 Td (Metformin) Tj ET BT /F1 10 Tf 150 -12 Td (500 mg) Tj ET";
    let found = text_of(&read(&sloped(commands, -3.0, false)));
    assert_eq!(found, ["Aspirin", "81 mg", "Metformin 500 mg"]);
}

#[test]
fn does_not_guess_the_row_of_a_dose_with_another_slope() {
    let page = |size: i32, distance: i32, degrees: f32, tilt: f32, cells: [(i32, i32, &str); 4]| {
        let mut commands = String::new();
        for (row, x, text) in cells {
            let tilt = if text == "81 mg" { tilt } else { 0.0 };
            let y = -distance * row;
            commands += &format!(
                "BT /F1 {size} Tf 1 {tilt} {} 1 {x} {y} Tm ({text}) Tj ET ",
                -tilt
            );
        }
        text_of(&read(&sloped(&commands, degrees, false)))
    };
    let by_column = [
        (0, 0, "Aspirin"),
        (1, 0, "Metformin"),
        (0, 430, "81 mg"),
        (1, 430, "500 mg"),
    ];
    let by_row = [
        (0, 0, "Aspirin"),
        (0, 430, "81 mg"),
        (1, 0, "Metformin"),
        (1, 430, "500 mg"),
    ];
    for degrees in [-3.0, 0.0, 3.0] {
        assert_eq!(
            page(8, 8, degrees, 0.019, by_column),
            ["Aspirin", "Metformin", "81 mg", "500 mg"]
        );
    }
    assert_eq!(
        page(10, 10, -1.0, 0.008, by_row),
        ["Aspirin", "81 mg", "Metformin 500 mg"]
    );
}

#[test]
fn does_not_guess_when_a_dose_fits_two_rows() {
    // Two of the four cells slope alike, but not like the page, so the dose of the first row stands
    // exactly on the line of the second medicine.
    let commands = "BT /F1 10 Tf (Aspirin) Tj ET
        BT /F1 10 Tf 1 .02 -.02 1 0 -12 Tm (Metformin) Tj ET
        BT /F1 10 Tf 1 .019 -.019 1 430 -2 Tm (81 mg) Tj ET
        BT /F1 10 Tf 430 -14 Td (500 mg) Tj ET";
    for degrees in [-3.0, -2.5, 0.0] {
        let found = text_of(&read(&sloped(commands, degrees, false)));
        assert_eq!(
            found,
            ["Aspirin", "Metformin", "81 mg", "500 mg"],
            "{degrees}"
        );
    }
}

#[test]
fn marks_no_word_of_the_test_documents() {
    for name in [
        "discharge-summary",
        "lab-report",
        "lab-columns",
        "raised-fractions",
        "form-fields",
    ] {
        for page in read(&fixture(&format!("{name}.pdf"))) {
            for line in page.lines {
                let is_marked = line.tokens.iter().any(|token| token.may_be_apart);
                assert!(!is_marked, "{name}: {}", line.text());
            }
        }
    }
}

/// Reads two pieces of text on the same line, with drawn lines around them. Checks that the text
/// stays the same, and whether the first word of the second piece is marked.
fn check_mark(name: &str, lines: &str, pieces: [&str; 2], is_marked: bool) {
    let commands = format!("{lines} 0 g {} {}", pieces[0], pieces[1]);
    for degrees in [-3.0, -1.0, 0.0, 2.0, 5.0] {
        for in_groups in [false, true] {
            let pages = read(&sloped(&commands, degrees, in_groups));
            let line = &pages[0].lines[0];
            let marked: Vec<&str> = line
                .tokens
                .iter()
                .filter(|token| token.may_be_apart)
                .map(|token| token.text.as_str())
                .collect();
            let name = format!("{name} {degrees} {in_groups}");
            let (text, second) = match pieces == MEDICINE_AND_DOSE {
                true => ("Aspirin 500 mg", "500"),
                false => ("Do not take Aspirin 500 mg", "Aspirin"),
            };
            assert_eq!(line.text(), text, "{name}");
            assert_eq!(
                marked,
                if is_marked { vec![second] } else { vec![] },
                "{name}"
            );
        }
    }
}

const MEDICINE_AND_DOSE: [&str; 2] = [
    "BT /F1 10 Tf (Aspirin) Tj ET",
    "BT /F1 10 Tf 240 0 Td (500 mg) Tj ET",
];

/// The limit is for the whole document, because each of its pages can be slow.
#[test]
fn reads_many_pages_with_many_lines_and_many_wide_gaps_quickly() {
    let lines = format!("1 5 m {} S ", "1 25 l 1 5 l ".repeat(25_000));
    let words = "A  ".repeat(800);
    let rows: String = (0..10)
        .map(|i| format!("BT /F1 .5 Tf 10 {} Td ({words}) Tj ET ", 10 + i))
        .collect();
    let pdf = String::from_utf8(small_pdf(&(lines + &rows))).unwrap();
    let pdf = pdf.replace(
        "/Kids[3 0 R]/Count 1",
        &format!("/Kids[{}]/Count 20", "3 0 R ".repeat(20)),
    );
    let start = std::time::Instant::now();
    let pages = read(pdf.as_bytes());
    assert!(start.elapsed().as_secs() < 90);
    assert_eq!(pages.len(), 20);
    assert!(!pages[0].lines[0].tokens[1].may_be_apart);
    assert!(pages[19].lines[9].tokens[1].may_be_apart);
}

#[test]
fn marks_a_word_with_letters_in_two_boxes() {
    let pages = read(&small_pdf(
        "20 270 180 65 re S 220 270 180 65 re S
        BT /F1 10 Tf 30 300 Td 210 Tc (BD) Tj ET",
    ));
    let tokens = &pages[0].lines[0].tokens;
    assert_eq!(tokens[0].text, "BD");
    assert!(tokens[0].may_be_apart);
}

/// Checks that drawn lines around "Aspirin" and "500 mg" mark the dose, or leave it unmarked.
fn check_drawn_lines(name: &str, lines: &str, is_marked: bool) {
    check_mark(name, lines, MEDICINE_AND_DOSE, is_marked);
}

#[test]
fn marks_a_dose_that_stands_in_another_box_than_the_medicine() {
    for (name, lines) in [
        ("boxes", "-10 -35 195 50 re S 230 -50 100 75 re S"),
        (
            "shaded boxes",
            ".9 g -10 -35 195 50 re f 230 -50 100 75 re f",
        ),
        (
            "boxes in a box",
            "-30 -80 420 130 re S -10 -35 195 50 re S 230 -35 100 50 re S",
        ),
        (
            "boxes under a line",
            "-30 40 m 400 40 l S -10 -35 195 50 re S 230 -35 100 50 re S",
        ),
        (
            "round corners",
            "-4 -35 m 179 -35 l 185 -29 l 185 9 l 179 15 l -4 15 l -10 9 l -10 -29 l h S
            236 -35 m 324 -35 l 330 -29 l 330 9 l 324 15 l 236 15 l 230 9 l 230 -29 l h S",
        ),
        (
            "a box that closes on its right side",
            "185 -35 m -10 -35 l -10 15 l 185 15 l h S 230 -50 100 75 re S",
        ),
        (
            "shapes that only the fill closes",
            ".9 g 185 -35 m -10 -35 l -10 15 l 185 15 l f
            230 15 m 330 15 l 330 -35 l 230 -35 l 185 -60 m 190 -60 l 190 -70 l f",
        ),
        ("a line between rows", "-5 6 m 330 -2 l S"),
        (
            "a short line on the side of a box",
            "185 -1 m 185 10 l S -10 -35 195 50 re S 230 -4 100 16 re S",
        ),
        (
            "a short line on the side of a box, drawn last",
            "-10 -35 195 50 re S 230 -4 100 16 re S 185 -1 m 185 10 l S",
        ),
        (
            "boxes with shaded headings",
            "-10 -35 195 50 re S .9 g -10 -3 195 18 re f 230 -3 100 18 re f 230 -35 100 50 re S",
        ),
    ] {
        check_drawn_lines(name, lines, true);
    }
}

/// Finding out which of the lines are boxes would take minutes. After a limit, the app marks the
/// doses without a check.
#[test]
fn marks_the_doses_quickly_if_thousands_of_boxes_stand_between_the_words() {
    let boxes: String = (0..10_000)
        .map(|i| format!("{} 10 .02 790 re S ", 40.0 + 0.05 * i as f32))
        .collect();
    let rows: String = (0..250)
        .map(|i| {
            let y = 250 + i;
            format!("BT /F1 .8 Tf 20 {y} Td (Aspirin) Tj 540 0 Td (500 mg) Tj ET ")
        })
        .collect();
    let start = std::time::Instant::now();
    let pages = read(&small_pdf(&(boxes + &rows)));
    assert!(start.elapsed().as_secs() < 90);
    assert_eq!(pages[0].lines.len(), 250);
    assert!(pages[0].lines[249].tokens[1].may_be_apart);
}

#[test]
fn keeps_do_not_take_with_the_medicine_in_the_next_cell() {
    let pieces =
        |x: u32, y: i32, size: u32| format!("BT /F1 {size} Tf {x} {y} Td (Aspirin 500 mg) Tj ET");
    let first = "BT /F1 10 Tf (Do not take) Tj ET";
    let row_lines = "-10 -10 m 325 -10 l S";
    for (name, lines, second, is_marked) in [
        (
            "white cells",
            "1 g -5 -5 110 18 re f 115 -5 205 18 re f".into(),
            pieces(240, 0, 10),
            false,
        ),
        (
            "shaded cells between lines",
            format!(
                ".9 g -5 -5 183 18 re f 192 -5 128 18 re f -5 -33 183 18 re f 192 -33 128 18 re f
                {row_lines} 185 -38 m 185 18 l S"
            ),
            pieces(200, 0, 10),
            false,
        ),
        (
            "a check box after a line",
            format!("{row_lines} 100 -38 m 100 18 l S 110 -2 10 10 re S"),
            pieces(130, 0, 10),
            false,
        ),
        (
            "struck out",
            "-5 2.7 m 300 2.7 l S".into(),
            pieces(100, 0, 12),
            false,
        ),
        (
            "struck out, uneven",
            "-5 3 m 300 3 l S".into(),
            pieces(100, 1, 10),
            false,
        ),
        (
            "a line to write on",
            "0 -1 m 300 -1 l S".into(),
            pieces(100, -4, 10),
            false,
        ),
        (
            "struck out low",
            "-5 1.5 m 300 1.5 l S".into(),
            pieces(100, -4, 10),
            false,
        ),
        // These cells look the same as two boxes.
        (
            "tall cells",
            "1 g -5 -18 185 30 re f 186 -18 134 30 re f".into(),
            pieces(200, 0, 10),
            true,
        ),
    ] {
        check_mark(name, &lines, [first, &second], is_marked);
    }
}

#[test]
fn does_not_mark_the_row_of_a_table_with_drawn_lines() {
    for (name, lines) in [
        (
            "cells",
            "-5 -5 105 17 re S 100 -5 130 17 re S 230 -5 100 17 re S",
        ),
        (
            "empty cell",
            "-5 -20 m -5 12 l S 100 -20 m 100 12 l S 230 -20 m 230 12 l S 330 -20 m 330 12 l S
            -5 -20 m 330 -20 l S -5 -5 m 330 -5 l S -5 12 m 330 12 l S",
        ),
        ("row lines", "-5 -5 m 330 -5 l S -5 12 m 330 12 l S"),
        ("column lines", "100 -20 m 100 12 l S 230 -20 m 230 12 l S"),
        (
            "shaded cells",
            ".9 g -5 -5 103 15 re f 100 -5 128 15 re f 230 -5 100 15 re f",
        ),
        (
            "shaded cells with spaces",
            ".9 g -5 -5 185 18 re f 186 -5 134 18 re f -5 -25 185 18 re f 186 -25 134 18 re f",
        ),
        (
            "shaded cells in a table with lines",
            ".9 g -5 -5 183 18 re f 192 -5 128 18 re f -5 -33 183 18 re f 192 -33 128 18 re f
            -10 -38 335 56 re S -10 -10 m 325 -10 l S 185 -38 m 185 18 l S",
        ),
        (
            "tall cells close together",
            "-10 -35 195 50 re S 188 -35 142 50 re S",
        ),
        ("check boxes", "65 -2 10 10 re S 120 -2 10 10 re S"),
        ("a curve above the text", "40 12 m 50 1 210 4 220 12 c S"),
        (
            "transparent boxes",
            "/Clear gs -10 -35 195 50 re f 230 -50 100 75 re f",
        ),
        ("a slash", "150 -4 m 156 12 l S"),
        ("medicine in a box", "-4 -4 60 14 re S 230 -20 m 230 12 l S"),
        (
            "dose in a box after a line",
            "100 -20 m 100 12 l S 235 -4 60 14 re S",
        ),
        ("dose in a box", "235 -4 60 14 re S"),
        ("medicine and dose in a box", "-10 -35 360 60 re S"),
        ("a line to write on", "45 -2 m 235 -2 l S"),
        ("invisible boxes", "-10 -35 195 50 re n 230 -50 100 75 re n"),
    ] {
        check_drawn_lines(name, lines, false);
    }
}

#[test]
fn keeps_a_high_exponent_with_its_number_on_a_crooked_page() {
    for (digits, expected) in [("3", "WBC 10³ /uL"), ("12", "WBC 10¹² /uL")] {
        let commands = format!(
            "BT /F1 10 Tf (WBC) Tj 80 0 Td (10) Tj /F1 6 Tf 11 7 Td ({digits}) Tj
            /F1 10 Tf 9 -7 Td (/uL) Tj ET"
        );
        for degrees in [-3.0, -1.0, 0.0] {
            let found = text_of(&read(&sloped(&commands, degrees, false)));
            assert_eq!(found, [expected], "{degrees}");
        }
    }
}

#[test]
fn keeps_a_slanted_stamp_off_the_line_of_a_dose() {
    let commands = "BT /F1 12 Tf 100 500 Td (Warfarin 2.5 mg) Tj ET
        BT /F1 14 Tf .97 .24 -.24 .97 230 520 Tm (COPY) Tj ET";
    let found = text_of(&read(&small_pdf(commands)));
    assert_eq!(found, ["Warfarin 2.5 mg", "COPY"]);
    // The stamp starts exactly on the sloping line of the dose.
    let commands = "BT /F1 10 Tf (Warfarin 2.5 mg) Tj ET
        BT /F1 10 Tf .97 .24 -.24 .97 150 0 Tm (COPY) Tj ET";
    let found = text_of(&read(&sloped(commands, 5.0, false)));
    assert_eq!(found, ["Warfarin 2.5 mg", "COPY"]);
}

#[test]
fn does_not_join_two_columns_on_a_crooked_page() {
    let texts = [
        (0, 0, "Do not take"),
        (0, 14, "aspirin with this."),
        (200, 0, "Warfarin 5 mg"),
        (200, 14, "every evening."),
    ];
    let commands: String = texts
        .iter()
        .map(|(x, y, text)| format!("BT /F1 10 Tf {x} -{y} Td ({text}) Tj ET "))
        .collect();
    for degrees in [-5.0, -4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 5.0] {
        let found = text_of(&read(&sloped(&commands, degrees, false)));
        assert_eq!(found, texts.map(|(_, _, text)| text), "{degrees}");
    }
}

#[test]
fn keeps_a_line_that_repeats_in_another_style() {
    let text = "Take 1 tablet twice a day";
    // Another font, or other spaces.
    for style in [
        "/F3 10 Tf",
        "/F1 10 Tf .05 Tc",
        "/F1 10 Tf 1 Tw",
        "/F1 10 Tf 98 Tz",
    ] {
        for (degrees, distance) in [(0.0, 8), (2.0, 12)] {
            let commands =
                format!("BT /F1 10 Tf ({text}) Tj ET BT {style} 0 -{distance} Td ({text}) Tj ET");
            let found = text_of(&read(&sloped(&commands, degrees, false)));
            assert_eq!(found, [text, text], "{style} {degrees}");
        }
    }
}

#[test]
fn does_not_take_other_text_in_the_same_place_for_a_copy() {
    let text = "(Take 1 tablet twice a day) Tj ET";
    let commands =
        format!("BT /F1 10 Tf {text} BT /F1 10 Tf 0 -8 Td (.) Tj ET BT /F1 10 Tf 0 -8 Td {text}");
    let found = text_of(&read(&sloped(&commands, 0.0, false))).join(" ");
    assert_eq!(found.matches("Take 1 tablet twice a day").count(), 2);
}

#[test]
fn keeps_a_line_that_repeats_beside_a_line_drawn_under_it() {
    let text = "(Take 1 tablet twice a day) Tj ET";
    let commands = format!(
        "BT /F1 10 Tf {text} BT /F1 10 Tf 0 -9 Td (______________________) Tj ET
        BT /F1 10 Tf 0 -9 Td {text}"
    );
    let found = text_of(&read(&sloped(&commands, 0.0, false))).join(" ");
    assert_eq!(found.matches("Take 1 tablet").count(), 2, "{found}");
}

#[test]
fn keeps_tight_lines_with_shadows() {
    let text = "Take 1 tablet twice a day";
    let mut commands = String::new();
    for row in 0..5 {
        let y = 500.0 - 8.0 * row as f32;
        for (x, y) in [(100.0, y), (102.5, y - 2.5)] {
            commands += &format!("BT /F1 10 Tf {x} {y} Td ({text}) Tj ET ");
        }
    }
    assert_eq!(text_of(&read(&small_pdf(&commands))), [text; 5]);
}

#[test]
fn finishes_reading_text_with_an_endless_font_size() {
    // Too large for a 32-bit float, or the largest that fits.
    for size in [
        "1".repeat(60),
        "340282346638528859811704183484516925440.0".into(),
    ] {
        let text = format!("BT /F1 {size} Tf 1 1 1 1 100 500 Tm (A) Tj ET ");
        assert_eq!(read(&small_pdf(&text.repeat(3))).len(), 1);
    }
}

#[test]
fn counts_bold_text_and_shadows_once() {
    let text = "(Take 5 mg daily) Tj ET";
    for second in [
        format!("BT /F1 10 Tf 100.3 500 Td {text}"),
        format!("BT /F1 10 Tf 102.5 497.5 Td {text}"),
        format!("BT /F1 10 Tf 100 495 Td {text}"),
        format!("BT /F1 10 Tf 1 Tr 103.5 500 Td {text}"),
        format!("BT /F1 10 Tf 3 Tr 104 500 Td {text}"),
    ] {
        let commands = format!("BT /F1 10 Tf 100 500 Td {text} {second}");
        assert_eq!(
            text_of(&read(&small_pdf(&commands))),
            ["Take 5 mg daily"],
            "{second}"
        );
    }
    // Narrow and leaning letters.
    for (matrix, x, y) in [(".5 0 0 1", 103.5, 500), ("1 0 .8 1", 103.5, 497)] {
        let commands = format!(
            "BT /F1 10 Tf {matrix} 100 500 Tm {text} BT /F1 10 Tf {matrix} {x} {y} Tm {text}"
        );
        let found = text_of(&read(&small_pdf(&commands)));
        assert_eq!(found, ["Take 5 mg daily"], "{matrix}");
    }
    let stretched =
        format!("BT /F1 10 Tf 2 0 0 1 100 500 Tm {text} BT /F1 10 Tf 2 0 0 1 103.5 500 Tm {text}");
    assert_eq!(text_of(&read(&small_pdf(&stretched))), ["Take 5 mg daily"]);
}

#[test]
fn withholds_a_stacked_fraction_on_a_steep_line() {
    for degrees in [-40.0, -30.0, -15.0, 15.0, 30.0, 40.0] {
        let (sin, cos) = f32::to_radians(degrees).sin_cos();
        let commands = format!(
            "q {cos} {sin} {} {cos} 300 300 cm BT /F1 10 Tf (Take ) Tj /F1 6 Tf 24 4.5 Td (1) Tj
            0 -6.5 Td (2) Tj /F1 10 Tf 5 2 Td (tablet) Tj ET Q",
            -sin
        );
        let text = text_of(&read(&small_pdf(&commands))).join(" ");
        assert!(text.contains('\u{FFFD}'), "{degrees} {text}");
        assert!(!text.contains(['1', '2']), "{degrees} {text}");
    }
}

#[test]
fn does_not_let_a_slanted_stamp_change_a_value() {
    let texts = [
        (
            "BT /F1 12 Tf 100 300 Td (Dose:) Tj /F1 10 Tf 33 2 Td (125.5 mg) Tj ET",
            "Dose:125.5 mg",
        ),
        (
            "BT /F1 12 Tf 100 300 Td (10) Tj /F1 8 Tf 14 3 Td (3) Tj /F1 12 Tf 5 -3 Td (/uL) Tj ET",
            "10³/uL",
        ),
    ];
    for degrees in [-20.0, -5.0, -3.0, -2.0, -1.0, 1.0, 2.0, 3.0, 5.0, 20.0] {
        let (sin, cos) = f32::to_radians(degrees).sin_cos();
        let stamp = format!(
            "BT /F1 14 Tf {cos} {sin} {} {cos} 100 500 Tm (CONFIDENTIAL - PATIENT COPY ONLY) Tj ET",
            -sin
        );
        for (commands, expected) in texts {
            for commands in [format!("{commands} {stamp}"), format!("{stamp} {commands}")] {
                let mut found = text_of(&read(&small_pdf(&commands)));
                found.sort_by_key(|line| line.starts_with("CONF"));
                assert_eq!(
                    found,
                    [expected, "CONFIDENTIAL - PATIENT COPY ONLY"],
                    "{degrees}"
                );
            }
        }
    }
}

#[test]
fn reads_text_with_a_negative_size_like_other_text() {
    // Each piece has a size, a place, and a text.
    for (pieces, expected) in [
        (
            vec![
                (10, 54.0, 300.0, "Take 1"),
                (6, 84.0, 303.5, "1"),
                (10, 87.4, 300.0, "/"),
                (6, 90.2, 300.0, "2"),
                (10, 96.2, 300.0, "tablets"),
            ],
            vec!["Take 1 1/2 tablets"],
        ),
        (
            vec![
                (10, 54.0, 300.0, "Take "),
                (6, 78.0, 304.5, "1"),
                (6, 78.0, 298.0, "2"),
                (10, 83.0, 300.0, "tablet"),
            ],
            vec!["Take \u{FFFD} tablet"],
        ),
        (
            vec![
                (10, 54.0, 300.0, "WBC 10"),
                (6, 91.2, 304.0, "3"),
                (10, 95.2, 300.0, "/uL"),
            ],
            vec!["WBC 10³/uL"],
        ),
        (
            vec![(10, 54.0, 300.0, "1"), (10, 54.0, 289.0, "2")],
            vec!["1", "2"],
        ),
    ] {
        for sign in [1, -1] {
            let to_command = |(size, x, y, text): &(i32, f32, f32, &str)| {
                format!(
                    "/F1 {} Tf {sign} 0 0 {sign} {x} {y} Tm ({text}) Tj ",
                    size * sign
                )
            };
            let commands: String = pieces.iter().map(to_command).collect();
            let pages = read(&small_pdf(&format!("BT {commands} ET")));
            assert_eq!(text_of(&pages), expected, "{sign}");
            assert!(pages[0].lines.iter().all(|line| line.quarter_turns == 0));
        }
    }
}

#[test]
fn keeps_raised_footnotes_raised() {
    for (before, raised, expected) in [
        ("WBC 11.8 10", "3.", "WBC 11.8 10³."),
        ("Take 10 mg", "1.", "Take 10 mg¹."),
        ("Metformin 500 mg", "1,2", "Metformin 500 mg¹,2"),
        ("Take 1 tablet", "1, 2", "Take 1 tablet¹, 2"),
        ("Take", "12.5 mg", "Take 12.5 mg"),
        ("Take", "1,000 mg", "Take 1,000 mg"),
    ] {
        let commands =
            format!("BT /F1 10 Tf 54 700 Td ({before}) Tj /F1 6 Tf 4 Ts ({raised}) Tj ET");
        assert_eq!(text_of(&read(&small_pdf(&commands))), [expected]);
    }
}

#[test]
fn does_not_measure_along_the_slope_of_other_text() {
    for (commands, expected) in [
        (
            "BT /F1 12 Tf 100 300 Td (Take ) Tj 1 -0.03 0 1 130 300 Tm (1) Tj
            /F1 11 Tf 1 0 0 1 137 302.25 Tm (25.5 mg) Tj ET",
            vec!["Take 125.5 mg"],
        ),
        (
            "BT /F1 12 Tf 1 0.01 0 1 100 300 Tm (10) Tj /F1 8 Tf 1 0 0 1 114 302.5 Tm (3) Tj
            /F1 12 Tf 1 0 0 1 119 300 Tm (/uL) Tj ET",
            vec!["10³/uL"],
        ),
        (
            "BT /F1 16 Tf 50 290 Td (Results) Tj ET BT /F1 10 Tf 1 0.01 0 1 400 300 Tm (5) Tj
            1 0 0 1 400 290 Tm (9) Tj ET",
            vec!["Results 5", "9"],
        ),
    ] {
        assert_eq!(text_of(&read(&small_pdf(commands))), expected);
    }
}

#[test]
fn keeps_words_that_slope_differently_in_order() {
    // The text of a scan can give each word a slope of its own.
    for slope in [-0.09, -0.06, -0.02, 0.02, 0.051, 0.06, 0.09] {
        for (first, second, x2, third, x3, expected) in [
            ("Do", "not", 119, "take 5 mg", 139, "Do not take 5 mg"),
            (
                "Take 1",
                "25.5",
                136,
                "mg once daily",
                163,
                "Take 125.5 mg once daily",
            ),
            (
                "Take 125.5 mg",
                "once",
                183,
                "daily",
                212,
                "Take 125.5 mg once daily",
            ),
        ] {
            let commands = format!(
                "BT /F1 12 Tf 1 0 0 1 100 300 Tm ({first}) Tj 1 {slope} 0 1 {x2} 300 Tm ({second}) Tj
                1 0 0 1 {x3} 300 Tm ({third}) Tj ET"
            );
            assert_eq!(text_of(&read(&small_pdf(&commands))), [expected], "{slope}");
        }
    }
}

#[test]
fn keeps_a_dose_whole_on_a_sloping_line() {
    for degrees in (0..360).step_by(5) {
        let (sin, cos) = (degrees as f32).to_radians().sin_cos();
        let turn = |x: f32, y: f32| (300.0 + x * cos - y * sin, 300.0 + x * sin + y * cos);
        let piece = |size: f32, x: f32, y: f32, text: &str| {
            let (x, y) = turn(x, y);
            format!(
                "BT /F1 {size} Tf {cos} {sin} {} {cos} {x} {y} Tm ({text}) Tj ET ",
                -sin
            )
        };
        let dose = piece(12.0, 0.0, 0.0, "Take 125.5 mg once daily");
        let stacked = piece(6.0, 0.0, -30.0, "1") + &piece(6.0, 0.0, -36.5, "2");
        for rotation in ["", "/Rotate 90", "/Rotate 180", "/Rotate 270"] {
            let page = String::from_utf8(small_pdf(&(dose.clone() + &stacked))).unwrap();
            let page = page.replace("/MediaBox", &format!("{rotation}/MediaBox"));
            let text = text_of(&read(page.as_bytes()));
            let case = format!("{degrees} {rotation} {text:?}");
            assert!(
                text.iter().any(|t| t == "Take 125.5 mg once daily"),
                "{case}"
            );
            assert!(!text.iter().any(|t| t == "12" || t == "21"), "{case}");
        }
    }
}

#[test]
fn does_not_withhold_digits_because_of_far_text() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (1) Tj 0 -11 Td (2) Tj ET 54 698 5.5 0.5 re f
        BT /F1 12 Tf 450 694 Td (Note) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["1", "2", "Note"]);
}

#[test]
fn does_not_take_text_from_another_column_for_a_label() {
    // The label is above the field.
    let text = "BT /F1 10 Tf 175 720 Td (Medication:) Tj ET
        BT /F1 10 Tf 54 700 Td (Allergies: None) Tj ET";
    for left in [128, 165, 175] {
        let field = format!("/Subtype/Widget/FT/Tx/T(a)/Rect[{left} 696 260 712]/V(Warfarin)");
        let pages = read(&pdf_with_annotations(text, &[&field]));
        let expected = ["Medication:", "Allergies: None", "Warfarin"];
        assert_eq!(text_of(&pages), expected, "{left}");
    }
    let pages = text.replace("Allergies: None", "Allergies:");
    let field = "/Subtype/Widget/FT/Tx/T(a)/Rect[160 696 260 712]/V(Warfarin)";
    let pages = read(&pdf_with_annotations(&pages, &[field]));
    assert_eq!(text_of(&pages), ["Medication:", "Allergies:", "Warfarin"]);
}

#[test]
fn marks_a_row_with_text_after_a_filled_field() {
    let row = "BT /F1 10 Tf 54 700 Td (Medicine:) Tj 200 0 Td (How much:) Tj ET";
    let apart = row.replace("200 0 Td", "ET BT /F1 10 Tf 254 700 Td");
    let columns = "BT /F1 10 Tf 54 700 Td (Stop:) Tj 200 0 Td (\\(continue\\)) Tj ET";
    let condition = "BT /F1 10 Tf 54 700 Td (INR:) Tj 200 0 Td (Hold warfarin.) Tj ET";
    let one = "BT /F1 10 Tf 54 700 Td (Medicine:) Tj 0 -60 Td (Rest at home until Monday, and do not lift anything heavy.) Tj ET";
    let three = row.replace("ET", "180 0 Td (daily) Tj ET");
    let hidden = "BT /F1 10 Tf 54 700 Td (Medicine:) Tj 3 Tr 200 0 Td (How much:) Tj ET";
    let first = "/Subtype/Widget/FT/Tx/T(a)/Rect[130 696 240 712]/V(Warfarin)";
    let second = "/Subtype/Widget/FT/Tx/T(b)/Rect[310 696 420 712]/V(5 mg)";
    let empty = "/Subtype/Widget/FT/Tx/T(a)/Rect[130 696 240 712]";
    let check_box = "/Subtype/Widget/FT/Btn/T(a)/Rect[130 696 142 708]/AS/Yes/V/Yes";
    let below = "/Subtype/Widget/FT/Tx/T(c)/Rect[54 600 560 616]/V(Notes)";
    let whole_row = [54.0, 696.0, 420.0, 712.0];
    let to_text = |right: f32| [54.0, 696.0, right, 712.0];
    for (text, fields, expected) in [
        (row, vec![first, second], vec![whole_row]),
        (row, vec![second, first], vec![whole_row]),
        (&apart, vec![first, second], vec![whole_row]),
        (row, vec![first, second, below], vec![whole_row]),
        (
            &three,
            vec![first, second],
            vec![[54.0, 696.0, 456.0, 712.0]],
        ),
        (columns, vec![first], vec![to_text(298.0)]),
        (condition, vec![first], vec![to_text(315.7)]),
        // The order is the same as on the page, or the field shows no text.
        (one, vec![first], vec![]),
        (one, vec![first, second], vec![]),
        (row, vec![empty, second], vec![]),
        (row, vec![check_box], vec![]),
        (hidden, vec![first], vec![]),
    ] {
        let pages = read(&pdf_with_annotations(text, &fields));
        check_changed_rows(&format!("{text} {fields:?}"), &pages[0], &expected);
    }

    // The lines beside a tall box for notes have nothing to do with it.
    let left = "54 740 Td 14 TL (Rest.) Tj T* (Walk.) Tj T* (Drink water.) Tj";
    let notes_left = "BT /F1 10 Tf 320 740 Td 14 TL (Rest.) Tj T* (Walk.) Tj T* (Eat.) Tj ET";
    let beside = format!("BT /F1 10 Tf {left} ET {row}");
    let notes =
        |area: &str, value: &str| format!("/Subtype/Widget/FT/Tx/Ff 4096/T(n)/Rect[{area}]{value}");
    let empty = notes("430 600 580 760", "");
    let filled = notes("430 600 580 760", "/V(Ask about pain)");
    for notes in [&empty, &filled] {
        let pages = read(&pdf_with_annotations(&beside, &[first, second, notes]));
        check_changed_rows("notes on the right", &pages[0], &[whole_row]);
    }
    let filled = notes("54 700 300 760", "/V(Ask about pain)");
    let pages = read(&pdf_with_annotations(notes_left, &[&filled]));
    check_changed_rows("notes on the left", &pages[0], &[]);
}

#[test]
fn counts_very_many_rows_as_one_area() {
    let read_rows = |count: usize| {
        let bottom = |row: usize| 780.0 - 7.0 * row as f32;
        let text = |row| {
            format!(
                "BT /F1 5 Tf 54 {} Td (A) Tj 200 0 Td (mg) Tj ET ",
                bottom(row)
            )
        };
        let text: String = (0..count).map(text).collect();
        let field = |row| {
            let (low, high) = (bottom(row) - 1.0, bottom(row) + 5.0);
            format!("/Subtype/Widget/FT/Tx/T(f{row})/Rect[100 {low} 180 {high}]/V(5)")
        };
        let fields: Vec<String> = (0..count).map(field).collect();
        let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
        read(&pdf_with_annotations(&text, &fields)).remove(0)
    };
    assert_eq!(read_rows(100).changed_rows.len(), 100);
    check_changed_rows("101 rows", &read_rows(101), &[[54.0, 79.0, 262.0, 785.0]]);
}

#[test]
fn does_not_attach_a_yes_or_no_box_to_an_instruction() {
    let check_box = |left: u32, state: &str| {
        let right = left + 12;
        format!(
            "/Subtype/Widget/FT/Btn/T(b{left})/Rect[{left} 696 {right} 708]/V/{state}/AS/{state}"
        )
    };
    // The checked box is below "No", so the patient must not stop aspirin.
    let text = "BT /F1 10 Tf 110 720 Td (No) Tj 22 0 Td (Yes) Tj ET
        BT /F1 10 Tf 54 700 Td (Stop aspirin) Tj ET";
    let boxes = [check_box(114, "Yes"), check_box(134, "Off")];
    let pages = read(&pdf_with_annotations(text, &[&boxes[0], &boxes[1]]));
    assert_eq!(text_of(&pages), ["No Yes", "Stop aspirin", "☑", "☐"]);

    // The same with the boxes before the text. The order stays as on the page.
    let text = "BT /F1 10 Tf 54 720 Td (No) Tj 20 0 Td (Yes) Tj ET
        BT /F1 10 Tf 92 700 Td (Stop aspirin) Tj ET";
    let boxes = [check_box(54, "Yes"), check_box(74, "Off")];
    let pages = read(&pdf_with_annotations(text, &[&boxes[0], &boxes[1]]));
    assert_eq!(text_of(&pages), ["No Yes", "☑", "☐", "Stop aspirin"]);

    // A box between two instructions could seem to belong to the next line.
    let text = "BT /F1 10 Tf 72 700 Td (Rest) Tj 128 0 Td (Stop aspirin) Tj ET";
    let boxes = [check_box(54, "Yes"), check_box(182, "Off")];
    let pages = read(&pdf_with_annotations(text, &[&boxes[0], &boxes[1]]));
    assert_eq!(text_of(&pages), ["Rest Stop aspirin", "☑", "☐"]);

    // Another row does not matter, and the parts of a row can be lines of their own in the PDF.
    let text = "BT /F1 10 Tf 40 730 Td (Your boxes) Tj ET BT /F1 10 Tf 72 700 Td (Rest) Tj ET
        BT /F1 10 Tf 72 670 Td (Walk) Tj ET BT /F1 10 Tf 200 700 Td (in bed) Tj ET";
    let below = check_box(300, "Off").replace("696 312 708", "666 312 678");
    let pages = read(&pdf_with_annotations(text, &[&boxes[0], &below]));
    let expected = ["Your boxes", "☑", "Rest", "Walk", "☐", "in bed"];
    assert_eq!(text_of(&pages), expected);

    // A filled text field keeps its place after the row.
    let text = "BT /F1 10 Tf 92 700 Td (mg of aspirin) Tj ET";
    let field = "/Subtype/Widget/FT/Tx/T(a)/Rect[54 696 84 708]/V(81)";
    let pages = read(&pdf_with_annotations(text, &[field]));
    assert_eq!(text_of(&pages), ["mg of aspirin", "81"]);
}

#[test]
fn keeps_a_raised_digit_with_its_number_above_another_number() {
    for y in [694, 690, 688, 686] {
        // An exponent as large as its number is not recognized, but it must not disappear.
        for (size, number) in [(6, "10³"), (8, "10³"), (9, "10³"), (10, "103")] {
            let pages = read(&small_pdf(&format!(
                "BT /F1 10 Tf 54 700 Td (WBC 10) Tj /F1 {size} Tf 4 Ts (3) Tj 0 Ts ET
                BT /F1 10 Tf 85 {y} Td (114) Tj ET"
            )));
            let found = text_of(&pages);
            assert_eq!(found, [&format!("WBC {number}"), "114"], "{size} {y}");
        }
    }
    // A stacked fraction right after a whole number is not a raised digit.
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (take 1) Tj ET BT /F1 6 Tf 82 704.5 Td (1) Tj 0 -6.5 Td (2) Tj ET
        BT /F1 10 Tf 86 700 Td (tablet) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["take 1 \u{FFFD} tablet"]);
}

#[test]
fn does_not_join_a_digit_with_a_sign_below_it() {
    // PDFium joins these into 1.2, 1<2, and 1-2.
    for below in [".2", "<2", "-2"] {
        let pages = read(&small_pdf(&format!(
            "BT /F1 10 Tf 150 700 Td (1) Tj /F1 6 Tf 0 -3 Td ({below}) Tj ET"
        )));
        assert_eq!(text_of(&pages), ["1", below]);
    }
}

#[test]
fn keeps_close_lines_of_numbers() {
    check_stays_apart(&[(54.0, 700.0, "12.5"), (54.0, 690.0, "100")]);
    check_stays_apart(&[(54.0, 700.0, "Take 12.5"), (86.0, 690.0, "100 mg")]);
    check_stays_apart(&[(54.0, 700.0, "104"), (54.0, 690.0, "139")]);
    check_stays_apart(&[(54.0, 700.0, "104"), (54.0, 690.0, "5.2")]);
    // Withholding only the 5 would leave 12, even with text at a height in between.
    // PDFium joins "mg" with the nearest line.
    let found = placed(&[
        (54.0, 700.0, "12.5"),
        (54.0, 690.0, "100"),
        (85.0, 695.0, "mg"),
    ]);
    assert_eq!(found, ["12.5", "100 mg"]);
}

#[test]
fn withholds_widely_spaced_stacked_digits_beside_text() {
    // The digits are as far apart as two lines, but the text beside them stands in between.
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (take) Tj ET
        BT /F1 6 Tf 78 706 Td (1) Tj 0 -9 Td (2) Tj ET
        BT /F1 10 Tf 86 700 Td (tablet) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["take \u{FFFD} tablet"]);
}

#[test]
fn withholds_digits_that_stand_above_each_other() {
    // PDFium joins these into numbers such as 12, 21, and 1281.
    let digits = [
        "150 704 Td (1) Tj 0 -5.5 Td (2)",
        "150 704 Td (1) Tj 0 -6 Td (2)",
        "150 704 Td (1) Tj 1.7 -6 Td (2)",
        "150 698 Td (2) Tj 0 6 Td (1)",
        "155 698 Td (128) Tj 3.33 6 Td (1)",
    ];
    for digits in digits {
        let pages = read(&small_pdf(&format!(
            "BT /F1 10 Tf 54 715 Td (Test) Tj 0 -15 Td (Ratio) Tj 96 15 Td (Result) Tj ET
            BT /F1 6 Tf {digits} Tj ET
            149 703 5 .5 re f
            BT /F1 10 Tf 220 715 Td (Units) Tj 0 -15 Td (mg) Tj ET",
        )));
        let found = text_of(&pages);
        let text = found.join(" ");
        assert!(text.contains('\u{FFFD}'), "{digits}: {found:?}");
        assert!(
            !text.contains(|c: char| c.is_ascii_digit()),
            "{digits}: {found:?}"
        );
    }
}

#[test]
fn withholds_stacked_numbers_as_large_as_the_text() {
    let pages = read(&small_pdf(
        "BT /F1 10 Tf 54 700 Td (1) Tj -2.78 -11 Td ( 2) Tj ET 54 698 5.5 0.5 re f
        BT /F1 10 Tf 72 694 Td (mg) Tj ET",
    ));
    assert_eq!(text_of(&pages), ["\u{FFFD} mg"]);
}

#[test]
fn does_not_make_a_fraction_from_an_underlined_number_in_small_print() {
    let pages = read(&small_pdf(
        "BT /F1 8 Tf 54 700 Td (1) Tj -2.224 -14 Td ( 2) Tj ET 54 698 5.5 0.5 re f
        BT /F1 10 Tf 72 693 Td (mg) Tj ET",
    ));
    assert!(!text_of(&pages).join(" ").contains("1/2"));
}

#[test]
fn puts_a_field_after_its_row_in_any_drawing_order() {
    let text = "BT /F1 10 Tf 54 670 Td (Footer) Tj 0 30 Td (Dose:) Tj ET";
    let field = "/Subtype/Widget/FT/Tx/T(a)/Rect[100 696 180 712]/V(5 mg)";
    let pages = read(&pdf_with_annotations(text, &[field]));
    assert_eq!(text_of(&pages), ["Footer", "Dose:", "5 mg"]);
}

fn check_changed_rows(name: &str, page: &Page, expected: &[[f32; 4]]) {
    assert!(page.unread.is_empty(), "{name}: nothing is missing");
    check_areas(name, &page.changed_rows, expected);
}

fn check_unread(name: &str, page: &Page, expected: &[[f32; 4]]) {
    check_areas(name, &page.unread, expected);
}

/// Checks that each area is within 3 points of the expected one: left, bottom, right, top.
fn check_areas(name: &str, areas: &[Bounds], expected: &[[f32; 4]]) {
    let areas: Vec<[f32; 4]> = areas
        .iter()
        .map(|area| [area.left, area.bottom, area.right, area.top])
        .collect();
    let is_near = |(found, expected): (&[f32; 4], &[f32; 4])| {
        found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 3.0)
    };
    let is_right = areas.len() == expected.len() && areas.iter().zip(expected).all(is_near);
    assert!(is_right, "{name}: {areas:?} is not {expected:?}");
}

const WHOLE_PAGE: [f32; 4] = [0.0, 0.0, 612.0, 792.0];
const DIRECTIONS: &str = "BT 0 g /F1 10 Tf 54 700 Td (Take 5 mg daily) Tj ET ";
const WAVE: &str = "300 450 m 310 480 320 420 330 450 c 340 480 350 420 360 450 c S ";

#[test]
fn finds_what_the_text_of_a_page_does_not_tell() {
    let text = [54.0, 698.0, 126.0, 709.0];
    let wave = [300.0, 441.0, 360.0, 459.0];
    for (name, commands, expected) in [
        ("handwriting", WAVE, vec![wave]),
        (
            "handwriting with a straight end",
            &format!(
                "{} 370 450 l 380 450 l S",
                WAVE.trim_end().trim_end_matches('S')
            ),
            vec![[300.0, 441.0, 380.0, 459.0]],
        ),
        (
            "a check box",
            "40 698 8 8 re S",
            vec![[40.0, 698.0, 48.0, 706.0]],
        ),
        (
            "text that is struck out",
            "50 703 m 130 703 l S",
            vec![text],
        ),
        (
            "a part that is crossed out",
            "250 600 m 400 680 l S",
            vec![[250.0, 600.0, 400.0, 680.0]],
        ),
        (
            "pale text",
            "BT .95 g /F1 10 Tf 54 600 Td (Stop 5 mg) Tj ET",
            vec![[54.0, 598.0, 101.0, 609.0]],
        ),
        (
            "hidden text",
            "BT /F1 10 Tf 3 Tr 54 600 Td (Stop 5 mg) Tj ET",
            vec![],
        ),
        (
            "a covered digit",
            "BT 0 g /F1 12 Tf 100 600 Td (50 mg) Tj ET 1 g 106.6 597 7 15 re f",
            vec![[100.0, 597.0, 113.0, 611.0]],
        ),
        (
            "a digit that is struck out",
            "79 703 m 85 703 l S",
            vec![[76.8, 698.0, 82.3, 709.0]],
        ),
        (
            "a pale check box",
            ".85 G 1.5 w 200 600 12 12 re S 200 600 m 212 612 l 200 612 m 212 600 l S",
            vec![[200.0, 600.0, 212.0, 612.0]],
        ),
        (
            "a pale picture",
            "q 28 0 0 28 300 500 cm BI /W 4 /H 4 /CS /G /BPC 8 /F /AHx ID
            DCFFDCFF FFDCFFDC DCFFDCFF FFDCFFDC > EI Q",
            vec![[300.0, 500.0, 328.0, 528.0]],
        ),
        (
            "a box with round corners",
            "62 500 m 238 500 l 244.63 500 250 505.37 250 512 c 250 588 l
            250 594.63 244.63 600 238 600 c 62 600 l 55.37 600 50 594.63 50 588 c
            50 512 l 50 505.37 55.37 500 62 500 c h S",
            vec![],
        ),
        (
            "a box with round ends",
            "62 500 m 238 500 l 244.63 500 250 505.37 250 512 c 250 518.63 244.63 524 238 524 c
            62 524 l 55.37 524 50 518.63 50 512 c 50 505.37 55.37 500 62 500 c h S",
            vec![],
        ),
        (
            "a thick line through text",
            "3 w 50 703 m 130 703 l S",
            vec![text],
        ),
        (
            "text outside the page",
            "BT /F1 10 Tf 595 600 Td (Header) Tj ET",
            vec![],
        ),
        (
            "a line cut away",
            "q 0 0 10 10 re W n 50 703 m 130 703 l S Q",
            vec![],
        ),
        ("a white line", "1 G 300 600 m 400 600 l S", vec![]),
        ("bullets", "44 701 4 4 re f 44 681 4 4 re f", vec![]),
        ("an underline", "50 698.5 m 130 698.5 l S", vec![]),
        (
            "a table",
            "50 690 200 20 re S 50 670 200 20 re S .9 g 250 690 90 20 re f",
            vec![],
        ),
        ("a line to write on", "54 600 m 300 600 l S", vec![]),
        ("a thick line", "10 w 300 600 m 500 600 l S", vec![]),
        ("a line beside the text", "130 703 m 300 703 l S", vec![]),
        ("a dash", "300 600 m 312 600 l S", vec![]),
    ] {
        let page = read(&small_pdf(&format!("{DIRECTIONS}{commands}"))).remove(0);
        check_unread(name, &page, &expected);
    }
}

/// Whether each word is inside an unread area.
fn all_words_are_unread(page: &Page) -> bool {
    let mut words = page.lines.iter().flat_map(|line| &line.tokens);
    words.all(|word| {
        page.unread.iter().any(|area| {
            area.left <= word.bounds.left
                && area.right >= word.bounds.right
                && area.bottom <= word.bounds.bottom
                && area.top >= word.bounds.top
        })
    })
}

#[test]
fn finds_lines_through_dark_words() {
    for font in ["F1", "Bold", "Times", "TimesBold", "Courier"] {
        for size in [8.0, 10.0, 12.0, 14.0] {
            let text = format!("BT 0 g /{font} {size} Tf 54 700 Td (Warfarin 5 mg daily) Tj ET");
            for (name, y, thickness) in [
                ("low", 0.24, 0.05),
                ("middle", 0.3, 0.05),
                ("high", 0.35, 0.05),
                ("high and thicker", 0.35, 0.25),
                ("thick", 0.3, 0.42),
                ("thick and low", 0.24, 0.42),
                ("above the small letters", 0.54, 0.05),
                ("very thick", 0.375, 0.65),
                ("over the upper half", 0.48, 0.4),
                ("over the lower half", 0.18, 0.35),
                ("very thick and high", 0.45, 0.65),
            ] {
                let (y, thickness) = (700.0 + y * size, thickness * size);
                for line in [
                    format!("{thickness} w 50 {y} m 250 {y} l S"),
                    format!("50 {} 200 {thickness} re f", y - thickness / 2.0),
                ] {
                    let page = &read(&small_pdf(&format!("{text} {line}")))[0];
                    assert!(all_words_are_unread(page), "{name}, {font} {size}: {line}");
                }
            }
            let underline = 700.0 - 0.15 * size;
            let above = 700.0 + 0.95 * size;
            for line in [
                format!("{} w 50 {underline} m 250 {underline} l S", 0.1 * size),
                format!("50 {above} m 250 {above} l S"),
                format!(
                    "q 0 0 9 9 re W n 50 {0} m 250 {0} l S Q",
                    700.0 + 0.3 * size
                ),
            ] {
                check_unread(&line, &read(&small_pdf(&format!("{text} {line}")))[0], &[]);
            }
            for (bottom, top) in [
                (-0.25, 0.95),
                (-0.1, 0.7),
                (0.0, 0.7),
                (0.0, 0.8),
                (-0.1, 0.55),
            ] {
                let (bottom, height) = (700.0 + bottom * size, (top - bottom) * size);
                let highlight = format!("1 1 0 rg 50 {bottom} 200 {height} re f {text}");
                check_unread(&highlight, &read(&small_pdf(&highlight))[0], &[]);
            }
        }
    }
}

#[test]
fn sees_an_underscore_at_the_bottom_of_its_box() {
    for size in [6, 8, 10, 11, 12, 14] {
        for font in ["F1", "Bold", "Times", "Courier", "Arial", "Calibri"] {
            let commands = format!(
                "BT 0 g /{font} {size} Tf 54 700 Td (Signature: __________) Tj 0 -20.3 Td
                (first_last@example.com) Tj 0 -20.3 Td (HBA1C_POC 5.4) Tj ET"
            );
            check_unread(&commands, &read(&small_pdf(&commands))[0], &[]);
        }
    }
}

#[test]
fn finds_no_unread_area_at_a_highlight_with_round_ends() {
    let commands = "1 1 0 rg 48 696 m 40 700 40 708 48 712 c 136 712 l 144 708 144 700 136 696 c f";
    let length = commands.len();
    let pdf = pdf_with_annotations(
        "BT 0 g /F1 10 Tf 54 700 Td (Take 5 mg daily) Tj ET",
        &[&format!(
            "/Subtype/Highlight/F 4/Rect[40 696 144 712]/C[1 1 0]
            /QuadPoints[40 712 144 712 40 696 144 696]/AP<</N 21 0 R>>>> endobj
            21 0 obj <</Type/XObject/Subtype/Form/BBox[40 696 144 712]/Length {length}>> stream\n{commands}\nendstream endobj 22 0 obj <<"
        )],
    );
    check_unread("a highlight", &read(&pdf)[0], &[]);
}

#[test]
fn finds_check_boxes_of_any_size() {
    for size in [8.0, 12.0, 15.0, 18.0, 20.0, 24.0] {
        let end = 300.0 + size;
        let square = format!("300 600 {size} {size} re");
        let (middle, inner) = (300.0 + size / 2.0, end - 2.0);
        for (name, commands) in [
            ("empty", format!("{square} S")),
            ("filled", format!("{square} f")),
            ("yellow", format!("1 1 .8 rg {square} f")),
            (
                "with a plus",
                format!(
                    "{square} S 302 {0} m {inner} {0} l {middle} 602 m {middle} {1} l S",
                    middle + 300.0,
                    inner + 300.0
                ),
            ),
            ("in a table", format!("{square} S 280 590 200 40 re S")),
        ] {
            let page = &read(&small_pdf(&format!("{DIRECTIONS}{commands}")))[0];
            let expected = [[300.0, 600.0, end, 600.0 + size]];
            check_unread(&format!("{name} {size}"), page, &expected);
        }
    }
}

#[test]
fn does_not_take_a_highlight_or_a_dark_box_for_a_line() {
    for font in ["F1", "Bold", "Times", "TimesBold", "Courier"] {
        for size in [8.0, 10.0, 12.0] {
            let words = format!("BT /{font} {size} Tf 54 700 Td (HBA1C_POC 5 mg daily E 1) Tj ET");
            let filled = |color: &str, bottom: f32, top: f32| {
                let (y, height) = (700.0 + bottom * size, (top - bottom) * size);
                format!("{color} rg 50 {y} 250 {height} re f")
            };
            for (bottom, top) in [
                (-0.2, 0.45),
                (-0.3, 0.6),
                (0.0, 0.5),
                (0.2, 1.0),
                (0.4, 1.0),
            ] {
                let page = format!("{} 0 g {words}", filled("1 1 0", bottom, top));
                check_unread(&page, &read(&small_pdf(&page))[0], &[]);
            }
            for (bottom, top) in [(-0.2, 0.75), (-0.3, 1.0), (-0.05, 0.8)] {
                let page = format!("{} 1 g {words}", filled(".1 .2 .4", bottom, top));
                let page = format!("{page} BT 0 g /F1 10 Tf 54 600 Td (Aspirin) Tj ET");
                check_unread(&page, &read(&small_pdf(&page))[0], &[]);
            }
            for y in [-0.2, -0.05, 0.05] {
                let y = 700.0 + y * size;
                let page = format!("BT 0 g ET {words} .5 w 50 {y} m 300 {y} l S");
                check_unread(&page, &read(&small_pdf(&page))[0], &[]);
            }
        }
    }
}

/// The words of a page. Hidden ones stand in brackets.
fn shown_words(page: &Page) -> String {
    let show = |token: &Token| match token.hidden {
        true => format!("[{}]", token.text),
        false => token.text.clone(),
    };
    let words = page.lines.iter().flat_map(|line| &line.tokens).map(show);
    words.collect::<Vec<_>>().join(" ")
}

/// Text at 54, 600 with these widths of its letters. The PDF stores each letter as a piece of its own.
fn one_by_one(text: &str, turn: &str, step: (f32, f32), width: fn(char) -> u32) -> String {
    let (mut x, mut y) = (54.0, 600.0);
    let mut commands = "0 g".to_string();
    for letter in text.chars() {
        commands += &format!(" BT /F1 12 Tf {turn} {x:.2} {y:.2} Tm ({letter}) Tj ET");
        x += 0.012 * width(letter) as f32 * step.0;
        y += 0.012 * width(letter) as f32 * step.1;
    }
    commands
}

fn helvetica(letter: char) -> u32 {
    match letter {
        'D' => 722,
        'W' => 944,
        ' ' | 't' | 'f' => 278,
        'i' | 'j' | 'l' => 222,
        'r' => 333,
        'k' | 'c' => 500,
        'm' => 833,
        _ => 556,
    }
}

fn times_italic(letter: char) -> u32 {
    match letter {
        'W' => 833,
        ' ' => 250,
        't' | 'f' | 'i' | 'j' | 'l' => 278,
        'r' => 389,
        'e' => 444,
        'm' => 722,
        _ => 500,
    }
}

#[test]
fn hides_words_that_the_page_does_not_clearly_show() {
    let old = "BT 0 g /F1 10 Tf 54 600 Td (Warfarin 7.5 mg daily) Tj ET 1 g 96 597 90 13 re f ";
    for (name, commands, expected) in [
        (
            "a new dose on a box over the old one",
            format!("{old} BT 0 g /F1 10 Tf 97.4 600 Td (2 mg at bedtime) Tj ET"),
            "Take 5 mg daily Warfarin � � � � � � �",
        ),
        (
            "a new dose in larger letters",
            format!("{old} BT 0 g /F1 16 Tf 97 600 Td (2 mg) Tj ET"),
            "Take 5 mg daily Warfarin � � � 2 mg",
        ),
        (
            "a new dose in much larger letters",
            format!("{old} BT 0 g /F1 30 Tf 97 600 Td (2 mg) Tj ET"),
            "Take 5 mg daily Warfarin � � � 2 mg",
        ),
        (
            "a box over the old dose",
            old.to_string(),
            "Take 5 mg daily Warfarin � � �",
        ),
        (
            "a new digit in the place of the old one",
            "BT 0 g /F1 10 Tf 54 600 Td (5) Tj ET 1 g 53 597 8 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (8) Tj ET"
                .to_string(),
            "Take 5 mg daily �",
        ),
        (
            "a new word with letters of the same width",
            "BT 0 g /F1 10 Tf 54 600 Td (hand) Tj ET 1 g 53 597 30 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (good) Tj ET"
                .to_string(),
            "Take 5 mg daily � �",
        ),
        (
            "white text",
            "BT 1 g /F1 10 Tf 54 600 Td (Take 800 mg) Tj ET".to_string(),
            "Take 5 mg daily � � �",
        ),
        (
            "a covered digit",
            "BT 0 g /F1 12 Tf 100 600 Td (50 mg) Tj ET 1 g 106.6 597 7 15 re f".to_string(),
            "Take 5 mg daily � mg",
        ),
        (
            "gray text",
            "BT .6 g /F1 10 Tf 54 600 Td (Take 800 mg) Tj ET".to_string(),
            "Take 5 mg daily Take 800 mg",
        ),
        (
            "white text on a dark box",
            "0 g 50 595 200 16 re f BT 1 g /F1 10 Tf 54 600 Td (Take 800 mg) Tj ET".to_string(),
            "Take 5 mg daily Take 800 mg",
        ),
        (
            "a large pale watermark",
            "BT .8 g /F1 60 Tf 40 690 Td (COPY) Tj ET".to_string(),
            "COPY Take 5 mg daily",
        ),
        (
            "text on a line to write on",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose: ________) Tj 32 1 Td (800 mg) Tj ET".to_string(),
            "Take 5 mg daily Dose: ________ 800 mg",
        ),
        (
            "tight lines",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 800 mg) Tj 0 -8 Td (Stop 200 mg) Tj ET".to_string(),
            "Take 5 mg daily Take 800 mg Stop 200 mg",
        ),
        (
            "letters drawn twice to make them bold",
            "BT 0 g /F1 10 Tf 54 600 Td (Will take 800 mg) Tj .4 0 Td (Will take 800 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Will take 800 mg",
        ),
        (
            "letters with a shadow",
            "BT .5 g /F1 10 Tf 55 599 Td (Will take 81 mg) Tj 0 g -1 1 Td (Will take 81 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Will take 81 mg",
        ),
        (
            "leaning letters",
            "BT 0 g /F1 12 Tf 1 0 .213 1 54 600 Tm (Do not) Tj 1 0 .213 1 54 580 Tm (take 81 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Do not take 81 mg",
        ),
        (
            "steep letters that are stored one by one",
            "0 g BT /F1 12 Tf .5 .866 -.866 .5 300 500 Tm (C) Tj ET
            BT /F1 12 Tf .5 .866 -.866 .5 304.3 507.5 Tm (O) Tj ET
            BT /F1 12 Tf .5 .866 -.866 .5 309 515.6 Tm (P) Tj ET"
                .to_string(),
            "Take 5 mg daily COP",
        ),
        (
            "leaning letters that are stored one by one",
            one_by_one("Do not take 81 mg", "1 0 .213 1", (1.0, 0.0), helvetica),
            "Take 5 mg daily Do not take 81 mg",
        ),
        (
            "a new dose that starts like the old one",
            "BT 0 g /F1 10 Tf 50 600 Td (Warfarin 2 mg daily) Tj ET 1 g 89.6 597 24.2 13 re f
            BT 0 g /F1 10 Tf 90.56 600 Td (2.5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � daily � �",
        ),
        (
            "a new dose with one more digit",
            "BT 0 g /F1 10 Tf 50 600 Td (Warfarin 5 mg daily) Tj ET 1 g 89.6 597 24.2 13 re f
            BT 0 g /F1 10 Tf 90.56 600 Td (50 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � daily � �",
        ),
        (
            "a new number that is longer than the old one",
            "BT 0 g /F1 10 Tf 54 600 Td (5) Tj ET 1 g 53 597 40 13 re f
            BT 0 g /F1 10 Tf 55 600 Td (50 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � mg",
        ),
        (
            "an answer on a line that is also drawn",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose: ________) Tj 32 1 Td (800 mg) Tj ET 54 594 120 5 re f"
                .to_string(),
            "Take 5 mg daily Dose: ________ 800 mg",
        ),
        (
            "a new frequency beside the same dose",
            "BT 0 g /Courier 12 Tf 50 600 Td (Take 10 mg daily) Tj ET 1 g 85 596 155 17 re f
            BT 0 g /Courier 12 Tf 86 600 Td (10 mg twice daily) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � � � � mg � daily",
        ),
        (
            "a new dose beside the same frequency",
            "BT 0 g /F1 12 Tf 50 600 Td (Take 10 mg daily) Tj ET 1 g 79 596 155 17 re f
            BT 0 g /F1 12 Tf 80.02 600 Td (25 mg daily) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � � � � mg daily",
        ),
        (
            "a new dose that starts in the place of the old one",
            "BT 0 g /Courier 10 Tf 50 600 Td (Warfarin 2 mg daily) Tj ET 1 g 103 597 26 13 re f
            BT 0 g /Courier 10 Tf 104 600 Td (2.5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � daily � �",
        ),
        (
            "a new dose that is a part of the old one",
            "BT 0 g /Courier 10 Tf 50 600 Td (Warfarin 2.5 mg daily) Tj ET 1 g 103 597 36 13 re f
            BT 0 g /Courier 10 Tf 104 600 Td (2 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � daily � �",
        ),
        (
            "a new sign",
            "BT 0 g /F1 10 Tf 50 600 Td (Troponin <0.01 ng) Tj ET 1 g 91 597 8 13 re f
            BT 0 g /F1 10 Tf 92 600 Td (>) Tj ET"
                .to_string(),
            "Take 5 mg daily Troponin � ng �",
        ),
        (
            "a new dose that is a little higher",
            "BT 0 g /F1 10 Tf 50 600 Td (Warfarin 5 mg daily) Tj ET 1 g 88 597 26 18 re f
            BT 0 g /F1 10 Tf 90 605.1 Td (2 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � daily � �",
        ),
        (
            "a new dose that is drawn twice to make it bold",
            "BT 0 g /F1 10 Tf 50 600 Td (Warfarin 5 mg daily) Tj ET 1 g 88 597 26 13 re f
            BT 0 g /F1 10 Tf 90 600 Td (2 mg) Tj .3 0 Td (2 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � daily � mg",
        ),
        // PDFium reads only the "2" of "25", because the "5" stands on the old one.
        (
            "a new dose that ends like the old one",
            "BT 0 g /F1 10 Tf 54 600 Td (15 mg) Tj ET 1 g 50 597 90 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (25 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � �",
        ),
        (
            "a longer dose in the same place",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin) Tj ET BT /F1 10 Tf 120 600 Td (5 mg) Tj ET
            1 g 118 597 60 13 re f BT 0 g /F1 10 Tf 120 600 Td (50 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � � �",
        ),
        (
            "a longer dose with a point",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin) Tj ET BT /F1 10 Tf 120 600 Td (2 mg) Tj ET
            1 g 118 597 60 13 re f BT 0 g /F1 10 Tf 120 600 Td (2.5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � � �",
        ),
        (
            "a longer dose in two pieces",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin) Tj ET BT /F1 10 Tf 120 600 Td (5 mg) Tj ET
            1 g 118 597 60 13 re f BT 0 g /F1 10 Tf 120 600 Td (5) Tj 5.56 0 Td (0 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � � �",
        ),
        (
            "the same dose with a frequency",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin) Tj ET BT /F1 10 Tf 120 600 Td (5 mg) Tj ET
            1 g 118 597 60 13 re f BT 0 g /F1 10 Tf 120 600 Td (5 mg BID) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � �",
        ),
        (
            "a clear dose with an outline on the number only",
            "BT 0 g /F1 10 Tf 54 600 Td (50 mg) Tj .8 w 2 Tr 0 0 Td (50) Tj
            0 Tr 1 0 0 1 54 589 Tm (88 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 50 mg 88 mg",
        ),
        (
            "an outlined number with a normal period",
            "BT 0 g /F1 10 Tf 54 600 Td (50) Tj .8 w 2 Tr 0 0 Td (50) Tj
            0 Tr 11.12 0 Td (.) Tj 1 0 0 1 54 589 Tm (88 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 50. 88 mg",
        ),
        (
            "a bold name with a normal colon",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin) Tj .2 0 Td (Warfarin) Tj
            37.58 0 Td (:) Tj 1 0 0 1 54 589 Tm (88 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin: 88 mg",
        ),
        (
            "a normal bracket before a bold dose",
            "BT 0 g /F1 10 Tf 50.67 600 Td (\\() Tj 3.33 0 Td (50 mg) Tj .2 0 Td (50) Tj 1 0 0 1 54 589 Tm (88 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily (50 mg 88 mg",
        ),
        (
            "a bold number in two pieces",
            "BT 0 g /F1 10 Tf 54 600 Td (50) Tj .2 0 Td (50) Tj 10.92 0 Td (.5) Tj
            .2 0 Td (.5) Tj 1 0 0 1 54 589 Tm (88 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 50.5 88 mg",
        ),
        (
            "a new dose in two pieces over an old one that is bold",
            "BT 0 g /F1 8 Tf 54 600 Td (Warfarin ) Tj 32.448 0 Td (15 ) Tj .2 0 Td (15 ) Tj 10.92 0 Td (mg) Tj ET
            1 g 85.45 598 30.68 8.4 re f
            BT 0 g /F1 8 Tf 86.948 600 Td (2) Tj 4.448 0 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � �",
        ),
        (
            "a new dose stored letter by letter over an old one that is bold",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose:) Tj 66 0 Td (5 mg) Tj .22 0 Td (5 mg) Tj ET
            1 g 118 596 48 15 re f
            BT 0 g /F1 10 Tf 120 600 Td (5) Tj 5.56 0 Td (0) Tj 8.56 0 Td (mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Dose: � � � �",
        ),
        (
            "only a new number over an old dose",
            "BT 0 g /Courier 10 Tf 54 600 Td (Dose:) Tj 66 0 Td (5 mg) Tj ET
            1 g 118 596 48 15 re f
            BT 0 g /Courier 10 Tf 120 600 Td (50) Tj ET"
                .to_string(),
            "Take 5 mg daily Dose: � � �",
        ),
        (
            "a new dose with a point over an old one",
            "BT 0 g /Courier 10 Tf 54 600 Td (Dose:) Tj 66 0 Td (5 mg) Tj ET
            1 g 118 596 48 15 re f BT 0 g /Courier 10 Tf 120 600 Td (5.5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Dose: � � � �",
        ),
        (
            "a new dose over an old one with wide spaces",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose:) Tj ET BT 0 g /Courier 10 Tf 120 600 Td (1   mg) Tj ET
            1 g 118 594 170 22 re f BT 0 g /Courier 10 Tf 120 600 Td (1) Tj (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Dose: � � �",
        ),
        (
            "a new number in words",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose:) Tj ET BT 0 g /Courier 10 Tf 120 600 Td (two mg) Tj ET
            1 g 118 594 170 22 re f BT 0 g /Courier 10 Tf 120 600 Td (tw) Tj 12 0 Td (elve mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Dose: � � � mg",
        ),
        (
            "a new dose over a sideways one",
            "BT 0 g /F1 10 Tf 0 1 -1 0 300 300 Tm (5 mg) Tj ET 1 g 288 298 15 48 re f
            BT 0 g /F1 10 Tf 0 1 -1 0 300 300 Tm (50 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "a clear number beside a pale unit",
            "BT 0 g /F1 10 Tf 54 600 Td (Glucose 98 ) Tj .97 g (mg/dL) Tj ET"
                .to_string(),
            "Take 5 mg daily Glucose 98 �",
        ),
        (
            "a clear dose over a very pale title",
            "BT .95 g /F1 14.4 Tf 54 602.7 Td (Discharge) Tj ET
            BT 0 g /F1 9 Tf 54 600 Td (\\(10 mg\\) at 8 AM) Tj ET"
                .to_string(),
            "Take 5 mg daily � (10 mg) at 8 AM",
        ),
        (
            "a clear dose over a transparent title",
            "q /Faint gs BT 0 g /F1 14.4 Tf 54 602.7 Td (Discharge) Tj ET Q
            BT 0 g /F1 9 Tf 54 600 Td (\\(10 mg\\) at 8 AM) Tj ET"
                .to_string(),
            "Take 5 mg daily � (10 mg) at 8 AM",
        ),
        (
            "a clear number beside a small unit that is a little less pale",
            "BT 0 g /Courier 6 Tf 54 600 Td (Glucose 98 ) Tj .92 g (mg/dL) Tj ET"
                .to_string(),
            "Take 5 mg daily Glucose 98 �",
        ),
        (
            "a new dose over a white one on a dark bar",
            "0 g 50 595 100 15 re f BT 1 g /Courier 10 Tf 54 600 Td (1   mg) Tj ET
            1 g 50 595 100 15 re f BT 0 g /Courier 10 Tf 54 600 Td (1) Tj (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � �",
        ),
        (
            "a new digit in the space after the old dose",
            "BT 0 g /F1 10 Tf 94.56 600 Td (5) Tj 5.56 0 Td ( mg) Tj ET 1 g 93.56 597.5 37 10.5 re f
            BT 0 g /F1 10 Tf 94.56 600 Td (5) Tj 5.56 0 Td (0) Tj 5.56 0 Td ( mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "a new dose over an almost white one on a dark bar",
            "0 g 50 595 100 15 re f BT .96 g /F1 10 Tf 54 600 Td (15 mg) Tj ET
            1 g 50 595 100 15 re f BT 0 g /F1 10 Tf 54 600 Td (2) Tj 5.56 0 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � �",
        ),
        (
            "a new dose over a pale one",
            "BT .89 g /F1 10 Tf 54 600 Td (15 mg) Tj ET 1 g 50 597 90 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (2) Tj 5.56 0 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � �",
        ),
        (
            "clear doses on a pale outlined watermark",
            "BT 1 Tr .95 G /F1 48 Tf .707 .707 -.707 .707 100 500 Tm (CONFIDENTIAL) Tj ET
            BT 0 Tr 0 g /F1 10 Tf 54 600 Td (Warfarin 5 mg daily) Tj 0 -15 Td (Metformin 500 mg BID) Tj ET"
                .to_string(),
            "Take 5 mg daily � Warfarin 5 mg daily Metformin 500 mg BID",
        ),
        (
            "clear doses on a watermark in a shaded box",
            ".9 g 40 560 400 60 re f BT .85 g /F1 36 Tf 54 580 Td (COPY) Tj ET
            BT 0 g /F1 10 Tf 54 600 Td (Warfarin 5 mg daily) Tj 0 -15 Td (Metformin 500 mg BID) Tj ET"
                .to_string(),
            "Take 5 mg daily � Warfarin 5 mg daily Metformin 500 mg BID",
        ),
        (
            "the same dose again",
            "BT 0 g /F1 12 Tf 54 600 Td (Take ) Tj 30 0 Td (15 mg) Tj 0 -40 Td (Stop) Tj ET
            1 g 83 595 60 16 re f BT 0 g /F1 12 Tf 84 600 Td (15 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 15 mg Stop",
        ),
        (
            "the same dose again on a box that leaves the lower edge of the old one",
            "BT 0 g /F1 12 Tf 54 600 Td (Take 1) Tj 36.684 0 Td (5 mg) Tj 0 -40 Td (Next) Tj ET
            1 g 90.584 598 32.2 14 re f BT 0 g /F1 12 Tf 90.684 600 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � � Next",
        ),
        (
            "a label before a covered dose",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose: 15 mg) Tj ET 1 g 84 597 12 13 re f
            BT 0 g /F1 10 Tf 84.3 600 Td (20) Tj ET"
                .to_string(),
            "Take 5 mg daily Dose: � mg �",
        ),
        (
            "a clear digit in a large letter of a watermark",
            "BT .8 g /F1 36 Tf 93.8 591 Td (O) Tj ET BT 0 g /F1 10 Tf 54 600 Td (Take daily 5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take daily 5 mg O",
        ),
        (
            "an accent that is a piece of its own",
            "BT 0 g /F1 10 Tf 54 600 Td (Take caf) Tj 38 0 Td (e) Tj 1.2 0 Td (\\302) Tj 10 0 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take cafe´ 5 mg",
        ),
        (
            "a new digit at the end of the PDF after the same first one",
            "BT 0 g /F1 10 Tf 54 600 Td (Take ) Tj 25 0 Td (5) Tj 12 0 Td (mg) Tj 0 -20 Td (Follow up in 2 weeks.) Tj ET
            1 g 78 597 13 13 re f BT 0 g /F1 10 Tf 79 600 Td (5) Tj 5.56 0 Td (0) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg Follow up in 2 weeks. �",
        ),
        (
            "a new number at the end of a longer PDF with the same first digit",
            "BT 0 g /F1 10 Tf 54 600 Td (Take ) Tj 25 0 Td (5) Tj 12 0 Td (mg) Tj 0 -15 Td (a) Tj 0 -15 Td (b) Tj 0 -15 Td (c) Tj
            0 -15 Td (d) Tj 0 -15 Td (e) Tj 0 -15 Td (f) Tj ET
            1 g 78 597 13 13 re f BT 0 g /F1 10 Tf 79 600 Td (5) Tj 5.56 0 Td (0) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg a b c d e f �",
        ),
        (
            "clear slanted letters that are stored in two pieces",
            "BT 0 g /F1 10 Tf 1 0 .213 1 54 600 Tm (dai) Tj 1 0 .213 1 67.09 600 Tm (ly) Tj ET"
                .to_string(),
            "Take 5 mg daily daily",
        ),
        (
            "a clear dose on a very pale watermark that is twice as large",
            "BT .95 g /F1 24 Tf .707 .707 -.707 .707 54 570 Tm (CONFIDENTIAL) Tj ET
            BT 0 g /F1 12 Tf 54 600 Td (Warfarin 5 mg daily) Tj ET"
                .to_string(),
            "Take 5 mg daily � Warfarin 5 mg daily",
        ),
        (
            "a clear dose on a watermark that is twice as large",
            "BT .8 g /F1 24 Tf 54 594 Td (CONFIDENTIAL) Tj ET
            BT 0 g /F1 12 Tf 54 600 Td (Warfarin 5 mg daily) Tj ET"
                .to_string(),
            "Take 5 mg daily CONFIDENTIAL Warfarin 5 mg daily",
        ),
        (
            "a new Roman number on a sideways line",
            "BT 0 g /F1 10 Tf 0 1 -1 0 120 500 Tm (i tab daily) Tj ET 1 g 111 498 13 60 re f
            BT 0 g /F1 10 Tf 0 1 -1 0 120 500 Tm (i) Tj 2.22 0 Td (i tab daily) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "a shadow that is stored after the whole line",
            "BT /F1 10 Tf 0.7 g 1 0 0 1 55 599 Tm (Take) Tj 1 0 0 1 80 599 Tm (Warfarin) Tj 1 0 0 1 121 599 Tm (15) Tj 1 0 0 1 135 599 Tm (mg) Tj 1 0 0 1 152 599 Tm (daily) Tj 1 0 0 1 176 599 Tm (with) Tj 1 0 0 1 197 599 Tm (food) Tj
            0 g 1 0 0 1 54 600 Tm (Take) Tj 1 0 0 1 79 600 Tm (Warfarin) Tj 1 0 0 1 120 600 Tm (15) Tj 1 0 0 1 134 600 Tm (mg) Tj 1 0 0 1 151 600 Tm (daily) Tj 1 0 0 1 175 600 Tm (with) Tj 1 0 0 1 196 600 Tm (food) Tj ET"
                .to_string(),
            "Take 5 mg daily Take Take Warfarin Warfarin � mg mg daily daily with with food food",
        ),
        (
            "clear equal digits in narrow slanted text that is stored one by one",
            "BT 0 g /F1 10 Tf .8 0 .3 1 54 600 Tm (Take ) Tj 1 0 0 1 0 0 Tm .8 0 .3 1 74 600 Tm (5) Tj .8 0 .3 1 78.45 600 Tm (5) Tj
            .8 0 .3 1 82.9 600 Tm (5) Tj .8 0 .3 1 89.6 600 Tm (mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 555 mg",
        ),
        (
            "clear equal digits in narrow slanted text on a sideways line",
            "BT 0 g /F1 10 Tf 0 .8 -1 .3 300 500 Tm (5) Tj 0 .8 -1 .3 300 504.45 Tm (5) Tj
            0 .8 -1 .3 300 511 Tm (mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 55 mg",
        ),
        (
            "a shadow of words that stand far apart",
            "BT /F1 10 Tf 0.7 g 1 0 0 1 55 599 Tm (Take) Tj 1 0 0 1 85 599 Tm (Warfarin) Tj 1 0 0 1 135 599 Tm (15) Tj 1 0 0 1 155 599 Tm (mg) Tj 1 0 0 1 175 599 Tm (daily) Tj 1 0 0 1 205 599 Tm (with) Tj 1 0 0 1 235 599 Tm (food) Tj
            0 g 1 0 0 1 54 600 Tm (Take) Tj 1 0 0 1 84 600 Tm (Warfarin) Tj 1 0 0 1 134 600 Tm (15) Tj 1 0 0 1 154 600 Tm (mg) Tj 1 0 0 1 174 600 Tm (daily) Tj 1 0 0 1 204 600 Tm (with) Tj 1 0 0 1 234 600 Tm (food) Tj ET"
                .to_string(),
            "Take 5 mg daily Take Take Warfarin Warfarin � mg mg daily daily with with food food",
        ),
        (
            "a shadow on a sideways line",
            "BT /F1 10 Tf 0.7 g 0 1 -1 0 299 301 Tm (Take) Tj 0 1 -1 0 299 331 Tm (Warfarin) Tj 0 1 -1 0 299 381 Tm (15) Tj 0 1 -1 0 299 401 Tm (mg) Tj 0 1 -1 0 299 421 Tm (daily) Tj 0 1 -1 0 299 451 Tm (with) Tj 0 1 -1 0 299 481 Tm (food) Tj
            0 g 0 1 -1 0 300 300 Tm (Take) Tj 0 1 -1 0 300 330 Tm (Warfarin) Tj 0 1 -1 0 300 380 Tm (15) Tj 0 1 -1 0 300 400 Tm (mg) Tj 0 1 -1 0 300 420 Tm (daily) Tj 0 1 -1 0 300 450 Tm (with) Tj 0 1 -1 0 300 480 Tm (food) Tj ET"
                .to_string(),
            "Take 5 mg daily Take Take Warfarin Warfarin � mg mg daily daily with with food food",
        ),
        (
            "a shadow of words with spaces",
            "BT /F1 10 Tf 0.7 g 1 0 0 1 55 599 Tm (Take ) Tj 1 0 0 1 80 599 Tm (Warfarin ) Tj 1 0 0 1 121 599 Tm (15 ) Tj 1 0 0 1 135 599 Tm (mg ) Tj 1 0 0 1 152 599 Tm (daily ) Tj 1 0 0 1 176 599 Tm (with ) Tj 1 0 0 1 197 599 Tm (food ) Tj
            0 g 1 0 0 1 54 600 Tm (Take ) Tj 1 0 0 1 79 600 Tm (Warfarin ) Tj 1 0 0 1 120 600 Tm (15 ) Tj 1 0 0 1 134 600 Tm (mg ) Tj 1 0 0 1 151 600 Tm (daily ) Tj 1 0 0 1 175 600 Tm (with ) Tj 1 0 0 1 196 600 Tm (food ) Tj ET"
                .to_string(),
            "Take 5 mg daily Take Take Warfarin Warfarin � � mg mg daily daily with with food food",
        ),
        (
            "a clear number in two pieces on a steep line",
            "BT 0 g /F1 10 Tf .866 .5 -.5 .866 250 400 Tm (10) Tj .866 .5 -.5 .866 259.63 405.56 Tm (0) Tj
            .866 .5 -.5 .866 264.45 408.34 Tm ( mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 100 mg",
        ),
        (
            "clear equal digits in very narrow slanted text",
            "BT 0 g /F1 10 Tf .6 0 .3 1 100 600 Tm (5) Tj .6 0 .3 1 103.34 600 Tm (5) Tj
            .6 0 .3 1 108.5 600 Tm ( mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 55 mg",
        ),
        (
            "a shadow that is two points away to the right and below",
            "BT /F1 10 Tf 0.7 g 1 0 0 1 56 598 Tm (Take) Tj 1 0 0 1 81 598 Tm (Warfarin) Tj 1 0 0 1 122 598 Tm (5) Tj 1 0 0 1 136 598 Tm (mg) Tj 1 0 0 1 153 598 Tm (daily) Tj 1 0 0 1 177 598 Tm (with) Tj 1 0 0 1 198 598 Tm (food) Tj
            0 g 1 0 0 1 54 600 Tm (Take) Tj 1 0 0 1 79 600 Tm (Warfarin) Tj 1 0 0 1 120 600 Tm (5) Tj 1 0 0 1 134 600 Tm (mg) Tj 1 0 0 1 151 600 Tm (daily) Tj 1 0 0 1 175 600 Tm (with) Tj 1 0 0 1 196 600 Tm (food) Tj ET"
                .to_string(),
            "Take 5 mg daily Take TakeWarfarin � mgmgdaily dailywith withfood food",
        ),
        (
            "a clear decimal point in very narrow slanted text",
            "BT 0 g /F1 10 Tf .6 0 .3 1 100 600 Tm (1) Tj .6 0 .3 1 103.34 600 Tm (.) Tj .6 0 .3 1 105 600 Tm (5) Tj
            .6 0 .3 1 108.5 600 Tm ( mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 1.5 mg",
        ),
        (
            "a new Roman number",
            "BT 0 g /F1 10 Tf 120 600 Td (i tab) Tj ET 1 g 118 597 50 13 re f
            BT 0 g /F1 10 Tf 120 600 Td (i) Tj 2.22 0 Td (i tab) Tj ET"
                .to_string(),
            "Take 5 mg daily � �",
        ),
        (
            "a new number in two pieces over a part of a line",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 1.5 mg) Tj ET 1 g 78.6 597.2 14.5 12 re f
            BT 0 g /F1 10 Tf 79.21 600 Td (1) Tj 5.56 0 Td (1) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg �",
        ),
        (
            "a new digit on the first of two equal ones",
            "BT 0 g /F1 8 Tf 54 600 Td (Take 22 mg) Tj ET 1 g 73.61 597.76 9.5 9.6 re f
            BT 0 g /F1 8 Tf 74.508 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg",
        ),
        (
            "single letters beside a covered dose",
            "BT 0 g /Courier 10 Tf 54 600 Td (T) Tj 6 0 Td (L) Tj 6 0 Td (1) Tj 6 0 Td (5) Tj 6 0 Td (L) Tj ET
            1 g 66 597 12 13 re f BT 0 g /Courier 10 Tf 66 600 Td (2) Tj 6 0 Td (5) Tj ET"
                .to_string(),
            "Take 5 mg daily �",
        ),
        (
            "bold letters with a second copy of a part",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin 15 mg) Tj 2 Tr .5 w 0 0 Td (Warf) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin 15 mg Warf",
        ),
        (
            "two pale copies of a dose",
            "BT .85 g /F1 10 Tf 54 600 Td (Take) Tj 28 0 Td (10 mg) Tj -28 0 Td (Take) Tj 28 0 Td (10 mg) Tj
            -28 -8 Td (Stop 20 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � 10 mg Stop 20 mg",
        ),
        (
            "an old unit that the new dose does not reach",
            "BT 0 g /F1 10 Tf 54 600 Td (15) Tj 14 0 Td (mg) Tj ET 1 g 50 597 90 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (2) Tj 5.56 0 Td (5) Tj ET"
                .to_string(),
            "Take 5 mg daily � �",
        ),
        (
            "a new first digit beside the rest of the old dose",
            "BT 0 g /F1 12 Tf 54 600 Td (Take) Tj 30 0 Td (15) Tj 16.68 0 Td (mg) Tj ET
            1 g 84 598 6.672 12 re f BT 0 g /F1 12 Tf 84 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg",
        ),
        (
            "a new last digit beside the rest of the old dose",
            "BT 0 g /F1 12 Tf 54 600 Td (Take 15 mg) Tj ET
            1 g 90.4 598 6.4 12 re f BT 0 g /F1 12 Tf 90.7 600 Td (0) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg �",
        ),
        (
            "a new first digit that reaches over the old second one",
            "BT 0 g /F1 10 Tf 54 600 Td (Take) Tj 25 0 Td (15) Tj 13.9 0 Td (mg) Tj ET
            1 g 78.5 597 5.8 13 re f BT 0 g /F1 10 Tf 81.2 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg",
        ),
        (
            "a new first digit in smaller letters",
            "BT 0 g /F1 12 Tf 54 600 Td (Take) Tj 30 0 Td (15) Tj 16.68 0 Td (mg) Tj ET
            1 g 83.5 597 6.8 14 re f BT 0 g /F1 8 Tf 84 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg",
        ),
        (
            "a new sign beside the old number",
            "BT 0 g /F1 10 Tf 54 600 Td (Change) Tj 38 0 Td (+5) Tj 15 0 Td (kg) Tj ET
            1 g 91.5 597 6.2 13 re f BT 0 g /F1 10 Tf 92 600 Td (-) Tj ET"
                .to_string(),
            "Take 5 mg daily Change � kg",
        ),
        (
            "a new first digit at the end of the PDF",
            "BT 0 g /F1 12 Tf 54 600 Td (Take ) Tj 30 0 Td (1) Tj 6.672 0 Td (5) Tj 6.672 0 Td ( mg) Tj ET
            BT 0 g /F1 12 Tf 54 550 Td (Follow up in two weeks.) Tj ET
            1 g 83.5 597 7 14 re f BT 0 g /F1 12 Tf 84 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg Follow up in two weeks. �",
        ),
        (
            "a new last digit at the end of the PDF",
            "BT 0 g /F1 12 Tf 54 600 Td (Take ) Tj 30 0 Td (1) Tj 6.672 0 Td (5) Tj 6.672 0 Td ( mg) Tj ET
            BT 0 g /F1 12 Tf 54 550 Td (Follow up in two weeks.) Tj ET
            1 g 90.5 597 7 14 re f BT 0 g /F1 12 Tf 90.672 600 Td (0) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg Follow up in two weeks. �",
        ),
        (
            "the same digit again at the end of the PDF",
            "BT 0 g /F1 12 Tf 54 600 Td (Take ) Tj 30 0 Td (1) Tj 6.672 0 Td (5) Tj 6.672 0 Td ( mg) Tj ET
            BT 0 g /F1 12 Tf 54 550 Td (Follow up in two weeks.) Tj ET
            1 g 83.5 597 7 14 re f BT 0 g /F1 12 Tf 84 600 Td (1) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 15 mg Follow up in two weeks.",
        ),
        (
            "a new number before the rest of an old unit",
            "BT 0 g /F1 10 Tf 54 600 Td (Take) Tj 25 0 Td (100mg) Tj ET
            1 g 78.5 597 25.4 13 re f BT 0 g /F1 10 Tf 98 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Take �",
        ),
        (
            "a new number that is changed again",
            "BT 0 g /F1 10 Tf 54 600 Td (Take) Tj 25 0 Td (15) Tj 13.9 0 Td (mg) Tj ET 1 g 78.5 597 11.4 13 re f
            BT 0 g /F1 10 Tf 79 600 Td (2) Tj 5.56 0 Td (0) Tj ET 1 g 78.5 597 5.8 13 re f BT 0 g /F1 10 Tf 79 600 Td (3) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg",
        ),
        (
            "a short dose on a longer one, without a box",
            "BT 0 g /F1 10 Tf 54 600 Td (5 mg) Tj 0 0 Td (50 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "a slanted number that is stored one by one",
            "BT 0 g /F1 10 Tf 1 0 .213 1 54 600 Tm (1) Tj 1 0 .213 1 59.56 600 Tm (.) Tj 1 0 .213 1 62.34 600 Tm (5) Tj
            1 0 .213 1 67.9 600 Tm ( mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 1.5 mg",
        ),
        (
            "a decimal point close to the digit before it",
            "BT 0 g /F1 10 Tf 54 600 Td (1) Tj 4.8 0 Td (.) Tj 2.2 0 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily 1.5 mg",
        ),
        (
            "narrow letters on their side",
            "BT 0 g /F1 12 Tf 0 1 -1 0 300 400 Tm (i) Tj 2.1 0 Td (l) Tj ET"
                .to_string(),
            "Take 5 mg daily il",
        ),
        (
            "the same last digit again at the end of the PDF",
            "BT 0 g /F1 12 Tf 54 600 Td (Take ) Tj 30 0 Td (1) Tj 6.672 0 Td (0) Tj 6.672 0 Td ( mg) Tj ET
            BT 0 g /F1 12 Tf 54 550 Td (Follow up in two weeks.) Tj ET
            1 g 90.5 597 7 14 re f BT 0 g /F1 12 Tf 90.672 600 Td (0) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 10 mg Follow up in two weeks.",
        ),
        (
            "a new number in one piece that is changed again",
            "BT 0 g /F1 10 Tf 54 600 Td (Take) Tj 25 0 Td (15) Tj 13.9 0 Td (mg) Tj ET 1 g 78.5 597 11.4 13 re f
            BT 0 g /F1 10 Tf 79 600 Td (20) Tj ET 1 g 78.5 597 5.8 13 re f BT 0 g /F1 10 Tf 79 600 Td (3) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � mg",
        ),
        (
            "a new bold number that is stored one by one",
            "BT 0 g /F1 8 Tf 54 600 Td (Warfarin ) Tj 32.448 0 Td (0.5 mg) Tj ET 1 g 85.45 598 30.68 8.4 re f
            BT 0 g /F1 8 Tf 86.948 600 Td (5) Tj .5 w 2 Tr 0 0 Td (5) Tj 0 Tr 4.448 0 Td (0 ) Tj .2 0 Td (0 ) Tj 6.472 0 Td (mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � � � �",
        ),
        (
            "a new number that stands on the space after the old one",
            "BT 0 g /F1 10 Tf 54 600 Td (Warfarin  5  mg daily) Tj ET 1 g 95 597 18 13 re f BT 0 g /F1 10 Tf 104.3 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin � mg daily �",
        ),
        (
            "a pale copy of the first word",
            "BT .8 g /F1 10 Tf 54 600 Td (Take 10 mg) Tj 0 0 Td (Take) Tj ET"
                .to_string(),
            "Take 5 mg daily � � mg �",
        ),
        (
            "a new number before an old unit",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 15mg) Tj ET
            1 g 78 597 12.5 13 re f BT 0 g /F1 10 Tf 79.3 600 Td (20) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � �",
        ),
        (
            "a new number after an old letter",
            "BT 0 g /F1 10 Tf 54 600 Td (Vitamin B6) Tj ET
            1 g 96 597 20 13 re f BT 0 g /F1 10 Tf 96.24 600 Td (12) Tj ET"
                .to_string(),
            "Take 5 mg daily Vitamin �",
        ),
        (
            "a new start of an old word",
            "BT 0 g /F1 10 Tf 54 600 Td (decrease) Tj ET
            1 g 52 597 13.12 13 re f BT 0 g /F1 10 Tf 57.3 600 Td (in) Tj ET"
                .to_string(),
            "Take 5 mg daily � �",
        ),
        (
            "a new digit below clear numbers",
            "BT 0 g /F1 10 Tf 54 609 Td (8181 mg) Tj 0 -9 Td (15 mg) Tj ET
            1 g 54 598 5.56 10 re f BT 0 g /F1 10 Tf 54 600 Td (2) Tj ET"
                .to_string(),
            "Take 5 mg daily 8181 mg � mg �",
        ),
        (
            "clear text with a second copy of its start",
            "BT 0 g /F1 10 Tf 54 600 Td (Dose: 0.5 mg, 2 tablets) Tj 2 Tr .5 w 0 0 Td (Dose: 0.5) Tj ET"
                .to_string(),
            "Take 5 mg daily � 0.5 mg, 2 tablets Dose: 0.5",
        ),
        (
            "a new dose a space away from the rest of an old word",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 15mg) Tj ET
            1 g 78 597 20 13 re f BT 0 g /F1 10 Tf 79 600 Td (25 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � � �",
        ),
        (
            "a new decimal point on two old spaces",
            "BT 0 g /F1 8 Tf 54 600 Td (2) Tj 4.448 0 Td ( ) Tj 2 Tr .5 w 0 0 Td ( ) Tj 0 Tr 2.224 0 Td (mg) Tj ET
            1 g 53 598 30.68 8.4 re f BT 0 g /F1 8 Tf 54.5 600 Td (2) Tj 4.448 0 Td (.) Tj 2.224 0 Td (5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "a box that leaves the lower edge of the old dose",
            "BT 0 g /F1 10 Tf 54 600 Td (88) Tj ET 1 g 50 601 90 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (1) Tj 5.56 0 Td (7) Tj ET"
                .to_string(),
            "Take 5 mg daily �",
        ),
        (
            "two doses on each other without a box",
            "BT 0 g /F1 10 Tf 54 600 Td (15 mg) Tj 0 0 Td (25 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � mg �",
        ),
        (
            "a decimal point in a dose on another one, without a box",
            "BT 0 g /F1 10 Tf 54 600 Td (15 mg) Tj 0 0 Td (1.5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "the same in two pieces",
            "BT 0 g /F1 10 Tf 54 600 Td (15 mg) Tj 0 0 Td (1) Tj 5.56 0 Td (.5 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily � mg � mg",
        ),
        (
            "a dose with two equal digits on another one, without a box",
            "BT 0 g /F1 10 Tf 54 600 Td (15 mg) Tj 0 0 Td (155 mL) Tj ET"
                .to_string(),
            "Take 5 mg daily � � � �",
        ),
        (
            "a dose that was changed twice",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 15 mg daily) Tj ET 1 g 78 597 60 13 re f
            BT 0 g /F1 10 Tf 79 600 Td (10 mg daily) Tj ET 1 g 78.5 597 11.5 13 re f
            BT 0 g /F1 10 Tf 79 600 Td (25) Tj ET"
                .to_string(),
            "Take 5 mg daily Take � � � � mg daily �",
        ),
        (
            "clear numbers around a new word",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 81 mg) Tj 66 0 Td (daily) Tj 60 0 Td (30 days) Tj 0 -14 Td (12) Tj ET
            1 g 118 596 40 15 re f BT 0 g /F1 10 Tf 120 600 Td (weekly) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 81 mg � 30 days 12 �",
        ),
        (
            "an outlined dose just below the end of another line",
            "BT 0 g /F1 8 Tf 54 600 Td (Warfarin: 5 mg daily) Tj 0 -7.6 Td (\\(10 mg\\) at 8 AM) Tj
            0 -7.6 Td (Do not take ) Tj 43.136 0 Td (100 mg) Tj .5 w 2 Tr 0 0 Td (100 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Warfarin: 5 mg daily (10 mg) at 8 AM Do not take 100 mg",
        ),
        (
            "an invisible digit beside a clear dose, on a page with a new dose",
            "BT 0 g /F1 10 Tf 54 500 Td (Take 81) Tj 3 Tr 36.69 0 Td (0) Tj ET
            BT 0 Tr /F1 10 Tf 54 600 Td (7 mg) Tj ET 1 g 50 597 90 13 re f
            BT 0 g /F1 10 Tf 54 600 Td (20 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 81 [0] � � � �",
        ),
        (
            "all text drawn twice",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 81 mg) Tj 0 -20 Td (at 8 AM) Tj 0 -20 Td (at 2 PM) Tj
            0 -20 Td (with food) Tj 0 -20 Td (or milk) Tj 0 -20 Td (daily) Tj 0 100 Td (Take 81 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Take 81 mg at 8 AM at 2 PM with food or milk daily Take 81 mg",
        ),
        (
            "a line that rises by 10 degrees",
            one_by_one("Warfarin 81 mg", ".985 .174 -.174 .985", (0.985, 0.174), helvetica),
            "Take 5 mg daily Warfarin 81 mg",
        ),
        (
            "raised letters close above lowered ones",
            "BT 0 g /F1 10 Tf 54 600 Td (Ca) Tj ET BT /F1 8 Tf 68 598.5 Td (2) Tj ET
            BT /F1 8 Tf 68 602 Td (a) Tj ET BT /F1 10 Tf 76 600 Td (500 mg) Tj ET"
                .to_string(),
            "Take 5 mg daily Ca2 a 500 mg",
        ),
        (
            "a word that is struck out",
            "BT 0 g /F1 10 Tf 54 600 Td (Take 800 mg) Tj ET 50 603 m 130 603 l S".to_string(),
            "Take 5 mg daily Take 800 mg",
        ),
    ] {
        let page = &read(&small_pdf(&format!("{DIRECTIONS}{commands}")))[0];
        assert_eq!(shown_words(page), expected, "{name}");
    }
}

#[test]
fn reads_kerned_italic_letters() {
    let commands = "BT /F1 12 Tf 30 70 Td [(T) 120 (ake 5 mg daily.)] TJ ET
        BT /F1 12 Tf 30 50 Td (T) Tj 5.9 0 Td (ake 81 mg daily.) Tj ET";
    for font in ["Helvetica-Oblique", "Helvetica-BoldOblique", "Times-Italic"] {
        let pdf = String::from_utf8(small_pdf(commands)).unwrap();
        let pdf = pdf.replace("/BaseFont/Helvetica/", &format!("/BaseFont/{font}/"));
        let pdf = pdf.replace("/BaseFont/Helvetica>", &format!("/BaseFont/{font}>"));
        assert!(pdf.contains(font));
        let page = &read(pdf.as_bytes())[0];
        assert_eq!(
            shown_words(page),
            "Take 5 mg daily. Take 81 mg daily.",
            "{font}"
        );
        let width = if font == "Times-Italic" {
            times_italic
        } else {
            helvetica
        };
        let text = "After injection of Warfarin if fever";
        let commands = one_by_one(text, "1 0 0 1", (1.0, 0.0), width);
        let pdf = String::from_utf8(small_pdf(&commands)).unwrap();
        let pdf = pdf.replace("/BaseFont/Helvetica/", &format!("/BaseFont/{font}/"));
        let pdf = pdf.replace("/BaseFont/Helvetica>", &format!("/BaseFont/{font}>"));
        assert_eq!(shown_words(&read(pdf.as_bytes())[0]), text, "{font}");
    }
}

#[test]
fn reads_bold_italic_words_in_two_pieces() {
    let commands = "BT /F1 12 Tf 54 600 Td (W) Tj .2 0 Td (W) Tj 8.8 0 Td (arfarin) Tj
        .2 0 Td (arfarin) Tj ET";
    let pdf = String::from_utf8(small_pdf(commands)).unwrap();
    let pdf = pdf.replace("/BaseFont/Helvetica/", "/BaseFont/Times-Italic/");
    let pdf = pdf.replace("/BaseFont/Helvetica>", "/BaseFont/Times-Italic>");
    assert!(pdf.contains("Times-Italic"));
    assert_eq!(shown_words(&read(pdf.as_bytes())[0]), "Warfarin");
}

#[test]
fn reads_many_pages_of_tight_bold_text() {
    let rows: String = (0..60)
        .map(|row| {
            let text =
                format!("(Med{row:02} WarfarinMetoprololLisinopril 50mg daily take one tablet) Tj");
            format!("1 0 0 1 40 {} Tm {text} .2 0 Td {text} ", 740 - 11 * row)
        })
        .collect();
    // One page may use only a small part of the work that a document can take.
    let pdf = String::from_utf8(small_pdf(&format!("BT 0 g /F1 10 Tf {rows} ET"))).unwrap();
    let all = format!("/Kids[{}]/Count 25", "3 0 R ".repeat(25));
    let pages = read(pdf.replace("/Kids[3 0 R]/Count 1", &all).as_bytes());
    assert_eq!(pages.len(), 25);
    for page in pages {
        assert!(page.unread.is_empty());
    }
}

/// The page looks the same without one of the two.
#[test]
fn reads_text_that_is_drawn_twice() {
    let text = "Till Lisinopril 1.5 mg - HIT it.";
    for part in 0..6 {
        for (font, size) in [("F1", 9), ("Courier", 8)] {
            let (x, y) = (54.0 + 0.17 * part as f32, 600.0 + 0.19 * part as f32);
            let place = format!("1 0 0 1 {x} {y} Tm ({text}) Tj");
            let below = y - 0.9 * size as f32;
            let other = format!("1 0 0 1 {x} {below} Tm (Other words over here now 25 AM) Tj");
            let start = format!("BT 0 g /{font} {size} Tf");
            let bold = format!("{start} {place} {place} {other} ET");
            let expected = format!("{text} Other words over here now 25 AM");
            assert_eq!(shown_words(&read(&small_pdf(&bold))[0]), expected);

            // PDFium reads both if there is enough text between them.
            let between: String = (1..7)
                .map(|n| format!("1 0 0 1 54 {} Tm (at {n} PM) Tj ", 100 + 20 * n))
                .collect();
            let all = format!("{start} {place} {between} {place} ET");
            let words = shown_words(&read(&small_pdf(&all))[0]);
            assert_eq!(words.matches(text).count(), 2, "{words}");
        }
    }
}

#[test]
fn the_edge_of_a_box_is_not_ink_of_the_digits_below_it() {
    // The digits stand from 600 to about 608.6.
    let text = "BT 0 g /F1 12 Tf 54 700 Td (Visit) Tj ET BT 0 g /F1 12 Tf 54 600 Td (2/2) Tj ET";
    for (name, paint) in [
        ("a box with a border", ".4 .4 .5 rg 50 598 24 12 re B"),
        ("a wide border at the top", "1 g 0 G 4 w 50 590 24 23 re B"),
        (
            "a wide border at the bottom",
            "1 g 0 G 4 w 50 596 24 24 re B",
        ),
        ("a box that is a little too low", "1 g 50 598 24 10 re f"),
        ("a box that is a little too high", "0 g 50 601 24 10 re f"),
    ] {
        let covered = &read(&small_pdf(&format!("{text} {paint}")))[0];
        assert_eq!(shown_words(covered), "Visit �", "{name}");
        check_unread(name, covered, &[[54.0, 597.5, 71.0, 611.0]]);
    }
    for (name, paint) in [
        ("a border around the date", "0 G 50 598 24 12 re S"),
        (
            "a box that ends at the next row",
            ".4 .4 .5 rg 50 608.8 24 12 re f",
        ),
        ("a box below the row", ".4 .4 .5 rg 50 587 24 12 re f"),
    ] {
        let visible = &read(&small_pdf(&format!("{text} {paint}")))[0];
        assert_eq!(shown_words(visible), "Visit 2/2", "{name}");
    }
    // The date stands on the box.
    let below = ".8 .9 1 rg 50 598 24 10 re f";
    let visible = &read(&small_pdf(&format!("{below} {text}")))[0];
    assert_eq!(shown_words(visible), "Visit 2/2");
}

#[test]
fn withholds_a_dose_when_only_the_side_of_a_digit_shows() {
    let text = "BT /F1 12 Tf 54 600 Td (40 mg) Tj ET";
    for paint in ["1 g 50 598 8.5 13 re f", "1 g 62.5 598 6 13 re f"] {
        for rotation in [0, 90, 180, 270] {
            let pdf = String::from_utf8(small_pdf(&format!("{text} {paint}"))).unwrap();
            let pdf = pdf.replace("/MediaBox", &format!("/Rotate {rotation}/MediaBox"));
            let page = &read(pdf.as_bytes())[0];
            assert_eq!(shown_words(page), "� mg", "{paint}, {rotation}");
            assert_eq!(page.unread.len(), 1);
            if rotation == 0 {
                check_unread(paint, page, &[[54.0, 597.5, 67.4, 611.0]]);
            }
        }
    }
}

#[test]
fn keeps_a_visible_dose_with_wide_digit_spacing() {
    let text = "BT 0 g /F1 10 Tf 54 600 Td (10 mg) Tj ET";
    for (width, commands, expected) in [
        (1000, format!(".8 g 51 598 45 16 re f {text}"), "10 mg"),
        (1500, format!(".8 g 51 598 45 16 re f {text}"), "10 mg"),
        (500, format!(".8 g 51 598 45 16 re f {text}"), "10 mg"),
        (1000, format!("{text} .8 g 58 598 6 16 re f"), "10 mg"),
        (1000, format!("{text} 1 g 65.5 598 8 16 re f"), "� mg"),
    ] {
        let widths = format!("{:?}", [width; 10]).replace(',', "");
        let pdf = String::from_utf8(small_pdf(&commands)).unwrap().replace(
            "/BaseFont/Helvetica>>",
            &format!("/BaseFont/Helvetica/FirstChar 48/LastChar 57/Widths{widths}>>"),
        );
        for rotation in [0, 90, 180, 270] {
            let pdf = pdf.replace("/MediaBox", &format!("/Rotate {rotation}/MediaBox"));
            let page = &read(pdf.as_bytes())[0];
            assert_eq!(
                shown_words(page),
                expected,
                "{commands}, {width}, {rotation}"
            );
            if expected == "10 mg" {
                check_unread(&commands, page, &[]);
            } else {
                assert_eq!(page.unread.len(), 1);
            }
        }
    }
}

#[test]
fn keeps_visible_digits_next_to_a_box() {
    for (size, scale) in [(12, 100), (6, 100), (12, 50)] {
        let text = format!("BT 0 g /F1 {size} Tf {scale} Tz 54 600 Td (140 mg) Tj ET");
        for commands in [
            format!(".8 g 53 599 5 6 re f {text}"),
            format!("{text} .8 g 51 599 3 6 re f"),
            format!("{text} 0 g 54 599 .25 6 re f"),
        ] {
            let page = &read(&small_pdf(&commands))[0];
            assert_eq!(shown_words(page), "140 mg", "{commands}");
            check_unread(&commands, page, &[]);
        }
    }
}

#[test]
fn checks_every_page_of_a_long_document_with_shaded_cells() {
    let cells: String = (0..70 * 10)
        .map(|cell| (50 * (cell % 10), 10 * (cell / 10)))
        .map(|(x, y)| {
            format!(
                ".8 .9 1 rg {x} {y} 49 9.5 re f 0 g BT /F1 7 Tf {} {} Td (12.34) Tj ET ",
                x + 3,
                y + 2
            )
        })
        .collect();
    let read = read(&repeated(&format!("1 0 0 1 50 40 cm {cells}"), 200));
    assert_eq!(read.len(), 200);
    assert!(read.iter().all(|page| page.unread.is_empty()));
}

#[test]
fn finds_covered_words_on_turned_pages() {
    let commands = "BT 0 g /F1 12 Tf 50 700 Td (Dose: 15 mg daily) Tj ET 1 g 82 696 15 16 re f
        BT 0 g /F1 12 Tf 83 700 Td (20) Tj ET BT /F1 12 Tf 50 630 Td (Today) Tj ET
        BT 0 1 -1 0 300 300 Tm (Left) Tj ET";
    for rotation in [0, 90, 180, 270] {
        let pdf = String::from_utf8(small_pdf(commands)).unwrap();
        let pdf = pdf.replace("/MediaBox", &format!("/Rotate {rotation}/MediaBox"));
        let words = shown_words(&read(pdf.as_bytes())[0]);
        for expected in ["Dose: � mg daily �", "Today", "Left"] {
            assert!(words.contains(expected), "{rotation}: {words}");
        }
        for hidden in ["15", "20"] {
            assert!(!words.contains(hidden), "{rotation}: {words}");
        }
    }
}

/// The group turns and shrinks its text.
#[test]
fn finds_covered_words_in_a_group() {
    let commands = "BT 0 g /F1 20 Tf (Warfarin 5 mg daily) Tj ET 1 g 80 -6 60 26 re f
        BT 0 g /F1 20 Tf 82 0 Td (2 mg) Tj ET";
    let page = &read(&sloped(commands, 0.0, true))[0];
    assert_eq!(shown_words(page), "Warfarin � � daily � mg");
}

/// The app hides the old dose and the new one, and must say that something is there.
#[test]
fn marks_the_place_of_text_that_it_leaves_out() {
    let commands = "BT 0 g /F1 10 Tf 54 600 Td (15 mg) Tj ET 1 g 50 597 90 13 re f
        BT 0 g /F1 10 Tf 54 600 Td (2) Tj 5.56 0 Td (5 mg) Tj 0 -40 Td (Next) Tj ET";
    let page = &read(&small_pdf(commands))[0];
    assert_eq!(shown_words(page), "� � � Next");
    let is_marked = |x: f32| {
        let mut areas = page.unread.iter();
        areas.any(|area| area.left < x && x < area.right && area.bottom < 601.0 && area.top > 606.0)
    };
    assert!([56.0, 58.0, 62.0, 75.0].into_iter().all(is_marked));
}

/// Without one of the copies, the page looks the same. But the reader gives the other one.
#[test]
fn does_not_mark_the_place_of_copies() {
    for commands in [
        "BT 0 g /F1 10 Tf 54 600 Td (50 mg) Tj .8 w 2 Tr 0 0 Td (50 mg) Tj ET",
        "BT .8 g /F1 10 Tf 54 600 Td (50 mg) Tj 0 0 Td (50 mg) Tj ET",
    ] {
        let page = &read(&small_pdf(commands))[0];
        assert_eq!(shown_words(page), "50 mg");
        assert!(page.unread.is_empty(), "{commands}");
    }
}

/// With so many layers, the app cannot tell which text the page shows.
#[test]
fn marks_a_page_with_many_layers_of_text_as_unread() {
    let layers: String = (0..130)
        .map(|at| {
            let (x, y) = (30.0 + 0.1 * (at % 8) as f32, 70.0 + 0.1 * (at % 6) as f32);
            format!("BT /F1 10 Tf {x} {y} Td (1234567890) Tj ET ")
        })
        .collect();
    let page = &read(&small_pdf(&format!("{layers}{ONE_LABEL}")))[0];
    assert!(all_words_are_unread(page));
}

#[test]
fn reads_leaning_letters_below_a_see_through_highlight() {
    let letters = one_by_one("Take 81 mg", "1 0 .213 1", (1.0, 0.0), helvetica);
    let commands = format!("{letters} /M gs 1 1 0 rg 50 596 80 14 re f");
    let pdf = String::from_utf8(small_pdf(&commands)).unwrap();
    let pdf = pdf.replace("/ExtGState<<", "/ExtGState<</M<</BM/Multiply>>");
    assert!(pdf.contains("Multiply"));
    assert_eq!(shown_words(&read(pdf.as_bytes())[0]), "Take 81 mg");
}

/// Some scanners put the text that they read below the picture of the page.
#[test]
fn leaves_out_the_text_of_a_page_that_covers_all_of_it() {
    let commands = "BT /F1 10 Tf 54 600 Td (Take 5 mg) Tj 0 -20 Td (daily) Tj ET 1 g 0 0 612 792 re f 0 g 60 500 90 90 re f";
    let page = &read(&small_pdf(commands))[0];
    assert_eq!(shown_words(page), "[Take] [5] [mg] [daily]");
    let commands = commands.replace("(daily)", "(daily \\001)");
    let page = &read(&small_pdf(&commands))[0];
    assert_eq!(shown_words(page), "[Take] [5] [mg] [daily] �");
}

/// The two letters of a ligature, such as the "fi" of "fine", have the same place.
#[test]
fn does_not_hide_the_letters_of_a_ligature() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/development/summary-table.pdf");
    let pages = read(&std::fs::read(path).unwrap());
    let words: Vec<String> = pages.iter().map(shown_words).collect();
    assert!(words[1].contains("feel fine"), "{}", words[1]);
    for (page, words) in pages.iter().zip(words) {
        assert!(page.unread.is_empty());
        assert!(!words.contains('['), "{words}");
    }
}

/// The placeholder is part of the page, and the value covers it.
#[test]
fn shows_the_value_of_a_field_over_pale_text() {
    let commands = format!("{DIRECTIONS} BT .97 g /F1 10 Tf 104 604 Td (MM/DD/YYYY) Tj ET");
    let field = "/Subtype/Widget/FT/Tx/T(a)/Rect[100 600 200 616]/V(02/10/2026)";
    let page = &read(&pdf_with_annotations(&commands, &[field]))[0];
    let words = shown_words(page);
    assert!(words.contains(" 02/10/2026"), "{words}");
    assert!(!words.contains("MM/DD/YYYY"), "{words}");
}

#[test]
fn checks_sideways_letters_like_level_ones() {
    let turns = ["1 0 0 1", "0 1 -1 0", "-1 0 0 -1", "0 -1 1 0"];
    for turn in turns {
        let place = format!("q {turn} 300 400 cm 0 g");
        let clean = format!("{place} BT /F1 10 Tf (Signature: _______ 505) Tj ET Q");
        check_unread(&clean, &read(&small_pdf(&clean))[0], &[]);
        let covered = format!(
            "{place} BT /F1 10 Tf (505) Tj 0 40 Td (Aspirin) Tj ET 1 g 5.56 -3 5.56 13 re f Q"
        );
        assert_eq!(read(&small_pdf(&covered))[0].unread.len(), 1, "{covered}");
        let struck_out = format!("{place} BT /F1 10 Tf (Stop 5 mg) Tj ET 0 3 m 60 3 l S Q");
        let page = &read(&small_pdf(&struck_out))[0];
        assert!(all_words_are_unread(page), "{struck_out}");
    }
}

#[test]
fn does_not_take_narrow_cells_for_check_boxes() {
    let mut table = String::from("q 1 0 0 1 54 600 cm 0 g 1 w ");
    for (y, flag) in [(0, ""), (-16, "H"), (-32, "")] {
        table += &format!(
            "0 {y} 120 16 re S 120 {y} 60 16 re S 180 {y} 20 16 re S BT /F1 10 Tf 4 {} Td
            (Sodium) Tj 120 0 Td (139) Tj 60 0 Td ({flag}) Tj ET ",
            y + 4
        );
    }
    let highlight = format!(
        "1 1 0 rg 53 696.9 18.7 13.2 re f 0 g {}",
        "BT /F1 10 Tf 54 700 Td (BID   Aspirin 81 mg) Tj ET"
    );
    let apart = format!(
        "{DIRECTIONS} .9 g 54 600 120 16 re f 176 600 20 16 re f 0 g
        BT /F1 10 Tf 58 604 Td (Potassium) Tj 124 0 Td (H) Tj ET"
    );
    for page in [table + "Q", highlight, apart] {
        check_unread(&page, &read(&small_pdf(&page))[0], &[]);
    }
}

#[test]
fn does_not_take_a_thin_letter_beside_a_line_for_a_line() {
    for turn in ["1 0 0 1", "0 1 -1 0", "-1 0 0 -1", "0 -1 1 0"] {
        for font in ["F1", "Times", "Courier"] {
            for word in ["1", "5", "I", "l", "7", "L", "T"] {
                for (size, x) in [
                    (8, 300.0),
                    (9, 300.2),
                    (10, 300.3),
                    (10, 300.0),
                    (12, 300.4),
                ] {
                    let commands = format!(
                        "q {turn} {x} 400 cm 0 g BT /{font} {size} Tf ({word}) Tj ET
                        -90 -3 180 14 re S -90 -1 m 90 -1 l S Q"
                    );
                    check_unread(&commands, &read(&small_pdf(&commands))[0], &[]);
                    let highlight = format!(
                        "{DIRECTIONS} q {turn} {x} 400 cm 1 1 0 rg -90 {} 180 {} re f 0 g
                        BT /{font} {size} Tf ({word}) Tj ET Q",
                        -0.2 * size as f32,
                        0.95 * size as f32,
                    );
                    check_unread(&highlight, &read(&small_pdf(&highlight))[0], &[]);
                }
            }
        }
    }
}

#[test]
fn does_not_take_the_empty_boxes_of_a_date_for_check_boxes() {
    let boxes: String = (0..8)
        .map(|digit| format!("{} 600 14 16 re S ", 200 + 14 * digit))
        .collect();
    check_unread(
        "a date",
        &read(&small_pdf(&format!("{DIRECTIONS} {boxes}")))[0],
        &[],
    );
    // MM / DD / YYYY, and boxes that a program places one by one on a crooked page.
    let short: String = [120, 132, 156, 168, 192, 204, 216, 228]
        .map(|x| format!("{x} 700 12 15 re S "))
        .concat();
    let short = format!(
        "BT 0 g /F1 10 Tf 54 704 Td (Date:) Tj 94 0 Td (/) Tj 36 0 Td (/) Tj ET .75 w {short}"
    );
    let placed: String = (0..8)
        .map(|digit| format!("q 1 0 0 1 {} 696 cm 0 0 14 16 re S Q ", 260 + 14 * digit))
        .collect();
    let placed = format!(
        "q .99863 .05234 -.05234 .99863 21.15 -15.48 cm
        BT 0 g /F1 10 Tf 54 700 Td (Date:) Tj ET .75 w {placed} Q"
    );
    for page in [short, placed] {
        check_unread(&page, &read(&small_pdf(&page))[0], &[]);
    }
}

#[test]
fn does_not_take_a_line_over_a_watermark_without_other_text_for_a_strikeout() {
    let rows: String = (0..16)
        .map(|row| 380 + 18 * row)
        .map(|y| {
            format!(
                "50 {y} 220 18 re S 270 {y} 280 18 re S BT /F1 9 Tf 55 {} Td (Glucose 104) Tj ET ",
                y + 5
            )
        })
        .collect();
    let writing: String = (0..12)
        .map(|row| 300 + 30 * row)
        .map(|y| format!("54 {y} m 558 {y} l S "))
        .collect();
    let turned = ".707 .707 -.707 .707";
    for page in [
        format!("BT .85 g /Bold 70 Tf {turned} 320 420 Tm (COPY) Tj ET 0 g .5 w {rows}"),
        "BT .85 g /Bold 60 Tf 100 400 Td (PATIENT COPY) Tj ET 0 g .75 w
        BT /F1 10 Tf 54 415 Td (Follow-up Instructions) Tj ET 54 410 m 558 410 l S"
            .to_string(),
        format!(
            "BT .85 g /Bold 80 Tf {turned} 180 350 Tm (DRAFT) Tj ET 0 g .5 w
        BT /F1 10 Tf 54 680 Td (Notes:) Tj ET {writing}"
        ),
        format!("BT .85 g /Bold 22 Tf {turned} 320 420 Tm (PATIENT COPY) Tj ET 0 g .5 w {rows}"),
    ] {
        check_unread(&page, &read(&small_pdf(&page))[0], &[]);
    }
}

#[test]
fn does_not_take_raised_letters_near_an_underline_for_struck_out_ones() {
    let font = "/F1<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>";
    for line in [
        "50 698.5 m 250 698.5 l S",
        "50 697 200 13 re S",
        ".9 g 50 698 200 12 re f",
    ] {
        let page = format!(
            "{line} BT 0 g /F1 10 Tf 54 700 Td (1.73 m \\262  10 \\263  1 \\272  2 \\252) Tj ET"
        );
        let pdf = String::from_utf8(small_pdf(&page))
            .unwrap()
            .replace("/F1 5 0 R", font);
        let page = &read(pdf.as_bytes())[0];
        assert!(page.lines[0].text().contains('²'));
        check_unread(line, page, &[]);
    }
}

#[test]
fn does_not_take_a_wide_line_on_a_crooked_page_for_a_drawing() {
    for width in [3.5, 6.0, 10.0] {
        let page = format!(
            "q .99939 .03490 -.03490 .99939 14.01 -10.44 cm
            BT 0 g /F1 10 Tf 54 720 Td (Medications) Tj ET {width} w 54 700 m 540 700 l S Q"
        );
        check_unread(&page, &read(&small_pdf(&page))[0], &[]);
    }
}

#[test]
fn does_not_take_the_lines_of_a_table_for_lines_through_a_watermark() {
    let rows: String = (0..20)
        .map(|row| 440 + 14 * row)
        .map(|y| format!("50 {y} 200 14 re S 250 {y} 200 14 re S BT /F1 8 Tf 54 {0} Td (Aspirin) Tj 200 0 Td (81 mg daily) Tj ET ", y + 4))
        .collect();
    for (name, turn) in [
        ("level", "1 0 0 1 120 570"),
        ("diagonal", ".766 .643 -.643 .766 150 460"),
        ("slanted", ".94 .342 -.342 .94 120 500"),
        ("sideways", "0 1 -1 0 300 470"),
    ] {
        for word in ["DRAFT", "COPY"] {
            let page = format!("BT .85 g /Bold 70 Tf {turn} Tm ({word}) Tj ET 0 g .5 w {rows}");
            check_unread(&format!("{name} {word}"), &read(&small_pdf(&page))[0], &[]);
        }
    }
}

#[test]
fn does_not_take_an_underline_below_a_watermark_for_a_line_through_the_word() {
    for (size, turn, x, y) in [
        (40, "1 0 0 1", 66, 688),
        (60, "1 0 0 1", 56, 682),
        (40, "0 1 -1 0", 85, 694),
    ] {
        let words = format!(
            "BT .85 g /F1 {size} Tf {turn} {x} {y} Tm (I) Tj ET
            BT 0 g /F1 10 Tf 1 0 0 1 54 700 Tm (Warfarin) Tj ET"
        );
        let underlined = format!("{words} 50 698.5 m 100 698.5 l S");
        check_unread(&underlined, &read(&small_pdf(&underlined))[0], &[]);
        let struck_out = format!("{words} 50 703 m 100 703 l S");
        let page = &read(&small_pdf(&struck_out))[0];
        let is_over_word = |area: &extraction::Bounds| area.left <= 54.1 && area.right >= 91.0;
        assert!(page.unread.iter().any(is_over_word), "{struck_out}");
    }
}

#[test]
fn finds_a_line_through_a_number_that_starts_with_a_raised_digit() {
    let commands =
        "BT 0 g /F1 7 Tf 54 704 Td (1) Tj /F1 12 Tf 4 -4 Td (25) Tj ET 50 703 m 80 703 l S";
    let page = &read(&small_pdf(commands))[0];
    assert!(all_words_are_unread(page));
}

#[test]
fn reads_text_that_is_outside_the_page() {
    for commands in [
        "BT /F1 10 Tf 54 -15 Td (Take 5 mg) Tj ET 50 -12 m 130 -12 l S",
        "BT /F1 10 Tf -90 700 Td (Take 5 mg) Tj ET -95 703 m -10 703 l S",
        "BT /F1 -100000000000000000.0 Tf 54 0 Td (A) Tj ET
        -100000000000000000.0 0 m 100000000000000000.0 0 l S",
        "q 1 0 0 1 0 -10000000000000000.0 cm BT /F1 5000000000000000.0 Tf 54 0 Td (A) Tj ET
        -10000000000000000.0 0 m 10000000000000000.0 0 l S Q",
    ] {
        read(&small_pdf(commands));
    }
}

#[test]
fn finds_a_line_through_a_word_at_any_height() {
    for tenth in 0..20 {
        let y = 703.0 + 0.1 * tenth as f32;
        for line in [
            format!(".1 w 50 {y} m 130 {y} l S"),
            format!(".5 w 50 {y} m 130 {y} l S"),
            format!("50 {y} 80 .3 re f"),
            format!("50 {y} 80 .8 re f"),
        ] {
            let page = &read(&small_pdf(&format!("{DIRECTIONS}{line}")))[0];
            assert_eq!(page.unread.len(), 1, "{line}");
        }
    }
}

#[test]
fn does_not_take_the_bars_of_letters_for_a_line() {
    for word in ["H", "-H-", "HH", "E", "--4--"] {
        for tenth in 0..20 {
            let y = 703.0 + 0.1 * tenth as f32;
            let commands = format!(
                "BT 0 g /Bold 12 Tf 54 700 Td ({word}) Tj ET q 0 0 9 9 re W n 40 {y} m 150 {y} l S Q"
            );
            check_unread(word, &read(&small_pdf(&commands))[0], &[]);
        }
    }
}

#[test]
fn checks_many_lines_quickly() {
    let words: String = (0..300)
        .map(|word| {
            format!(
                "1 0 0 1 54 {} Tm (Warfarin{word}warfarinwarfarinwarfarin) Tj ",
                700.0 + 0.01 * word as f32
            )
        })
        .collect();
    let lines: String = (0..20_000)
        .map(|line| format!("40 {0} m 350 {0} l S ", 703.0 + 0.0001 * line as f32))
        .collect();
    check_speed(&format!(
        "BT /F1 10 Tf {words} ET q 0 0 1 1 re W n {lines} Q"
    ));
}

#[test]
fn checks_many_huge_letters_quickly() {
    // Nothing of the letters shows, so the app looks for ink in all of their area.
    let letters: String = (0..5_000)
        .map(|at| (at % 100, at / 100))
        .map(|(column, row)| {
            // PDFium leaves out a letter that repeats in the same place.
            let letter = char::from(b'A' + (column + row) as u8 % 26);
            format!("1 0 0 1 {} {} Tm ({letter}) Tj ", 3 * column, 3 * row)
        })
        .collect();
    check_speed(&format!(
        "q 0 0 1 1 re W n BT /F1 500 Tf {letters} ET Q {DIRECTIONS}"
    ));
}

#[test]
fn checks_many_letters_in_one_place_quickly() {
    let letters: String = (0..15_000)
        .map(|at| {
            // PDFium leaves out letters that have the same size.
            let size = 10.0 + 0.001 * (at % 50) as f32;
            let letter = char::from(b'A' + (at % 26) as u8);
            format!("BT /F1 {size} Tf 50 700 Td ({letter}) Tj ET ")
        })
        .collect();
    check_speed(&letters);
}

/// One letter of such a watermark holds hundreds of letters of the text.
#[test]
fn reads_a_full_page_with_a_large_watermark() {
    let text: String = (0..70)
        .map(|row| {
            let line = "Take Zorvexa 5 mg twice daily with food. ".repeat(3);
            let bottom = 40 + 10 * row;
            format!("BT 0 g /F1 8 Tf 40 {bottom} Td ({line}) Tj ET ")
        })
        .collect();
    let draft = "/F1 150 Tf .707 .707 -.707 .707 140 160 Tm (DRAFT) Tj ET";
    let doses = |page: &Page| shown_words(page).matches("5 mg twice").count();

    let behind = format!("BT .85 g {draft} {text}");
    let clear = small_pdf(&format!("{text} q /Faint gs BT 0 g {draft} Q"));
    let clear = String::from_utf8(clear)
        .unwrap()
        .replace("/ca .05", "/ca .2");
    for pdf in [small_pdf(&behind), clear.into_bytes()] {
        let page = &read(&pdf)[0];
        check_unread("a watermark that hides nothing", page, &[]);
        assert_eq!(doses(page), 210);
        assert!(!shown_words(page).contains(UNKNOWN_CHARACTER));
    }

    // Only the words below its letters are gone.
    let page = &read(&small_pdf(&format!("{text} BT .85 g {draft}")))[0];
    assert!((150..210).contains(&doses(page)), "{}", doses(page));
    let is_small = |area: &Bounds| area.right - area.left < 200.0 && area.top - area.bottom < 20.0;
    assert!(!page.unread.is_empty() && page.unread.iter().all(is_small));

    // A new dose on an old one still counts as unread.
    let old = "BT 0 g /F1 8 Tf 40 750 Td (Stop Warfarin 2 mg now) Tj ET";
    let new = "1 g 90.5 748 22 8 re f BT 0 g /F1 8 Tf 91 750 Td (7 mg) Tj ET";
    let page = &read(&small_pdf(&format!("{behind} {old} {new}")))[0];
    let words = shown_words(page);
    assert!(!words.contains(['2', '7']), "{words}");
    let is_at_dose = |area: &Bounds| area.left < 95.0 && area.right > 90.0 && area.top > 750.0;
    assert!(page.unread.iter().any(is_at_dose));
    assert_eq!(doses(page), 210);
}

#[test]
fn checks_every_page_of_a_long_document_with_dense_tables() {
    for slope in [0.0, 0.05] {
        let cells: String = (0..60 * 10)
            .map(|cell| (45 * (cell % 10), 12 * (cell / 10)))
            .map(|(x, y)| {
                format!(
                    "{x} {y} 45 12 re S BT /F1 8 Tf 1 0 0 1 {} {} Tm (5.4 mg) Tj ET ",
                    x + 3,
                    y + 2
                )
            })
            .collect();
        let commands = format!("1 {slope} -{slope} 1 70 30 cm 0 g {cells}");
        let read = read(&repeated(&commands, 200));
        assert_eq!(read.len(), 200);
        assert!(read.iter().all(|page| page.unread.is_empty()), "{slope}");
    }
}

/// A PDF that has the same page many times.
fn repeated(commands: &str, pages: usize) -> Vec<u8> {
    let pdf = String::from_utf8(small_pdf(commands)).unwrap();
    let kids = "3 0 R ".repeat(pages);
    let pdf = pdf.replace("[3 0 R]/Count 1", &format!("[{kids}]/Count {pages}"));
    pdf.into_bytes()
}

#[test]
fn checks_every_page_of_a_long_document_with_lines_that_leave_the_page() {
    let lines: String = (0..40)
        .map(|line| format!("{} 640 m 9000 5000 l S ", 60 + line))
        .collect();
    let read = read(&repeated(&format!("{MEDICINES} {lines}"), 200));
    let is_whole = |area: &Bounds| area.bottom < 100.0;
    assert!(read.iter().all(|page| !page.unread.is_empty()));
    assert!(!read.iter().flat_map(|page| &page.unread).any(is_whole));
}

fn check_speed(commands: &str) {
    let start = std::time::Instant::now();
    let page = &read(&small_pdf(commands))[0];
    check_unread("too much work", page, &[WHOLE_PAGE]);
    assert!(start.elapsed().as_secs() < 90);
}

#[test]
fn finds_a_struck_out_medicine_in_large_print_above_a_small_footer() {
    let footer = "Printed copy of the medication list for use at follow-up. Keep this document.";
    for (size, small) in [(14, 4.5), (16, 5.0), (20, 6.0), (30, 12.0)] {
        for turn in ["1 0 0 1 0 0", ".99939 .03490 -.03490 .99939 14.01 -10.44"] {
            let page = format!(
                "q {turn} cm BT 0 g /F1 {size} Tf 54 700 Td (Metformin) Tj 0 -30 Td (Next visit) Tj ET
                BT /F1 {small} Tf 54 65 Td ({footer}) Tj 0 -8 Td ({footer} Page 1) Tj ET
                50 {y} m 210 {y} l S Q",
                y = 700.0 + 0.3 * size as f32
            );
            assert_eq!(read(&small_pdf(&page))[0].unread.len(), 1, "{page}");
        }
    }
}

#[test]
fn finds_a_plus_sign_drawn_as_an_outline() {
    let plus = "300 600 m 304 600 l 304 596 l 308 596 l 308 600 l 312 600 l 312 604 l 308 604 l
        308 608 l 304 608 l 304 604 l 300 604 l h f";
    let page = &read(&small_pdf(&format!("{DIRECTIONS} {plus}")))[0];
    check_unread("a plus sign", page, &[[300.0, 596.0, 312.0, 608.0]]);
}

#[test]
fn does_not_take_empty_squared_paper_for_check_boxes() {
    let squares: String = (0..15_000)
        .map(|at| format!("{} {} 4 4 re S ", 100 + 4 * (at % 100), 50 + 4 * (at / 100)))
        .collect();
    check_unread(
        "squares",
        &read(&small_pdf(&format!("{DIRECTIONS} .2 w {squares}")))[0],
        &[],
    );
}

#[test]
fn finds_a_drawing_on_a_very_wide_line() {
    let commands = format!("{DIRECTIONS} .9 G 80 w 100 470 m 500 470 l S 0 G .5 w {WAVE}");
    assert!(!read(&small_pdf(&commands))[0].unread.is_empty());
}

#[test]
fn finds_a_large_cross_through_a_row() {
    let commands = format!(
        "{DIRECTIONS} BT /F1 10 Tf 354 700 Td (Until Friday) Tj ET
        50 692 m 450 714 l 50 714 m 450 692 l S"
    );
    assert!(!read(&small_pdf(&commands))[0].unread.is_empty());
}

#[test]
fn finds_comments_that_a_reader_program_adds() {
    for (kind, expected) in [
        ("StrikeOut", vec![[50.0, 698.0, 130.0, 708.0]]),
        ("Ink", vec![[50.0, 698.0, 130.0, 708.0]]),
        ("Link", vec![]),
        ("Highlight", vec![]),
        (
            "Highlight/Contents(Stopped)",
            vec![[50.0, 698.0, 130.0, 708.0]],
        ),
        ("StrikeOut/F 2", vec![]),
    ] {
        let note = format!(
            "/Annots[<</Type/Annot/Subtype/{kind}/Rect[50 698 130 708]
            /QuadPoints[50 708 130 708 50 698 130 698]/C[1 0 0]>>]/MediaBox"
        );
        let pdf = String::from_utf8(small_pdf(DIRECTIONS)).unwrap();
        let pages = read(pdf.replace("/MediaBox", &note).as_bytes());
        check_unread(kind, &pages[0], &expected);
    }
}

#[test]
fn marks_the_whole_page_as_unread_if_it_shows_no_text() {
    let covered = format!("{DIRECTIONS} 1 g 50 695 300 14 re f");
    let white = "BT 1 g /F1 10 Tf 54 700 Td (Take 5 mg daily) Tj ET";
    let hidden = format!("{WAVE} BT /F1 10 Tf 3 Tr 300 445 Td (Take 5 mg) Tj ET");
    for (name, commands, expected) in [
        ("a scan", WAVE, vec![WHOLE_PAGE]),
        ("a scan with hidden text", &hidden, vec![WHOLE_PAGE]),
        (
            "text that nobody can read",
            "BT /F2 12 Tf 54 700 Td (AAA) Tj ET",
            vec![WHOLE_PAGE],
        ),
        ("covered text", &covered, vec![WHOLE_PAGE]),
        ("white text", white, vec![WHOLE_PAGE]),
        ("a blank page", "", vec![]),
    ] {
        check_unread(name, &read(&small_pdf(commands))[0], &expected);
    }
}

#[test]
fn finds_unread_areas_on_crooked_and_turned_pages() {
    let table = "0 -10 300 30 re S 0 -40 300 30 re S 150 -40 m 150 20 l S 0 g
        BT /F1 10 Tf 10 0 Td (Aspirin) Tj 150 0 Td (81 mg) Tj -150 -30 Td (Metformin) Tj
        150 0 Td (500 mg) Tj ET";
    for degrees in [-5.0, -2.0, 0.0, 1.0, 4.0] {
        for in_groups in [false, true] {
            let name = format!("a table {degrees} {in_groups}");
            check_unread(&name, &read(&sloped(table, degrees, in_groups))[0], &[]);
            let struck_out = format!("{table} 155 3 m 200 3 l S");
            let found = &read(&sloped(&struck_out, degrees, in_groups))[0].unread;
            assert_eq!(found.len(), 1, "struck out {name}");
        }
    }
    let near_a_line = "BT 0 g /F1 10 Tf 5 -20 Td (Aspirin) Tj ET 0 0 m 300 0 l S
        20 12 m 30 20 40 4 50 12 c 60 20 70 4 80 12 c S";
    let page = &read(&sloped(near_a_line, 4.0, false))[0];
    assert_eq!(page.unread.len(), 1, "handwriting on a sloping line");
    let cells: String = (0..30)
        .map(|row| format!("0 {0} 60 12 re S 60 {0} 60 12 re S ", -12 * row))
        .collect();
    let cells = format!("{cells} BT 0 g /F1 10 Tf 5 2 Td (Aspirin) Tj ET");
    check_unread("many cells", &read(&sloped(&cells, 4.0, false))[0], &[]);
    let commands = format!("{DIRECTIONS}{WAVE} 50 703 m 130 703 l S");
    let turned = String::from_utf8(small_pdf(&commands)).unwrap();
    let turned = turned.replace("/MediaBox", "/Rotate 90/MediaBox");
    let expected = [[698.0, 486.0, 709.0, 558.0], [441.0, 252.0, 459.0, 312.0]];
    let cropped = String::from_utf8(small_pdf(&format!(
        "{DIRECTIONS} BT /F1 10 Tf 54 760 Td (Header) Tj ET"
    )));
    let cropped = cropped
        .unwrap()
        .replace("/MediaBox", "/CropBox[30 50 530 750]/MediaBox");
    check_unread("text outside the page", &read(cropped.as_bytes())[0], &[]);
    check_unread("a turned page", &read(turned.as_bytes())[0], &expected);
}

#[test]
fn finds_no_unread_areas_in_the_test_documents() {
    for name in [
        "discharge-summary",
        "lab-report",
        "lab-columns",
        "raised-fractions",
        "form-fields",
    ] {
        for page in read(&fixture(&format!("{name}.pdf"))) {
            check_unread(name, &page, &[]);
        }
    }
}

/// The words of a PDF that are known to be bold.
fn bold_words(pdf: &[u8]) -> Vec<String> {
    let pages = read(pdf);
    let tokens = pages.iter().flat_map(|page| &page.lines);
    let tokens = tokens.flat_map(|line| &line.tokens);
    let bold = tokens.filter(|token| token.is_bold);
    bold.map(|token| token.text.clone()).collect()
}

#[test]
fn knows_which_words_are_bold() {
    // "STOP" and "10" are bold. "mg" has a bold letter and a regular one.
    let pdf = small_pdf(
        "BT /Bold 12 Tf 72 700 Td (STOP ) Tj /F1 12 Tf (warfarin ) Tj /TimesBold 12 Tf (10 m) Tj /Times 12 Tf (g) Tj ET",
    );
    assert_eq!(text_of(&read(&pdf)), ["STOP warfarin 10 mg"]);
    assert_eq!(bold_words(&pdf), ["STOP", "10"]);
}

#[test]
fn knows_a_bold_font_by_its_name_or_its_flag() {
    let pdf = small_pdf("BT /Calibri 12 Tf 72 700 Td (STOP) Tj ET");
    let pdf = String::from_utf8(pdf).unwrap();
    let with_font = |font: &str| {
        let pdf = pdf.replace("/BaseFont/Calibri", &format!("/BaseFont/{font}"));
        bold_words(pdf.as_bytes()) == ["STOP"]
    };
    let flags = |flags: u32| {
        format!("Calibri/FontDescriptor<</Type/FontDescriptor/FontName/Calibri/Flags {flags}>>")
    };
    for font in [
        "ABCDEF+Calibri-Bold",
        "Calibri,BoldItalic",
        "OpenSans-SemiBold",
        "Arial-Black",
        "Avenir-Heavy",
        "AvantGarde-DemiOblique",
        "HelveticaNeueLTStd-Bd",
        "HelveticaNeueLTStd-BlkIt",
        &flags(32 + (1 << 18)),
    ] {
        assert!(with_font(font), "{font}");
    }
    for font in [
        "Calibri",
        "Calibri-Italic",
        "BOLDAB+Calibri",
        "Black-Regular",
        "Heavy",
        "OpenSans-Light",
        &flags(32),
    ] {
        assert!(!with_font(font), "{font}");
    }
}

#[test]
fn does_not_call_a_withheld_fraction_or_a_form_field_bold() {
    let pdf = small_pdf(
        "BT /Bold 12 Tf 72 700 Td (Take) Tj ET BT /Bold 7 Tf 105 705 Td (1) Tj ET BT /F1 7 Tf 105 697 Td (2) Tj ET BT /Bold 12 Tf 114 700 Td (tablet) Tj ET",
    );
    assert_eq!(text_of(&read(&pdf)), ["Take \u{FFFD} tablet"]);
    assert_eq!(bold_words(&pdf), ["Take", "tablet"]);

    let words = bold_words(&fixture("form-fields.pdf"));
    assert!(!words.iter().any(|word| word == "☑" || word == "10"));
}

#[test]
fn finds_the_bold_headings_of_the_test_documents() {
    let headings = [
        (
            "discharge-summary",
            "Example Valley Hospital: Discharge Summary Reason for your stay Medications Follow-up \
             Activity Call your doctor if you have Call 911 if you have",
        ),
        (
            "lab-report",
            "Example Valley Laboratory: Final Report Complete blood count Basic metabolic panel \
             Other Key",
        ),
    ];
    for (name, expected) in headings {
        let found = bold_words(&fixture(&format!("{name}.pdf"))).join(" ");
        assert_eq!(found, expected, "{name}");
    }
}

/// Four medicines, 14 points apart. The rows are from 647 to 709 points high.
const MEDICINES: &str = "BT 0 g /F1 10 Tf 14 TL 60 700 Td (Take Zorvexa 5 mg BID) Tj T*
    (Take Aspirin 81 mg BID) Tj T* (Take Lisinopril 10 mg BID) Tj T* (Stop Metoprolol 25 mg BID) Tj ET ";

/// The first word of each medicine that has an unread area over some of its words.
fn marked_medicines(drawn: &str) -> Vec<String> {
    marked_between("", drawn)
}

fn marked_between(below: &str, above: &str) -> Vec<String> {
    marked_on(&small_pdf(&format!("q {below} Q {MEDICINES} {above}")))
}

fn marked_on(pdf: &[u8]) -> Vec<String> {
    let page = &read(pdf)[0];
    let is_marked = |token: &Token| {
        let word = token.bounds;
        page.unread.iter().any(|area| {
            area.left < word.right
                && area.right > word.left
                && area.bottom < word.top
                && area.top > word.bottom
        })
    };
    let marked = page.lines.iter();
    let marked = marked.filter(|line| line.tokens.iter().any(is_marked));
    // A stamp has only one word.
    let marked = marked.filter_map(|line| line.tokens.get(1));
    marked.map(|token| token.text.clone()).collect()
}

#[test]
fn finds_medicines_that_are_crossed_out() {
    let all = ["Zorvexa", "Aspirin", "Lisinopril", "Metoprolol"];
    for (name, drawn, expected) in [
        (
            "an X",
            "55 652 m 190 712 l S 55 712 m 190 652 l S",
            &all[..],
        ),
        ("a slash", "55 652 m 190 712 l S", &all),
        (
            "two lines side by side",
            "100 712 m 150 690 l S 110 694 m 180 652 l S",
            &all,
        ),
        ("a thin slash", "0 w 55 652 m 190 712 l S", &all),
        (
            "two slashes close together",
            "55 652 m 190 712 l S 55 653.65 m 190 713.65 l S",
            &all,
        ),
        ("a steep line", "100 652 m 108 712 l S", &all),
        ("a dashed slash", "[3 2] 0 d 55 652 m 190 712 l S", &all),
        ("even dashes", "[2] 0 d 55 652 m 190 712 l S", &all),
        (
            "a slash from the corner of a box",
            "55 648 145 66 re S 55 714 m 164 699 l S",
            &all[..1],
        ),
        (
            "a slash like a stamp",
            "55 652 m 190 712 l S BT /F1 20 Tf .9138 .4061 -.4061 .9138 300 400 Tm (COPY) Tj ET",
            &all,
        ),
        (
            "an upright pen stroke",
            "100 650 m 100 670 100 690 100 712 c S",
            &all,
        ),
        (
            "a flat curve",
            "60 698 m 90 706 130 706 170 698 c S",
            &all[..1],
        ),
        ("a slash through a dose", "128 696 m 146 710 l S", &all[..1]),
        (
            "a zigzag",
            "100 700 m 104 709 l 108 699 l 112 709 l 116 699 l 120 709 l S",
            &all[..1],
        ),
        (
            "a scribble",
            "90 684 m 92 695 94 682 97 692 c 99 695 101 682 104 684 c 106 695 108 682 111 692 c S",
            &all[1..2],
        ),
        (
            "a long curve over the page",
            "20 600 m 600 1000 1200 400 590 760 c S",
            &all,
        ),
        (
            "one curve",
            "60 700 m 90 712 130 694 180 706 c S",
            &all[..1],
        ),
        (
            "a tight circle",
            "125 703.5 m 125 710 160 710 160 703.5 c 160 697 125 697 125 703.5 c S",
            &all[..1],
        ),
    ] {
        assert_eq!(marked_medicines(drawn), expected, "{name}");
    }
}

#[test]
fn finds_a_slash_in_a_group() {
    // The group draws everything at half the size.
    let commands = format!("1 0 0 1 -90 -480 cm {MEDICINES} 55 652 m 190 712 l S");
    let page = &read(&sloped(&commands, 0.0, true))[0];
    assert_eq!(page.lines.len(), 4);
    let is_whole = |area: &Bounds| area.right - area.left > 60.0 && area.top - area.bottom > 25.0;
    assert!(page.unread.iter().any(is_whole));

    // The group turns a level line into a slash.
    let line = "0 0 m 148 0 l S";
    let group = format!(
        "20 0 obj <</Type/XObject/Subtype/Form/BBox[-9 -9 200 9]/Length {}>> stream\n{line}\nendstream endobj\n",
        line.len()
    );
    let pdf = String::from_utf8(small_pdf(&format!(
        "{MEDICINES} q .9138 .4061 -.4061 .9138 55 652 cm /Outer Do Q"
    )))
    .unwrap();
    let pdf = pdf
        .replace("/ExtGState<<", "/XObject<</Outer 20 0 R>>/ExtGState<<")
        .replace("trailer", &format!("{group}trailer"));
    let all = ["Zorvexa", "Aspirin", "Lisinopril", "Metoprolol"];
    assert_eq!(marked_on(pdf.as_bytes()), all);
}

#[test]
fn makes_one_area_of_an_x_and_the_text_under_it() {
    let x = "55 652 m 190 712 l S 55 712 m 190 652 l S";
    let page = &read(&small_pdf(&format!("{MEDICINES}{x}")))[0];
    let [area] = page.unread[..] else {
        panic!("{} areas", page.unread.len());
    };
    let found = [area.left, area.bottom, area.right, area.top];
    for (found, expected) in found.into_iter().zip([55.0, 652.0, 190.0, 712.0]) {
        assert!((found - expected).abs() < 3.0, "{found} {expected}");
    }
    // The slash starts outside the page.
    let areas = areas_with("/MediaBox[0 0 612 792]", "", "-35 612 m 190 712 l S");
    assert!(areas.len() == 1 && areas[0][0] >= 0.0, "{areas:?}");
}

#[test]
fn finds_a_short_line_through_any_letter() {
    for x in 85..118 {
        let line = format!("{x} 696 m {}.5 712 l S", x + 2);
        assert_eq!(marked_medicines(&line), ["Zorvexa"], "{x}");
    }
}

#[test]
fn finds_a_pen_line_with_many_short_parts() {
    let mut line = String::from("62 652 m ");
    for step in 1..=50 {
        line += &format!(
            "{} {} l ",
            62.0 + 1.9 * step as f32,
            652.0 + 1.12 * step as f32
        );
    }
    assert_eq!(marked_medicines(&(line + "S")).len(), 4);
}

/// The unread areas of the medicines with something drawn below them, on a page with these settings.
fn areas_with(settings: &str, below: &str, above: &str) -> Vec<[f32; 4]> {
    let pdf = small_pdf(&format!("q {below} Q {MEDICINES} {above}"));
    let pdf = String::from_utf8(pdf).unwrap();
    let pdf = pdf.replace("/MediaBox[0 0 612 792]", settings);
    let unread = &read(pdf.as_bytes())[0].unread;
    let sides = |area: &Bounds| [area.left, area.bottom, area.right, area.top];
    unread.iter().map(sides).collect()
}

#[test]
fn follows_curves_on_a_turned_or_cut_page() {
    let border = "55 698 m 55 706.84 62.16 714 71 714 c 200 714 l 200 648 l 55 648 l h S";
    let strike = "60 709 m 90 698 130 698 170 709 c S";
    for settings in [
        "/MediaBox[0 0 612 792]",
        "/MediaBox[0 0 612 792]/Rotate 90",
        "/MediaBox[0 0 612 792]/Rotate 180",
        "/MediaBox[0 0 612 792]/Rotate 270",
        "/MediaBox[0 0 612 792]/CropBox[40 72 540 780]",
    ] {
        assert_eq!(areas_with(settings, border, "").len(), 0, "{settings}");
        let marks = areas_with(settings, "", strike);
        let [[left, bottom, right, top]] = marks[..] else {
            panic!("{settings}: {marks:?}");
        };
        let (long, short) = (right - left, top - bottom);
        assert!(
            long.max(short) < 125.0 && long.min(short) < 25.0,
            "{settings}"
        );
    }
}

#[test]
fn ignores_lines_that_the_page_does_not_show_over_the_text() {
    let page = "/MediaBox[0 0 612 792]";
    let curve = "0 760 m 200 620 400 620 612 760 c S";
    for (name, below) in [
        (
            "a curve that ends with the header",
            format!("0 730 612 62 re W n .8 G 2 w {curve}"),
        ),
        (
            "a covered curve",
            format!(".85 G {curve} 1 g 0 600 612 192 re f"),
        ),
        ("a white line", "1 G 55 652 m 190 712 l S".to_string()),
        (
            "a slash that ends with the header",
            "0 730 612 62 re W n .9 G .5 w 0 600 m 612 906 l S".to_string(),
        ),
        (
            "a covered slash",
            "40 652 m 170 712 l S 1 g 0 600 240 150 re f".to_string(),
        ),
        (
            "the open side of a filled shape",
            ".92 g .7 G 40 640 m 40 730 l 230 730 l 230 640 l B".to_string(),
        ),
    ] {
        for [_, bottom, _, _] in areas_with(page, &below, "") {
            assert!(bottom > 712.0, "{name}");
        }
    }
    // Both ends of the line show, beside the text.
    let below = "10 640 m 400 720 l S 1 g 50 600 200 192 re f";
    let areas = areas_with(page, below, "");
    assert!(!areas.is_empty());
    for [left, _, right, _] in areas {
        assert!(right < 55.0 || left > 245.0);
    }
}

#[test]
fn does_not_take_letters_for_a_line_that_the_page_does_not_show() {
    for shift in 0..40 {
        for color in ["1 G", "1 G 2 w"] {
            let (from, to) = (20 + 3 * shift, 150 + 3 * shift);
            let line = format!("{color} {from} 652 m {to} 712 l S");
            let areas = areas_with("/MediaBox[0 0 612 792]", &line, "");
            assert_eq!(areas, [[0.0; 4]; 0], "{line}");
        }
    }
    // Many letters of this size are as far apart as the dashes.
    for (shift, across) in (0..30).flat_map(|shift| [12.0, 60.0, 260.0].map(|x| (shift, x))) {
        let x = 15.0 + 3.3 * shift as f32;
        let pdf = small_pdf(&format!(
            "q 0 158 300 2 re W n [3 2] 0 d {x} 52 m {} 120 l S Q BT /F1 13 Tf 16 TL 20 110 Td
            (Take Zorvexa 5 mg BID with food and water) Tj T*
            (Take Aspirin 81 mg BID at 08:00 and 20:00) Tj T*
            (Take Lisinopril 10 mg BID by mouth) Tj T* (Stop Metoprolol 25 mg BID today) Tj ET",
            x + across
        ));
        assert!(read(&pdf)[0].unread.is_empty(), "{x} {across}");
    }
}

#[test]
fn does_not_take_lines_behind_the_text_for_a_mark() {
    let gradient: String = (0..50)
        .map(|band| {
            let color = 0.2 + 0.016 * band as f32;
            format!("{color} {color} 1 rg {} 645 4 100 re f ", 50 + 4 * band)
        })
        .collect();
    let clipped = "0 730 612 62 re W n";
    let table: String = [654, 668, 682, 696, 710]
        .map(|y| format!("50 {y} m 220 {y} l S "))
        .concat();
    let frame = |size: i32, width: i32, height: i32, text: &str| {
        format!(
            ".866 .5 -.5 .866 60 640 cm .88 G .88 g 1.5 w 0 0 {width} {height} re S
            BT /Bold {size} Tf 15 8 Td ({text}) Tj ET"
        )
    };
    let outline = |lines: &str| {
        format!(
            ".866 .5 -.5 .866 60 640 cm .88 G .88 g 1.5 w {lines}
            BT /Bold 34 Tf 15 8 Td (DRAFT) Tj ET"
        )
    };
    let stamp = |inside: &str| outline(&format!("0 0 180 42 re S {inside}"));
    for (name, below) in [
        (
            "an open shape with a color",
            ".9 .95 1 rg 0 G 40 652 m 20 730 l 200 730 l 170 712 l B".to_string(),
        ),
        (
            "an open banner",
            ".88 .94 1 rg .2 .4 .7 RG 40 650 m 40 730 l 220 730 l 220 710 190 710 180 712 c B"
                .to_string(),
        ),
        (
            "a clipped line at the edge of a color",
            format!("q .9 g 50 645 200 58 re f Q {clipped} 55 695 m 190 710 l S"),
        ),
        (
            "a covered line at the edge of a color",
            "55 695 m 190 710 l S 1 g 50 703 200 20 re f .9 g 50 645 200 58 re f".to_string(),
        ),
        (
            "a wide clipped line on a gradient",
            format!("{gradient} {clipped} 20 w 55 652 m 190 712 l S"),
        ),
        ("a framed stamp", frame(34, 180, 42, "DRAFT")),
        (
            "a frame with corners that reach too far",
            ".866 .5 -.5 .866 60 640 cm .88 G .88 g 1.5 w -.5 0 m 180.5 0 l S 180 0 m 180 42 l S
            180.5 42 m -.5 42 l S 0 42 m 0 0 l S BT /Bold 34 Tf 15 8 Td (DRAFT) Tj ET"
                .to_string(),
        ),
        (
            "a clipped line in a table",
            format!(".5 w .65 G 50 698 m 220 698 l S {clipped} 50 650 m 170 720 l S"),
        ),
        (
            "an open shape in a table",
            format!(".9 .95 1 rg 0 G 40 652 m 20 730 l 200 730 l 170 712 l B 2 w .65 G {table}"),
        ),
        (
            "a highlighter",
            "1 1 0 RG 10 w 1 J 60 702 m 90 703 120 701 164 702 c S".to_string(),
        ),
        (
            "a highlighter that is not level",
            "1 1 0 RG 10 w 1 J 60 700 m 90 706 120 698 164 704 c S".to_string(),
        ),
        (
            "a frame that closes itself",
            ".866 .5 -.5 .866 60 640 cm .88 G .88 g 0 0 m 180 0 l 180 42 l 0 42 l h S
            BT /Bold 34 Tf 15 8 Td (DRAFT) Tj ET"
                .to_string(),
        ),
        ("a small framed stamp", frame(22, 130, 30, "COPY")),
        ("a stamp with a double frame", stamp("2 2 176 38 re S")),
        (
            "a stamp with a double frame of curves that are straight",
            stamp("2 2 m 60 2 120 2 178 2 c 178 40 l 120 40 60 40 2 40 c h S"),
        ),
        (
            "a stamp with a wavy side",
            outline(
                "0 0 m 60 0 l 66 1 l 72 0 l 78 1 l 84 0 l 90 1 l 96 0 l 102 1 l 108 0 l 114 1 l
                120 0 l 180 0 l 180 42 l 0 42 l h S",
            ),
        ),
        (
            "a stamp with two parts side by side",
            outline("0 0 90 42 re S 90 0 90 42 re S"),
        ),
        (
            "a stamp with a crooked line between two parts",
            outline("0 0 180 42 re S 0 0 m 0 18 l 60 18 l 120 22 l 180 22 l 180 42 l S"),
        ),
        (
            "a stamp with two parts",
            stamp("0 21 m 180 21 l S 0 0 180 21 re S"),
        ),
    ] {
        assert_eq!(marked_between(&below, ""), [""; 0], "{name}");
    }
    // Each corner has 12 short lines.
    let short: String = (0..52)
        .map(|at| {
            let (corner, step) = (at / 13, at % 13);
            let (x, y) = [(166.0, 14.0), (166.0, 28.0), (14.0, 28.0), (14.0, 14.0)][corner];
            let angle = (90.0 * corner as f32 - 90.0 + 7.5 * step as f32).to_radians();
            let (x, y) = (x + 14.0 * angle.cos(), y + 14.0 * angle.sin());
            format!("{x:.2} {y:.2} {} ", if at == 0 { "m" } else { "l" })
        })
        .collect::<String>()
        + "h S";
    for (name, lines) in [
        ("round corners of short lines", short.as_str()),
        (
            "cut corners",
            "8 0 m 172 0 l 180 8 l 180 34 l 172 42 l 8 42 l 0 34 l 0 8 l h S",
        ),
        (
            "round corners",
            "14 0 m 166 0 l 174 0 180 6 180 14 c 180 28 l 180 36 174 42 166 42 c 14 42 l
            6 42 0 36 0 28 c 0 14 l 0 6 6 0 14 0 c h S",
        ),
        (
            "round corners of two curves",
            "7 0 m 173 0 l 174.9 0 176.6 .7 178 2 c 179.3 3.4 180 5.1 180 7 c 180 35 l
            180 36.9 179.3 38.6 178 40 c 176.6 41.3 174.9 42 173 42 c 7 42 l
            5.1 42 3.4 41.3 2 40 c .7 38.6 0 36.9 0 35 c 0 7 l
            0 5.1 .7 3.4 2 2 c 3.4 .7 5.1 0 7 0 c h S",
        ),
    ] {
        // The corners cross the words at some of these places.
        for at in 0..12 {
            let (x, y) = (62 + 7 * at, 660 + 14 * (at % 4));
            let below = format!("1 0 0 1 {} {} cm {}", x - 60, y - 640, outline(lines));
            assert_eq!(marked_between(&below, ""), [""; 0], "{name} {x} {y}");
        }
    }
}

#[test]
fn finds_marks_on_colors_and_dense_marks() {
    let all = ["Zorvexa", "Aspirin", "Lisinopril", "Metoprolol"];
    let rows = ".92 g 50 695 200 14 re f 50 667 200 14 re f";
    let zigzag = |step: f32| {
        let peak = |at: i32| {
            let x = 52.0 + step * at as f32;
            format!("{x} 685 l {} 694 l ", x + step / 2.0)
        };
        let peaks: String = (0..(120.0 / step) as i32).map(peak).collect();
        format!("2 w 52 685 m {peaks} S")
    };
    let slash = "55 652 m 190 712 l S";
    // A pen that a program stores as many short straight lines.
    let pen = |place: &dyn Fn(f32) -> (f32, f32)| {
        let points = (0..=160).map(|at| place(at as f32 / 160.0));
        let points = points.map(|(x, y)| format!("{x:.2} {y:.2}"));
        format!(
            "{} l S",
            points
                .collect::<Vec<_>>()
                .join(" l ")
                .replacen(" l", " m", 1)
        )
    };
    let turn = std::f32::consts::TAU;
    let loops = pen(&|at| {
        let angle = 6.0 * turn * at;
        (
            60.0 + 100.0 * at + 9.0 * angle.cos(),
            703.0 + 7.0 * angle.sin(),
        )
    });
    let eight = pen(&|at| {
        let angle = turn * at;
        (
            115.0 + 50.0 * angle.sin(),
            703.0 + 8.0 * (2.0 * angle).sin(),
        )
    });
    let turned = ".866 .5 -.5 .866 60 640 cm";
    let stamp =
        format!("{turned} .88 G .88 g 1.5 w 0 0 180 42 re S BT /Bold 34 Tf 15 8 Td (DRAFT) Tj ET");
    for (name, below, above, expected) in [
        ("loops of short lines", "", loops, &all[..1]),
        ("an eight of short lines", "", eight, &all[..1]),
        (
            "a slash from the corner of a stamp",
            &stamp,
            format!("q {turned} 0 0 m 120 30 l S Q"),
            &all,
        ),
        (
            "a short slash from the corner of a stamp",
            &stamp,
            format!("q {turned} 0 0 m 75 26 l S Q"),
            &all,
        ),
        (
            "a curve from the corner of a stamp",
            &stamp,
            format!("q {turned} 0 0 m 40 5 80 15 120 30 c S Q"),
            &all,
        ),
        (
            "a curve from corner to corner of a stamp",
            &stamp,
            format!("q {turned} 0 0 m 60 10 120 32 180 42 c S Q"),
            &all,
        ),
        (
            "a flatter curve from corner to corner of a stamp",
            &stamp,
            format!("q {turned} 0 0 m 10 5 170 37 180 42 c S Q"),
            &all,
        ),
        (
            "a loop from the corner of a stamp",
            &stamp,
            format!("q {turned} 0 0 m 160 10 160 40 4 6 c S Q"),
            &all,
        ),
        ("a slash on rows", rows, slash.to_string(), &all[..]),
        ("dashes on rows", rows, format!("[3] 0 d {slash}"), &all),
        ("dots on rows", rows, format!("[2 4] 0 d {slash}"), &all),
        ("long dashes", "", format!("[18] 18 d {slash}"), &all),
        ("a dense zigzag", "", zigzag(1.8), &all[1..2]),
        (
            "a zigzag with right angles",
            "",
            "60 700 m 67 707 l 74 700 l 81 707 l 88 700 l 95 707 l 102 700 l S".to_string(),
            &all[..1],
        ),
        (
            "a hook",
            "",
            "60 650 m 120 710 l 150 680 l S".to_string(),
            &all,
        ),
        (
            "a slash with a small hook",
            "",
            "60 650 m 120 710 l 113 717 l 107 711 l S".to_string(),
            &all,
        ),
        (
            "a thin box across the list",
            "",
            "q .7071 .7071 -.7071 .7071 60 650 cm 0 0 85 3 re S Q".to_string(),
            &all,
        ),
        (
            "a slash with a small slope",
            "",
            "8 w 60 698 m 120 711 l S".to_string(),
            &all[..1],
        ),
        (
            "a wide slash",
            "",
            "8 w 55 652 m 90 670 150 690 190 712 c S".to_string(),
            &all,
        ),
        ("a zigzag", "", zigzag(3.0), &all[1..2]),
        (
            "a line that the page stretches",
            "",
            "q 1 0 0 10 0 0 cm 55 65.2 m 190 71.2 l S Q".to_string(),
            &all,
        ),
    ] {
        assert_eq!(marked_between(below, &above), expected, "{name}");
    }
}

#[test]
fn does_not_take_a_side_that_is_not_drawn_for_a_mark() {
    let page = "/MediaBox[0 0 612 792]";
    let shape = "1 g 0 G 40 652 m 20 730 l 200 730 l 170 712 l";
    for [left, _, right, _] in areas_with(page, &format!("{shape} B"), "") {
        assert!(right - left < 100.0);
    }
}

#[test]
fn does_not_take_a_box_around_other_text_for_a_mark() {
    let page = "/MediaBox[0 0 612 792]";
    for (name, below, above) in [
        (
            "a round box over a watermark",
            "BT .85 g /Bold 80 Tf 60 640 Td (SAMPLE) Tj ET",
            "76 640 m 230 640 l 235 640 240 644 240 650 c 240 710 l 240 715 236 720 230 720 c
            60 720 l 55 720 50 716 50 710 c 50 650 l 50 645 54 640 60 640 c h S",
        ),
        (
            "a stamp in a box",
            "",
            "q .866 .5 -.5 .866 360 640 cm 1 0 0 RG 1 0 0 rg 1.5 w 0 0 115 22 re S
            BT /Bold 18 Tf 8 4 Td (APPROVED) Tj ET Q",
        ),
        (
            "a stamp in a box that is too small",
            "",
            "q .866 .5 -.5 .866 360 640 cm 1 0 0 RG 1 0 0 rg 1.5 w 0 0 104 22 re S
            BT /Bold 18 Tf 8 4 Td (APPROVED) Tj ET Q",
        ),
        (
            "a level table with crooked text",
            "",
            "50 500 m 415 500 l S 50 520 m 415 520 l S 50 540 m 415 540 l S 115 500 m 115 540 l S
            BT /F1 10 Tf .99978 .02094 -.02094 .99978 54 526 Tm (Aspirin) Tj
            .99978 .02094 -.02094 .99978 54 506 Tm (Hydrochlorothiazide) Tj ET",
        ),
    ] {
        assert_eq!(areas_with(page, below, above), [[0.0; 4]; 0], "{name}");
    }
}

#[test]
fn does_not_take_other_lines_for_a_mark() {
    for (name, drawn) in [
        ("a line beside the text", "200 652 m 300 712 l S"),
        ("a line under a word", "60 698 m 83 698.6 l S"),
        (
            "the side of a color",
            ".9 g 0 792 m 612 792 l 612 715 l 0 640 l h f",
        ),
        (
            "a thin pale band",
            ".9 g 55 652 m 190 712 l 192 712 l 57 652 l h f",
        ),
        (
            "a border with round corners",
            "55 698 m 55 706.84 62.16 714 71 714 c 200 714 l 200 648 l 55 648 l h S",
        ),
        (
            "a table",
            "55 712 m 190 712 l S 55 698 m 190 698 l S 100 712 m 100 652 l S",
        ),
    ] {
        // The side of a color is drawn below the text.
        let page = &read(&small_pdf(&format!("q {drawn} Q {MEDICINES}")))[0];
        for area in &page.unread {
            let height = area.top - area.bottom;
            assert!(height < 75.0, "{name}");
        }
        if !name.contains("color") {
            assert_eq!(marked_medicines(drawn), [""; 0], "{name}");
        }
    }
}

/// Reads text of size 10. The numbers in it move the next letters to the left, in thousandths of the
/// text size. `matrix` leans, turns, or narrows the text. A word with a doubt gets a question mark.
fn spaced(font: &str, matrix: &str, letter_space: f32, text: &str) -> String {
    let commands = format!("BT /{font} 10 Tf {letter_space} Tc {matrix} Tm [{text}] TJ ET");
    let pdf = String::from_utf8(small_pdf(&commands)).unwrap();
    let pdf = pdf.replace("/BaseFont/Calibri", "/BaseFont/Times-Italic");
    doubts(pdf.as_bytes()).join(" ")
}

const LEVEL: &str = "1 0 0 1 72 400";
/// The font of `spaced` with letters whose ink reaches over the next letter.
const ITALIC: &str = "Calibri";

#[test]
fn marks_words_that_stand_close_together() {
    let matrices = [
        LEVEL,
        "0 1 -1 0 300 100",                    // sideways
        "0.9986 0.0523 -0.0523 0.9986 72 400", // crooked
        "0.9063 0.4226 -0.4226 0.9063 72 400", // steep
        "1 0 0.3 1 72 400",                    // leaning
        "0.8 0 0 1 72 400",                    // narrow
    ];
    // PDFium finds some of the spaces.
    for font in ["F1", "Bold", "Times", "TimesBold"] {
        for matrix in matrices {
            let mut joined = 0;
            for text in [
                "Take 10 mg twice daily by mouth",
                "Take a dose of 5 mg at 08:00",
            ] {
                let drawn = format!("({})", text.replace(' ', ") -120 ("));
                let found = spaced(font, matrix, 0.0, &drawn);
                assert_eq!(found.replace([' ', '?'], ""), text.replace(' ', ""));
                for word in found.split(' ') {
                    let is_word = text.split(' ').any(|expected| expected == word);
                    assert!(is_word || word.ends_with('?'), "{font} {matrix} {found}");
                    joined += word.ends_with('?') as i32;
                }
            }
            assert!(joined > 0, "{font} {matrix}");
            let text = "Take 10 mg with milk";
            assert_eq!(spaced(font, matrix, 0.0, &format!("({text})")), text);
        }
    }
}

#[test]
fn marks_a_short_word_beside_another() {
    for (text, expected) in [
        ("[(Take one) -125 (a) ( day)] TJ", "Take onea? day"),
        ("[(with food a) -125 (cut now)] TJ", "with food acut? now"),
        // Every letter of one word has extra room.
        (
            "(Take ) Tj 1.25 Tc (WARFARIN) Tj 0 Tc ( with food) Tj",
            "Take WARFARIN with food",
        ),
        (
            "(Take ) Tj 1.25 Tc (1,000) Tj 0 Tc ( mg daily) Tj",
            "Take 1,000 mg daily",
        ),
        // One of two characters is hidden.
        (
            "(Take 5) Tj 3 Tr [(0) -120] TJ 0 Tr (mg daily) Tj",
            "Take 5 0 mg daily",
        ),
    ] {
        let found = doubts(&small_pdf(&format!("BT /F1 10 Tf 72 400 Td {text} ET")));
        assert_eq!(found.join(" "), expected);
    }
}

/// Each word of the first line, with a question mark if it may be apart from the text before it.
fn doubts(pdf: &[u8]) -> Vec<String> {
    let tokens = &read(pdf)[0].lines[0].tokens;
    let show = |token: &Token| {
        let mark = if token.may_be_apart { "?" } else { "" };
        format!("{}{mark}", token.text)
    };
    tokens.iter().map(show).collect()
}

#[test]
fn marks_close_numbers_that_look_like_one_number() {
    for (text, expected) in [
        ("5) -120 (5", "55?"),
        ("5) -120 (10", "510?"),
        ("1.5) -120 (2", "1.52?"),
        ("03/04/2026) -120 (1", "03/04/20261?"),
        ("1,000", "1,000"),
    ] {
        let commands = format!("BT /F1 10 Tf 72 400 Td [(Take ) ({text}) ( tablets daily)] TJ ET");
        assert_eq!(
            doubts(&small_pdf(&commands)),
            ["Take", expected, "tablets", "daily"]
        );
    }
}

#[test]
fn keeps_words_whole_if_every_letter_has_extra_room() {
    // Only the gaps between the words get a mark.
    let text = "(WARFARIN) -120 (AVOID) -120 (1,000) -120 (mg) -120 (for) -120 (10) -120 (days)";
    for font in ["F1", "Times", "Courier"] {
        let found = spaced(font, LEVEL, 1.2, text);
        let words = "WARFARIN AVOID 1,000 mg for 10 days";
        assert!(found == words || found.ends_with('?'), "{font} {found}");
    }
    // The ink of some letters reaches over the next one, so their room looks too small.
    let text = "(Take) -300 (7.5) -300 (mg) -300 (of) -300 (KEFF) -300 (for) -300 (77) -300 (days)";
    let found = spaced(ITALIC, LEVEL, 1.2, text);
    assert_eq!(found, "Take 7.5 mg of KEFF for 77 days");
    let found = spaced("Times", LEVEL, 1.2, "(Take) -300 (5) -300 (mg)");
    assert_eq!(found, "Take 5 mg");
    // The font moves some letters closer together.
    let found = spaced("F1", LEVEL, 1.2, "(W) 90 (A) 90 (V) 90 (ERLY)");
    assert_eq!(found, "WAVERLY");
}

/// A heading can have extra room after every letter, and share its line with an instruction.
#[test]
fn marks_close_words_beside_a_heading_with_extra_room() {
    let heading = "1.25 Tc (HOW TO TAKE WARFARIN:) Tj 0 Tc";
    let dose = "[( Take) -120 (10) -120 (mg twice)] TJ";
    for (text, expected) in [
        (
            format!("{heading} {dose}"),
            "HOW TO TAKE WARFARIN: Take10mg? twice",
        ),
        (
            format!("{dose} ( ) Tj {heading}"),
            "Take10mg? twice HOW TO TAKE WARFARIN:",
        ),
        (
            format!("{heading} ( Take 10 mg at 08:00) Tj"),
            "HOW TO TAKE WARFARIN: Take 10 mg at 08:00",
        ),
        (
            format!("{heading} [( Take 5) -120 (5 tablets)] TJ"),
            "HOW TO TAKE WARFARIN: Take 55? tablets",
        ),
        (
            format!("{heading} [( 5) -120 (5 tablets)] TJ"),
            "HOW TO TAKE WARFARIN: 55? tablets",
        ),
        (
            format!("{heading} [( Take tablets) -120 (2)] TJ"),
            "HOW TO TAKE WARFARIN: Take tablets2?",
        ),
        (
            "1.25 Tc (TAKE ON DAY 10) Tj 0 Tc ( with food) Tj".to_string(),
            "TAKE ON DAY 10 with food",
        ),
        (
            "1.2 Tc [(EC) (G W) 80 (A) 80 (VE FINDINGS)] TJ 0 Tc ( at 10 today) Tj".to_string(),
            "ECG WAVE FINDINGS at 10 today",
        ),
        // A short text says too little if the font moves its letters.
        (
            format!("{heading} ( ) Tj 1.25 Tc [(W) 105 (A) 105 (VE)] TJ 0 Tc ( with food) Tj"),
            "HOW TO TAKE WARFARIN: WAVE with food",
        ),
        // Outside such a line, letters that stand closer say nothing new.
        (
            "-1 Tc [(Reme) -100 (mber:)] TJ 0 Tc ( Take 10 mg with food) Tj".to_string(),
            "Remember: Take 10 mg with food",
        ),
        (
            "[(KEEP A) 60 (W) 60 (A) 90 (Y 10 feet from oxygen)] TJ".to_string(),
            "KEEP AWAY 10 feet from oxygen",
        ),
        // The leaning word must not hide the gap in the dose.
        (
            "/Calibri 10 Tf (Take ) Tj /F1 10 Tf [(5) -120 (10 mg daily)] TJ".to_string(),
            "Take 510? mg daily",
        ),
    ] {
        let pdf =
            String::from_utf8(small_pdf(&format!("BT /F1 10 Tf 72 400 Td {text} ET"))).unwrap();
        let pdf = pdf.replace("/BaseFont/Calibri", "/BaseFont/Times-Italic");
        assert_eq!(doubts(pdf.as_bytes()).join(" "), expected);
    }
}

/// The marks can be needless here, but the text must stay as it is.
#[test]
fn never_splits_text_with_uneven_room() {
    for (space, text, expected) in [
        // The font moves 7 and the comma closer together.
        (
            1.1,
            "(TAKE 7) 100 (, 7) 100 (,000 MCG, 12.5 MG ON 03/04/2026)",
            "TAKE 7, 7,000 MCG, 12.5 MG ON 03/04/2026",
        ),
        (
            1.1,
            "(THE 1) 140 (1 AND 1,000 MG, 12.5 MG ON 03/04/2026)",
            "THE 11 AND 1,000 MG, 12.5 MG ON 03/04/2026",
        ),
        (0.0, "(Take 10 m) -110 (cg daily)", "Take 10 mcg daily"),
        (
            0.0,
            "(Take 10 mg q) -110 (8h daily)",
            "Take 10 mg q8h daily",
        ),
        (0.0, "(Take 1,) -110 (000 mg daily)", "Take 1,000 mg daily"),
    ] {
        let found = spaced("F1", LEVEL, space, text).replace('?', "");
        assert_eq!(found, expected);
    }
}

#[test]
fn does_not_mark_words_if_the_pdf_rounds_the_places_of_letters() {
    let texts = [
        "Take 1,000 mg on 03/04/2026",
        "Take 5 mcg q8h",
        "Take 5 mg daily",
        "Take 1,000 mg of warfarin on 03/04/2026 q8h",
    ];
    for size in [7.0, 8.0, 10.5] {
        for step in [1.0, 0.75, 0.6, 0.5, 0.48] {
            // A printer can make the page smaller or larger.
            for scale in [1.0, 0.94, 0.6, 1.1, 1.5] {
                for text in texts {
                    // The label is larger, and its places are not rounded.
                    let mut commands = format!(
                        "{scale} 0 0 {scale} 0 0 cm BT /F1 10 Tf 40 400 Td [(T) 33 (ime:)] TJ /Courier {size} Tf "
                    );
                    for (index, character) in text.chars().enumerate() {
                        if character != ' ' {
                            // Letters in Courier are 0.6 of the text size wide.
                            let x = ((72.0 + 0.6 * size * index as f32) / step).round() * step;
                            commands += &format!("1 0 0 1 {x} 400 Tm ({character}) Tj ");
                        }
                    }
                    let found = doubts(&small_pdf(&(commands + "ET"))).join(" ");
                    assert_eq!(found, format!("Time: {text}"), "{size} {step} {scale}");
                }
            }
        }
    }
}

/// Draws each letter where Helvetica puts it, rounded to steps, on a page that is made smaller or
/// larger and saved with two decimals.
fn rounded(text: &str, size: f32, step: f32, scale: f32) -> String {
    let mut commands = format!("/F1 {} Tf ", size * scale);
    let mut x = 54.0_f32;
    for character in text.chars() {
        if character != ' ' {
            let at = (x / step).round() * step * scale;
            commands += &format!("1 0 0 1 {at:.2} 704 Tm ({character}) Tj ");
        }
        x += size
            * match character {
                'i' | 'l' => 0.222,
                ' ' | ',' | '.' | ':' | '/' | 'f' | 't' => 0.278,
                'r' => 0.333,
                'c' | 'k' | 's' | 'v' | 'x' | 'y' => 0.5,
                'T' => 0.611,
                'P' => 0.667,
                'w' | 'C' | 'D' => 0.722,
                'O' => 0.778,
                'm' => 0.833,
                _ => 0.556,
            };
    }
    commands
}

#[test]
fn does_not_mark_words_if_the_pdf_rounds_text_in_helvetica() {
    let texts = [
        "Do not stop taking apixaban unless your doctor tells you to.",
        "Do not take more than 3,000 mg of acetaminophen in 24 hours.",
        "Take 1/2 tablet twice daily: 03/04/2026",
    ];
    for (size, step) in [
        (7.0, 0.75),
        (8.0, 0.5),
        (8.5, 0.75),
        (9.0, 0.75),
        (11.5, 1.0),
        (12.0, 1.0),
    ] {
        for scale in [1.0, 0.94, 0.65, 1.1] {
            for text in texts {
                let commands = format!("BT {} ET", rounded(text, size, step, scale));
                let found = doubts(&small_pdf(&commands)).join(" ");
                assert_eq!(found, text, "{size} {step} {scale}");
            }
        }
    }
}

#[test]
fn marks_close_words_that_fit_the_letters_of_helvetica() {
    // All letters of Helvetica are about as wide as some steps of 0.0556, and this gap is two steps.
    let text = "(Take) -111 (10) -111 (mg twice daily)";
    assert_eq!(spaced("F1", LEVEL, 0.0, text), "Take10mg? twice daily");
}

#[test]
fn looks_at_the_rest_of_the_line_if_a_text_size_has_few_letters() {
    // Two letters always fit some steps.
    let commands = "BT 54 700 Td /F1 10 Tf [(T) 33 (ake )] TJ /Bold 12 Tf [(5) -120 (5)] TJ /F1 10 Tf ( tablets daily) Tj ET";
    assert_eq!(
        doubts(&small_pdf(commands)).join(" "),
        "Take 55? tablets daily"
    );

    let text = rounded(
        "Do not stop taking apixaban unless your doctor",
        8.0,
        1.0,
        1.0,
    );
    let commands =
        format!("BT {text} /Bold 9 Tf 1 0 0 1 300 704 Tm (1) Tj 1 0 0 1 306 704 Tm (0) Tj ET");
    let found = doubts(&small_pdf(&commands)).join(" ");
    assert_eq!(found, "Do not stop taking apixaban unless your doctor 10");
}

#[test]
fn does_not_mark_characters_that_the_pdf_names_in_another_way() {
    let mut x = 79.01;
    let mut commands = String::from("BT /F1 10 Tf 54 700 Td [(T) 33 (ake )] TJ ET ");
    for (character, width) in [
        ("1", 5.56),
        (",", 2.78),
        ("0", 5.56),
        ("0", 5.56),
        ("0", 5.56),
    ] {
        commands += &format!(
            "/Span <</ActualText ({character})>> BDC BT /F1 10 Tf {x} 700 Td ({character}) Tj ET EMC "
        );
        x += width;
    }
    commands += "BT /F1 10 Tf 104.03 700 Td ( mg daily.) Tj ET";
    assert_eq!(
        doubts(&small_pdf(&commands)).join(" "),
        "Take 1,000 mg daily."
    );

    // The font has one shape for two letters.
    let commands = "BT /F1 10 Tf 54 700 Td [(P) 33 (ro)] TJ /Span <</ActualText (fi)>> BDC (1) Tj EMC (le) Tj ET";
    assert_eq!(doubts(&small_pdf(commands)), ["Profile"]);

    let span = |text: &str| format!("/Span <</ActualText ({text})>> BDC ({text}) Tj EMC");
    let commands = format!(
        "BT /F1 10 Tf 54 700 Td [(T) 33 (ake )] TJ {} ( mg on ) Tj {} (. ) Tj {} ( ) Tj {} ( at 11:15.) Tj ET",
        span("1,000"),
        span("03/01/2026"),
        span("Visit"),
        span("clinic")
    );
    assert_eq!(
        doubts(&small_pdf(&commands)).join(" "),
        "Take 1,000 mg on 03/01/2026. Visit clinic at 11:15."
    );
}

#[test]
fn does_not_mark_or_split_text_that_leans_or_slopes_far() {
    let found = spaced(
        "F1",
        ".766 .643 -.643 .766 100 400",
        0.0,
        "(T) 33 (ake a gummy each day)",
    );
    assert_eq!(found, "Take a gummy each day");
    let found = spaced("F1", "1 .5 1 0 100 400", 0.0, "(1,000 mg)");
    assert_eq!(found, "1,000 mg");
}

#[test]
fn keeps_words_whole_if_the_font_moves_letters() {
    // Fonts move A and V closer together. Justified text has a little more room.
    let text = "(A) 80 (V) 80 (AS) -40 (T) 70 (o) -40 (n) -220 (1) 74 (1.1) -60 (0)";
    assert_eq!(spaced("F1", LEVEL, 0.0, text), "AVASTon 11.10");
}

#[test]
fn keeps_a_raised_digit_with_its_number_if_it_stands_a_little_apart() {
    // The number ends at 130.9.
    for (size, height, after) in [(6.0, 404.0, 136.5), (9.2, 402.5, 138.3)] {
        let pdf = small_pdf(&format!(
            "BT /F1 10 Tf 72 400 Td (WBC 7.4 x10) Tj ET BT /F1 {size} Tf 132 {height} Td (3) Tj ET
            BT /F1 10 Tf {after} 400 Td (/uL) Tj ET"
        ));
        assert_eq!(doubts(&pdf), ["WBC", "7.4", "x10³/uL"], "{size}");
    }
}

#[test]
fn marks_a_high_digit_of_the_same_size_beside_a_number() {
    // The number ends at 108.1.
    let pdf =
        small_pdf("BT /F1 10 Tf 72 400 Td (Take 10) Tj ET BT /F1 10 Tf 109.3 404 Td (3) Tj ET");
    assert_eq!(doubts(&pdf), ["Take", "103?"]);
}

#[test]
fn keeps_words_whole_if_the_pdf_gives_wrong_widths() {
    // Each character has its own place. But the PDF says that some are narrower than they are.
    for (text, real_widths, stated_widths) in [
        (
            "1,000 in",
            [556, 278, 556, 556, 556, 278, 222, 556],
            [445, 222, 445, 445, 445, 445, 222, 556],
        ),
        (
            "warfarin",
            [722, 556, 333, 278, 556, 333, 222, 556],
            [600, 556, 333, 278, 556, 333, 222, 556],
        ),
    ] {
        let mut x = 72.0;
        let mut commands = String::from("BT /Calibri 10 Tf ");
        let mut widths = [0; 95];
        for ((character, real), stated) in text.chars().zip(real_widths).zip(stated_widths) {
            if character != ' ' {
                commands += &format!("1 0 0 1 {x} 400 Tm ({character}) Tj ");
            }
            x += real as f32 / 100.0;
            widths[character as usize - 32] = stated;
        }
        let widths = format!("{widths:?}").replace(',', "");
        let font = format!("/BaseFont/Calibri/FirstChar 32/LastChar 126/Widths{widths}");
        let pdf = String::from_utf8(small_pdf(&(commands + "ET"))).unwrap();
        let pdf = pdf.replace("/BaseFont/Calibri", &font);
        assert_eq!(text_of(&read(pdf.as_bytes())), [text]);
    }
}
