//! Turns the pages of a document into what the interface shows: the exact text, with the values
//! found in it, their explanations, and their place on the page image.
//!
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::ops::Range;

use extraction::{Bounds, Line, Page, Token, UNKNOWN_CHARACTER};
use locking::{FoundValue, TextLine, ValueKind, find_values};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    /// Text that the page shows. `UNKNOWN_CHARACTER` stands where hidden text was, because hidden
    /// text can split a value: without a mark, "10 mg" could become "1 0 mg".
    /// The parts of a line, joined, are exactly the line.
    pub lines: Vec<Vec<Part>>,
    /// The PDF contains text that the page does not show, and `lines` leaves it out.
    pub has_hidden_text: bool,
}

#[derive(Serialize)]
pub struct Part {
    pub text: String,
    /// Missing for plain text.
    pub value: Option<Value>,
}

#[derive(Serialize)]
pub struct Value {
    kind: &'static str,
    /// Missing when the app cannot explain the value. The interface must say so.
    pub explanation: Option<Explanation>,
    /// Where the value is on the page image. Empty when the app is not certain.
    pub boxes: Vec<ImageBox>,
}

/// The text for each language. It is empty when the value needs no explanation.
#[derive(Serialize)]
pub struct Explanation {
    pub en: String,
    pub es: String,
}

/// Fractions of the page image, from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ImageBox {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

pub fn page_views(pdf: &[u8], mut pages: Vec<Page>) -> Vec<PageView> {
    let knows_places = image_matches_bounds(pdf);
    let has_hidden_text: Vec<bool> = pages.iter_mut().map(remove_hidden_text).collect();

    // All lines go together, because a value can go on at the top of the next page.
    let lines = pages.iter().flat_map(|page| &page.lines);
    let texts: Vec<TextLine> = lines.map(text_line).collect();
    let mut found = texts.iter().zip(find_values(&texts));

    let mut views = Vec::new();
    for (page, has_hidden_text) in pages.iter().zip(has_hidden_text) {
        let mut lines = Vec::new();
        for (line, (text, values)) in page.lines.iter().zip(&mut found) {
            let place = |range: &Range<usize>| match knows_places {
                true => boxes(page, line, range),
                false => Vec::new(),
            };
            lines.push(parts(&text.text, values, place));
        }
        views.push(PageView {
            lines,
            has_hidden_text,
        });
    }
    views
}

/// PDFium joins columns that share a row into one line, so "once" in one column can come before
/// "weekly" in the next one. The tokens show where the columns are.
fn text_line(line: &Line) -> TextLine {
    let mut columns = Vec::new();
    let mut start = 0;
    for (index, token) in line.tokens.iter().enumerate() {
        if index > 0 && !is_next_word(&line.tokens[index - 1].bounds, &token.bounds) {
            columns.push(start);
        }
        // `Line::text` puts one space between tokens.
        start += token.text.len() + 1;
    }
    TextLine {
        text: line.text(),
        columns,
    }
}

/// Removes lines that the page does not show, and marks hidden text in the others.
/// Returns whether there was any.
fn remove_hidden_text(page: &mut Page) -> bool {
    let mut tokens = page.lines.iter().flat_map(|line| &line.tokens);
    let has_hidden_text = tokens.any(|token| token.hidden);
    page.lines
        .retain(|line| line.tokens.iter().any(|token| !token.hidden));
    for token in page.lines.iter_mut().flat_map(|line| &mut line.tokens) {
        if token.hidden {
            token.text = UNKNOWN_CHARACTER.to_string();
        }
    }
    has_hidden_text
}

fn parts(
    text: &str,
    values: Vec<FoundValue>,
    place: impl Fn(&Range<usize>) -> Vec<ImageBox>,
) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut end = 0;
    let plain = |range: Range<usize>| Part {
        text: text[range].to_string(),
        value: None,
    };
    for value in values {
        if value.range.start > end {
            parts.push(plain(end..value.range.start));
        }
        end = value.range.end;
        parts.push(Part {
            text: text[value.range.clone()].to_string(),
            value: Some(Value {
                kind: match value.kind {
                    ValueKind::Amount => "amount",
                    ValueKind::Date => "date",
                    ValueKind::Term => "term",
                    ValueKind::Medicine => "medicine",
                },
                boxes: place(&value.range),
                explanation: match value.explanation {
                    locking::Explanation::Unclear => None,
                    locking::Explanation::Known { english, spanish } => Some(Explanation {
                        en: english,
                        es: spanish,
                    }),
                },
            }),
        });
    }
    if end < text.len() {
        parts.push(plain(end..text.len()));
    }
    parts
}

/// One box for each run of tokens that touch `range` of the line. If one of them has no certain
/// place, there are no boxes, because a box around half of a value would be wrong.
fn boxes(page: &Page, line: &Line, range: &Range<usize>) -> Vec<ImageBox> {
    let mut runs: Vec<Bounds> = Vec::new();
    let mut start = 0;
    for token in &line.tokens {
        let end = start + token.text.len();
        if start < range.end && range.start < end {
            if token.hidden || !is_on_page(page, token) {
                return Vec::new();
            }
            let bounds = token.bounds;
            match runs.last_mut().filter(|run| is_next_word(run, &bounds)) {
                Some(run) => {
                    run.right = run.right.max(bounds.right);
                    run.bottom = run.bottom.min(bounds.bottom);
                    run.top = run.top.max(bounds.top);
                }
                None => runs.push(bounds),
            }
        }
        start = end + 1;
    }
    let image_box = |run: &Bounds| ImageBox {
        left: run.left / page.width,
        top: 1.0 - run.top / page.height,
        width: (run.right - run.left) / page.width,
        height: (run.top - run.bottom) / page.height,
    };
    runs.iter().map(image_box).collect()
}

fn is_on_page(page: &Page, token: &Token) -> bool {
    let Bounds {
        left,
        bottom,
        right,
        top,
    } = token.bounds;
    0.0 <= left
        && left < right
        && right <= page.width
        && 0.0 <= bottom
        && bottom < top
        && top <= page.height
}

/// How wide a space inside a sentence can be, compared with the height of the text. A normal space
/// is about 0.25, and a space in justified text can be about 0.6. A narrower column gap is not a
/// danger to a reader who sees the page, but a wider space only takes an explanation away.
const WIDEST_SPACE: f32 = 0.75;

/// Whether a token goes on with the text before it, on the same row and without a column between.
fn is_next_word(before: &Bounds, next: &Bounds) -> bool {
    // All words of a form field have the box of the whole field.
    let sides = |b: &Bounds| [b.left, b.bottom, b.right, b.top];
    if sides(before) == sides(next) {
        return true;
    }
    let height = (before.top - before.bottom).min(next.top - next.bottom);
    let shared = before.top.min(next.top) - before.bottom.max(next.bottom);
    let gap = next.left - before.right;
    shared > height / 2.0 && gap > -height / 2.0 && gap < height * WIDEST_SPACE
}

/// Whether every page is drawn exactly as its text bounds say.
///
/// `Bounds` ignores page rotation and starts at the zero point of the PDF, but the image is rotated
/// and starts at the corner of the visible area. `Page` does not say how the two differ, so this
/// looks for the settings that make them differ in the file itself. It refuses a file if the
/// settings can be out of sight in a compressed object. A wrong box is worse than none.
fn image_matches_bounds(pdf: &[u8]) -> bool {
    let pdf = decode_names(pdf);
    let names = (0..pdf.len()).filter(|index| pdf[*index] == b'/');
    names.map(|index| &pdf[index + 1..]).all(|rest| {
        if let Some(value) = rest.strip_prefix(b"Rotate") {
            numbers(value) == [0.0]
        } else if let Some(value) = rest
            .strip_prefix(b"MediaBox")
            .or(rest.strip_prefix(b"CropBox"))
        {
            matches!(numbers(value)[..], [0.0, 0.0, right, top] if right > 0.0 && top > 0.0)
        } else {
            // A compressed object, or a page with its own size for a point.
            !rest.starts_with(b"ObjStm") && !rest.starts_with(b"UserUnit")
        }
    })
}

/// The numbers after a name: one, or all in an array. Anything unexpected gives no numbers.
fn numbers(value: &[u8]) -> Vec<f32> {
    let start = &value[..value.len().min(200)];
    let text = String::from_utf8_lossy(start.trim_ascii_start());
    let numbers = match text.strip_prefix('[') {
        Some(array) => array.split_once(']').map_or("", |(inside, _)| inside),
        None => {
            let end = text.find(|c: char| !matches!(c, '0'..='9' | '.' | '+' | '-'));
            &text[..end.unwrap_or(0)]
        }
    };
    let numbers = numbers.split_ascii_whitespace().map(str::parse);
    numbers.collect::<Result<_, _>>().unwrap_or_default()
}

/// A PDF can write "/Rotate" as "/Rot#61te".
fn decode_names(pdf: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(pdf.len());
    let mut rest = pdf;
    while let [first, after @ ..] = rest {
        let code = after.get(..2).filter(|_| *first == b'#');
        let code = code.and_then(|digits| std::str::from_utf8(digits).ok());
        match code.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            Some(letter) => {
                decoded.push(letter);
                rest = &after[2..];
            }
            None => {
                decoded.push(*first);
                rest = after;
            }
        }
    }
    decoded
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN_PDF: &[u8] = b"/MediaBox [0 0 612 792] /Rotate 0 >>";

    /// Tokens are 46 points wide and 10 points high, 50 points apart, from the left edge.
    fn token(index: usize, text: &str) -> Token {
        let left = index as f32 * 50.0;
        Token {
            text: text.to_string(),
            bounds: Bounds {
                left,
                bottom: 700.0,
                right: left + 46.0,
                top: 710.0,
            },
            hidden: false,
        }
    }

    fn line(text: &str) -> Line {
        let words = text.split(' ').enumerate();
        Line {
            tokens: words.map(|(index, word)| token(index, word)).collect(),
        }
    }

    fn page(lines: Vec<Line>) -> Page {
        Page {
            width: 612.0,
            height: 792.0,
            lines,
        }
    }

    fn view(lines: &[&str]) -> PageView {
        let lines = lines.iter().map(|text| line(text)).collect();
        page_views(PLAIN_PDF, vec![page(lines)]).remove(0)
    }

    /// Each value of a line with its Spanish explanation, or "unclear".
    fn values(line: &[Part]) -> Vec<(&str, &str)> {
        let values = line.iter().filter_map(|part| {
            let explanation = part.value.as_ref()?.explanation.as_ref();
            Some((
                part.text.as_str(),
                explanation.map_or("unclear", |text| text.es.as_str()),
            ))
        });
        values.collect()
    }

    fn text(line: &[Part]) -> String {
        line.iter().map(|part| part.text.as_str()).collect()
    }

    #[test]
    fn marks_where_hidden_text_was_instead_of_joining_the_rest() {
        let mut split = line("5 0 mg");
        split.tokens[1].hidden = true;
        let mut secret = line("secret");
        secret.tokens[0].hidden = true;
        let view = page_views(PLAIN_PDF, vec![page(vec![split, secret])]).remove(0);
        assert_eq!(view.lines.len(), 1);
        assert_eq!(text(&view.lines[0]), format!("5 {UNKNOWN_CHARACTER} mg"));
        assert_eq!(values(&view.lines[0]), [("5", "unclear")]);
        assert!(view.has_hidden_text);
    }

    #[test]
    fn finds_the_values_in_the_text_of_a_filled_form() {
        let view = view(&[
            "How often:",
            "BID",
            "\u{2611}",
            "Take 1 1/2 tablets PO TID",
            "\u{2610}",
            "Take 5\u{FFFD} mg BID",
            "\u{FFFD}",
            "WBC 11.8 10³/uL",
            "Sodium",
            "139",
            "mmol/L",
        ]);
        assert_eq!(values(&view.lines[1]), [("BID", "dos veces al día")]);
        let spanish = "por la boca, tres veces al día";
        assert_eq!(values(&view.lines[3]), [("1 1/2", ""), ("PO TID", spanish)]);
        let unclear = [("5", "unclear"), ("BID", "unclear")];
        assert_eq!(values(&view.lines[5]), unclear);
        assert_eq!(values(&view.lines[7]), [("11.8 10³/uL", "")]);
        assert_eq!(values(&view.lines[9]), [("139", "")]);
        for line in [0, 2, 4, 6, 8, 10] {
            assert!(values(&view.lines[line]).is_empty(), "{line}");
        }
    }

    #[test]
    fn follows_a_value_and_the_date_order_across_pages() {
        let first = page(vec![line("Seen 03/04/2026"), line("Take 1 tablet every")]);
        let second = page(vec![line("6 hours"), line("Return 03/16/2026")]);
        let views = page_views(PLAIN_PDF, vec![first, second]);
        assert_eq!(values(&views[0].lines[0]), [("03/04/2026", "mes/día/año")]);
        assert_eq!(
            values(&views[0].lines[1]).last(),
            Some(&("every", "unclear"))
        );
        assert_eq!(values(&views[1].lines[0]), [("6 hours", "unclear")]);
    }

    fn boxes_of_last_value(page: Page) -> Vec<ImageBox> {
        let views = page_views(PLAIN_PDF, vec![page]);
        let parts = views[0].lines[0].iter();
        let value = parts.filter_map(|part| part.value.as_ref()).next_back();
        value.unwrap().boxes.clone()
    }

    #[test]
    fn puts_one_box_around_each_run_of_tokens() {
        let near = |a: f32, b: f32| (a - b).abs() < 0.0001;
        let found = boxes_of_last_value(page(vec![line("Take it every 6 hours")]));
        assert_eq!(found.len(), 1);
        assert!(near(found[0].left, 100.0 / 612.0));
        assert!(near(found[0].width, 146.0 / 612.0));
        assert!(near(found[0].top, (792.0 - 710.0) / 792.0));
        assert!(near(found[0].height, 10.0 / 792.0));

        // The unit is in another column of a lab table.
        let row = columns("RBC 4.21", 100.0, "10^6/uL");
        assert_eq!(boxes_of_last_value(page(vec![row])).len(), 2);
    }

    #[test]
    fn has_no_box_when_a_part_of_the_value_has_no_certain_place() {
        let boxes = |change: fn(&mut Bounds)| {
            let mut line = line("Take it every 6 hours");
            change(&mut line.tokens[4].bounds);
            boxes_of_last_value(page(vec![line]))
        };
        assert_eq!(boxes(|_| ()).len(), 1);
        assert!(boxes(|bounds| bounds.right = 700.0).is_empty());
        assert!(boxes(|bounds| bounds.top = 800.0).is_empty());
        assert!(boxes(|bounds| bounds.left = -1.0).is_empty());
        assert!(boxes(|bounds| bounds.right = bounds.left).is_empty());
        assert!(boxes(|bounds| bounds.top = f32::NAN).is_empty());
    }

    /// Two texts on one row, with a gap between them in points.
    fn columns(first: &str, gap: f32, second: &str) -> Line {
        let mut row = line(first);
        let end = row.tokens.last().unwrap().bounds.right;
        for mut token in line(second).tokens {
            token.bounds.left += end + gap;
            token.bounds.right += end + gap;
            row.tokens.push(token);
        }
        row
    }

    #[test]
    fn never_explains_a_value_across_two_columns() {
        for gap in [10.0, 14.0, 28.0, 60.0, 200.0] {
            for (first, second, expected) in [
                (
                    "once",
                    "Weekly weight",
                    [("once", "unclear"), ("Weekly", "unclear")],
                ),
                (
                    "every",
                    "7 days",
                    [("every", "unclear"), ("7 days", "unclear")],
                ),
                (
                    "twice",
                    "daily",
                    [("twice", "unclear"), ("daily", "unclear")],
                ),
                ("x 7", "days", [("x 7", "unclear"), ("days", "unclear")]),
                // The clear value of each column stays.
                (
                    "BID",
                    "TID",
                    [("BID", "dos veces al día"), ("TID", "tres veces al día")],
                ),
                (
                    "daily",
                    "03/16/2026",
                    [("daily", "todos los días"), ("03/16/2026", "mes/día/año")],
                ),
                ("PO", "10 mg", [("PO", "por la boca"), ("10 mg", "")]),
            ] {
                let row = columns(first, gap, second);
                let view = page_views(PLAIN_PDF, vec![page(vec![row])]).remove(0);
                assert_eq!(text(&view.lines[0]), format!("{first} {second}"));
                assert_eq!(values(&view.lines[0]), expected, "{first} {gap} {second}");
            }
        }
        // The first column goes on in the next row, below the second one.
        let rows = vec![
            columns("Take it once", 60.0, "Weekly weight check"),
            columns("daily with food", 14.0, "Bring your log"),
        ];
        let view = page_views(PLAIN_PDF, vec![page(rows)]).remove(0);
        assert_eq!(values(&view.lines[1]), [("daily", "unclear")]);
    }

    #[test]
    fn keeps_a_lab_result_with_its_unit_across_columns() {
        for (first, second, expected) in [
            ("RBC 4.21", "10^6/uL", "4.21 10^6/uL"),
            ("Sodium 139", "mmol/L", "139 mmol/L"),
            ("eGFR >60", "mL/min/1.73 m2", ">60 mL/min/1.73 m2"),
            ("Hemoglobin 11.6", "L", "11.6"),
        ] {
            let row = columns(first, 60.0, second);
            let view = page_views(PLAIN_PDF, vec![page(vec![row])]).remove(0);
            assert_eq!(values(&view.lines[0]), [(expected, "")]);
        }
    }

    #[test]
    fn only_trusts_places_in_a_file_without_rotation_or_crop() {
        for pdf in [
            "/MediaBox[0 0 612 792]/Rotate 0/Parent",
            "/MediaBox [ 0.0 0 612.5 792 ] /CropBox [0 0 600 700] >>",
            "",
        ] {
            assert!(image_matches_bounds(pdf.as_bytes()), "{pdf}");
        }
        for pdf in [
            "/MediaBox [0 0 612 792] /Rotate 90 >>",
            "/Rot#61te 180 >>",
            "/Rotate 5 0 R >>",
            "/Rotate -90 >>",
            "/MediaBox [10 0 612 792]",
            "/MediaBox [0 0 -612 792]",
            "/MediaBox [0 792 612 0]",
            "/MediaBox 7 0 R",
            "/MediaBox [0 0 612 792] /CropBox [50 50 500 700]",
            "/CropBox % a comment\n [0 0 612 792]",
            "<< /Type /ObjStm /N 5 >>",
            "/UserUnit 2",
        ] {
            assert!(!image_matches_bounds(pdf.as_bytes()), "{pdf}");
        }
    }
}
