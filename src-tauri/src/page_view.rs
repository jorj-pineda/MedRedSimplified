//! Turns the pages of a document into what the interface shows: the exact text, with the values
//! found in it, their explanations, and their place on the page image.
//!
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::ops::Range;

use extraction::{Bounds, Line, Page, Token, UNKNOWN_CHARACTER};
use locking::{FoundValue, TextLine, ValueKind, find_values};
use serde::Serialize;

use crate::segments::{self, Segment};
use crate::{time_tables, wrapped_cells};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    /// Text that the page shows. `UNKNOWN_CHARACTER` stands where hidden text was, because hidden
    /// text can split a value: without a mark, "10 mg" could become "1 0 mg".
    /// The parts of a line, joined, are exactly the line.
    pub lines: Vec<Vec<Part>>,
    /// Which of these lines the app translates together.
    pub segments: Vec<Segment>,
    /// The PDF contains text that the page does not show, and `lines` leaves it out.
    pub has_hidden_text: bool,
    /// Areas that a person must read on the page itself, such as pictures. See `Page::unread`.
    pub unread: Vec<ImageBox>,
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

pub fn page_views(mut pages: Vec<Page>) -> Vec<PageView> {
    let has_hidden_text: Vec<bool> = pages.iter_mut().map(remove_hidden_text).collect();
    let segments = segments::split(&pages);
    // After `split`, because an unread area also keeps the lines near it in the original.
    pages.iter_mut().for_each(add_outlines);

    // All lines go together, because a value can go on at the top of the next page.
    let lines = pages.iter().flat_map(|page| &page.lines);
    let texts: Vec<TextLine> = lines.map(text_line).collect();
    let mut found = texts.iter().zip(find_values(&texts));

    let mut views = Vec::new();
    let pages = pages.iter().zip(segments).zip(has_hidden_text);
    for ((page, segments), has_hidden_text) in pages {
        let mut lines = Vec::new();
        for (line, (text, values)) in page.lines.iter().zip(&mut found) {
            let place = |range: &Range<usize>| boxes(page, line, range);
            lines.push(parts(&text.text, values, place));
        }
        views.push(PageView {
            lines,
            segments,
            has_hidden_text,
            unread: unread_boxes(page),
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
        if index > 0 && !is_next_word(line, &line.tokens[index - 1].bounds, &token.bounds) {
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
            match runs
                .last_mut()
                .filter(|run| is_next_word(line, run, &bounds))
            {
                Some(run) => {
                    run.left = run.left.min(bounds.left);
                    run.right = run.right.max(bounds.right);
                    run.bottom = run.bottom.min(bounds.bottom);
                    run.top = run.top.max(bounds.top);
                }
                None => runs.push(bounds),
            }
        }
        start = end + 1;
    }
    runs.iter().map(|run| image_box(page, run)).collect()
}

fn image_box(page: &Page, area: &Bounds) -> ImageBox {
    ImageBox {
        left: area.left / page.width,
        top: 1.0 - area.top / page.height,
        width: (area.right - area.left) / page.width,
        height: (area.top - area.bottom) / page.height,
    }
}

/// Adds places with readable text that a person must still check on the page, because the order of
/// the lines or the columns is lost.
pub fn add_outlines(page: &mut Page) {
    time_tables::mark(page);
    let wrapped = wrapped_cells::find(page);
    page.unread.extend(wrapped);
    page.unread.append(&mut page.changed_rows);
}

/// The parts of the unread areas that are on the page image.
fn unread_boxes(page: &Page) -> Vec<ImageBox> {
    let on_page = page.unread.iter().map(|area| Bounds {
        left: area.left.max(0.0),
        bottom: area.bottom.max(0.0),
        right: area.right.min(page.width),
        top: area.top.min(page.height),
    });
    on_page
        .filter(|area| area.left < area.right && area.bottom < area.top)
        .map(|area| image_box(page, &area))
        .collect()
}

pub fn is_on_page(page: &Page, token: &Token) -> bool {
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
pub fn is_next_word(line: &Line, before: &Bounds, next: &Bounds) -> bool {
    // All words of a form field have the box of the whole field.
    let sides = |b: &Bounds| [b.left, b.bottom, b.right, b.top];
    if sides(before) == sides(next) {
        return true;
    }
    let before = before.turned_upright(line.quarter_turns);
    let next = next.turned_upright(line.quarter_turns);
    let height = (before.top - before.bottom).min(next.top - next.bottom);
    let shared = before.top.min(next.top) - before.bottom.max(next.bottom);
    let gap = next.left - before.right;
    shared > height / 2.0 && gap > -height / 2.0 && gap < height * WIDEST_SPACE
}

#[cfg(test)]
mod tests {
    use super::*;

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
            is_bold: false,
            may_be_apart: false,
        }
    }

    fn line(text: &str) -> Line {
        let words = text.split(' ').enumerate();
        Line {
            tokens: words.map(|(index, word)| token(index, word)).collect(),
            quarter_turns: 0,
        }
    }

    fn page(lines: Vec<Line>) -> Page {
        Page {
            width: 612.0,
            height: 792.0,
            lines,
            unread: Vec::new(),
            changed_rows: Vec::new(),
        }
    }

    fn view(lines: &[&str]) -> PageView {
        let lines = lines.iter().map(|text| line(text)).collect();
        page_views(vec![page(lines)]).remove(0)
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
    fn shows_the_unread_areas_that_are_on_the_page() {
        let mut page = page(vec![line("Take 5 mg")]);
        let area = |left, bottom, right, top| Bounds {
            left,
            bottom,
            right,
            top,
        };
        page.unread = vec![
            area(153.0, 198.0, 306.0, 396.0),
            area(-50.0, 594.0, 306.0, 900.0),
            area(459.0, -40.0, 700.0, 198.0),
            area(700.0, 100.0, 800.0, 200.0),
        ];
        page.changed_rows = vec![area(0.0, 0.0, 306.0, 198.0)];
        let image_box = |left, top, width, height| ImageBox {
            left,
            top,
            width,
            height,
        };
        assert_eq!(
            page_views(vec![page]).remove(0).unread,
            [
                image_box(0.25, 0.5, 0.25, 0.25),
                image_box(0.0, 0.0, 0.5, 0.25),
                image_box(0.75, 0.75, 0.25, 0.25),
                image_box(0.0, 0.75, 0.5, 0.25),
            ]
        );
    }

    #[test]
    fn translates_a_line_that_only_has_an_outline() {
        let mut page = page(vec![line("Rest in bed today.")]);
        let on_line = page.lines[0].tokens[0].bounds;
        page.changed_rows = vec![on_line];
        let view = page_views(vec![page]).remove(0);
        assert_eq!(view.unread.len(), 1);
        assert!(view.segments[0].can_translate);
    }

    #[test]
    fn marks_where_hidden_text_was_instead_of_joining_the_rest() {
        let mut split = line("5 0 mg");
        split.tokens[1].hidden = true;
        let mut secret = line("secret");
        secret.tokens[0].hidden = true;
        let view = page_views(vec![page(vec![split, secret])]).remove(0);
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
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[0]), [("03/04/2026", "mes/día/año")]);
        assert_eq!(
            values(&views[0].lines[1]).last(),
            Some(&("every", "unclear"))
        );
        assert_eq!(values(&views[1].lines[0]), [("6 hours", "unclear")]);
    }

    fn boxes_of_last_value(page: Page) -> Vec<ImageBox> {
        let views = page_views(vec![page]);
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
                let view = page_views(vec![page(vec![row])]).remove(0);
                assert_eq!(text(&view.lines[0]), format!("{first} {second}"));
                assert_eq!(values(&view.lines[0]), expected, "{first} {gap} {second}");
            }
        }
        // The first column goes on in the next row, below the second one.
        let rows = vec![
            columns("Take it once", 60.0, "Weekly weight check"),
            columns("daily with food", 14.0, "Bring your log"),
        ];
        let view = page_views(vec![page(rows)]).remove(0);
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
            let view = page_views(vec![page(vec![row])]).remove(0);
            assert_eq!(values(&view.lines[0]), [(expected, "")]);
        }
    }
}
