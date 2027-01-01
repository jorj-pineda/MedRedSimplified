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

/// How many lines a page can repeat at its top or its bottom, such as the hospital and the patient.
const MOST_RUNNING_ROWS: usize = 4;

/// How the heading of another list starts, if it is bold or plain.
const NEXT_LISTS: [&str; 3] = ["keep taking", "continue taking", "start taking"];

/// The whole heading of another list, if it is bold or plain.
const WHOLE_NEXT_LISTS: [&str; 3] = [
    "medicines to take",
    "medications to take",
    "medicines to keep taking",
];

/// A bold line with one of these words, without a number and with only one column, starts another section. Other bold lines
/// can be the names of medicines.
const SECTION_WORDS: &str = "keep continue continued start resume results appointments appointment \
    follow followup activity diet visits allergies";

/// These can also be in the title of a page, such as "Your hospital visit" or "Lakeside Care Center".
const SECTION_OR_TITLE_WORDS: &str = "call care change changed new your tests instructions";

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
        // A larger single-cell heading starts a new section. A same-size bold row in the left
        // column can be a medicine name, so it does not end the outline.
        let is_new_heading = next.len() == 1
            && next[0].area.left < split
            && height(&next[0].area) > 1.1 * height(&first[0].area);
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

/// Lists at the top of a page whose warning heading ended on an earlier page.
pub fn continued(pages: &[Page]) -> Vec<Vec<Bounds>> {
    let mut found = vec![Vec::new(); pages.len()];
    for quarter_turns in 0..4 {
        let mut open: Option<OpenWarning> = None;
        let all_rows: Vec<_> = pages.iter().map(|page| rows(page, quarter_turns)).collect();
        // The middle of the text on all pages, because one page can be short.
        let areas = all_rows.iter().flatten().flatten().map(|cell| cell.area);
        let middle = areas
            .reduce(union)
            .map_or(0.0, |text| (text.top + text.bottom) / 2.0);
        for (page_index, page) in pages.iter().enumerate() {
            let rows =
                &all_rows[page_index][without_running_rows(page, &all_rows, page_index, middle)];
            // A page with only a picture does not end the list.
            if rows.is_empty() {
                continue;
            }
            let body_slice = &rows[body_rows(rows)];
            let mut count = 0;
            let mut start = 0;
            let mut carried_to_bottom = None;
            if let Some(carried) = open {
                match continues_until(page, body_slice, carried, &mut count) {
                    Ok(Some((end, updated))) => {
                        let cells = body_slice[..=end].iter().flatten();
                        if let Some(area) = cells.map(|cell| cell.on_page).reduce(union)
                            && !found[page_index].contains(&area)
                        {
                            found[page_index].push(area);
                        }
                        start = end + 1;
                        if start == body_slice.len() {
                            carried_to_bottom = Some(updated);
                        }
                    }
                    Ok(None) => {}
                    Err(()) => {
                        if let Some(all) = all_text(page)
                            && !found[page_index].contains(&all)
                        {
                            found[page_index].push(all);
                        }
                        open = None;
                        continue;
                    }
                }
            }
            if let Some(updated) = carried_to_bottom {
                open = Some(updated);
                continue;
            }
            open = match open_at_bottom(page, body_slice, start, &mut count) {
                Ok(active) => active,
                Err(()) => {
                    if let Some(all) = all_text(page)
                        && !found[page_index].contains(&all)
                    {
                        found[page_index].push(all);
                    }
                    None
                }
            };
        }
    }
    found
}

/// The rows of a page without the lines that its neighbors have in the same place, and without the
/// lines above or below a page number.
///
/// At the top, a repeated heading of a list stays, because pages 2 and 3 can both start with "Lab
/// results". At the bottom, "In an emergency, call 911" is a footer if both pages have it.
fn without_running_rows(
    page: &Page,
    all: &[Vec<Vec<Cell>>],
    index: usize,
    middle: f32,
) -> Range<usize> {
    let rows = &all[index];
    let neighbors = [index.checked_sub(1), Some(index + 1)];
    let neighbors: Vec<_> = neighbors
        .into_iter()
        .flatten()
        .filter_map(|page| all.get(page))
        .collect();
    let most = MOST_RUNNING_ROWS.min(rows.len());
    let top = (0..most).take_while(|place| {
        let row = &rows[*place];
        has_page_number(row)
            || !is_list_heading(page, row)
                && neighbors
                    .iter()
                    .any(|other| other.get(*place).is_some_and(|other| repeats(row, other)))
    });
    let bottom = (1..=most).take_while(|place| {
        let row = &rows[rows.len() - place];
        has_page_number(row)
            || neighbors.iter().any(|other| {
                let other = other.len().checked_sub(*place).map(|place| &other[place]);
                other.is_some_and(|other| repeats(row, other))
            })
    });
    let (top, bottom) = (top.count(), bottom.count());
    // A page number belongs to the nearer end.
    let is_upper = |row: &[Cell]| row[0].area.top >= middle;
    let numbered_top =
        (0..most).rfind(|place| is_upper(&rows[*place]) && has_page_number(&rows[*place]));
    let numbered_bottom = (1..=most).rfind(|place| {
        let row = &rows[rows.len() - place];
        !is_upper(row) && has_page_number(row)
    });
    let start = top.max(numbered_top.map_or(0, |place| place + 1));
    let end = rows.len() - bottom.max(numbered_bottom.unwrap_or(0));
    start..end.max(start)
}

/// Whether two pages have the same line in the same place.
fn repeats(row: &[Cell], other: &[Cell]) -> bool {
    let (a, b) = (&row[0].area, &other[0].area);
    (a.top - b.top).abs() <= height(a)
        && row.len() == other.len()
        && row.iter().zip(other).all(|(a, b)| a.text == b.text)
}

/// "Do not take", "Keep taking", and "Medicines:". "Patient:" with a name beside it is not one.
fn is_list_heading(page: &Page, row: &[Cell]) -> bool {
    row.last().is_some_and(|cell| cell.text.ends_with(':'))
        || row
            .iter()
            .any(|cell| has_warning(cell) || names_a_section(page, row, cell, SECTION_WORDS))
}

/// "Page 2", "Ana Rivera, page 2 of 3", "2 / 3", and "2" alone, but not "see page 3".
fn has_page_number(row: &[Cell]) -> bool {
    row.iter().any(|cell| {
        let words: Vec<String> = words(&cell.text).filter(|word| !word.is_empty()).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let is_number = |word: &str| word.chars().all(|c| c.is_ascii_digit());
        let starts = matches!(words[..], ["page", number, ..] if is_number(number));
        let has_count = words.windows(4).any(|part| {
            matches!(part, ["page", number, "of", count] if is_number(number) && is_number(count))
        });
        let is_alone = row.len() == 1
            && words.iter().all(|word| *word == "of" || is_number(word))
            && words.first().is_some_and(|word| is_number(word));
        starts || has_count || is_alone
    })
}

#[derive(Clone, Copy)]
struct OpenWarning {
    /// "1. Do not take:", so "2. Keep taking:" ends the list.
    is_numbered: bool,
    item_height: Option<f32>,
    item_has_marker: bool,
    column: Bounds,
}

fn all_text(page: &Page) -> Option<Bounds> {
    page.lines
        .iter()
        .flat_map(|line| &line.tokens)
        .map(|word| word.bounds)
        .reduce(union)
}

fn leftmost(row: &[Cell]) -> &Cell {
    row.iter()
        .min_by(|a, b| a.area.left.total_cmp(&b.area.left))
        .unwrap_or(&row[0])
}

fn body_rows(rows: &[Vec<Cell>]) -> Range<usize> {
    let has_page = |edge: usize| {
        rows[edge]
            .iter()
            .any(|cell| has_word(&cell.text, PAGE_WORDS))
    };
    if rows.len() >= 3 {
        let mut range = body(rows);
        // On a 3-row page whose sole interior row is a larger warning heading, keep row 0 unless
        // it is an explicit page header so the heading can still compare its size with row 0.
        if rows.len() == 3 && range.start == 1 && !has_page(0) && rows[1].iter().any(has_warning) {
            range.start = 0;
        }
        return range;
    }
    if rows.len() < 2 || gap(&leftmost(&rows[0]).area, &leftmost(&rows[1]).area) <= WIDEST_LIST_GAP
    {
        return 0..rows.len();
    }
    if has_page(0) {
        1..2
    } else if has_page(1) {
        0..1
    } else {
        0..2
    }
}

fn is_numbered(text: &str) -> bool {
    let first = text.trim_start_matches('(').chars().next();
    has_marker(text) && first.is_some_and(|c| c.is_ascii_digit())
}

/// Whether the words name another section. "Keep taking" does without bold text too. The bold words
/// count only alone in a row, because "Medicine | Instructions" can be the titles of a table.
fn names_a_section(page: &Page, row: &[Cell], cell: &Cell, section_words: &str) -> bool {
    let text = plain(without_marker(&cell.text));
    let starts = |start: &&str| text.starts_with(&format!(" {start} "));
    let is_whole = |name: &&str| text == format!(" {name} ");
    let is_next_list = NEXT_LISTS.iter().any(starts) || WHOLE_NEXT_LISTS.iter().any(is_whole);
    is_short(cell)
        && !has_digit(&cell.text)
        && (is_next_list
            || row.len() == 1 && is_bold(page, cell) && has_word(&cell.text, section_words))
}

fn has_marker(text: &str) -> bool {
    without_marker(text).len() < text.trim_start().len()
}

fn is_column_heading_row(row: &[Cell], heading: &Cell) -> bool {
    row.iter().any(|other| {
        !std::ptr::eq(other, heading)
            && is_short(other)
            && !has_digit(&other.text)
            && (other.text.ends_with(':') || has_word(&other.text, OTHER_LISTS))
    })
}

fn is_status_badge_row(row: &[Cell], cell: &Cell, heading: &Cell) -> bool {
    if heading.text.ends_with(':') || is_column_heading_row(row, cell) {
        return false;
    }
    let single_word = without_marker(&heading.text).split(' ').count() <= 1;
    let sibling_has_digit = row
        .iter()
        .any(|other| !std::ptr::eq(other, cell) && has_digit(&other.text));
    single_word || sibling_has_digit
}

fn warning_heading_row(
    page: &Page,
    body_slice: &[Vec<Cell>],
    index: usize,
    count: &mut usize,
) -> Result<Option<(usize, OpenWarning)>, ()> {
    let row = &body_slice[index];
    for cell in row {
        let (heading_end, wrapped);
        let heading = if has_warning(cell) {
            heading_end = index;
            cell
        } else if index + 1 < body_slice.len()
            && let Some(combined) = wrapped_heading(page, body_slice, index, cell)
        {
            heading_end = index + 1;
            wrapped = combined;
            &wrapped
        } else {
            continue;
        };
        *count += 1;
        if *count > MOST_HEADINGS {
            return Err(());
        }
        // In a multi-cell row, reject row status badges such as "STOP | Aspirin 81 mg",
        // while keeping genuine headings beside another column (e.g. "Do not take: | Notes").
        let is_multi_heading = row.len() > 1 && is_column_heading_row(row, cell);
        if row.len() > 1 && is_status_badge_row(row, cell, heading) {
            continue;
        }
        let line_height = height(&cell.area);
        let is_widowed = heading_end + 1 == body_slice.len();
        let stands = if is_widowed {
            let larger_than_above =
                index > 0 && line_height > 1.1 * height(&leftmost(&body_slice[index - 1]).area);
            heading.text.ends_with(':') || is_bold(page, cell) || larger_than_above
        } else {
            stands_out(page, body_slice, heading_end, heading, line_height)
        };
        let text = plain(without_marker(&heading.text));
        let is_about_medicines = ABOUT_MEDICINES.iter().any(|start| text.starts_with(start));
        if has_marker(&heading.text) && !heading.text.ends_with(':') && !stands {
            continue;
        }
        if !stands && !is_about_medicines && !is_multi_heading {
            continue;
        }
        let item = body_slice.get(heading_end + 1).map(|row| leftmost(row));
        let open = OpenWarning {
            is_numbered: is_numbered(&heading.text),
            item_height: item.map(|cell| height(&cell.area)),
            item_has_marker: item.is_some_and(|cell| has_marker(&cell.text)),
            column: list_area(body_slice, index, heading),
        };
        return Ok(Some((heading_end, open)));
    }
    Ok(None)
}

fn cell_is_section_heading(
    page: &Page,
    body_slice: &[Vec<Cell>],
    index: usize,
    cell: &Cell,
    open: OpenWarning,
) -> bool {
    let is_next_number = open.is_numbered && is_numbered(&cell.text);
    if !is_short(cell)
        || (has_marker(&cell.text) && !is_next_number)
        || has_warning(cell)
        || (index + 1 < body_slice.len()
            && wrapped_heading(page, body_slice, index, cell).is_some())
    {
        return false;
    }
    let cell_height = height(&cell.area);
    let larger = match open.item_height {
        Some(item) => cell_height > 1.1 * item,
        None => {
            index + 1 < body_slice.len()
                && cell_height > 1.1 * height(&leftmost(&body_slice[index + 1]).area)
        }
    };
    cell.text.ends_with(':')
        || larger
        || names_a_section(page, &body_slice[index], cell, SECTION_WORDS)
        || names_a_section(page, &body_slice[index], cell, SECTION_OR_TITLE_WORDS)
}

fn is_section_heading(
    page: &Page,
    body_slice: &[Vec<Cell>],
    index: usize,
    open: OpenWarning,
) -> bool {
    let row = &body_slice[index];
    if row.len() == 1 {
        return cell_is_section_heading(page, body_slice, index, &row[0], open);
    }
    // On a two-column page, only a non-warning heading in the same column closes the warning.
    row.iter().any(|cell| {
        shares_a_column(&cell.area, &open.column)
            && cell_is_section_heading(page, body_slice, index, cell, open)
    })
}

fn ends_bulleted_list(body_slice: &[Vec<Cell>], r: usize, open: OpenWarning) -> bool {
    let prev = leftmost(&body_slice[r - 1]);
    let curr = leftmost(&body_slice[r]);
    open.item_has_marker && !has_marker(&curr.text) && gap(&prev.area, &curr.area) > WIDEST_LIST_GAP
}

fn continues_until(
    page: &Page,
    body_slice: &[Vec<Cell>],
    mut open: OpenWarning,
    count: &mut usize,
) -> Result<Option<(usize, OpenWarning)>, ()> {
    if warning_heading_row(page, body_slice, 0, count)?.is_some()
        || is_section_heading(page, body_slice, 0, open)
    {
        return Ok(None);
    }
    let first = leftmost(&body_slice[0]);
    if open.item_height.is_none() {
        open.item_height = Some(height(&first.area));
        open.item_has_marker = has_marker(&first.text);
    }
    let mut end = 0;
    for r in 1..body_slice.len() {
        let prev = leftmost(&body_slice[r - 1]);
        let curr = leftmost(&body_slice[r]);
        if gap(&prev.area, &curr.area) > WIDEST_ROW_GAP
            || ends_bulleted_list(body_slice, r, open)
            || warning_heading_row(page, body_slice, r, count)?.is_some()
            || is_section_heading(page, body_slice, r, open)
        {
            break;
        }
        end = r;
    }
    Ok(Some((end, open)))
}

fn open_at_bottom(
    page: &Page,
    body_slice: &[Vec<Cell>],
    start: usize,
    count: &mut usize,
) -> Result<Option<OpenWarning>, ()> {
    let mut active: Option<OpenWarning> = None;
    let mut r = start;
    while r < body_slice.len() {
        if let Some((heading_end, opened)) = warning_heading_row(page, body_slice, r, count)? {
            active = Some(opened);
            r = heading_end + 1;
            continue;
        }
        if let Some(current) = active {
            let prev = leftmost(&body_slice[r - 1]);
            let curr = leftmost(&body_slice[r]);
            if gap(&prev.area, &curr.area) > WIDEST_ROW_GAP
                || ends_bulleted_list(body_slice, r, current)
                || is_section_heading(page, body_slice, r, current)
            {
                active = None;
            }
        }
        r += 1;
    }
    Ok(active)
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
            (
                "\
Continue            Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Aspirin
Call your clinic if you have questions about these medicines.",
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
        let mut larger = page(
            "\
Take                Do not take
Metformin 500 mg    Ibuprofen 400 mg
Iron                Aspirin
Appointments
Heart clinic        June 4",
        );
        for line in [0, 3] {
            let words = larger.lines[line].tokens.iter_mut();
            words.for_each(|word| word.is_bold = true);
        }
        for word in &mut larger.lines[3].tokens {
            word.bounds.top += 2.0;
        }
        assert_eq!(marked(&larger), ["Take", "Metformin", "Iron"]);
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

    fn marked_continued(pages: &[Page]) -> Vec<Vec<&str>> {
        let areas = continued(pages);
        pages
            .iter()
            .zip(&areas)
            .map(|(page, areas)| {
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
                    let is_marked = |word: &extraction::Token| {
                        areas.iter().any(|area| is_in(&word.bounds, area))
                    };
                    let count = line.tokens.iter().filter(|word| is_marked(word)).count();
                    assert!(count == 0 || count == line.tokens.len(), "part of a line");
                    if count > 0 {
                        marked.push(&*line.tokens[0].text);
                    }
                }
                marked
            })
            .collect()
    }

    #[test]
    fn marks_a_warning_list_that_continues_on_the_next_page() {
        let pages = vec![
            page("Your medicines\n\nDo not take:\nIbuprofen 400 mg\nNaproxen 250 mg"),
            page("Aspirin 325 mg\nWarfarin 5 mg\n\nKeep taking:\nMetformin 500 mg"),
        ];
        assert_eq!(
            marked_continued(&pages),
            vec![vec![""; 0], vec!["Aspirin", "Warfarin"]]
        );
        let views = page_views(pages);
        assert_eq!(views[0].unread.len(), 0);
        assert_eq!(views[1].unread.len(), 1);
        assert!(!views[1].is_unread && views[1].unread_lines.is_empty());
    }

    #[test]
    fn marks_a_warning_heading_that_lands_alone_at_the_bottom_of_a_page() {
        let pages = [
            page("Your medicines\n\nDo not take:"),
            page("Ibuprofen 400 mg\nNaproxen 250 mg"),
        ];
        assert_eq!(
            marked_continued(&pages),
            vec![vec![""; 0], vec!["Ibuprofen", "Naproxen"]]
        );
    }

    #[test]
    fn marks_a_warning_list_that_spans_three_pages() {
        let pages = [
            page("Do not take:\nIbuprofen 400 mg"),
            page("Naproxen 250 mg\nAspirin 325 mg"),
            page("Ketorolac 10 mg\n\nKeep taking:\nMetformin 500 mg"),
        ];
        assert_eq!(
            marked_continued(&pages),
            vec![vec![""; 0], vec!["Naproxen", "Aspirin"], vec!["Ketorolac"],]
        );
    }

    #[test]
    fn skips_page_headers_and_footers_around_continued_warning_lists() {
        let pages = [
            page("Do not take:\nIbuprofen 400 mg\n\n\nPage 1 of 2"),
            page("Page 2 of 2\n\n\nAspirin 325 mg"),
        ];
        assert_eq!(marked_continued(&pages), vec![vec![""; 0], vec!["Aspirin"]]);
    }

    #[test]
    fn marks_a_continued_warning_table_with_repeated_column_headers() {
        let pages = [
            page("STOP taking these medicines:\nMedicine        Dose\nIbuprofen       400 mg"),
            page("Medicine        Dose\nAspirin         325 mg"),
        ];
        assert_eq!(
            marked_continued(&pages),
            vec![vec![""; 0], vec!["Medicine", "Aspirin"]]
        );
    }

    #[test]
    fn does_not_mark_the_next_page_when_the_warning_ends_or_repeats() {
        // Repeated warning heading on page 2, then continued without heading on page 3.
        let repeated = [
            page("Do not take:\nIbuprofen 400 mg"),
            page("Do not take (continued):\nAspirin 325 mg"),
            page("Ketorolac 10 mg"),
        ];
        assert_eq!(
            marked_continued(&repeated),
            vec![vec![""; 0], vec![""; 0], vec!["Ketorolac"]]
        );

        // Non-warning heading on page 2 ends the section.
        let new_section = [
            page("Do not take:\nIbuprofen 400 mg"),
            page("Keep taking:\nMetformin 500 mg"),
        ];
        assert_eq!(
            marked_continued(&new_section),
            vec![vec![""; 0], vec![""; 0]]
        );

        // Non-warning heading on page 1 already closed the warning.
        let closed = [
            page("Do not take:\nIbuprofen 400 mg\n\nKeep taking:\nMetformin 500 mg"),
            page("Lisinopril 10 mg"),
        ];
        assert_eq!(marked_continued(&closed), vec![vec![""; 0], vec![""; 0]]);

        // Bulleted instruction at the bottom of page 1 is not a warning heading.
        let bullet_item = [
            page("Activity:\n• Walk 15 minutes a day\n• Do not drive"),
            page("• Eat a low-salt diet"),
        ];
        assert_eq!(
            marked_continued(&bullet_item),
            vec![vec![""; 0], vec![""; 0]]
        );

        // Unbulleted paragraph after a blank line ends a bulleted warning list.
        let prose_after = [
            page(
                "Do not take:\n• Ibuprofen 400 mg\n• Naproxen 250 mg\n\n\nYou were seen in the clinic today for mild back pain.",
            ),
            page("Call the office if your pain gets worse."),
        ];
        assert_eq!(
            marked_continued(&prose_after),
            vec![vec![""; 0], vec![""; 0]]
        );

        // Unbulleted plain instruction in a list is not a warning heading.
        let plain_instruction = [
            page("Activity:\nWalk 15 minutes a day\nDo not drive\nEat a low-salt diet"),
            page("Rest when tired"),
        ];
        assert_eq!(
            marked_continued(&plain_instruction),
            vec![vec![""; 0], vec![""; 0]]
        );

        // Status badge beside a medicine row is not a warning heading.
        let status_table = [
            page("STOP        Aspirin 81 mg       Risk of bleeding"),
            page("CONTINUE    Metformin 500 mg    Twice daily"),
        ];
        assert_eq!(
            marked_continued(&status_table),
            vec![vec![""; 0], vec![""; 0]]
        );

        // Non-warning heading in a two-column layout closes the warning.
        let two_columns = [
            page(
                "\
Do not take:        Your appointment
Ibuprofen 400 mg    May 5 at 2:00 PM
Keep taking:        Bring your list",
            ),
            page("Call the office if you have questions."),
        ];
        assert_eq!(
            marked_continued(&two_columns),
            vec![vec![""; 0], vec![""; 0]]
        );

        // Bulleted instruction above a smaller footer does not open a warning.
        let mut bullet_above_footer =
            page("Activity:\n• Walk 15 minutes\n• Do not drive\n\n\nPage 1 of 2");
        for token in &mut bullet_above_footer.lines[3].tokens {
            token.bounds.top = token.bounds.bottom + 6.0;
        }
        assert_eq!(
            marked_continued(&[bullet_above_footer, page("• Eat a low-salt diet")]),
            vec![vec![""; 0], vec![""; 0]]
        );
    }

    #[test]
    fn keeps_outlining_continued_lists_with_bold_medicine_names_and_large_widowed_headings() {
        // Widowed heading followed by bold medicine name on page 2.
        let mut page2 = page("Ibuprofen\n400 mg every 6 hours");
        page2.lines[0]
            .tokens
            .iter_mut()
            .for_each(|token| token.is_bold = true);
        assert_eq!(
            marked_continued(&[page("Your medicines\n\nDo not take:"), page2]),
            vec![vec![""; 0], vec!["Ibuprofen", "400"]]
        );

        // Plain intro line, then bold medicine name on page 1 and page 2.
        let mut intro_p1 = page("Do not take:\nThese can harm your kidneys.\nIbuprofen\n400 mg");
        intro_p1.lines[2]
            .tokens
            .iter_mut()
            .for_each(|token| token.is_bold = true);
        let mut intro_p2 = page("Naproxen\n250 mg");
        intro_p2.lines[0]
            .tokens
            .iter_mut()
            .for_each(|token| token.is_bold = true);
        assert_eq!(
            marked_continued(&[intro_p1, intro_p2]),
            vec![vec![""; 0], vec!["Naproxen", "250"]]
        );

        // Widowed larger-font heading without colon or bold (e.g., "When to call 911").
        let mut large_widow = page("Your visit\n\nWhen to call 911");
        for token in &mut large_widow.lines[1].tokens {
            token.bounds.top = token.bounds.bottom + 14.0;
        }
        assert_eq!(
            marked_continued(&[large_widow, page("Chest pain\nTrouble breathing")]),
            vec![vec![""; 0], vec!["Chest", "Trouble"]]
        );

        // 3-row page with a larger widowed heading and a footer.
        let mut three_row_widow = page("Your visit\n\n\nWhen to call 911\n\n\nPage 1 of 2");
        for token in &mut three_row_widow.lines[1].tokens {
            token.bounds.top = token.bounds.bottom + 14.0;
        }
        assert_eq!(
            marked_continued(&[three_row_widow, page("Chest pain\nTrouble breathing")]),
            vec![vec![""; 0], vec!["Chest", "Trouble"]]
        );
    }

    #[test]
    fn keeps_outlining_two_column_warning_lists_until_a_same_column_heading() {
        // Two-column warning beside prose opens and continues to page 2 (proving the
        // `two_columns` closing test actually opened Row 0 and closed on Row 2).
        let open_two_columns = [
            page(
                "\
Do not take:        Your appointment
Ibuprofen 400 mg    May 5 at 2:00 PM
Naproxen 250 mg     Bring your list",
            ),
            page("Aspirin 325 mg"),
        ];
        assert_eq!(
            marked_continued(&open_two_columns),
            vec![vec![""; 0], vec!["Aspirin"]]
        );

        // Right-column heading on page 1 does not close a left-column warning.
        let right_heading_p1 = [
            page(
                "\
Do not take:        Your appointment:
Ibuprofen 400 mg    Follow-up:
Naproxen 250 mg     May 5 at 2:00 PM",
            ),
            page("Aspirin 325 mg"),
        ];
        assert_eq!(
            marked_continued(&right_heading_p1),
            vec![vec![""; 0], vec!["Aspirin"]]
        );

        // Right-column heading on page 2 does not close a single-column warning from page 1.
        let right_heading_p2 = [
            page("Do not take:\nIbuprofen 400 mg"),
            page(
                "\
Aspirin 325 mg      Notes:
Warfarin 5 mg       Risk of bleeding",
            ),
        ];
        assert_eq!(
            marked_continued(&right_heading_p2),
            vec![vec![""; 0], vec!["Aspirin", "Warfarin"]]
        );

        // Multi-cell heading beside a date or short label opens and continues to page 2.
        let beside_date = [
            page("Do not take:        Updated 03/04/2026\nIbuprofen 400 mg"),
            page("Aspirin 325 mg"),
        ];
        assert_eq!(
            marked_continued(&beside_date),
            vec![vec![""; 0], vec!["Aspirin"]]
        );

        let beside_why = [
            page("Do not take:        Why\nIbuprofen 400 mg    Risk of bleeding"),
            page("Aspirin 325 mg      Risk of bleeding"),
        ];
        assert_eq!(
            marked_continued(&beside_why),
            vec![vec![""; 0], vec!["Aspirin"]]
        );

        // Bold status badge beside a medicine row still does not open a warning.
        let mut bold_badge = page("STOP        Aspirin 81 mg       Risk of bleeding");
        bold_badge.lines[0].tokens[0].is_bold = true;
        assert_eq!(
            marked_continued(&[bold_badge, page("CONTINUE    Metformin 500 mg")]),
            vec![vec![""; 0], vec![""; 0]]
        );
    }

    /// Makes the words of a line bold.
    fn bold(mut page: Page, line: usize) -> Page {
        for token in &mut page.lines[line].tokens {
            token.is_bold = true;
        }
        page
    }

    #[test]
    fn skips_lines_that_pages_repeat_and_lines_beside_a_page_number() {
        let medicines = [
            "Do not take:\n• Ibuprofen 400 mg\n• Naproxen 250 mg",
            "• Aspirin 325 mg\n• Warfarin 5 mg\n• Ketorolac 10 mg",
        ];
        for (top, bottom) in [
            ("", "\n\n\nLakeside Hospital, 12 Shore Road\nPage # of 2"),
            ("", "\n\n\n#"),
            ("Discharge Instructions\n\n", ""),
            ("Lakeside Hospital\nAna Rivera   Page # of 2\n\n\n\n\n", ""),
            ("Lakeside Hospital\nAna Rivera   Page # of 2\n", ""),
            ("Lakeside Hospital\n\n\n\n\n", "\n\n\n# of 2"),
            ("#\n\n\n\n\n", ""),
            (
                "Patient:   Ana Rivera   MRN:   100200\n",
                "\n\n\nPage # of 2",
            ),
            ("", "\n\n\nLakeside Hospital\nIn an emergency, call 911"),
            ("One\nTwo\nAna Rivera, page # of 2\n", ""),
        ] {
            let pages = [1, 2].map(|number| {
                let drawing = format!("{top}{}{bottom}", medicines[number - 1]);
                page(&drawing.replace('#', &number.to_string()))
            });
            let found = marked_continued(&pages);
            // The first word is the bullet.
            assert_eq!(found, [vec![""; 0], vec!["•"; 3]], "{top}{bottom}");
        }

        // Only page 2 has a header.
        let pages = [
            page(medicines[0]),
            page("Lakeside Hospital\nPage 2 of 2\nAspirin 325 mg"),
        ];
        assert_eq!(marked_continued(&pages)[1], ["Aspirin"]);

        // A short page has its number near both ends.
        let long = format!(
            "Rest and drink water.\nWalk each day.\nSleep well.\n\n{}",
            medicines[0]
        );
        let pages = [
            page(&long),
            page("Lakeside Hospital\nAna Rivera\nPage 2 of 2\nAspirin 325 mg"),
        ];
        assert_eq!(marked_continued(&pages)[1], ["Aspirin"]);

        // An item can name a page.
        let pages = [
            page("Do not take:\nIbuprofen 400 mg"),
            page("Aspirin 325 mg\nNaproxen 250 mg (see page 3)\nWarfarin 5 mg\nKetorolac 10 mg"),
        ];
        assert_eq!(marked_continued(&pages)[1].len(), 4);

        // A page with only its number does not end the list.
        let pages = [
            page("Do not take:\nIbuprofen 400 mg"),
            page("Page 2 of 3"),
            page("Aspirin 325 mg"),
        ];
        assert_eq!(marked_continued(&pages)[2], ["Aspirin"]);

        // A heading that both pages repeat is not a page header.
        let pages = [
            page("Do not take:\nIbuprofen 400 mg"),
            page("Do not take:\nNaproxen 250 mg"),
            page("Aspirin 325 mg"),
        ];
        assert_eq!(marked_continued(&pages)[2], ["Aspirin"]);
    }

    #[test]
    fn ends_at_bold_plain_and_numbered_section_headings() {
        let none = vec![""; 0];
        let list = "Do not take:\nIbuprofen 400 mg";
        let keep = "Medicines to keep taking\nMetformin 500 mg\nLisinopril 10 mg";
        for next in [
            bold(page(keep), 0),
            page(keep),
            page("Keep taking\nMetformin 500 mg"),
            bold(page("Lab results\nPotassium 4.1"), 0),
            bold(page("Follow-up\nSee Dr. Vale in 2 weeks"), 0),
            bold(page("When to call your doctor\nFever"), 0),
            bold(page("Your medicines\nMetformin 500 mg"), 0),
            page("CONTINUE taking these medications\nMetformin 500 mg"),
        ] {
            assert_eq!(marked_continued(&[page(list), next])[1], none);
        }

        let first = page("Do not take\nIbuprofen 400 mg\nKeep taking\nMetformin 500 mg");
        let first = bold(bold(first, 0), 2);
        assert_eq!(
            marked_continued(&[first, page("Lisinopril 10 mg")])[1],
            none
        );

        let first = "1. Do not take:\nIbuprofen 400 mg\n2. Keep taking:\nMetformin 500 mg";
        let pages = [page(first), page("Lisinopril 10 mg")];
        assert_eq!(marked_continued(&pages)[1], none);

        // Two pages can start with the same section.
        let results = || bold(page("Lab results\nPotassium 4.1"), 0);
        let pages = [page(list), results(), results()];
        let found = marked_continued(&pages);
        assert_eq!(found, [none.clone(), none.clone(), none.clone()]);

        // The titles of a table do not end the list.
        for titles in [
            "Medicine        Instructions",
            "Medicine        What changed        Why",
            "Your medicine        Dose        Why",
        ] {
            let first = format!("STOP taking these medicines\n{titles}\nIbuprofen       400 mg");
            let next = format!("{titles}\nAspirin         325 mg");
            let pages = [bold(bold(page(&first), 0), 1), bold(page(&next), 0)];
            assert!(marked_continued(&pages)[1].contains(&"Aspirin"), "{titles}");
        }

        // A bold name of a medicine does not end the list.
        let pages = [page(list), bold(page("Naproxen\n250 mg"), 0)];
        assert_eq!(marked_continued(&pages)[1], ["Naproxen", "250"]);
    }

    #[test]
    fn fails_safe_when_a_page_has_too_many_warning_headings() {
        let many = (0..MOST_HEADINGS + 10)
            .map(|_| "Do not take:")
            .collect::<Vec<_>>()
            .join("\n");
        let areas = continued(&[page(&many), page("Aspirin 325 mg")]);
        assert_eq!(areas[0].len(), 1);
    }
}
