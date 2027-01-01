//! Finds tables that the PDF stores column by column.
//!
//! The app shows the text in the order that the PDF stores it. It then shows all names of such a
//! table, and after them all doses or results: "Sodium", "Potassium", "138", "5.9 H". Nothing tells
//! which result belongs to which test. The app does not put the rows together, because the lines of
//! two lists can stand beside each other by chance. It marks the table, and the person must read it on
//! the page itself.

use std::ops::RangeInclusive;

use extraction::{Bounds, Page};

use crate::segments::has_word;
use crate::time_tables::{
    AMOUNTS, Cell, WIDEST_LINE_GAP, WIDEST_ROW_GAP, bottom, height, middle, rows, top, union,
};
use crate::wrapped_cells::{NAMES, RESULTS};

/// What the headings of a table with medicines say, like `NAMES` and `RESULTS` for lab results.
const MEDICINES: &str = "medicine medicines medication medications drug drugs";
const DOSES: &str = "dose doses amount strength often frequency when how instructions directions";

/// A longer cell is a sentence, such as "2 times a day with food".
const MOST_WORDS: usize = 4;

/// A name can have three lines, and the other cells of its row only one.
const MOST_LINES_BETWEEN: usize = 2;

/// The lines of the last instructions can stand this far apart, compared with the height of the text.
const WIDEST_INSTRUCTION_GAP: f32 = 1.2;

/// The lines of two paragraphs beside each other are longer than most names.
const MOST_NAME_WORDS: usize = 6;

/// More columns say nothing new. This keeps very wide rows fast.
const MOST_COLUMNS: usize = 30;

/// Where the tables are, with their headings.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut found = Vec::new();
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        let mut stored: Vec<&Cell> = rows.iter().flatten().collect();
        stored.sort_by_key(|cell| place(cell));
        let mut start = 0;
        while start < rows.len() {
            let mut end = start;
            let mut has_values = false;
            let mut stands_apart = false;
            while let Some((next, values)) = next_row(&rows, end) {
                stands_apart |= gap(&rows[end], &rows[next]) > WIDEST_LINE_GAP;
                end = next;
                has_values |= values;
            }
            if end == start {
                start += 1;
                continue;
            }
            // The headings can be one line above the columns.
            let has_headings_above =
                start > 0 && rows[start - 1].len() > 1 && is_near(&rows[start - 1], &rows[start]);
            let first = start - usize::from(has_headings_above);
            // Lines that stand close together can also be the lines of one row.
            let has_headings = is_heading(&rows[start])
                || has_headings_above && stands_apart && is_heading(&rows[start - 1]);
            let names = rows[start..=end]
                .iter()
                .filter_map(|row| from_left(row).first().copied());
            if has_values || has_headings && has_names(names) {
                let places = || rows[start..=end].iter().flatten().map(place);
                let between =
                    places().min().unwrap_or_default()..=places().max().unwrap_or_default();
                let cells: Vec<&Cell> = rows[first..=end].iter().flatten().collect();
                let all = stored.iter().copied();
                let is_table =
                    has_headings || has_names(all.filter(|cell| between.contains(&place(cell))));
                if is_table {
                    let has_headings = has_headings_above || has_headings;
                    found.extend(whole_table(&stored, between, &cells, has_headings));
                }
            }
            start = end + 1;
        }
        let headings = rows.iter().filter(|row| is_heading(row));
        found.extend(headings.filter_map(|headings| {
            let between = below_headings(&stored, headings)?;
            let headings: Vec<&Cell> = headings.iter().collect();
            whole_table(&stored, between, &headings, true)
        }));
    }
    joined(found)
}

/// Where the PDF stores the cell.
fn place(cell: &Cell) -> (usize, usize) {
    (cell.line, cell.tokens.start)
}

/// The area of a table, if the PDF stores these `cells` of it by column.
///
/// The other cells can be on other lines and do not have to line up with these. But what the PDF
/// stores `between` the columns belongs to the table, and so does the text before and after it that
/// stands beside the table.
fn whole_table(
    stored: &[&Cell],
    between: RangeInclusive<(usize, usize)>,
    cells: &[&Cell],
    has_headings: bool,
) -> Option<Bounds> {
    let mut table = cells.iter().map(|cell| cell.area).reduce(union)?;
    let mut on_page = cells.iter().map(|cell| cell.on_page).reduce(union)?;
    let mut add = |table: &mut Bounds, cell: &Cell| {
        *table = union(*table, cell.area);
        on_page = union(on_page, cell.on_page);
    };
    let start = stored.partition_point(|cell| place(cell) < *between.start());
    let end = stored.partition_point(|cell| place(cell) <= *between.end());
    for cell in &stored[start..end] {
        add(&mut table, cell);
    }
    let is_beside =
        |table: &Bounds, cell: &Cell| (table.bottom..=table.top).contains(&middle(&cell.area));
    // The last column can end below the other ones. Text below the names is the next paragraph, or
    // the rest of the last name if the PDF stores the names last.
    let names_end = names_end(cells.iter().chain(&stored[start..end]).copied());
    let ends_with_names = stored[end - 1].area.left < names_end;
    let most_below_names = if ends_with_names {
        MOST_LINES_BETWEEN
    } else {
        0
    };
    let mut lines_below_names = 0;
    for cell in &stored[end..] {
        if !is_beside(&table, cell) {
            let is_below_names = cell.area.left < names_end;
            lines_below_names += usize::from(is_below_names);
            let widest = if is_below_names {
                WIDEST_LINE_GAP
            } else {
                WIDEST_INSTRUCTION_GAP
            };
            let is_below = middle(&cell.area) < table.bottom;
            let gap = (table.bottom - cell.area.top) / height(&cell.area);
            if !is_below || gap > widest || lines_below_names > most_below_names {
                break;
            }
        }
        add(&mut table, cell);
    }
    // The headings can have more than one line, or stand between two lines of each other.
    let mut lines_above = 0;
    for cell in stored[..start].iter().rev() {
        if !is_beside(&table, cell) {
            let gap = (cell.area.bottom - table.top) / height(&cell.area);
            let is_above = middle(&cell.area) > table.top && gap <= WIDEST_ROW_GAP;
            if has_headings || !is_above || !is_short(cell) || lines_above == MOST_LINES_BETWEEN {
                break;
            }
            lines_above += 1;
        }
        add(&mut table, cell);
    }
    Some(on_page)
}

/// Text that starts on the left of this place is below the names, not below the second column. It is
/// in the middle between the two, because the lines of a centered cell do not start below each other.
fn names_end<'a>(cells: impl Iterator<Item = &'a Cell> + Clone) -> f32 {
    let lefts = cells.clone().map(|cell| cell.area.left);
    let left = lefts.clone().fold(f32::MAX, f32::min);
    let names = cells.filter(|cell| cell.area.left < left + height(&cell.area));
    let end = names.map(|cell| cell.area.right).fold(left, f32::max);
    let next = lefts.filter(|left| *left >= end).reduce(f32::min);
    next.map_or(end, |next| (end + next) / 2.0)
}

/// The table with these headings, if the PDF stores it by column. The cells of a row can have
/// different heights, so this needs no cells beside each other. It follows the cells in the order
/// that the PDF stores them, down one column and then down the next one. The result is where the PDF
/// stores the table.
fn below_headings(stored: &[&Cell], headings: &[Cell]) -> Option<RangeInclusive<(usize, usize)>> {
    struct Column<'a> {
        heading: usize,
        cells: Vec<&'a Cell>,
        has_rows: bool,
    }
    let heading_of = |cell: &Cell| {
        let mut above = headings.iter().enumerate().filter(|(_, heading)| {
            heading.area.left < cell.area.right && cell.area.left < heading.area.right
        });
        let (index, _) = above.next()?;
        // Text below more than one heading is not in a column.
        above.next().is_none().then_some(index)
    };
    let is_heading = |cell: &Cell| headings.iter().any(|heading| std::ptr::eq(heading, cell));
    let start = stored.iter().position(|cell| is_heading(cell))?;
    let mut columns: Vec<Column> = Vec::new();
    let mut lowest = bottom(headings);
    let mut end = place(stored[start]);
    let mut has_cells_between_headings = false;
    let mut below_names = None;
    for (index, &cell) in stored.iter().enumerate().skip(start) {
        if is_heading(cell) {
            has_cells_between_headings |= !columns.is_empty();
            continue;
        }
        let Some(heading) = heading_of(cell) else {
            break;
        };
        let gap_below = |bottom: f32| (bottom - cell.area.top) / height(&cell.area);
        let is_first_column = columns.len() < 2;
        // Text below the table can also be a paragraph that starts below the names.
        if !is_first_column && middle(&cell.area) < lowest {
            let table = headings.iter().chain(stored[start..index].iter().copied());
            let names_end = *below_names.get_or_insert_with(|| names_end(table));
            if cell.area.left < names_end {
                break;
            }
        }
        match columns.last_mut() {
            Some(column) if column.heading == heading => {
                let last = column.cells[column.cells.len() - 1];
                let gap = gap_below(last.area.bottom);
                let is_below = middle(&cell.area) < middle(&last.area);
                // Long instructions can keep two names far apart.
                let is_near = is_first_column || gap <= WIDEST_ROW_GAP || gap_below(lowest) < 0.0;
                if !is_below || !is_near {
                    break;
                }
                column.cells.push(cell);
                column.has_rows |= gap > WIDEST_LINE_GAP;
            }
            // The next column starts beside the ones before it. In a table that the PDF stores by
            // row, the next name is below them.
            last => {
                let is_beside = match last {
                    Some(_) => gap_below(lowest) < 0.0,
                    None => middle(&cell.area) < lowest,
                };
                if !is_beside || columns.iter().any(|column| column.heading == heading) {
                    break;
                }
                columns.push(Column {
                    heading,
                    cells: vec![cell],
                    has_rows: false,
                });
            }
        }
        lowest = lowest.min(cell.area.bottom);
        end = place(cell);
    }
    // Cells of one row can also have more than one line. Then the lines stand close together, and
    // the PDF stores the headings together. The names of a table can stand as close, but one name
    // does not have so many lines.
    let has_rows = columns.iter().any(|column| column.has_rows);
    let is_whole = |column: &&Column| {
        let is_long = has_rows && column.cells.len() > 1 + MOST_LINES_BETWEEN;
        column.cells.len() > 1 && (column.has_rows || is_long || has_cells_between_headings)
    };
    let is_table = columns.iter().filter(is_whole).count() > 1
        && columns
            .iter()
            .any(|column| has_names(column.cells.iter().copied()));
    is_table.then_some(place(stored[start])..=end)
}

/// One area for all areas that share a part of the page.
fn joined(areas: Vec<Bounds>) -> Vec<Bounds> {
    let mut joined: Vec<Bounds> = Vec::new();
    for mut area in areas {
        while let Some(index) = joined.iter().position(|other| {
            other.left < area.right
                && area.left < other.right
                && other.bottom < area.top
                && area.bottom < other.top
        }) {
            area = union(area, joined.swap_remove(index));
        }
        joined.push(area);
    }
    joined
}

/// The next row of a table that the PDF stores by column, and whether both rows have a value beside a
/// name.
fn next_row(rows: &[Vec<Cell>], index: usize) -> Option<(usize, bool)> {
    let above = from_left(&rows[index]);
    if above.len() < 2 {
        return None;
    }
    for next in index + 1..(index + 2 + MOST_LINES_BETWEEN).min(rows.len()) {
        if !is_near(&rows[next - 1], &rows[next]) {
            return None;
        }
        let below = from_left(&rows[next]);
        if below.len() < 2 {
            continue;
        }
        let mut is_by_column = false;
        let mut has_values = false;
        for pair in above.windows(2) {
            let [name, value] = pair else { continue };
            let (Some(next_name), Some(next_value)) =
                (in_column(&below, name), in_column(&below, value))
            else {
                continue;
            };
            // One column is complete before the other one starts.
            let is_apart = name.line < next_name.line && next_name.line < value.line
                || value.line < next_value.line && next_value.line < name.line;
            is_by_column |= is_apart;
            has_values |= is_apart
                && is_value(value)
                && is_value(next_value)
                && is_name(name)
                && is_name(next_name);
        }
        return is_by_column.then_some((next, has_values));
    }
    None
}

fn from_left(row: &[Cell]) -> Vec<&Cell> {
    let mut cells: Vec<&Cell> = row.iter().take(MOST_COLUMNS).collect();
    cells.sort_by(|a, b| a.area.left.total_cmp(&b.area.left));
    cells
}

fn in_column<'a>(row: &[&'a Cell], other: &Cell) -> Option<&'a Cell> {
    let shares_a_column =
        |cell: &&&Cell| cell.area.left < other.area.right && other.area.left < cell.area.right;
    row.iter().find(shares_a_column).copied()
}

fn is_near(above: &[Cell], below: &[Cell]) -> bool {
    gap(above, below) <= WIDEST_ROW_GAP
}

/// The space between two rows, compared with the height of the text.
fn gap(above: &[Cell], below: &[Cell]) -> f32 {
    (bottom(above) - top(below)) / height(&below[0].area)
}

/// "138", "5.9 H", "<200", "500 mg", and "1 tablet by mouth every day".
fn is_value(cell: &Cell) -> bool {
    let text = cell.text.trim_start_matches(['<', '>', '≤', '≥', ' ']);
    let second = cell.text.split(' ').nth(1).unwrap_or_default();
    (is_short(cell) || has_word(second, AMOUNTS)) && text.starts_with(|c: char| c.is_ascii_digit())
}

fn is_name(cell: &Cell) -> bool {
    is_short(cell) && cell.text.starts_with(char::is_alphabetic)
}

fn is_short(cell: &Cell) -> bool {
    cell.text.split(' ').count() <= MOST_WORDS
}

/// At least half of the cells can be names. If not, they are the lines of a paragraph.
fn has_names<'a>(cells: impl Iterator<Item = &'a Cell>) -> bool {
    let is_name = |cell: &Cell| cell.text.split(' ').count() <= MOST_NAME_WORDS;
    let (names, others): (Vec<&Cell>, Vec<&Cell>) = cells.partition(|cell| is_name(cell));
    names.len() >= others.len()
}

/// The headings of a table with results or medicines. "Medication instructions" is only one heading.
fn is_heading(row: &[Cell]) -> bool {
    let has_both = |names: &str, values: &str| {
        let is_in = |cell: &Cell, list: &str| is_short(cell) && has_word(&cell.text, list);
        let mut indexes = 0..row.len();
        indexes.any(|name| {
            let mut others = 0..row.len();
            is_in(&row[name], names)
                && others.any(|value| value != name && is_in(&row[value], values))
        })
    };
    has_both(NAMES, RESULTS) || has_both(MEDICINES, DOSES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_view::page_views;
    use crate::time_tables::rows;
    use crate::time_tables::tests::page;

    /// The page, if the PDF stores each column as a whole. The first rows can stay whole.
    fn by_column(drawing: &str, whole_rows: usize) -> Page {
        let mut page = page(drawing);
        let mut cells = Vec::new();
        for (index, row) in rows(&page, 0).into_iter().enumerate() {
            for cell in row {
                let column = if index < whole_rows {
                    -1.0
                } else {
                    cell.area.left
                };
                cells.push((column, cell.line, cell.tokens));
            }
        }
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut words: Vec<Vec<_>> = std::mem::take(&mut page.lines)
            .into_iter()
            .map(|line| line.tokens.into_iter().map(Some).collect())
            .collect();
        for (_, line, range) in cells {
            let tokens = range.map(|word| words[line][word].take().unwrap());
            page.lines.push(extraction::Line {
                tokens: tokens.collect(),
                quarter_turns: 0,
            });
        }
        page
    }

    /// The first words of the lines with a mark.
    fn marked(page: &Page) -> Vec<&str> {
        let areas = find(page);
        let is_in = |word: &Bounds, area: &Bounds| {
            area.bottom <= word.bottom
                && word.top <= area.top
                && area.left <= word.left
                && word.right <= area.right
        };
        let words = page.lines.iter().map(|line| &line.tokens[0]);
        words
            .filter(|word| areas.iter().any(|area| is_in(&word.bounds, area)))
            .map(|word| &*word.text)
            .collect()
    }

    const RESULTS: &str = "\
Test            Result     Units       Range
Sodium          138        mmol/L      135-146
Potassium       5.9 H      mmol/L      3.5-5.3
Glucose         98         mg/dL       70-99";

    const MEDICINES: &str = "\
Medicine        Dose       How often
Metformin       500 mg     twice daily
Lisinopril      10 mg      once daily
Warfarin        5 mg       at bedtime";

    #[test]
    fn marks_a_table_that_the_pdf_stores_by_column() {
        for (drawing, cells) in [(RESULTS, 16), (MEDICINES, 12)] {
            let page = by_column(drawing, 0);
            assert_eq!(marked(&page).len(), cells, "{drawing}");
            assert_eq!(find(&page).len(), 1);
            // Only the headings are one line.
            let page = by_column(drawing, 1);
            assert_eq!(marked(&page).len(), cells, "{drawing}");
            // The app shows the mark.
            assert_eq!(page_views(vec![page])[0].unread.len(), 1);
        }
    }

    #[test]
    fn marks_numbers_without_headings_and_words_with_headings() {
        let numbers = "\
Metformin       500 mg
Lisinopril      10 mg
Warfarin        5 mg";
        assert_eq!(marked(&by_column(numbers, 0)).len(), 6);
        let words = "\
Test            Result
Hepatitis B     Negative
Hepatitis C     Positive";
        assert_eq!(marked(&by_column(words, 0)).len(), 6);
        // The headings are one line, and the rows stand apart.
        let apart = words.replace('\n', "\n\n");
        assert_eq!(marked(&by_column(&apart, 1)).len(), 6);
    }

    #[test]
    fn marks_only_the_table() {
        let drawing = format!("Your results are here.\n\n{RESULTS}\n\nCall us with questions.");
        let mut page = by_column(&drawing, 2);
        // The PDF stores the last sentence after the table.
        let is_last = |line: &extraction::Line| line.tokens[0].text == "Call";
        let last = page.lines.iter().position(is_last).unwrap();
        let last = page.lines.remove(last);
        page.lines.push(last);
        let found = marked(&page);
        assert!(
            !found.contains(&"Your") && !found.contains(&"Call"),
            "{found:?}"
        );
        assert_eq!(found.len(), 16);
    }

    #[test]
    fn marks_a_table_with_wrapped_names() {
        let drawing = "\
Test              Result     Units
Hepatitis B       12         mIU/mL
surface antibody
Potassium         5.9 H      mmol/L
Glucose           98         mg/dL";
        assert_eq!(marked(&by_column(drawing, 0)).len(), 13);
    }

    #[test]
    fn marks_a_table_with_doses_between_two_lines_of_a_name() {
        // Each dose stands in the middle of its row, so no dose shares a line with a name.
        let drawing = "\
Medicine          Dose
Metformin
                  1 tablet
500 mg tablet

Lisinopril
                  2 tablets
10 mg tablet";
        for whole_rows in [0, 1] {
            let page = by_column(drawing, whole_rows);
            assert_eq!(marked(&page).len(), 8, "{whole_rows}");
        }
        // The PDF stores each row as a whole.
        let mut page = by_column(drawing, 1);
        let first_dose = page.lines.remove(6);
        page.lines.insert(4, first_dose);
        let words: Vec<&str> = page.lines.iter().map(|l| &*l.tokens[0].text).collect();
        assert_eq!(
            words[2..],
            ["Metformin", "500", "1", "Lisinopril", "10", "2"]
        );
        assert_eq!(marked(&page), [""; 0]);
    }

    #[test]
    fn marks_a_table_with_names_that_stand_close_together() {
        // Nothing tells where a name ends, but one name does not have four lines.
        let drawing = "\
Test              Result
Hepatitis B
                  Negative
surface antigen
Hepatitis C
                  Positive
antibody";
        let mut page = by_column(drawing, 1);
        for line in &mut page.lines {
            let bounds = &mut line.tokens[0].bounds;
            let middle = (bounds.top + bounds.bottom) / 2.0;
            let half = 0.9 * (bounds.top - bounds.bottom);
            (bounds.bottom, bounds.top) = (middle - half, middle + half);
        }
        assert_eq!(marked(&page).len(), 8);
    }

    #[test]
    fn marks_all_lines_of_the_last_row() {
        // The dose of warfarin is above its name.
        let between = "\
Medicine          Instructions

Metformin         Twice daily

                  One tablet
Warfarin
                  at bedtime";
        let below = "\
Medicine          Instructions
Metformin         Twice daily
Warfarin          One tablet
                  at bedtime";
        let numbers = "\
Metformin         2 tablets
Warfarin          1 tablet
                  at bedtime";
        for (drawing, lines) in [(between, 7), (below, 7), (numbers, 5)] {
            let page = by_column(drawing, 0);
            assert_eq!(marked(&page).len(), lines, "{drawing}");
            assert_eq!(find(&page).len(), 1);
        }
    }

    #[test]
    fn marks_the_whole_table_if_some_cells_do_not_line_up() {
        // The doses are on the right of their heading, and the last one is between two lines.
        let right = "\
Medicine          Dose

Metformin                  1 tablet

Lisinopril                 2 tablets

Warfarin
                           1 tablet
5 mg tablet";
        let wrapped_headings = "\
Name of
                  Dose
medicine

Metformin         1 tablet

Lisinopril        2 tablets

Warfarin
                  1 tablet
5 mg tablet";
        let indented = "\
Medicine          Dose
Metformin         500 mg
Warfarin          5 mg
                           at bedtime";
        let last_column = "\
Medicine          Dose            When

Metformin         500 mg                  noon

Warfarin          5 mg                    bedtime";
        let first_column = "\
Name
                     Daily        30 days
Metformin
500 mg tablet
                     Nightly      60 days
Lisinopril
10 mg tablet";
        let drawings = [
            (right, 9),
            (wrapped_headings, 10),
            (indented, 7),
            (last_column, 9),
            (first_column, 9),
        ];
        for (drawing, lines) in drawings {
            let page = by_column(drawing, 0);
            assert_eq!(marked(&page).len(), lines, "{drawing}");
            assert_eq!(find(&page).len(), 1);
        }
    }

    #[test]
    fn marks_all_lines_of_long_instructions() {
        let taper = "\
Medicine          Dose
Metformin         500 mg
Prednisone        20 mg
                    for 3 days,
                    then 10 mg
                    for 3 days,
                    then 5 mg
                    for 3 days";
        let tall_row = format!(
            "\
Medicine          Dose
Metformin         500 mg
Prednisone        20 mg
{}Warfarin          5 mg",
            "                  then less\n".repeat(12)
        );
        for (drawing, lines) in [(taper, 11), (&tall_row, 20)] {
            let page = by_column(drawing, 0);
            assert_eq!(marked(&page).len(), lines, "{drawing}");
            assert_eq!(find(&page).len(), 1);
        }
    }

    #[test]
    fn ends_the_outline_after_the_last_instruction() {
        let drawing = "\
Medicine          Dose

Metformin         500 mg

Prednisone        20 mg
                    for 3 days,
                    then 10 mg
                    for 3 days
Visits
Bring this paper.
Parking is free.
Ask for a copy.";
        let mut page = by_column(drawing, 0);
        // The PDF stores the text below the table last.
        let is_below = |line: &extraction::Line| line.tokens[0].bounds.bottom < 610.0;
        let (below, table): (Vec<_>, Vec<_>) = page.lines.into_iter().partition(is_below);
        assert_eq!((table.len(), below.len()), (9, 4));
        page.lines = table.into_iter().chain(below).collect();
        assert_eq!(marked(&page).len(), 9);
        // The lines of the instructions stand further apart than other lines.
        for line in &mut page.lines {
            let bounds = &mut line.tokens[0].bounds;
            bounds.top = bounds.bottom + 6.5;
        }
        assert_eq!(marked(&page).len(), 9);
    }

    #[test]
    fn does_not_mark_a_paragraph_below_the_table() {
        let short_names = "\
Test              Result
Na                138
K                 4.2
Cl                101";
        // The paragraph can be indented, and its lines can touch each other.
        for (drawing, cells) in [(MEDICINES, 12), (short_names, 8)] {
            for (indent, line_height) in [(0, 9.0), (0, 12.5), (4, 9.0), (4, 12.5), (8, 9.0)] {
                let indent = " ".repeat(indent);
                let sentence = format!("\n{indent}Keep this page and bring it with you.");
                let whole = page(&format!("{drawing}{}", sentence.repeat(10)));
                let mut page = by_column(drawing, 0);
                page.lines.extend(whole.lines.into_iter().skip(4));
                for token in page.lines.iter_mut().flat_map(|line| &mut line.tokens) {
                    token.bounds.top = token.bounds.bottom + line_height;
                }
                let found = marked(&page);
                assert_eq!(found.len(), cells, "{indent:?} {line_height} {found:?}");
            }
        }
    }

    #[test]
    fn does_not_mark_two_columns_of_sentences() {
        for headings in [
            "Medication instructions                       Home care",
            "Medication instructions                       Home care instructions",
        ] {
            let drawing = format!(
                "\
{headings}

Take your medicines as the label tells you    Rest for the first two days and then walk
and bring the list to every one of            a little more each day until you feel
your visits.                                  well.

Ask the pharmacy before you buy any new       Keep the wound dry and call the clinic if
medicine, because some do not go well         the skin around it gets red or warm
together.                                     again."
            );
            for whole_rows in [0, 1] {
                let page = by_column(&drawing, whole_rows);
                assert_eq!(marked(&page), [""; 0], "{drawing}");
            }
        }
    }

    #[test]
    fn does_not_mark_sentences_with_numbers_beside_them() {
        let drawing = "\
You can find the rest of this on the last page     Bring a copy of the papers to your next visit
and you can ask the office for a copy of it.       and keep this page with all of your records.
Please arrive at                                   10 minutes early.
the office before                                  2 days before.
You can find the rest of this on the last page     Bring a copy of the papers to your next visit
and you can ask the office for a copy of it.       and keep this page with all of your records.";
        assert_eq!(marked(&by_column(drawing, 0)), [""; 0]);
    }

    #[test]
    fn marks_long_doses_without_headings() {
        let drawing = "\
Metformin         1 tablet by mouth daily
Lisinopril        2 tablets by mouth daily";
        assert_eq!(marked(&by_column(drawing, 0)).len(), 4);
    }

    #[test]
    fn does_not_mark_rows_with_cells_of_two_lines() {
        // The PDF stores each cell as a whole, and the rows follow each other.
        let drawing = "\
Medicine          How much      How often
Apixaban          2 tablets     twice a day
5 mg tablet       (10 mg)       for 7 days

Sertraline        1 tablet      once daily
50 mg tablet      (50 mg)       in the morning";
        let mut table = page(drawing);
        let whole = by_column(drawing, 1).lines;
        let (top, below) = (
            table.lines[3].tokens[0].bounds.top,
            table.lines[0].tokens[0].bounds,
        );
        table.lines = Vec::new();
        let (mut headings, mut first, mut second) = (Vec::new(), Vec::new(), Vec::new());
        for line in whole {
            let place = line.tokens[0].bounds;
            if place.top == below.top {
                headings.push(line);
            } else if place.top > top {
                first.push(line);
            } else {
                second.push(line);
            }
        }
        table
            .lines
            .extend(headings.into_iter().chain(first).chain(second));
        assert_eq!(marked(&table), [""; 0]);
    }

    #[test]
    fn does_not_mark_rows_or_lists_beside_each_other() {
        for drawing in [RESULTS, MEDICINES] {
            assert_eq!(marked(&page(drawing)), [""; 0], "{drawing}");
        }
        for lists in [
            "\
Take 1 tablet of aspirin      Do not drive or drink
2 times a day with food       2 days after surgery
until your next visit         3 beers are too many",
            "\
Aspirin 81 mg       Chest pain
Metformin 500 mg    Trouble breathing",
            "\
Activity            Food
Walk every day      Eat slowly
Do not lift         Drink water",
            "\
Aspirin 81 mg       Warfarin 5 mg
Metformin 500 mg    Iron 65 mg",
        ] {
            assert_eq!(marked(&by_column(lists, 0)), [""; 0], "{lists}");
        }
    }
}
