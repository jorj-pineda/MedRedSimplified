//! Finds lists that lose their warning heading, such as "Do not take:".
//!
//! The app shows the text in the order that the PDF stores it. If the PDF stores a heading after its
//! list, "Do not take:" can stand right above the medicines of the next heading. If two headings
//! share a line, as in a table with "Take" and "Do not take", nothing tells which list is which. The
//! app does not move the text, because its place does not prove which heading it belongs to. It marks
//! the place, and the person must read it on the page itself.

use std::collections::HashSet;
use std::ops::Range;

use extraction::{Bounds, Page};

use crate::segments::{has_word, words};
use crate::time_tables::{Cell, WIDEST_ROW_GAP, height, rows, union};

/// How an instruction starts if its list is dangerous without it, or below another heading.
const STARTS: [&str; 12] = [
    "do not",
    "don't",
    "don’t",
    "never",
    "stop",
    "avoid",
    "hold",
    "held",
    "discontinue",
    "discontinued",
    "stopped",
    "no longer",
];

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

/// What the heading beside such a list can say. Beside "Do not drive", "Until cleared" is a part of the
/// same instruction.
const OTHER_LISTS: &str = "take taking keep continue continued start started stop stopped avoid \
    change changed unchanged resume resumed hold held discontinued do eat drink call ask allowed \
    safe ok yes current active new home";

/// A cell with these words is the title of a column of dates, such as "Stop date" in a table of
/// medicines.
const DATE_WORDS: &str = "date dates";

/// What a line at the top or the bottom of the page can say.
const PAGE_WORDS: &str = "page printed";

/// A longer cell is a sentence, such as "Do not take more than two of these on the same day".
const MOST_HEADING_WORDS: usize = 8;

/// A colon shows that a longer cell is a heading too.
const MOST_WORDS_BEFORE_COLON: usize = 15;

/// A heading that looks like the text below it, such as "Do not take" in a table. A longer one can be
/// a line of a paragraph.
const MOST_PLAIN_WORDS: usize = 4;

/// A longer heading that starts like this counts even if it looks like the text below it.
const ABOUT_MEDICINES: [&str; 2] = [" do not take ", " stop taking "];

/// How many rows a list can have.
const MOST_ROWS: usize = 60;

/// Rows of one list stand this close together, compared with the height of the text.
const WIDEST_LIST_GAP: f32 = 1.0;

/// How far below its heading a list can stand, compared with the height of the text.
const WIDEST_SECTION_GAP: f32 = 6.0;

/// How far to the right of the start of its heading a list can start, compared with the height of the
/// text.
const WIDEST_INDENT: f32 = 8.0;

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
            for cell in row {
                let (heading_end, wrapped);
                let heading = if has_warning(cell) {
                    heading_end = index;
                    cell
                } else if let Some(combined) = wrapped_heading(page, &rows, index, cell) {
                    heading_end = index + 1;
                    wrapped = combined;
                    &wrapped
                } else {
                    continue;
                };
                count += 1;
                if count > MOST_HEADINGS {
                    let words = page.lines.iter().flat_map(|line| &line.tokens);
                    let all = words.map(|word| word.bounds).reduce(union);
                    return all.into_iter().collect();
                }
                let line_height = height(&cell.area);
                if !is_heading(page, &rows, heading_end, heading, line_height) {
                    continue;
                }
                let areas = [
                    stored_apart(&rows, index, heading_end, heading),
                    beside_another(page, &rows, index, heading_end, heading, line_height),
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

/// Whether a few words have a warning, and can be a heading.
fn has_warning(cell: &Cell) -> bool {
    if !is_short(cell) || has_word(&cell.text, DATE_WORDS) {
        return false;
    }
    let text = plain(&cell.text);
    let mut warnings = STARTS.iter().chain(&WARNINGS);
    warnings.any(|words| text.contains(&format!(" {words} ")))
}

fn is_short(cell: &Cell) -> bool {
    let text = without_marker(&cell.text);
    let most_words = match text.ends_with(':') {
        true => MOST_WORDS_BEFORE_COLON,
        false => MOST_HEADING_WORDS,
    };
    text.split(' ').count() <= most_words
        && text.starts_with(char::is_uppercase)
        && !text.ends_with(['.', '?', ','])
        && !text.contains(". ")
}

/// A heading whose warning words land on the second line, such as "Do" above "not take".
fn wrapped_heading(page: &Page, rows: &[Vec<Cell>], index: usize, cell: &Cell) -> Option<Cell> {
    let text = without_marker(&cell.text);
    if !text.starts_with(char::is_uppercase)
        || text.ends_with(['.', '?', ',', ':', '!'])
        || text.contains(". ")
    {
        return None;
    }
    let next = rows.get(index + 1)?;
    let below = next.iter().find(|other| {
        shares_a_column(&cell.area, &other.area)
            && gap(&cell.area, &other.area) <= WIDEST_LIST_GAP
            && is_bold(page, cell) == is_bold(page, other)
            && (height(&cell.area) - height(&other.area)).abs() <= 0.1 * height(&cell.area)
    })?;
    let combined = Cell {
        text: format!("{} {}", cell.text, below.text),
        area: union(cell.area, below.area),
        on_page: union(cell.on_page, below.on_page),
        line: cell.line,
        tokens: cell.tokens.clone(),
    };
    has_warning(&combined).then_some(combined)
}

/// Whether the words are a heading, and not a line of a paragraph.
fn is_heading(
    page: &Page,
    rows: &[Vec<Cell>],
    index: usize,
    cell: &Cell,
    line_height: f32,
) -> bool {
    let is_plain = starts_with_warning(&cell.text)
        && without_marker(&cell.text).split(' ').count() <= MOST_PLAIN_WORDS
        && !has_digit(&cell.text);
    let text = plain(without_marker(&cell.text));
    let is_about_medicines = ABOUT_MEDICINES.iter().any(|start| text.starts_with(start));
    is_plain || is_about_medicines || stands_out(page, rows, index, cell, line_height)
}

/// The cell ends with a colon, or it does not look like the text below it.
fn stands_out(
    page: &Page,
    rows: &[Vec<Cell>],
    index: usize,
    cell: &Cell,
    line_height: f32,
) -> bool {
    let below = column(rows[index + 1..].iter(), cell, cell.area);
    let looks_different = |other: &Cell| {
        is_bold(page, cell) && !is_bold(page, other) || line_height > 1.1 * height(&other.area)
    };
    // The heading can have two lines.
    let mut next = below[1..].iter().take(2);
    cell.text.ends_with(':')
        || below.len() == 1 && is_bold(page, cell)
        || next.any(|other| looks_different(other))
}

/// The last word counts, because a bullet can be bold before normal text.
fn is_bold(page: &Page, cell: &Cell) -> bool {
    page.lines[cell.line].tokens[cell.tokens.end - 1].is_bold
}

/// "Do not take:" of "1. Do not take:", "(1) Do not take:" and "• Do not take:".
fn without_marker(text: &str) -> &str {
    let text = text
        .trim_start_matches(['•', '▪', '▸', '►', '‣', '⁃', '◦', '–', '—'])
        .trim_start();
    let Some((first, rest)) = text.split_once(' ') else {
        return text;
    };
    let number = first
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or_else(|| first.trim_end_matches(['.', ')']));
    let is_number = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    let is_bullet = !first.contains(char::is_alphanumeric);
    if is_bullet || is_number && number != first {
        rest
    } else {
        text
    }
}

fn has_digit(text: &str) -> bool {
    let text = without_marker(text).replace("911", "");
    text.contains(|c: char| c.is_ascii_digit())
}

fn starts_with_warning(text: &str) -> bool {
    let text = plain(without_marker(text));
    let mut starts = STARTS.iter();
    starts.any(|start| text.starts_with(&format!(" {start} ")))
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
fn gap(a: &Bounds, b: &Bounds) -> f32 {
    (a.bottom - b.top).max(b.bottom - a.top) / height(a).min(height(b))
}

/// Where the list of a heading can start, from left to right. It can start to the right of a short
/// heading, but not if the heading stands beside its list.
fn list_area(rows: &[Vec<Cell>], index: usize, heading: &Cell) -> Bounds {
    let mut area = heading.area;
    area.right = area.right.max(area.left + WIDEST_INDENT * height(&area));
    let near = index.saturating_sub(1)..(index + 2).min(rows.len());
    let is_beside = |cell: &Cell| {
        shares_a_column(&cell.area, &area)
            && !shares_a_column(&cell.area, &heading.area)
            && gap(&cell.area, &heading.area) < 0.0
    };
    if rows[near].iter().flatten().any(is_beside) {
        heading.area
    } else {
        area
    }
}

/// The cells in this area, one row after the other, up to a wide gap. The heading comes first.
fn column<'a>(
    rows: impl Iterator<Item = &'a Vec<Cell>>,
    heading: &'a Cell,
    area: Bounds,
) -> Vec<&'a Cell> {
    let mut cells = vec![heading];
    let in_column = |cell: &&Cell| shares_a_column(&cell.area, &area);
    for cell in rows
        .take(MOST_ROWS)
        .filter_map(|row| row.iter().find(in_column))
    {
        if gap(&cells[cells.len() - 1].area, &cell.area) > WIDEST_SECTION_GAP {
            break;
        }
        cells.push(cell);
    }
    cells
}

/// The rows without a date or a page number at the top or the bottom. Many programs store those before
/// or after everything else.
fn body(rows: &[Vec<Cell>]) -> Range<usize> {
    // The smallest text except at the edges. A medicine can be smaller than its heading.
    let inside = rows.iter().skip(1).rev().skip(1);
    let smallest = inside
        .map(|row| height(&row[0].area))
        .fold(f32::INFINITY, f32::min);
    let is_outside = |edge: usize, next: usize| {
        let (edge_row, next) = (&rows[edge], &rows[next][0]);
        let edge = &edge_row[0];
        gap(&edge.area, &next.area) > WIDEST_LIST_GAP
            && (height(&edge.area) < 0.9 * smallest
                || edge_row.iter().any(|cell| has_word(&cell.text, PAGE_WORDS)))
    };
    let count = rows.len();
    if count < 3 {
        return 0..count;
    }
    usize::from(is_outside(0, 1))..count - usize::from(is_outside(count - 1, count - 2))
}

/// The heading and the text below it, if the PDF stores them in another order than the page.
fn stored_apart(
    rows: &[Vec<Cell>],
    index: usize,
    heading_end: usize,
    heading: &Cell,
) -> Option<Bounds> {
    let body = body(rows);
    let area = list_area(rows, index, heading);
    let above = column(
        rows[body.start.min(index)..index].iter().rev(),
        heading,
        area,
    );
    let below = column(
        rows[heading_end + 1..body.end.max(heading_end + 1)].iter(),
        heading,
        area,
    );
    let first = above.iter().rposition(|cell| cell.line > heading.line);
    let is_apart = |at: &usize| {
        let line = below[*at].line;
        let mut later = below[at + 1..].iter();
        let mut earlier = below[..*at].iter();
        later.any(|cell| cell.line < line) || earlier.any(|cell| cell.line > line)
    };
    let last = (0..below.len()).rfind(is_apart);
    if first.is_none() && last.is_none() {
        return None;
    }
    // The rest of the last list has lost its heading too.
    let mut end = last.unwrap_or(0);
    while end + 1 < below.len() && gap(&below[end].area, &below[end + 1].area) <= WIDEST_LIST_GAP {
        end += 1;
    }
    let cells = above[..=first.unwrap_or(0)].iter().chain(&below[..=end]);
    cells.map(|cell| cell.on_page).reduce(union)
}

/// The heading and another one beside it, with the lists below them, if the text does not tell which
/// list belongs to which heading.
fn beside_another(
    page: &Page,
    rows: &[Vec<Cell>],
    index: usize,
    heading_end: usize,
    heading: &Cell,
    line_height: f32,
) -> Option<Bounds> {
    // One of the headings can stand a little lower.
    let near = index.saturating_sub(1)..(index + 2).min(rows.len());
    let is_other = |cell: &Cell| {
        is_short(cell)
            && !shares_a_column(&cell.area, &heading.area)
            && gap(&cell.area, &heading.area) < 0.5
            && !has_digit(&cell.text)
            && has_word(&cell.text, OTHER_LISTS)
            && (cell.text.split(' ').count() <= MOST_PLAIN_WORDS || cell.text.ends_with(':'))
    };
    let others = rows[near.clone()].iter().enumerate();
    let others = others.flat_map(|(row, cells)| cells.iter().map(move |cell| (row, cell)));
    let distance = |cell: &Cell| {
        let (a, b) = (&cell.area, &heading.area);
        (a.left - b.right).max(b.left - a.right)
    };
    let (row, other) = others
        .filter(|(_, cell)| is_other(cell))
        .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))?;
    let (start, last) = (
        index.min(near.start + row),
        heading_end.max(near.start + row),
    );

    // The lists do not have to start below their headings: those can stand in the middle.
    let (left, right) = if other.area.left < heading.area.left {
        (other, heading)
    } else {
        (heading, other)
    };
    let split = (left.area.right + right.area.left) / 2.0;
    let first = rows.get(last + 1)?;
    let mut end = last;
    let is_wide = |cell: &Cell| {
        shares_a_column(&cell.area, &left.area) && shares_a_column(&cell.area, &right.area)
    };
    // In a narrow table, the text of two columns can look like one cell. Below other lists, such text
    // is a paragraph.
    let is_narrow = first.iter().any(is_wide);
    let mut shares_a_line = is_narrow;
    for next in rows[last + 1..].iter().take(MOST_ROWS) {
        // A new heading. A same-size bold row in the left column can also be a medicine name if it
        // is the last row of the table or if the right column continues further down.
        let is_larger = height(&next[0].area) > 1.1 * height(&first[0].area);
        let is_bold_heading = next.len() == 1
            && next[0].area.left < split
            && is_bold(page, &next[0])
            && !is_bold(page, &first[0])
            && !has_digit(&next[0].text)
            && !continues_right(
                &rows[end + 2..],
                &next[0].area,
                height(&first[0].area),
                split,
                is_narrow,
                is_wide,
            );
        let is_new_heading =
            next.len() == 1 && next[0].area.left < split && is_larger || is_bold_heading;
        let is_end = gap(&rows[end][0].area, &next[0].area) > WIDEST_ROW_GAP
            || !is_narrow && next.iter().any(is_wide)
            || is_new_heading;
        if is_end {
            break;
        }
        let (left_side, right_side): (Vec<&Cell>, Vec<&Cell>) =
            next.iter().partition(|cell| cell.area.left < split);
        let lines: HashSet<usize> = left_side.iter().map(|cell| cell.line).collect();
        shares_a_line |= right_side.iter().any(|cell| lines.contains(&cell.line));
        end += 1;
    }
    // Each list can also follow its own heading, unless another column holds the medicine names.
    let has_extra_column = rows[start..=end].iter().flatten().any(|cell| {
        !shares_a_column(&cell.area, &left.area) && !shares_a_column(&cell.area, &right.area)
    });
    let is_clear = left.line.abs_diff(right.line) > 1 && !shares_a_line && !has_extra_column;
    // Not a list of instructions, such as "Do not drive" above "Do not lift".
    let is_instruction = !stands_out(page, rows, heading_end, heading, line_height)
        && column(rows[heading_end + 1..].iter(), heading, heading.area)
            .get(1)
            .is_some_and(|cell| starts_with_warning(&cell.text));
    if end == last || is_clear || is_instruction {
        return None;
    }
    let cells = rows[start..=end].iter().flatten();
    cells.map(|cell| cell.on_page).reduce(union)
}

/// Whether the rows below a single-cell bold row either end immediately (so the bold row is the
/// last item of the table) or still have a cell in the right column before a gap or new section.
fn continues_right(
    following: &[Vec<Cell>],
    start_area: &Bounds,
    row_height: f32,
    split: f32,
    is_narrow: bool,
    is_wide: impl Fn(&Cell) -> bool,
) -> bool {
    let mut prev = start_area;
    let mut has_body = false;
    for after in following.iter().take(MOST_ROWS) {
        if gap(prev, &after[0].area) > WIDEST_ROW_GAP || height(&after[0].area) > 1.1 * row_height {
            break;
        }
        if !is_narrow && after.iter().any(&is_wide) {
            return false;
        }
        has_body = true;
        if after.iter().any(|cell| cell.area.left >= split) {
            return true;
        }
        prev = &after[0].area;
    }
    !has_body
}

/// The heading and the text beside it, if the two have different directions. The app shows the text
/// of each direction on its own.
fn sideways(page: &Page, quarter_turns: usize, heading: &Cell) -> Option<Bounds> {
    if quarter_turns == 0 {
        return None;
    }
    let lines = page.lines.iter();
    let mut other: Vec<Bounds> = lines
        .filter(|line| line.quarter_turns != quarter_turns)
        .flat_map(|line| line.tokens.iter().map(|word| word.bounds))
        .collect();
    // Turned so that the heading is level, the list is a row of columns.
    let turned = |word: &Bounds| word.turned_upright(quarter_turns);
    let level = heading.area;
    let mut list = level;
    let mut on_page = heading.on_page;
    let mut found = false;
    // The list can be longer than its heading.
    for _ in 0..MOST_ROWS {
        let count = other.len();
        other.retain(|word| {
            let area = turned(word);
            let width = area.right - area.left;
            let room = if found {
                WIDEST_LIST_GAP * width.min(height(&level))
            } else {
                0.0
            };
            let is_part = area.left < list.right + room && list.left - room < area.right;
            if is_part {
                on_page = union(on_page, *word);
            }
            !is_part
        });
        if other.len() == count {
            break;
        }
        found = true;
        let whole = turned(&on_page);
        list = Bounds {
            left: whole.left,
            right: whole.right,
            ..level
        };
    }
    found.then_some(on_page)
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
        let mut page = stored_as(drawing, &[0, 1, 3, 2]);
        let expected = ["Do", "Ibuprofen"];
        assert_eq!(marked(&page), expected);
        // The headings are larger than the medicines.
        for line in [0, 3] {
            for word in &mut page.lines[line].tokens {
                word.bounds.top += 2.0;
            }
        }
        assert_eq!(marked(&page), expected);
    }

    #[test]
    fn marks_a_list_far_to_the_right_or_far_below() {
        // "STOP" ends before its list starts.
        let drawing = "STOP\n          Ibuprofen\n\nCONTINUE\n          Metformin";
        let all = ["STOP", "Ibuprofen", "CONTINUE", "Metformin"];
        assert_eq!(marked(&stored_as(drawing, &[1, 0, 3, 2])), all);
        // Only the heading of the second list has the wrong place.
        let drawing = "Do not take:\nIbuprofen\n\n\n\nKeep taking:\nMetformin";
        let all = ["Do", "Ibuprofen", "Keep", "Metformin"];
        assert_eq!(marked(&stored_as(drawing, &[0, 1, 3, 2])), all);
    }

    #[test]
    fn marks_headings_with_numbers() {
        for heading in [
            "1. Do not take:",
            "(1) Do not take:",
            "Do NOT take for 7 days:",
            "2) STOP taking",
            "• Do not take:",
            "•Do not take:",
            "* STOP:",
            "DO NOT TAKE!",
            "Do not take for 7 days",
            "HOLD:",
            "Discontinue:",
            "Stopped medicines:",
            "Do not take any of these until your next visit:",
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
            // The first line of the lists has no wide gap between the two.
            "\
Take                     Do not take
Metformin 500 mg at noon Ibuprofen 400 mg
Iron                     Aspirin",
            "\
Continue            Discontinued
Metformin 500 mg    Ibuprofen 400 mg",
            "\
Continued           Discontinued
Metformin 500 mg    Ibuprofen 400 mg",
            "\
Started             Stopped
Lisinopril 10 mg    Ibuprofen 400 mg",
            "\
Changed             Stopped
Metformin 1000 mg   Ibuprofen 400 mg",
            "\
Unchanged           Discontinued
Metformin 500 mg    Ibuprofen 400 mg",
            "\
Resume              Hold
Metformin 500 mg    Warfarin 5 mg",
            "\
Resumed             Held
Metformin 500 mg    Warfarin 5 mg",
            "\
Home medications    Stopped medications
Metformin 500 mg    Ibuprofen 400 mg",
            "\
Hold                Discontinued
Warfarin 5 mg       Ibuprofen 400 mg",
            "\
Still taking        No longer taking
Metformin 500 mg    Ibuprofen 400 mg",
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
    fn marks_a_wrapped_warning_heading_with_the_warning_on_the_second_line() {
        let mut table = page(
            "\
Continue            Do
                    not take
Metformin 500 mg    Ibuprofen 400 mg",
        );
        for line in &mut table.lines[..2] {
            line.tokens.iter_mut().for_each(|word| word.is_bold = true);
        }
        assert_eq!(marked(&table), ["Continue", "not", "Metformin"]);

        let mut two_lines = page(
            "\
Keep taking         Medications to
                    stop taking
Metformin 500 mg    Ibuprofen 400 mg",
        );
        for line in &mut two_lines.lines[..2] {
            line.tokens.iter_mut().for_each(|word| word.is_bold = true);
        }
        assert_eq!(marked(&two_lines), ["Keep", "stop", "Metformin"]);

        let mut apart = stored_as(
            "\
Medications
not to take:
Ibuprofen 400 mg

Keep taking:
Metformin 500 mg",
            &[2, 0, 1, 3, 4],
        );
        for line in [1, 2, 3] {
            apart.lines[line]
                .tokens
                .iter_mut()
                .for_each(|word| word.is_bold = true);
        }
        assert_eq!(marked(&apart), ["Medications", "not", "Ibuprofen"]);
    }

    #[test]
    fn keeps_outlining_past_a_bold_medicine_row() {
        for (drawing, bold_lines, expected_lines) in [
            (
                "\
Continue            Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Lisinopril 10 mg
Atorvastatin 20 mg  Naproxen 250 mg",
                vec![0, 2],
                4,
            ),
            (
                "\
Continue            Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Aspirin
Atorvastatin 20 mg  Naproxen 250 mg",
                vec![0, 2],
                4,
            ),
            (
                "\
Continue            Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Aspirin
Lisinopril 10 mg
Atorvastatin 20 mg  Naproxen 250 mg",
                vec![0, 2],
                5,
            ),
            (
                "\
Continue            Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Aspirin",
                vec![0, 2],
                3,
            ),
        ] {
            let mut page = page(drawing);
            for line in bold_lines {
                page.lines[line]
                    .tokens
                    .iter_mut()
                    .for_each(|word| word.is_bold = true);
            }
            assert_eq!(marked(&page).len(), expected_lines, "{drawing}");
        }
    }

    #[test]
    fn marks_a_three_column_x_table_stored_by_column() {
        let mut page = page(
            "\
Medication          Take      Do not take
Metformin 500 mg    X
Ibuprofen 400 mg              X",
        );
        // Store each column as its own sequence of lines.
        let mut col1 = Vec::new();
        let mut col2 = Vec::new();
        let mut col3 = Vec::new();
        for line in page.lines {
            let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
            for word in line.tokens {
                if word.bounds.left < 90.0 {
                    a.push(word);
                } else if word.bounds.left < 140.0 {
                    b.push(word);
                } else {
                    c.push(word);
                }
            }
            if !a.is_empty() {
                col1.push(extraction::Line {
                    tokens: a,
                    quarter_turns: 0,
                });
            }
            if !b.is_empty() {
                col2.push(extraction::Line {
                    tokens: b,
                    quarter_turns: 0,
                });
            }
            if !c.is_empty() {
                col3.push(extraction::Line {
                    tokens: c,
                    quarter_turns: 0,
                });
            }
        }
        page.lines = col1.into_iter().chain(col2).chain(col3).collect();
        assert_eq!(find(&page).len(), 1);
    }

    #[test]
    fn ends_at_the_next_heading() {
        let mut page = page(
            "\
Take                Do not take
Metformin 500 mg    Ibuprofen 400 mg
Iron                Aspirin
Appointments
Call your clinic on Monday",
        );
        for line in [0, 3] {
            let words = page.lines[line].tokens.iter_mut();
            words.for_each(|word| word.is_bold = true);
        }
        assert_eq!(marked(&page), ["Take", "Metformin", "Iron"]);

        let mut larger = page_with_two_column_follow_up();
        for word in &mut larger.lines[3].tokens {
            word.bounds.top += 2.0;
        }
        assert_eq!(marked(&larger), ["Take", "Metformin", "Iron"]);
    }

    fn page_with_two_column_follow_up() -> Page {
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
        page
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
    fn does_not_mark_a_heading_in_the_middle_beside_its_list() {
        // The PDF stores the heading first, although it stands lower than the first medicine.
        for lines in [2, 3] {
            let names = ["Ibuprofen", "Naproxen", "Aspirin"];
            let list: Vec<String> = names[..lines]
                .iter()
                .map(|name| format!("       {name}"))
                .collect();
            let mut page = page(&format!("STOP\n{}", list.join("\n")));
            let height = (page.lines[1].tokens[0].bounds.bottom
                + page.lines[lines].tokens[0].bounds.bottom)
                / 2.0;
            let heading = &mut page.lines[0].tokens[0].bounds;
            (heading.bottom, heading.top) = (height, height + 9.0);
            assert_eq!(marked(&page), [""; 0], "{lines}");
        }
    }

    #[test]
    fn does_not_mark_a_column_of_dates() {
        for drawing in [
            "\
Medicine            Dose       When to take      Stop date
Amoxicillin         500 mg     3 times a day     June 10
Metformin           500 mg     2 times a day     Keep taking",
            "\
Medicine            Take          Start date     Stop date
Amoxicillin         3 times       June 1         June 10",
            "\
Medicine            How to take       Date stopped
Ibuprofen           As needed         June 1",
        ] {
            let mut page = page(drawing);
            assert_eq!(marked(&page), [""; 0], "{drawing}");
            let words = page.lines[0].tokens.iter_mut();
            words.for_each(|word| word.is_bold = true);
            assert_eq!(marked(&page), [""; 0], "bold: {drawing}");
        }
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
Do not drive        Ask your doctor before driving
Walking             As tolerated",
            "\
Do not take         Why
Ibuprofen           It can hurt your kidneys
Naproxen            It can hurt your kidneys",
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
        let whole = "Printed June 1\n\nYour medicines\nDo not take:\nIbuprofen\nNaproxen\n\nJane Doe            Page 1";
        for order in [[0, 1, 2, 3, 4, 5], [5, 0, 1, 2, 3, 4], [1, 2, 3, 4, 5, 0]] {
            assert_eq!(marked(&stored_as(whole, &order)), [""; 0], "{order:?}");
        }
        // A rotated stamp elsewhere on the page does not make an upright heading sideways.
        let mut stamped = page(LISTS);
        stamped.lines.push(extraction::Line {
            tokens: vec![extraction::Token {
                text: "CONFIDENTIAL".into(),
                bounds: Bounds {
                    left: 10.0,
                    bottom: 100.0,
                    right: 19.0,
                    top: 180.0,
                },
                hidden: false,
                is_bold: false,
                may_be_apart: false,
            }],
            quarter_turns: 1,
        });
        assert!(find(&stamped).is_empty());
    }
}
