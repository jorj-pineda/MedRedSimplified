//! Finds lists that lose their warning heading, such as "Do not take:".
//!
//! The app shows the text in the order that the PDF stores it. If the PDF stores a heading after its
//! list, "Do not take:" can stand right above the medicines of the next heading. If two headings
//! share a line, as in a table with "Take" and "Do not take", nothing tells which list is which. The
//! app does not move the text, because its place does not prove which heading it belongs to. It marks
//! the place, and the person must read it on the page itself.

use std::ops::Range;

use extraction::{Bounds, Page};

use crate::segments::words;
use crate::time_tables::{Cell, WIDEST_ROW_GAP, height, rows, union};

/// How an instruction starts if its list is dangerous without it, or below another heading.
const STARTS: [&str; 6] = ["do not", "don't", "don’t", "never", "stop", "avoid"];

/// What the heading of such a list can also say, as in "Medicines not to take" and "When to call 911".
/// "Not" alone can be a result, such as "Not detected".
const WARNINGS: [&str; 8] = [
    "should not",
    "must not",
    "not take",
    "not to",
    "911",
    "emergency room",
    "emergency department",
    "right away",
];

/// A longer cell is a sentence, such as "Do not take more than two of these on the same day".
const MOST_HEADING_WORDS: usize = 8;

/// A heading that looks like the text below it, such as "Do not take" in a table. A longer one can be
/// a line of a paragraph.
const MOST_PLAIN_WORDS: usize = 4;

/// How many rows a list can have.
const MOST_ROWS: usize = 60;

/// Rows of one list stand this close together, compared with the height of the text.
const WIDEST_LIST_GAP: f32 = 1.0;

/// No real page has so many. Then the mark goes around all text, because checking each one takes too
/// long.
const MOST_HEADINGS: usize = 500;

/// Where the headings are, with the lists that can belong to them.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut found: Vec<Bounds> = Vec::new();
    let mut count = 0;
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        for (index, row) in rows.iter().enumerate() {
            for heading in row {
                if !is_warning(page, &rows, index, heading) {
                    continue;
                }
                count += 1;
                if count > MOST_HEADINGS {
                    let words = page.lines.iter().flat_map(|line| &line.tokens);
                    let all = words.map(|word| word.bounds).reduce(union);
                    return all.into_iter().collect();
                }
                let areas = [
                    stored_apart(&rows, index, heading),
                    beside_another(&rows, index, heading),
                    sideways(page, quarter_turns, heading),
                ];
                for area in areas.into_iter().flatten() {
                    if !found.contains(&area) {
                        found.push(area);
                    }
                }
            }
        }
    }
    found
}

fn is_heading(cell: &Cell) -> bool {
    let text = &cell.text;
    let is_digit = |c: char| c.is_ascii_digit();
    text.split(' ').count() <= MOST_HEADING_WORDS
        && text.starts_with(char::is_uppercase)
        && !text.ends_with(['.', '!', '?', ','])
        && !text.replace("911", "").contains(is_digit)
}

/// Whether the cell is the heading of a warning, and not a line of a paragraph.
fn is_warning(page: &Page, rows: &[Vec<Cell>], index: usize, cell: &Cell) -> bool {
    if !is_heading(cell) {
        return false;
    }
    let text = plain(&cell.text);
    let starts = starts_with_warning(&cell.text);
    let has_warning = |list: &[&str]| {
        list.iter()
            .any(|words| text.contains(&format!(" {words} ")))
    };
    if !has_warning(&STARTS) && !has_warning(&WARNINGS) {
        return false;
    }
    let is_bold = |cell: &Cell| page.lines[cell.line].tokens[cell.tokens.start].is_bold;
    let below = column(rows[index + 1..].iter(), cell);
    let looks_different = |other: &Cell| {
        is_bold(cell) && !is_bold(other) || height(&cell.area) > 1.1 * height(&other.area)
    };
    // The heading can have two lines.
    let mut next = below[1..].iter().take(2);
    let stands_out = below.len() == 1 && is_bold(cell) || next.any(|other| looks_different(other));
    cell.text.ends_with(':')
        || stands_out
        || starts && cell.text.split(' ').count() <= MOST_PLAIN_WORDS
}

fn starts_with_warning(text: &str) -> bool {
    let text = plain(text);
    STARTS
        .iter()
        .any(|start| text.starts_with(&format!(" {start} ")))
}

/// The words in small letters and without punctuation, with a space before and after each one.
fn plain(text: &str) -> String {
    let words: Vec<String> = words(text).filter(|word| !word.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

/// Whether one cell stands above or below the other one.
fn shares_a_column(a: &Bounds, b: &Bounds) -> bool {
    a.left < b.right && b.left < a.right
}

/// The space between two rows, compared with the height of the text.
fn gap(a: &Cell, b: &Cell) -> f32 {
    let (a, b) = (&a.area, &b.area);
    (a.bottom - b.top).max(b.bottom - a.top) / height(a).min(height(b))
}

/// The cells in the column of the heading, one row after the other, up to a wide gap.
fn column<'a>(rows: impl Iterator<Item = &'a Vec<Cell>>, heading: &'a Cell) -> Vec<&'a Cell> {
    let mut cells = vec![heading];
    let in_column = |cell: &&Cell| shares_a_column(&cell.area, &heading.area);
    for cell in rows
        .take(MOST_ROWS)
        .filter_map(|row| row.iter().find(in_column))
    {
        let last = cells[cells.len() - 1];
        if gap(last, cell) > WIDEST_ROW_GAP {
            break;
        }
        cells.push(cell);
    }
    cells
}

/// The rows without a line at the top or the bottom that stands apart. Many programs store the date
/// and the page number before or after everything else.
fn body(rows: &[Vec<Cell>]) -> Range<usize> {
    let is_apart = |a: usize, b: usize| gap(&rows[a][0], &rows[b][0]) > WIDEST_LIST_GAP;
    let count = rows.len();
    if count < 3 {
        return 0..count;
    }
    usize::from(is_apart(0, 1))..count - usize::from(is_apart(count - 2, count - 1))
}

/// The heading and the text below it, if the PDF stores them in another order than the page.
fn stored_apart(rows: &[Vec<Cell>], index: usize, heading: &Cell) -> Option<Bounds> {
    let body = body(rows);
    let above = column(rows[body.start.min(index)..index].iter().rev(), heading);
    let below = column(rows[index + 1..body.end.max(index + 1)].iter(), heading);
    let first = above.iter().rposition(|cell| cell.line > heading.line);
    let is_too_late = |at: &usize| {
        below[*at + 1..]
            .iter()
            .any(|cell| cell.line < below[*at].line)
    };
    let is_too_early = |at: &usize| below[..*at].iter().any(|cell| cell.line > below[*at].line);
    let last = (0..below.len()).rfind(|at| is_too_late(at) || is_too_early(at));
    if first.is_none() && last.is_none() {
        return None;
    }
    // The rest of the last list has lost its heading too.
    let mut end = last.unwrap_or(0);
    while end + 1 < below.len() && gap(below[end], below[end + 1]) <= WIDEST_LIST_GAP {
        end += 1;
    }
    let cells = above[..=first.unwrap_or(0)].iter().chain(&below[..=end]);
    cells.map(|cell| cell.on_page).reduce(union)
}

/// The heading and another one on the same line, with the lists below them.
fn beside_another(rows: &[Vec<Cell>], index: usize, heading: &Cell) -> Option<Bounds> {
    let row = &rows[index];
    let below = column(rows[index + 1..].iter(), heading);
    let is_left = |other: &Cell| other.area.left < heading.area.left;
    let other = row.iter().find(|other| {
        // A heading without text below it can stand beside its list.
        let has_list = || column(rows[index + 1..].iter(), other).len() > 1;
        other.line == heading.line
            && other.tokens != heading.tokens
            && is_heading(other)
            && (below.len() > 1 || is_left(other))
            && has_list()
    })?;
    // Not a list of instructions, such as "Do not drive" above "Do not lift".
    if below
        .get(1)
        .is_some_and(|cell| starts_with_warning(&cell.text))
    {
        return None;
    }
    let mut end = index;
    for next in rows[index + 1..].iter().take(MOST_ROWS) {
        let is_wide = |cell: &Cell| {
            shares_a_column(&cell.area, &heading.area) && shares_a_column(&cell.area, &other.area)
        };
        if gap(&rows[end][0], &next[0]) > WIDEST_ROW_GAP || next.iter().any(is_wide) {
            break;
        }
        end += 1;
    }
    let cells = rows[index..=end].iter().flatten();
    cells.map(|cell| cell.on_page).reduce(union)
}

/// The heading and the text beside it, if the two have different directions. The app shows the text
/// of each direction on its own.
fn sideways(page: &Page, quarter_turns: usize, heading: &Cell) -> Option<Bounds> {
    let lines = page.lines.iter();
    let other = lines.filter(|line| line.quarter_turns != quarter_turns);
    let words = other
        .flat_map(|line| &line.tokens)
        .map(|token| token.bounds);
    let is_level = quarter_turns.is_multiple_of(2);
    let is_beside = |word: &Bounds| {
        if is_level {
            shares_a_column(word, &heading.on_page)
        } else {
            word.bottom < heading.on_page.top && heading.on_page.bottom < word.top
        }
    };
    let list = words.filter(is_beside).reduce(union)?;
    Some(union(list, heading.on_page))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_view::page_views;
    use crate::time_tables::tests::page;

    /// The page, if the PDF stores its lines in another order. Each number is the place of a line.
    fn stored_as(drawing: &str, order: &[usize]) -> Page {
        let mut page = page(drawing);
        let mut lines: Vec<_> = std::mem::take(&mut page.lines)
            .into_iter()
            .map(Some)
            .collect();
        page.lines = order
            .iter()
            .map(|line| lines[*line].take().unwrap())
            .collect();
        assert!(lines.iter().all(Option::is_none));
        page
    }

    /// The first words of the lines with a mark, in the order of the page. The mark must go around the
    /// whole line.
    fn marked(page: &Page) -> Vec<&str> {
        let areas = find(page);
        let mut lines: Vec<_> = page.lines.iter().collect();
        let top = |line: &extraction::Line| line.tokens[0].bounds.top;
        lines.sort_by(|a, b| top(b).total_cmp(&top(a)));
        let is_in = |word: &Bounds, area: &Bounds| {
            area.bottom <= word.bottom
                && word.top <= area.top
                && area.left <= word.left
                && word.right <= area.right
        };
        let mut marked = Vec::new();
        for line in lines {
            let is_marked =
                |word: &extraction::Token| areas.iter().any(|area| is_in(&word.bounds, area));
            let count = line.tokens.iter().filter(|word| is_marked(word)).count();
            assert!(count == 0 || count == line.tokens.len(), "part of a line");
            if count > 0 {
                marked.push(&*line.tokens[0].text);
            }
        }
        marked
    }

    const LISTS: &str = "\
Your medicines

Do not take:
Ibuprofen 400 mg
Naproxen 250 mg

Keep taking:
Metformin 500 mg
Lisinopril 10 mg";

    #[test]
    fn marks_lists_that_the_pdf_stores_apart_from_their_headings() {
        let both = [
            "Do",
            "Ibuprofen",
            "Naproxen",
            "Keep",
            "Metformin",
            "Lisinopril",
        ];
        for (name, order) in [
            // "Do not take:" stands above metformin.
            ("each heading after its list", [0, 2, 3, 1, 5, 6, 4]),
            ("the headings first", [0, 1, 4, 2, 3, 5, 6]),
            ("the headings last", [0, 2, 3, 5, 6, 1, 4]),
            // "Do not take:" also covers metformin.
            ("only the other heading last", [0, 1, 2, 3, 5, 6, 4]),
        ] {
            assert_eq!(marked(&stored_as(LISTS, &order)), both, "{name}");
        }
    }

    #[test]
    fn marks_a_heading_with_two_lines_after_its_list() {
        let mut page = stored_as(
            "\
Do not take these medicines until
your doctor says it is safe
Ibuprofen
Naproxen
Walk every day",
            &[2, 3, 0, 1, 4],
        );
        for line in &mut page.lines[2..4] {
            line.tokens
                .iter_mut()
                .for_each(|token| token.is_bold = true);
        }
        let all = ["Do", "your", "Ibuprofen", "Naproxen", "Walk"];
        assert_eq!(marked(&page), all);
    }

    #[test]
    fn the_app_outlines_the_place_on_the_page() {
        let views = page_views(vec![page(LISTS), stored_as(LISTS, &[0, 2, 3, 1, 5, 6, 4])]);
        let outlines: Vec<usize> = views.iter().map(|view| view.unread.len()).collect();
        assert_eq!(outlines, [0, 1]);
        // It can read each word.
        assert!(!views[1].is_unread && views[1].unread_lines.is_empty());
    }

    #[test]
    fn marks_lists_that_share_their_lines() {
        for drawing in [
            "\
Take:               Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Lisinopril 10 mg    Naproxen 250 mg",
            "\
STOP taking         CONTINUE
Ibuprofen           Metformin",
            "\
Call 911 if you have:    Call your clinic if you have:
Chest pain               A fever
Trouble breathing        Pain that does not stop",
            // Nothing tells which column an X stands in.
            "\
Medicine            Take      Do not take
Metformin           X
Ibuprofen                     X",
            "\
Medicine            Take      Do not take
Metformin           X",
        ] {
            let page = page(drawing);
            let all: Vec<&str> = page
                .lines
                .iter()
                .map(|line| &*line.tokens[0].text)
                .collect();
            assert_eq!(marked(&page), all, "{drawing}");
        }
    }

    #[test]
    fn marks_lists_below_headings_that_share_a_line() {
        // The PDF stores the headings as one line, and then each list as a whole.
        let mut page = page(
            "\
Take                Do not take
Metformin 500 mg    Ibuprofen 400 mg
Lisinopril 10 mg    Naproxen 250 mg",
        );
        let lists = page.lines.split_off(1);
        let mut second_list = Vec::new();
        for mut line in lists {
            let start = line
                .tokens
                .iter()
                .position(|token| token.bounds.left >= 100.0);
            let tokens = line.tokens.split_off(start.unwrap());
            page.lines.push(line);
            second_list.push(extraction::Line {
                tokens,
                quarter_turns: 0,
            });
        }
        page.lines.extend(second_list);
        let [area] = find(&page)[..] else {
            panic!("not one area");
        };
        let [first, .., last] = &page.lines[..] else {
            panic!("no lines");
        };
        assert_eq!(area.top, first.tokens[0].bounds.top);
        assert_eq!(area.right, page.lines[3].tokens[2].bounds.right);
        assert_eq!(area.bottom, last.tokens[0].bounds.bottom);
    }

    #[test]
    fn marks_the_last_medicine_far_below_its_heading() {
        let drawing = "\
Keep taking:
Metformin 500 mg

Do not take:

Ibuprofen 400 mg";
        let expected = ["Do", "Ibuprofen"];
        assert_eq!(marked(&stored_as(drawing, &[0, 1, 3, 2])), expected);
    }

    #[test]
    fn marks_headings_with_numbers() {
        for heading in [
            "1. Do not take:",
            "Do NOT take for 7 days:",
            "2) STOP taking",
        ] {
            let drawing = format!("{heading}\nIbuprofen\nNaproxen\n\nKeep taking:\nMetformin");
            let page = stored_as(&drawing, &[1, 2, 0, 4, 3]);
            assert_eq!(marked(&page).len(), 5, "{heading}");
        }
    }

    #[test]
    fn marks_headings_that_do_not_stand_right_above_their_lists() {
        for drawing in [
            // In the middle of each column.
            "\
                     Take                                      Do not take
Metformin 500 mg                    Ibuprofen 400 mg
Iron                                Aspirin",
            // The second heading stands lower.
            "\
Keep taking:
                          Do not take:
Metformin 500 mg          Ibuprofen 400 mg",
        ] {
            let page = page(drawing);
            let all: Vec<&str> = page
                .lines
                .iter()
                .map(|line| &*line.tokens[0].text)
                .collect();
            assert_eq!(marked(&page), all, "{drawing}");
        }
    }

    #[test]
    fn ends_at_the_next_heading() {
        let mut page = page(
            "\
Take                Do not take
Metformin 500 mg    Ibuprofen 400 mg
Iron                Aspirin
Appointments
Heart clinic        June 4",
        );
        for line in [0, 3] {
            let words = page.lines[line].tokens.iter_mut();
            words.for_each(|word| word.is_bold = true);
        }
        assert_eq!(marked(&page), ["Take", "Metformin", "Iron"]);
    }

    #[test]
    fn marks_a_sideways_heading_beside_its_list() {
        let mut page = page(
            "\
      Ketorolac 10 mg
      Ibuprofen 400 mg
      Naproxen 250 mg
      Aspirin 325 mg
      Meloxicam 15 mg

Walk every day",
        );
        // From the bottom to the top of the list, in the margin.
        let word = |text: &str, bottom: f32| extraction::Token {
            text: text.into(),
            bounds: Bounds {
                left: 5.0,
                bottom,
                right: 14.0,
                top: bottom + 9.0,
            },
            hidden: false,
            is_bold: false,
            may_be_apart: false,
        };
        let tokens = vec![word("DO", 668.0), word("NOT", 676.0), word("TAKE", 684.0)];
        page.lines.push(extraction::Line {
            tokens,
            quarter_turns: 1,
        });
        let list = ["Ketorolac", "Ibuprofen", "Naproxen", "Aspirin", "Meloxicam"];
        let found = marked(&page);
        assert!(list.iter().all(|name| found.contains(name)), "{found:?}");
        assert!(found.contains(&"DO") && !found.contains(&"Walk"));
    }

    #[test]
    fn checks_very_many_headings_quickly() {
        let mut page = page(&"Stop        Avoid\n".repeat(10_000));
        for line in page.lines.iter_mut().step_by(2) {
            line.quarter_turns = 1;
        }
        let start = std::time::Instant::now();
        assert_eq!(find(&page).len(), 1);
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn does_not_mark_lists_that_follow_their_heading() {
        assert_eq!(marked(&page(LISTS)), [""; 0]);
        for drawing in [
            // A heading beside its list.
            "\
Do not take:        Ibuprofen 400 mg
                    Naproxen 250 mg
Keep taking:        Metformin 500 mg",
            // Instructions, each with a time.
            "\
Do not drive        for 2 weeks
Do not lift         for 6 weeks",
            "\
Do not drive        Until cleared
Walking             As tolerated",
            "\
Do not take:        Ibuprofen
                    Naproxen
Keep taking:        Metformin",
            // Lines of paragraphs.
            "\
send the form back. Do not        You can call the clinic
sign it before your visit.        Do not come without your
Bring it with you.                insurance card.",
            // Sentences.
            "\
Do not stop this medicine.    Call us with questions.
Take it with food.            We are open every day.",
        ] {
            assert_eq!(marked(&page(drawing)), [""; 0], "{drawing}");
        }
        // Results.
        let results = "Hepatitis B    Not detected    Not detected\nHepatitis C    Detected        Not detected";
        assert_eq!(marked(&page(results)), [""; 0]);
        // The top and the bottom of the page can be stored first or last.
        let whole = "Printed June 1\n\nYour medicines\nDo not take:\nIbuprofen\nNaproxen\n\nPage 1";
        for order in [[0, 1, 2, 3, 4, 5], [5, 0, 1, 2, 3, 4], [1, 2, 3, 4, 5, 0]] {
            assert_eq!(marked(&stored_as(whole, &order)), [""; 0], "{order:?}");
        }
    }
}
