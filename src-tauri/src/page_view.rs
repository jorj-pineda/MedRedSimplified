//! Turns the pages of a document into what the interface shows: the exact text, with the values
//! found in it, their explanations, and their place on the page image.
//!
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::ops::Range;

use extraction::{Bounds, Line, Page, Token, UNKNOWN_CHARACTER};
use locking::{FoundValue, TextLine, ValueKind, find_values};
use serde::Serialize;

use crate::segments::{self, Segment};
use crate::{
    column_tables, page_numbers, side_by_side, time_tables, warning_headings, wrapped_cells,
};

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
    /// How many of the last areas in `unread` are around text that the app did read. There, the order,
    /// the columns or a heading may be lost, as in a list without its "Do not take".
    pub unordered: usize,
    /// The app could not read or check any of this page. Then `unread_lines` is empty.
    pub is_unread: bool,
    /// The lines with words that an unread area covers, counted from zero. The interface must send
    /// the reader to the page for them. Tables that only lose their order are not among them.
    pub unread_lines: Vec<usize>,
    /// The lines with words that may not belong together, counted from zero. See
    /// `Token::may_be_apart`.
    pub mixed_lines: Vec<usize>,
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
    /// Never leaves this process in a build without Spanish.
    #[cfg_attr(not(feature = "spanish"), serde(skip))]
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
    let missed: Vec<usize> = pages.iter().map(|page| page.unread.len()).collect();
    // The outlines that come next are around readable text.
    let touched: Vec<Vec<bool>> = pages.iter().map(touched_lines).collect();
    let is_unread: Vec<bool> = pages.iter().map(is_unread).collect();
    // After `split`, because an unread area also keeps the lines near it in the original.
    add_outlines(&mut pages);

    // All lines go together, because a value can go on at the top of the next page.
    let lines = pages.iter().flat_map(|page| &page.lines);
    let texts: Vec<TextLine> = lines.map(text_line).collect();
    let mut found = texts
        .iter()
        .zip(find_values(&without_page_numbers(&pages, &is_unread)));

    let mut views = Vec::new();
    let pages = pages.iter().zip(segments).zip(has_hidden_text);
    let marks = touched.into_iter().zip(is_unread);
    for ((((page, segments), has_hidden_text), (touched, is_unread)), missed) in
        pages.zip(marks).zip(missed)
    {
        let mut lines = Vec::new();
        let mut unread_lines = Vec::new();
        let mut mixed_lines = Vec::new();
        for (number, (line, (text, values))) in page.lines.iter().zip(&mut found).enumerate() {
            let place = |range: &Range<usize>| boxes(page, line, range);
            let mut parts = parts(&text.text, values, place);
            if touched[number] {
                remove_explanations(&mut parts);
                if !is_unread {
                    unread_lines.push(number);
                }
            }
            // The first word can have the mark too, if the lines are inside it.
            if line.tokens.iter().any(|token| token.may_be_apart) {
                mixed_lines.push(number);
            }
            lines.push(parts);
        }
        views.push(PageView {
            lines,
            segments,
            has_hidden_text,
            unread: unread_boxes(page, &page.unread),
            unordered: unread_boxes(page, &page.unread[missed..]).len(),
            is_unread,
            unread_lines,
            mixed_lines,
        });
    }
    views
}

fn touched_lines(page: &Page) -> Vec<bool> {
    let lines = page.lines.iter();
    lines.map(|line| touches_unread_area(page, line)).collect()
}

/// The app gives one area for the whole page if it could not read or check it. With other areas, it
/// did check the page, and something else covers all of it.
fn is_unread(page: &Page) -> bool {
    let [area] = &page.unread[..] else {
        return false;
    };
    area.left <= 0.0 && area.bottom <= 0.0 && area.right >= page.width && area.top >= page.height
}

/// Whether an unread area lies on a word of the line. They must share more than a quarter of the
/// height of the lower one, because the boxes of two close rows can overlap a little. An area
/// beside the words, such as a logo, does not count.
fn touches_unread_area(page: &Page, line: &Line) -> bool {
    page.unread.iter().any(|area| {
        let area = area.turned_upright(line.quarter_turns);
        line.tokens.iter().any(|token| {
            let word = token.bounds.turned_upright(line.quarter_turns);
            let shared_width = word.right.min(area.right) - word.left.max(area.left);
            let shared_height = word.top.min(area.top) - word.bottom.max(area.bottom);
            let lower = (word.top - word.bottom).min(area.top - area.bottom);
            shared_width > 0.0 && shared_height > lower / 4.0
        })
    })
}

/// The interface says "not clear" where an explanation was. A value that needs none stays as it is.
fn remove_explanations(parts: &mut [Part]) {
    for value in parts.iter_mut().filter_map(|part| part.value.as_mut()) {
        value.explanation = value
            .explanation
            .take()
            .filter(|text| text.en.is_empty() && text.es.is_empty());
    }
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

/// The same lines, without the page numbers. The text of an unread page is not reliable, so it
/// cannot prove a page number, and then no page can.
fn without_page_numbers(pages: &[Page], is_unread: &[bool]) -> Vec<TextLine> {
    let lines = |page: &Page| page.lines.iter().map(text_line).collect::<Vec<_>>();
    let mut texts: Vec<Vec<TextLine>> = pages.iter().map(lines).collect();
    if !is_unread.contains(&true) {
        let footers: Option<Vec<_>> = pages
            .iter()
            .zip(&mut texts)
            .map(|(page, lines)| lines.get_mut(footer_line(page)?))
            .collect();
        if let Some(mut footers) = footers {
            page_numbers::hide(&mut footers);
        }
    }
    texts.into_iter().flatten().collect()
}

/// A browser footer stands in the bottom tenth of the page, at least one line
/// below the other text. The PDF can store it before the rest of the page.
fn footer_line(page: &Page) -> Option<usize> {
    let lines = page.lines.iter().enumerate();
    let (index, bottom) = lines
        .clone()
        .flat_map(|(i, line)| line.tokens.iter().map(move |t| (i, t.bounds.bottom)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let line = &page.lines[index];
    let top = line
        .tokens
        .iter()
        .map(|t| t.bounds.top)
        .fold(bottom, f32::max);
    if line.quarter_turns != 0
        || touches_unread_area(page, line)
        || top > page.height / 10.0
        || top <= bottom
        || line
            .tokens
            .iter()
            .any(|t| t.may_be_apart || !is_on_page(page, t))
    {
        return None;
    }
    let above = top + (top - bottom);
    lines
        .filter(|(i, _)| *i != index)
        .all(|(_, line)| line.tokens.iter().all(|t| t.bounds.bottom >= above))
        .then_some(index)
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
pub fn add_outlines(pages: &mut [Page]) {
    for page in pages.iter_mut() {
        time_tables::mark(page);
        let wrapped = wrapped_cells::find(page);
        page.unread.extend(wrapped);
        let side_by_side = side_by_side::find(page);
        page.unread.extend(side_by_side);
        let headings = warning_headings::find(page);
        page.unread.extend(headings);
        let by_column = column_tables::find(page);
        page.unread.extend(by_column);
        page.unread.append(&mut page.changed_rows);
    }
    let continued = warning_headings::continued(pages);
    for (page, continued) in pages.iter_mut().zip(continued) {
        for area in continued {
            if !page.unread.contains(&area) {
                page.unread.push(area);
            }
        }
    }
}

/// The parts of the unread areas that are on the page image.
fn unread_boxes(page: &Page, areas: &[Bounds]) -> Vec<ImageBox> {
    let on_page = areas.iter().map(|area| Bounds {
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

    #[test]
    fn sends_spanish_only_in_a_build_that_offers_it() {
        let view = view(&["Take 5 mg BID"]);
        let sent = serde_json::to_string(&view).unwrap();
        assert!(sent.contains("twice a day"));
        let has_spanish = cfg!(feature = "spanish");
        assert_eq!(sent.contains("dos veces al día"), has_spanish);
        assert_eq!(sent.contains("\"es\""), has_spanish);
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
        page.changed_rows = vec![
            area(0.0, 0.0, 306.0, 198.0),
            area(700.0, 300.0, 800.0, 400.0),
        ];
        let image_box = |left, top, width, height| ImageBox {
            left,
            top,
            width,
            height,
        };
        let view = page_views(vec![page]).remove(0);
        // The readable one of the two that are on the page.
        assert_eq!(view.unordered, 1);
        assert_eq!(
            view.unread,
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
        assert_eq!((view.unread.len(), view.unordered), (1, 1));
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

    fn footer(text: &str) -> Line {
        let mut row = line(text);
        for token in &mut row.tokens {
            token.bounds.bottom = 20.0;
            token.bounds.top = 30.0;
        }
        row
    }

    #[test]
    fn a_header_cannot_prove_that_a_visit_date_is_a_page_number() {
        let first = page(vec![
            line("Page 1 of 2"),
            line("Follow up with Dr."),
            footer("Page 1/2"),
        ]);
        let second = page(vec![line("Page 2 of 2")]);
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[2]), [("1/2", "unclear")]);
    }

    #[test]
    fn keeps_visit_counts_after_a_name_on_every_page() {
        let first = page(vec![line("Infusion with Dr. Page 1 of 2")]);
        let second = page(vec![line("Infusion with Dr. Page 2 of 2")]);
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[0]), [("1", ""), ("2", "")]);
        assert_eq!(values(&views[1].lines[0]), [("2", ""), ("2", "")]);
    }

    #[test]
    fn keeps_dates_in_the_body_even_when_every_page_has_one() {
        for label in ["https://visit.example.org", "Page"] {
            let first = page(vec![columns(label, 150.0, "1/2")]);
            let second = page(vec![columns(label, 150.0, "2/2")]);
            let views = page_views(vec![first, second]);
            assert_eq!(values(&views[0].lines[0]), [("1/2", "unclear")]);
            assert_eq!(values(&views[1].lines[0]), [("2/2", "unclear")]);
        }
    }

    #[test]
    fn finds_a_browser_footer_stored_before_the_body() {
        let browser_page = |number| {
            let mut row = columns("https://portal.example/print", 200.0, number);
            for token in &mut row.tokens {
                token.bounds.bottom = 15.0;
                token.bounds.top = 21.0;
            }
            page(vec![row, line("Take 5 mg daily")])
        };
        let views = page_views(vec![browser_page("1/2"), browser_page("2/2")]);
        for view in views {
            assert_eq!(values(&view.lines[0]), []);
            assert_eq!(
                values(&view.lines[1]),
                [("5 mg", ""), ("daily", "todos los días")]
            );
        }
    }

    #[test]
    fn keeps_a_date_close_to_a_line_above_it() {
        let mut name = footer("Follow up with Dr.");
        for token in &mut name.tokens {
            token.bounds.bottom += 12.0;
            token.bounds.top += 12.0;
        }
        let first = page(vec![name, footer("Page 1/2")]);
        let second = page(vec![footer("Page 2/2")]);
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[1]), [("1/2", "unclear")]);
        assert_eq!(values(&views[1].lines[0]), [("2/2", "unclear")]);
    }

    #[test]
    fn does_not_take_a_page_number_for_a_value() {
        for (number, last) in [
            ("Page 1/2", "Page 2/2"),
            ("Page 1 of 2", "Page 2 of 2"),
            ("about:blank 1/2", "about:blank 2/2"),
        ] {
            let first = page(vec![line("Take 1/2 tablet BID"), footer(number)]);
            let second = page(vec![
                line("7/22/2026, 4:15 PM"),
                line("Take 5 mg daily"),
                footer(last),
            ]);
            let views = page_views(vec![first, second]);
            assert_eq!(text(&views[0].lines[1]), number);
            assert_eq!(values(&views[0].lines[1]), []);
            assert_eq!(values(&views[1].lines[2]), []);
            // A dose and the next page keep what they say.
            let dose = [("1/2", ""), ("BID", "dos veces al día")];
            assert_eq!(values(&views[0].lines[0]), dose);
            let date = [("7/22/2026", "mes/día/año"), ("4:15 PM", "")];
            assert_eq!(values(&views[1].lines[0]), date);
            let daily = [("5 mg", ""), ("daily", "todos los días")];
            assert_eq!(values(&views[1].lines[1]), daily);
        }
    }

    #[test]
    fn keeps_the_doubt_if_only_one_page_has_the_number() {
        for start in ["", "Follow up with Dr. Page ", "https://visit.example.org "] {
            let first = page(vec![line("Take with food"), footer(&format!("{start}1/2"))]);
            let views = page_views(vec![first, page(vec![line("Rest")])]);
            assert_eq!(values(&views[0].lines[1]), [("1/2", "unclear")], "{start}");
        }
    }

    #[test]
    fn keeps_the_warning_on_repeated_visit_dates_after_a_name() {
        let first = page(vec![footer("Follow up with Dr. Page 1/2")]);
        let second = page(vec![footer("Follow up with Dr. Page 2/2")]);
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[0]), [("1/2", "unclear")]);
        assert_eq!(values(&views[1].lines[0]), [("2/2", "unclear")]);
    }

    #[test]
    fn a_page_number_keeps_a_frequency_away_from_the_next_page() {
        for (number, last) in [("Page 1 of 2", "Page 2 of 2"), ("Page 1 / 2", "Page 2 / 2")] {
            let first = page(vec![line("Take 1 tablet once"), footer(number)]);
            let second = page(vec![line("Daily blood pressure log"), footer(last)]);
            let views = page_views(vec![first, second]);
            assert_eq!(values(&views[0].lines[1]), []);
            assert_eq!(values(&views[1].lines[0]), [("Daily", "todos los días")]);
        }
    }

    #[test]
    fn an_unread_page_proves_no_page_number() {
        let first = page(vec![footer("Page 1/2")]);
        let mut second = page(vec![footer("Page 2/2")]);
        second.unread = vec![area(0.0, 0.0, second.width, second.height)];
        let views = page_views(vec![first, second]);
        assert!(views[1].is_unread);
        assert_eq!(values(&views[0].lines[0]), [("1/2", "unclear")]);
    }

    #[test]
    fn a_divided_row_cannot_prove_a_page_number() {
        let first = page(vec![footer("https://visit.example.org 1/2")]);
        let mut second = page(vec![footer("https://visit.example.org 2/2")]);
        second.lines[0].tokens[1].may_be_apart = true;
        let views = page_views(vec![first, second]);
        assert_eq!(views[1].mixed_lines, [0]);
        assert_eq!(values(&views[0].lines[0]), [("1/2", "unclear")]);
        assert_eq!(values(&views[1].lines[0]), [("2/2", "unclear")]);
    }

    #[test]
    fn a_partly_unread_footer_proves_no_page_number() {
        let first = page(vec![footer("https://visit.example.org 1/2")]);
        let mut second = page(vec![footer("https://visit.example.org 2/2")]);
        second.unread = vec![area(52.0, 22.0, 90.0, 28.0)];
        let views = page_views(vec![first, second]);
        assert!(!views[1].is_unread);
        assert_eq!(views[1].unread_lines, [0]);
        assert_eq!(values(&views[0].lines[0]), [("1/2", "unclear")]);
        assert_eq!(values(&views[1].lines[0]), [("2/2", "unclear")]);
    }

    #[test]
    fn a_mark_beside_the_footer_does_not_hide_it() {
        let first = page(vec![footer("Page 1/2")]);
        let mut second = page(vec![footer("Page 2/2")]);
        second.unread = vec![area(110.0, 22.0, 150.0, 28.0)];
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[0]), []);
        assert_eq!(values(&views[1].lines[0]), []);
    }

    #[test]
    fn a_web_address_does_not_go_on_in_a_date() {
        let address = "https://visit.example.org/123";
        let first = page(vec![footer(&format!("{address} 1/2"))]);
        let second = page(vec![line("7/22/2026"), footer(&format!("{address} 2/2"))]);
        let views = page_views(vec![first, second]);
        assert_eq!(values(&views[0].lines[0]), [("123", "")]);
        assert_eq!(values(&views[1].lines[0]), [("7/22/2026", "mes/día/año")]);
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

    fn area(left: f32, bottom: f32, right: f32, top: f32) -> Bounds {
        Bounds {
            left,
            bottom,
            right,
            top,
        }
    }

    /// The words stand from 0 to 296 points across, and from 700 to 710 points up.
    fn with_unread(unread: Bounds) -> PageView {
        let mut page = page(vec![line("Take Zorvexa 5 mg once daily")]);
        page.unread = vec![unread];
        page_views(vec![page]).remove(0)
    }

    #[test]
    fn takes_explanations_away_only_where_an_unread_area_is_on_the_words() {
        for (place, unread, is_on_line) in [
            ("on a word", area(50.0, 700.0, 96.0, 710.0), true),
            (
                "a small mark on a word",
                area(60.0, 703.0, 66.0, 708.0),
                true,
            ),
            (
                "across the lower half",
                area(0.0, 690.0, 300.0, 705.0),
                true,
            ),
            (
                "a logo far to the side",
                area(500.0, 680.0, 560.0, 740.0),
                false,
            ),
            (
                "just beside the last word",
                area(297.0, 700.0, 330.0, 710.0),
                false,
            ),
            (
                "the row above, a little too low",
                area(0.0, 708.0, 300.0, 718.0),
                false,
            ),
            ("the row below", area(0.0, 686.0, 300.0, 696.0), false),
        ] {
            let view = with_unread(unread);
            assert_eq!(text(&view.lines[0]), "Take Zorvexa 5 mg once daily");
            let spanish = if is_on_line {
                "unclear"
            } else {
                "una vez al día"
            };
            // The dose stays exact and needs no explanation.
            assert_eq!(
                values(&view.lines[0]),
                [("5 mg", ""), ("once daily", spanish)],
                "{place}"
            );
            assert_eq!(view.unread_lines.len(), usize::from(is_on_line), "{place}");
            assert_eq!(view.unread.len(), 1, "{place}");
            assert!(!view.is_unread, "{place}");
        }
    }

    #[test]
    fn compares_sideways_text_with_unread_areas_along_its_own_rows() {
        // The row is 10 points wide on the page, and 46 points long.
        let word = area(300.0, 400.0, 310.0, 446.0);
        let next_row = area(309.0, 400.0, 319.0, 446.0);
        for (unread, expected) in [(word, vec![0]), (next_row, vec![])] {
            let mut page = page(vec![line("BID")]);
            page.lines[0].quarter_turns = 1;
            page.lines[0].tokens[0].bounds = word;
            page.unread = vec![unread];
            assert_eq!(page_views(vec![page])[0].unread_lines, expected);
        }
    }

    #[test]
    fn says_when_the_whole_page_is_unread() {
        let view = with_unread(area(0.0, 0.0, 612.0, 792.0));
        assert!(view.is_unread);
        // One notice for the page says it all.
        assert!(view.unread_lines.is_empty());
        assert_eq!(text(&view.lines[0]), "Take Zorvexa 5 mg once daily");
        let expected = [("5 mg", ""), ("once daily", "unclear")];
        assert_eq!(values(&view.lines[0]), expected);
    }

    #[test]
    fn marks_a_struck_out_line_also_when_something_covers_the_whole_page() {
        let mut page = page(vec![line("Take Zorvexa 5 mg once daily")]);
        page.unread = vec![area(0.0, 0.0, 612.0, 792.0), area(50.0, 700.0, 96.0, 710.0)];
        let view = page_views(vec![page]).remove(0);
        assert!(!view.is_unread);
        assert_eq!(view.unread_lines, [0]);
        assert_eq!(view.unread.len(), 2);
    }

    #[test]
    fn finds_lines_with_words_that_may_be_apart() {
        let mut lines = vec![line("Zorvexa 5 mg"), line("Aspirin 81 mg"), line("Rest")];
        lines[0].tokens[1].may_be_apart = true;
        lines[1].tokens[0].may_be_apart = true;
        let view = page_views(vec![page(lines)]).remove(0);
        assert_eq!(view.mixed_lines, [0, 1]);
        assert_eq!(text(&view.lines[0]), "Zorvexa 5 mg");
        assert_eq!(values(&view.lines[0]), [("5 mg", "")]);
    }
}
