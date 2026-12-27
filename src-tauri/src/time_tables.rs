//! Finds tables that tell when to take each medicine, with a column for each time of the day or each
//! day of the week.
//!
//! The app shows a table row as one line of text. If a cell is empty, "Sertraline 50 mg", with
//! "1 tablet" under "Bedtime", becomes "Sertraline 50 mg 1 tablet", and nothing tells when to take it.
//! So the app marks such a table, and the person must read it on the page itself.

use extraction::{Bounds, Page};

use crate::page_view::is_next_word;
use crate::segments::{is_in, words};

/// What the heading of a column can say.
const TIMES_OF_DAY: &str = "morning noon midday afternoon evening night bedtime bed hs meals ac pc breakfast lunch dinner supper \
    am pm";
const DAYS: &str = "monday tuesday wednesday thursday friday saturday sunday \
    mon tue tues wed thu thur thurs fri sat sun";

/// The first cell of a visit, or of the heading above visits. It can also be a day or a full date.
const VISITS: &str = "date day time when \
    january february march april may june july august september october november december \
    jan feb mar apr jun jul aug sep sept oct nov dec";

/// A longer cell is a sentence, such as "Take it in the morning with food".
const MOST_HEADING_WORDS: usize = 4;

/// A wider gap between two rows, compared with the height of the text, ends every table.
const WIDEST_ROW_GAP: f32 = 3.0;

/// Text without a wide gap inside, on one row.
struct Cell {
    text: String,
    /// Turned so that the text is upright.
    area: Bounds,
    on_page: Bounds,
}

/// Adds the tables with empty cells to the areas that a person must read on the page.
pub fn mark(page: &mut Page) {
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        let mut start = 0;
        while start < rows.len() {
            let table = table(&rows, start);
            if let Some(table) = table.as_ref().filter(|table| table.has_empty_cell) {
                let cells = rows[start..table.end].iter().flatten();
                page.unread
                    .extend(cells.map(|cell| cell.on_page).reduce(union));
            }
            start = table.map_or(start + 1, |table| table.end);
        }
    }
}

/// The cells of each row, from top to bottom. The PDF can store the cells in any order.
fn rows(page: &Page, quarter_turns: usize) -> Vec<Vec<Cell>> {
    let mut cells: Vec<Cell> = Vec::new();
    let lines = page.lines.iter();
    for line in lines.filter(|line| line.quarter_turns == quarter_turns) {
        for (index, token) in line.tokens.iter().enumerate() {
            let area = token.bounds.turned_upright(quarter_turns);
            let goes_on =
                index > 0 && is_next_word(line, &line.tokens[index - 1].bounds, &token.bounds);
            match cells.last_mut().filter(|_| goes_on) {
                Some(cell) => {
                    cell.text += " ";
                    cell.text += &token.text;
                    cell.area = union(cell.area, area);
                    cell.on_page = union(cell.on_page, token.bounds);
                }
                None => cells.push(Cell {
                    text: token.text.clone(),
                    area,
                    on_page: token.bounds,
                }),
            }
        }
    }
    cells.sort_by(|a, b| middle(&b.area).total_cmp(&middle(&a.area)));
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    for cell in cells {
        let row = rows.last_mut().filter(|row| {
            let first = &row[0].area;
            middle(first) - middle(&cell.area) < 0.5 * height(first).min(height(&cell.area))
        });
        match row {
            Some(row) => row.push(cell),
            None => rows.push(vec![cell]),
        }
    }
    rows
}

struct Table {
    /// The row after the last one with a dose.
    end: usize,
    has_empty_cell: bool,
}

/// The table with this heading. Nothing if this is not such a heading.
///
/// Any text can follow a table, so only a row with a name and a dose below a time belongs to it.
fn table(rows: &[Vec<Cell>], heading: usize) -> Option<Table> {
    let columns = columns(&rows[heading])?;
    let first = left(&columns);
    let right = columns
        .iter()
        .map(|column| column.right)
        .fold(f32::MIN, f32::max);
    let starts = rows[heading].iter().map(|cell| cell.area.left);
    let name_heading = starts.filter(|start| *start < first).reduce(f32::max);

    let mut table = Table {
        end: heading + 1,
        has_empty_cell: false,
    };
    let mut leftmost = first;
    let mut widest_gap: f32 = 0.0;
    let mut is_name_above = false;
    let mut is_sentence_above = false;
    for (index, row) in rows.iter().enumerate().skip(heading + 1) {
        leftmost = leftmost.min(left(row.iter().map(|cell| &cell.area)));
        // A long name can reach below the first time. It starts near the heading of the names, and a
        // wide dose starts near its own heading.
        let is_name =
            |cell: &Cell| cell.area.left < (name_heading.unwrap_or(leftmost) + first) / 2.0;
        let is_below = |cell: &Cell| cell.area.right > first && cell.area.left < right;
        let has_name = row.iter().any(is_name);
        let doses = row
            .iter()
            .filter(|cell| is_below(cell) && !is_name(cell))
            .count();

        // A dose can stand beside the middle of a name with two lines.
        let is_row = doses > 0 && (has_name || is_name_above);

        let gap = bottom(&rows[index - 1]) - top(row);
        // The next part stands farther away than the rows from each other. But a row can be taller.
        let is_apart = index > heading + 1 && gap > 1.5 * widest_gap.max(1.0);
        let is_next_part = if is_sentence_above {
            is_apart || !is_row
        } else {
            is_apart && !(is_row && has_name)
        };
        if gap > WIDEST_ROW_GAP * height(&row[0].area)
            || is_next_part
            || self::columns(row).is_some()
            || is_visit(row)
        {
            break;
        }
        if is_row {
            table.end = index + 1;
            table.has_empty_cell |= doses < columns.len();
        }
        widest_gap = widest_gap.max(gap);
        let is_text = has_name && doses == 0;
        let has_full_stop = row.iter().any(|cell| cell.text.ends_with('.'));
        is_name_above = is_text && !has_full_stop;
        is_sentence_above = is_text && (has_full_stop || row.iter().any(is_below));
    }
    Some(table)
}

/// The headings with a time, if there are at least two.
fn columns(row: &[Cell]) -> Option<Vec<Bounds>> {
    let having = |kind: &str| -> Vec<Bounds> {
        let cells = row.iter().filter(|cell| has_time(cell, kind));
        cells.map(|cell| cell.area).collect()
    };
    let (times, days) = (having(TIMES_OF_DAY), having(DAYS));
    if days.len() > 1 {
        Some(days)
    } else {
        // With a day beside the times, it is a visit or opening hours.
        (times.len() > 1 && !is_visit(row)).then_some(times)
    }
}

fn is_visit(row: &[Cell]) -> bool {
    let first = row
        .iter()
        .min_by(|a, b| a.area.left.total_cmp(&b.area.left));
    first.is_some_and(|cell| {
        // "07/30/2026", but not the strength "5/325"
        let word = cell.text.split(' ').next().unwrap_or_default();
        let is_date = word.starts_with(|c: char| c.is_ascii_digit())
            && word
                .split(['/', '-'])
                .filter(|part| !part.is_empty())
                .count()
                == 3;
        let word = words(&cell.text).next().unwrap_or_default();
        is_date || is_in(VISITS, &word) || is_in(DAYS, &word)
    })
}

fn has_time(cell: &Cell, kind: &str) -> bool {
    // "8 a.m." and "8AM"
    let text = cell.text.replace('.', "");
    let words: Vec<String> = words(&text).collect();
    let is_time = |word: &String| {
        let word = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':');
        is_in(kind, word)
    };
    words.len() <= MOST_HEADING_WORDS && words.iter().any(is_time)
}

fn left<'a>(areas: impl IntoIterator<Item = &'a Bounds>) -> f32 {
    areas
        .into_iter()
        .map(|area| area.left)
        .fold(f32::MAX, f32::min)
}

fn top(row: &[Cell]) -> f32 {
    row.iter()
        .map(|cell| cell.area.top)
        .fold(f32::MIN, f32::max)
}

fn bottom(row: &[Cell]) -> f32 {
    row.iter()
        .map(|cell| cell.area.bottom)
        .fold(f32::MAX, f32::min)
}

fn middle(area: &Bounds) -> f32 {
    (area.top + area.bottom) / 2.0
}

fn height(area: &Bounds) -> f32 {
    area.top - area.bottom
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    Bounds {
        left: a.left.min(b.left),
        bottom: a.bottom.min(b.bottom),
        right: a.right.max(b.right),
        top: a.top.max(b.top),
    }
}

#[cfg(test)]
mod tests {
    use extraction::{Line, Token};

    use super::*;

    /// Each line of the drawing is a row of 12 points, and each character is 5 points wide. Two spaces
    /// or more are a gap between cells.
    fn page(drawing: &str) -> Page {
        let lines = drawing
            .lines()
            .enumerate()
            .filter(|(_, row)| !row.trim().is_empty());
        let lines = lines.map(|(number, row)| {
            let mut tokens = Vec::new();
            let mut start = 0;
            for word in row.split(' ') {
                let (left, bottom) = (start as f32 * 5.0, 700.0 - 12.0 * number as f32);
                if !word.is_empty() {
                    tokens.push(Token {
                        text: word.to_string(),
                        bounds: Bounds {
                            left,
                            bottom,
                            right: left + 5.0 * word.len() as f32,
                            top: bottom + 9.0,
                        },
                        hidden: false,
                        is_bold: false,
                        may_be_apart: false,
                    });
                }
                start += word.len() + 1;
            }
            Line {
                tokens,
                quarter_turns: 0,
            }
        });
        Page {
            width: 612.0,
            height: 792.0,
            lines: lines.collect(),
            unread: Vec::new(),
        }
    }

    /// The first words of the marked rows.
    fn marked(mut page: Page) -> Vec<String> {
        mark(&mut page);
        let is_marked = |token: &Token| {
            let (x, y) = (token.bounds.left + 1.0, middle(&token.bounds));
            let mut areas = page.unread.iter();
            areas.any(|area| area.left < x && x < area.right && area.bottom < y && y < area.top)
        };
        let lines = page
            .lines
            .iter()
            .filter(|line| line.tokens.iter().any(is_marked));
        lines.map(|line| line.tokens[0].text.clone()).collect()
    }

    const TABLE: &str = "\
Your medicines
Medicine          Morning     Noon      Evening    Bedtime
Apixaban 5 mg     1 tablet              1 tablet
Ibuprofen
Sertraline 50 mg                                   1 tablet

Follow-up visits
Date              Time        Who
07/30/2026        10:20 AM    Dr. Sample";

    #[test]
    fn marks_a_table_with_empty_cells() {
        let expected = ["Medicine", "Apixaban", "Ibuprofen", "Sertraline"];
        assert_eq!(marked(page(TABLE)), expected);

        let mut page = page(TABLE);
        mark(&mut page);
        let right = |line: &Line| line.tokens.last().unwrap().bounds.right;
        assert_eq!(page.unread[0].right, right(&page.lines[4]));
    }

    #[test]
    fn marks_rows_of_every_kind() {
        let tables = [
            // A first row without a time.
            "Medicine     Morning     Night\nIbuprofen\nAspirin      1 tab",
            // A cell that names a time.
            "Medicine     Morning     Night\nMelatonin                at bedtime\nAspirin      1 tab",
            // A column after the times.
            "Medicine     Morning     Night     Notes\nAspirin      1 tab       2 tabs    -\n\
             Loratadine   1 tab                 With food",
            // A cell that is wider than its heading.
            "Medicine        Noon          Night\nIron        1 tab with food\nZinc          1 tab",
            // A dose beside the middle of a name, also if it is wider than its heading.
            "Medicine           Noon          Night\nIron\n                   1 tab\nsulfate",
            "                   Noon          Night\nIron\n                1 tab with food\nsulfate",
            // Without a heading for the names.
            "             Noon          Night\nIron        1 tab with food\nZinc",
            // Names, and doses in a column before the times, that reach below the first time.
            "Medicine     Morning     Night\nMetoprolol succinate     1 tab\nIron",
            "Medicine      Dose     Morning     Night\nIron          1 long tablet        1 tab\nZinc",
            // A name that reaches below two times, and a dose that does.
            "Medicine     AM     Noon     Night\nMetoprolol succinate 25 mg     1 tab\nIron",
            "Medicine     AM     Noon     Night\nIron        1 tab every day\nZinc",
            // A row that stands farther away.
            "Medicine     AM     PM\nIron         1      1\n\nZinc                1",
            // A name with three lines, and a complete row after the other one.
            "Medicine     Morning     Night\nMetoprolol\nsuccinate\n25 mg        1 tab",
            "Medicine     Morning     Night\nIron         1 tab\nZinc         1 tab       1 tab",
            // A dose for one day.
            "Medicine        Morning     Night\nAlendronate     Sunday",
            // A name that goes on with two strengths.
            "Medicine     Morning     Night\nHydrocodone\n5/325 mg     1 tab",
            // A long name with two lines, and a dose beside them.
            "Medicine     Morning     Night\nMetoprolol succinate\n                         1 tab\nIron",
            // A sentence between two rows.
            "Medicine     Morning     Night\nTake each one with a full glass of water.\nAspirin                  1 tab",
        ];
        for table in tables {
            assert!(!marked(page(table)).is_empty(), "{table}");
        }
    }

    #[test]
    fn marks_a_table_that_is_stored_cell_by_cell() {
        let mut page = page(TABLE);
        let tokens = page.lines.drain(..).flat_map(|line| line.tokens);
        let line = |token| Line {
            tokens: vec![token],
            quarter_turns: 0,
        };
        page.lines = tokens.map(line).collect();
        page.lines.reverse();
        mark(&mut page);
        assert_eq!(page.unread.len(), 1);
        assert_eq!(page.unread[0].top, 697.0);
        assert_eq!(page.unread[0].bottom, 652.0);
    }

    #[test]
    fn marks_a_table_on_its_side() {
        let mut page = page(TABLE);
        for line in &mut page.lines {
            line.quarter_turns = 1;
            for token in &mut line.tokens {
                token.bounds = token.bounds.turned_upright(3);
            }
        }
        assert_eq!(marked(page).len(), 4);
    }

    #[test]
    fn knows_days_and_clock_times() {
        let tables = [
            "Warfarin     Mon     Tue     Wed\n2 mg         1 tab           1 tab",
            "Medicine     8 AM    12 PM    9:00 PM\nAspirin 81 mg          1 tab",
            "Medicine     With breakfast     With dinner\nMetformin    1 tablet",
            "Medicine     AC      HS\nSenna        1 tab",
            "Medicine     AM      HS\nSenna                1 tab",
            "Medicine     8AM     9:00PM\nSenna                1 tab",
            "Medicine     8 a.m.     9 p.m.\nSenna                   1 tab",
        ];
        for table in tables {
            assert_eq!(marked(page(table)).len(), 2, "{table}");
        }
    }

    #[test]
    fn marks_each_of_two_tables() {
        let half = "Medicine     Morning     Night\nAspirin      1 tab\n";
        assert_eq!(marked(page(&half.repeat(2))).len(), 4);
        let full = "Medicine     Morning     Night\nLoratadine   1 tab       1 tab\n";
        assert_eq!(
            marked(page(&format!("{full}{half}"))),
            ["Medicine", "Aspirin"]
        );
    }

    #[test]
    fn stops_at_the_text_below_a_table() {
        let below = [
            "Take with food.\nCall us.",
            "Eat well.\nVisits\nPharmacy     555-0100",
            "Take with meals and a full glass of water\nVisits\nPharmacy     555-0100",
            "Take with meals and water.\nCall us.",
            "Take with meals and a full glass of water.\n\n             Page 1",
            "Take with meals and a full glass of water.\nVisits\nDate         Time\n07/30/2026   Noon",
            "Take with meals and a full glass of water.\n\nPharmacy     555-0100",
            "Take these with meals and a full glass of water.\nCall us.",
            "Take with food.\n             Page 1",
            "Take with food\nVisits\nDate         Time     Who\n07/30/2026   Noon     Dr. Sample",
            "Visits\n07/30/2026   Noon",
            "Visits\nJuly 30      Noon",
            "Visits\nThursday     Noon",
            "\nNext steps\nCall us with any questions about your medicines.",
        ];
        for text in below {
            let table = "Medicine     Morning     Night\nAspirin                  1 tab\nIbuprofen";
            let expected = ["Medicine", "Aspirin"];
            assert_eq!(marked(page(&format!("{table}\n{text}"))), expected);
        }
    }

    #[test]
    fn leaves_other_text_alone() {
        let others = [
            "Medicine     Morning     Night\nAspirin      1 tab       2 tabs",
            "Medicine     Morning     Night\nIbuprofen",
            "Take 1 tablet in the morning and 2 tablets at bedtime.\nAspirin     81 mg",
            "Date         Time         Who\n07/30/2026   10:20 AM     Dr. Sample\n08/19/2026   4:00 PM",
            "Medicine     Morning\nAspirin      1 tab",
            "Take 1 tablet in the morning with food.     Take 2 tablets at bedtime with water.\nCall us.",
            "Morning visits     Night visits\n\n\n\n\n\n\n\nAspirin 81 mg",
            "Medicine     Morning     Night\nAspirin      1 tab       1 tab\nDo not take more than 2 tablets in one day.\nCall us.",
            "Medicine     AM     PM\nAspirin      1      1\nTake with meals and a full glass of water.\nCall us with any questions.",
            "Medicine     AM     PM\nAspirin      1      1\n          Take them with food.",
            "Medicine     AM     PM\nAspirin      1      1\n             tab",
            "Medicine     AM     PM\nAspirin      1      1\n\n\n\nJane Doe     Page 1",
            "Medicine     AM     PM\nAspirin      1      1\nIbuprofen\n\n             Page 1",
            "Aspirin     1 tablet in the morning with food     2 tablets at bedtime with food\nIron        1 tab",
            "Morning care     Evening care\nBrush teeth      Brush teeth\nWalk\n\nCall us if you feel dizzy.",
            "Monday - Friday     8 AM     5 PM\nHolidays            Closed",
            "07/30/2026     9 AM     9:30 AM\n08/05/2026     Call us",
            "Date         Time      Who\nMon 6/8      9 AM      Dr. Sample\nTue 6/9      10 AM     Dr. Example\n\nBring a list of your medicines.",
        ];
        for text in others {
            assert!(marked(page(text)).is_empty(), "{text}");
        }
    }
}
