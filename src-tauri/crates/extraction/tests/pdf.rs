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
            Some((mark @ ("☑" | "☐"), text)) => vec![text.to_string(), mark.to_string()],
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
    assert!(start.elapsed().as_secs() < 30);
    assert_eq!(pages.len(), 20);
    assert!(!pages[0].lines[0].tokens[1].may_be_apart);
    assert!(pages[19].lines[9].tokens[1].may_be_apart);
}

#[test]
fn marks_a_word_with_letters_in_two_boxes() {
    let pages = read(&small_pdf(
        "20 270 180 65 re S 220 270 180 65 re S
        BT /F1 10 Tf 30 300 Td 210 Tc (AB) Tj ET",
    ));
    let tokens = &pages[0].lines[0].tokens;
    assert_eq!(tokens[0].text, "AB");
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
    assert!(start.elapsed().as_secs() < 20);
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

    // The same with the boxes before the text.
    let text = "BT /F1 10 Tf 54 720 Td (No) Tj 20 0 Td (Yes) Tj ET
        BT /F1 10 Tf 92 700 Td (Stop aspirin) Tj ET";
    let boxes = [check_box(54, "Yes"), check_box(74, "Off")];
    let pages = read(&pdf_with_annotations(text, &[&boxes[0], &boxes[1]]));
    assert_eq!(text_of(&pages), ["No Yes", "Stop aspirin", "☑", "☐"]);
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
