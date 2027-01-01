//! Finds tables that tell when to take each medicine, with a column for each time of the day or each
//! day of the week.
//!
//! The app shows a table row as one line of text. If a cell is empty, "Sertraline 50 mg", with
//! "1 tablet" under "Bedtime", becomes "Sertraline 50 mg 1 tablet", and nothing tells when to take it.
//! So the app marks such a table, and the person must read it on the page itself.

use std::ops::Range;

use extraction::{Bounds, Page};

use crate::page_view::is_next_word;
use crate::segments::{is_in, words};

/// What the heading of a column can say.
const TIMES_OF_DAY: &str = "morning noon midday afternoon evening night bedtime bed hs meals ac pc breakfast lunch dinner supper \
    am pm";
const DAYS: &str = "monday tuesday wednesday thursday friday saturday sunday \
    mon tue tues wed thu thur thurs fri sat sun";

/// What a dose can say.
pub const AMOUNTS: &str = "tablet tablets tab tabs capsule capsules cap caps pill pills unit units u iu puff puffs drop drops \
    spray sprays patch patches teaspoon teaspoons tsp mg mcg g ml";

/// A longer number, such as a phone number, is not a dose.
const LONGEST_COUNT: usize = 4;

/// A longer cell is a sentence, such as "Take it in the morning with food".
const MOST_HEADING_WORDS: usize = 4;

/// A name can have three lines, with the dose beside the last one.
const MOST_ROWS_WITHOUT_DOSE: usize = 2;

/// Lines of one cell stand this close together, compared with the height of the text.
pub const WIDEST_LINE_GAP: f32 = 0.6;

/// A wider gap between two rows, compared with the height of the text, ends every table.
pub const WIDEST_ROW_GAP: f32 = 3.0;

/// Text without a wide gap inside, on one row.
pub struct Cell {
    pub text: String,
    /// Turned so that the text is upright.
    pub area: Bounds,
    pub on_page: Bounds,
    /// The line of the page, and its tokens in this cell.
    pub line: usize,
    pub tokens: Range<usize>,
}

/// Adds the tables with empty cells to the areas that a person must read on the page.
pub fn mark(page: &mut Page) {
    let tables = find(page);
    page.unread.extend(tables);
}

/// Where the tables with empty cells are.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut tables = Vec::new();
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        let mut start = 0;
        while start < rows.len() {
            let table = table(&rows, start);
            if let Some(table) = table.as_ref().filter(|table| table.has_empty_cell) {
                let cells = rows[start..table.end].iter().flatten();
                tables.extend(cells.map(|cell| cell.on_page).reduce(union));
            }
            start = table.map_or(start + 1, |table| table.end);
        }
    }
    tables
}

/// The cells of each row, from top to bottom. The PDF can store the cells in any order.
pub fn rows(page: &Page, quarter_turns: usize) -> Vec<Vec<Cell>> {
    let mut cells: Vec<Cell> = Vec::new();
    let lines = page.lines.iter().enumerate();
    for (number, line) in lines.filter(|(_, line)| line.quarter_turns == quarter_turns) {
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
                    cell.tokens.end = index + 1;
                }
                None => cells.push(Cell {
                    text: token.text.clone(),
                    area,
                    on_page: token.bounds,
                    line: number,
                    tokens: index..index + 1,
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
    let last = columns
        .iter()
        .map(|column| column.right)
        .fold(f32::MIN, f32::max);
    let starts = || rows[heading].iter().map(|cell| cell.area.left);
    let names = starts().filter(|start| *start < first).reduce(f32::max);
    // A dose can stand to the right of the last time, but not in the next column.
    let next = starts().filter(|start| *start > last).reduce(f32::min);
    let end = next.map_or(f32::MAX, |next| (last + next) / 2.0);
    // A long name can reach below the first time. It starts near the heading of the names, and a
    // wide dose starts near its own heading.
    let is_name = |cell: &Cell| match names {
        Some(names) => cell.area.left < (names + first) / 2.0,
        None => cell.area.right < first,
    };

    // A column of instructions can stand between the names and the times. A close line that has nothing
    // in it is the text below the table.
    let first_name = starts().fold(f32::MAX, f32::min);
    let is_instruction = |cell: &Cell| {
        names.is_some_and(|start| start > first_name && cell.area.left > (first_name + start) / 2.0)
    };

    let mut table = Table {
        end: heading + 1,
        has_empty_cell: false,
    };
    let mut widest_gap: f32 = 0.0;
    let mut is_name_above = false;
    let mut rows_without_dose = 0;
    let mut sentences = 0;
    // Lines since the last dose that only a tall cell can have.
    let mut tall_lines = 0;
    let mut is_tall = false;
    for (index, row) in rows.iter().enumerate().skip(heading + 1) {
        let has_name = row.iter().any(is_name);
        let is_below = |cell: &&Cell| cell.area.right > first && cell.area.left < end;
        let doses: Vec<&Cell> = row
            .iter()
            .filter(is_below)
            .filter(|cell| !is_name(cell))
            .collect();
        // A dose can stand beside the middle of a name with two lines.
        let is_row = has_dose(&doses) && (has_name || is_name_above);

        let gap = bottom(&rows[index - 1]) - top(row);
        // The instructions can have many lines, with the dose beside one of them. All of them end before
        // the first time, and stand closer together than the rows.
        let is_beside_times = doses.is_empty()
            && row.iter().all(|cell| cell.area.right < first)
            && row.iter().any(is_instruction);
        let size = height(&row[0].area);
        let is_same_cell =
            is_beside_times && gap < WIDEST_LINE_GAP * size && 1.5 * gap < widest_gap;
        // The next part stands farther away than the rows from each other. But a row can be taller.
        let is_apart = index > heading + 1 && gap > 1.5 * widest_gap.max(1.0);
        // A note, such as "Take with food.", can stand between two rows. Two sentences end the table.
        if is_row {
            is_tall |= tall_lines > MOST_ROWS_WITHOUT_DOSE;
            (rows_without_dose, sentences, tall_lines) = (0, 0, 0);
        } else {
            tall_lines += usize::from(is_same_cell);
            rows_without_dose += usize::from(!is_same_cell);
            sentences += usize::from(row.iter().any(|cell| cell.text.ends_with('.')));
        }
        if gap > WIDEST_ROW_GAP * size
            || is_apart && !is_row
            || rows_without_dose > MOST_ROWS_WITHOUT_DOSE
            || sentences > 1 && !is_beside_times
            || self::columns(row).is_some()
        {
            break;
        }
        if is_row {
            table.end = index + 1;
            table.has_empty_cell |= doses.len() < columns.len();
        } else if is_same_cell && is_tall && table.end == index {
            // The rest of the cell beside the last dose.
            table.end = index + 1;
        }
        widest_gap = widest_gap.max(gap);
        is_name_above = doses.is_empty();
    }
    Some(table)
}

/// If the cells below the times say how much to take: "1 tablet", or only "1", "X" or "-".
fn has_dose(cells: &[&Cell]) -> bool {
    let has_amount = |cell: &&Cell| {
        let mut words = cell.text.split(' ');
        words.any(|word| {
            let word = word.trim_matches(|c: char| !c.is_alphabetic());
            is_in(AMOUNTS, &word.to_lowercase())
        })
    };
    let is_count = |cell: &&Cell| {
        let text = &cell.text;
        text.chars().count() <= LONGEST_COUNT && !text.contains(char::is_alphabetic)
            || text.eq_ignore_ascii_case("x")
    };
    cells.iter().any(has_amount) || !cells.is_empty() && cells.iter().all(is_count)
}

/// The headings with a time, if there are at least two of the same kind.
fn columns(row: &[Cell]) -> Option<Vec<Bounds>> {
    let having = |kind: &str| -> Vec<Bounds> {
        let cells = row.iter().filter(|cell| has_time(cell, kind));
        cells.map(|cell| cell.area).collect()
    };
    let mut kinds = [having(DAYS), having(TIMES_OF_DAY)].into_iter();
    kinds.find(|columns| columns.len() > 1)
}

fn has_time(cell: &Cell, kind: &str) -> bool {
    // "8 a.m." and "8AM"
    let text = cell.text.replace('.', "");
    let words: Vec<String> = words(&text).filter(|word| !word.is_empty()).collect();
    let is_time = |word: &String| {
        let word = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':');
        is_in(kind, word)
    };
    // "Collected: 8 AM" stands above the results of a test.
    words.len() <= MOST_HEADING_WORDS && !text.contains(": ") && words.iter().any(is_time)
}

fn left<'a>(areas: impl IntoIterator<Item = &'a Bounds>) -> f32 {
    areas
        .into_iter()
        .map(|area| area.left)
        .fold(f32::MAX, f32::min)
}

pub fn top(row: &[Cell]) -> f32 {
    row.iter()
        .map(|cell| cell.area.top)
        .fold(f32::MIN, f32::max)
}

pub fn bottom(row: &[Cell]) -> f32 {
    row.iter()
        .map(|cell| cell.area.bottom)
        .fold(f32::MAX, f32::min)
}

pub fn middle(area: &Bounds) -> f32 {
    (area.top + area.bottom) / 2.0
}

pub fn height(area: &Bounds) -> f32 {
    area.top - area.bottom
}

pub fn union(a: Bounds, b: Bounds) -> Bounds {
    Bounds {
        left: a.left.min(b.left),
        bottom: a.bottom.min(b.bottom),
        right: a.right.max(b.right),
        top: a.top.max(b.top),
    }
}

#[cfg(test)]
pub mod tests {
    use extraction::{Line, Token};

    use super::*;

    /// Each line of the drawing is a row of 12 points, and each character is 5 points wide. Two spaces
    /// or more are a gap between cells.
    pub fn page(drawing: &str) -> Page {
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
            changed_rows: Vec::new(),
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
            "Medicine     Morning     Night\nMelatonin                1 at bedtime\nAspirin      1 tab",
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
            // Doses to the right of a short heading, and beside other words.
            "Medicine     AM     PM\nIron                   1\nZinc         1        1",
            "Medicine     Morning     Night\nIron                     X",
            "Medicine     Morning     Night     Notes\nIron         (1 Tab)               Eat first",
            "Medicine     Morning - 8 AM     Night - 9 PM\nIron                            1",
            // Short for units.
            "Medicine     Morning     Night\nInsulin                  8 U",
            "Medicine     Morning     Night\nInsulin                  8U",
            "Medicine     Morning     Night\nVitamin D                1000 IU",
            // A dose for one day.
            "Medicine        Morning     Night\nAlendronate     1 tab on Sunday",
            // Notes with one and with two lines.
            "Medicine     AM     PM\nIron         1      1\nEat first.\nZinc         1      1\nEat first.\nSenna               1",
            "Medicine     AM     PM\nIron         1      1\nDo not take it with\nmilk.\nZinc                1",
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
    fn marks_a_table_with_tall_rows() {
        let table = "\
Name            Instructions                Morning     Noon     Night
Metformin       Take 1 tablet in the        1                    1/2
1,000 mg        morning. Take half a
Also known as   tablet at bedtime. Take
Glucophage      it with food.

Lisinopril      Take 1 tablet each day.
20 mg           Call us if you feel
Also known as   dizzy. Do not stop it
Zestril         without a call.             1

Visits
Pharmacy        555-0100";
        let first_words = [
            "Name",
            "Metformin",
            "1,000",
            "Also",
            "Glucophage",
            "Lisinopril",
            "20",
            "Also",
            "Zestril",
        ];
        // The gap between two rows is wider than between two lines of a cell.
        let mut page = page(table);
        for line in &mut page.lines {
            for token in &mut line.tokens {
                let up = match token.bounds.top {
                    top if top > 705.0 => 5.0,
                    top if top < 645.0 => 7.0,
                    _ => 0.0,
                };
                token.bounds.top += up;
                token.bounds.bottom += up;
            }
        }
        assert_eq!(marked(page), first_words);
    }

    #[test]
    fn leaves_text_below_a_table_with_instructions_alone() {
        let table = "\
Medicine      Instructions     Morning     Night
Metformin     With meals       1           1
Take with food.
Do not crush.
Vital signs
Pulse                          74
Temperature                    98.6
Breaths                        16";
        for section_gap in 0..=12 {
            let mut page = page(table);
            for line in &mut page.lines {
                for token in &mut line.tokens {
                    let up = match token.bounds.top {
                        top if top > 705.0 => 5.0,
                        top if top < 670.0 => 3.0 - section_gap as f32,
                        _ => 0.0,
                    };
                    token.bounds.top += up;
                    token.bounds.bottom += up;
                }
            }
            assert!(marked(page).is_empty(), "{section_gap}");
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
            "Medicine     AM     PM\nAspirin      1      1\n\nPharmacy     555-0100",
            "Medicine     AM     PM\nAspirin      1      1\n\nStopped\nIbuprofen    200 mg",
            "Medicine     AM     PM\nAspirin      1      1\n\n\n\nIbuprofen    200 mg",
            "Medicine     AM     PM        Notes\nAspirin        1        1      None",
            "Floor     AM visit     PM visit     Night visit\nWest      12           Dr. Sample",
            "Medicine     AM     PM\nAspirin      1      1\nEat first.\nDo not take more.\nMost         2 tablets",
            "Clinic     9:00 AM     9:15 AM\nBring your card.\nCome early.\nRoom       204",
            "Medicine     AM     PM\nAspirin      1      1\nAllergies\nPenicillin   Rash\nStopped\nIbuprofen    200 mg",
            "Medicine     AM     PM\nAspirin      1      1\nStop these.\nUntil your visit.\nMedicine     Dose\nIbuprofen    200 mg",
            "Medicine      AM     PM\nMetformin     1      1\nTake with food.\nDo not crush.\n\nVital signs\nPulse         74\nTemperature   98.6\nOxygen        99%",
            "Medicine     AM         PM\nAspirin         1 tab      1 tab",
            "Patient: Jane     Collected: 8 AM     Received: 9 AM\nIron, whole          45 mg",
            "Doctor         Arrival     Visit\nDr. Sample     9:00 AM     9:15 AM\nDr. Example    Call us",
            "Clinic       8 AM     5 PM\nPharmacy     Open 24 hours",
            "       Morning     Night\nTake 1 tablet.     Take 1 tablet.",
            "Date         Time      Who\nMon 6/8      9 AM      Dr. Sample\nTue 6/9      10 AM     Dr. Example\n\nBring a list of your medicines.",
        ];
        for text in others {
            assert!(marked(page(text)).is_empty(), "{text}");
        }
    }
}
