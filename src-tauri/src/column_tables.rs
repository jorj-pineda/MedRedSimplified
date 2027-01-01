//! Finds tables that the PDF stores column by column.
//!
//! The app shows the text in the order that the PDF stores it. It then shows all names of such a
//! table, and after them all doses or results: "Sodium", "Potassium", "138", "5.9 H". Nothing tells
//! which result belongs to which test. The app does not put the rows together, because the lines of
//! two lists can stand beside each other by chance. It marks the table, and the person must read it on
//! the page itself.

use extraction::{Bounds, Page};

use crate::segments::has_word;
use crate::time_tables::{Cell, WIDEST_LINE_GAP, WIDEST_ROW_GAP, bottom, height, rows, top, union};
use crate::wrapped_cells::{NAMES, RESULTS};

/// What the headings of a table with medicines say, like `NAMES` and `RESULTS` for lab results.
const MEDICINES: &str = "medicine medicines medication medications drug drugs";
const DOSES: &str = "dose doses amount strength often frequency when how instructions directions";

/// A longer cell is a sentence, such as "2 times a day with food".
const MOST_WORDS: usize = 4;

/// A name can have three lines, and the other cells of its row only one.
const MOST_LINES_BETWEEN: usize = 2;

/// More columns say nothing new. This keeps very wide rows fast.
const MOST_COLUMNS: usize = 30;

/// Where the tables are, with their headings.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut found = Vec::new();
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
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
            if has_values || has_headings {
                // The rest of a name can stand below the last row.
                let lines = || rows[start..=end].iter().flatten().map(|cell| cell.line);
                let lines = lines().min().unwrap_or(0)..lines().max().unwrap_or(0);
                let is_rest = |row: &usize| {
                    gap(&rows[row - 1], &rows[*row]) <= WIDEST_LINE_GAP
                        && rows[*row].iter().all(|cell| lines.contains(&cell.line))
                };
                let rest = (end + 1..rows.len()).take(MOST_LINES_BETWEEN);
                let rest = rest.take_while(is_rest).count();
                let cells = rows[first..=end + rest].iter().flatten();
                found.extend(cells.map(|cell| cell.on_page).reduce(union));
            }
            start = end + 1;
        }
    }
    found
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

/// "138", "5.9 H", "<200", and "500 mg".
fn is_value(cell: &Cell) -> bool {
    let text = cell.text.trim_start_matches(['<', '>', '≤', '≥', ' ']);
    is_short(cell) && text.starts_with(|c: char| c.is_ascii_digit())
}

fn is_name(cell: &Cell) -> bool {
    is_short(cell) && cell.text.starts_with(char::is_alphabetic)
}

fn is_short(cell: &Cell) -> bool {
    cell.text.split(' ').count() <= MOST_WORDS
}

/// The headings of a table with results or medicines.
fn is_heading(row: &[Cell]) -> bool {
    let has = |list: &str| {
        let mut cells = row.iter();
        cells.any(|cell| is_short(cell) && has_word(&cell.text, list))
    };
    has(NAMES) && has(RESULTS) || has(MEDICINES) && has(DOSES)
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
        let page = by_column(&drawing, 2);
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
        let lisinopril = page.lines.remove(3);
        let strength = page.lines.remove(3);
        page.lines.insert(4, lisinopril);
        page.lines.insert(5, strength);
        let words: Vec<&str> = page.lines.iter().map(|l| &*l.tokens[0].text).collect();
        assert_eq!(
            words[2..],
            ["Metformin", "500", "1", "Lisinopril", "10", "2"]
        );
        assert_eq!(marked(&page), [""; 0]);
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
