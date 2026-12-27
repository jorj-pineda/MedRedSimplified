//! Finds rows of a lab table where the rest of a cell comes after the whole row.
//!
//! Many reports store a page row by row. "CREATININE, RANDOM / URINE" in the column of the names then
//! becomes "CREATININE, RANDOM 92 mg/dL 20-320", with "URINE" on the next line. "URINE" could also be
//! the heading of the next rows, so the app does not join the two. It marks the place, and the person
//! must read it on the page itself.

use extraction::{Bounds, Page};

use crate::time_tables::{Cell, height, middle, rows, union};

/// A name can have three lines.
const MOST_LINES_BELOW: usize = 2;

/// The distance between two lines of a cell, compared with the height of the text.
const WIDEST_LINE_GAP: f32 = 1.8;

/// Where the rows are, with the lines that can belong to them.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut found = Vec::new();
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        for (index, row) in rows.iter().enumerate() {
            let Some(result) = result(row) else {
                continue;
            };
            let below = rows[index + 1..].iter().take(MOST_LINES_BELOW);
            let mut above = row;
            let rest = below.take_while(|below| {
                let is_rest = is_near(above, below) && are_parts(page, row, result, below);
                above = below;
                is_rest
            });
            let rest: Vec<&Vec<Cell>> = rest.collect();
            let is_apart = |cell: &&Cell| !follows(page, row, cell);
            if rest.iter().copied().flatten().any(|cell| is_apart(&cell)) {
                let cells = row.iter().chain(rest.into_iter().flatten());
                found.extend(cells.map(|cell| cell.on_page).reduce(union));
            }
        }
    }
    found
}

/// The result of a row: a number in a cell of its own, with a unit or a range on its right.
fn result(row: &[Cell]) -> Option<&Cell> {
    let is_unit_or_range = |cell: &Cell| {
        let has_digit = cell.text.contains(|c: char| c.is_ascii_digit());
        cell.text.contains(['/', '%'])
            || has_digit && cell.text.contains(['-', '–', '<', '>', '≤', '≥'])
    };
    let number = row.iter().position(is_number)?;
    let is_lab_row = row.len() > 2 && row[number + 1..].iter().any(is_unit_or_range);
    is_lab_row.then_some(&row[number])
}

/// "104", "<0.01", and "104 H".
fn is_number(cell: &Cell) -> bool {
    let mut words = cell.text.split(' ');
    let first = words.next().unwrap_or_default();
    let number = first.trim_start_matches(['<', '>', '≤', '≥']);
    let is_part = |c: char| c.is_ascii_digit() || ".,:".contains(c);
    number.starts_with(|c: char| c.is_ascii_digit())
        && number.chars().all(is_part)
        && words.count() <= 1
}

fn is_near(above: &[Cell], below: &[Cell]) -> bool {
    let distance = middle(&above[0].area) - middle(&below[0].area);
    distance < WIDEST_LINE_GAP * height(&above[0].area)
}

/// Each cell starts below a cell of the row, and looks like it. Text
/// below the result, such as "PENDING", is a result of its own.
fn are_parts(page: &Page, row: &[Cell], result: &Cell, below: &[Cell]) -> bool {
    let is_below_result =
        |cell: &Cell| cell.area.left < result.area.right && result.area.left < cell.area.right;
    let looks_like = |cell: &Cell, other: &Cell| {
        (height(&other.area) / height(&cell.area) - 1.0).abs() < 0.05
            && is_bold(page, other) == is_bold(page, cell)
    };
    let is_part = |cell: &Cell| cell_above(row, cell).is_some_and(|other| looks_like(cell, other));
    !below.iter().any(is_below_result) && below.iter().all(is_part)
}

/// The rest of a cell can be indented a little.
fn cell_above<'a>(row: &'a [Cell], cell: &Cell) -> Option<&'a Cell> {
    let height = height(&cell.area);
    let is_above = |other: &&Cell| {
        let indent = cell.area.left - other.area.left;
        -0.5 * height < indent && indent < 2.0 * height
    };
    row.iter().find(is_above)
}

fn is_bold(page: &Page, cell: &Cell) -> bool {
    page.lines[cell.line].tokens[cell.tokens.start].is_bold
}

/// The text of the page goes on with this cell after the one above it, as it does if the PDF stores
/// each cell as a whole.
fn follows(page: &Page, row: &[Cell], cell: &Cell) -> bool {
    let is_before = |above: &Cell| {
        let is_last = above.tokens.end == page.lines[above.line].tokens.len();
        above.line + 1 == cell.line && is_last
    };
    cell_above(row, cell).is_some_and(is_before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_tables::tests::page;

    /// The first words of the lines with a mark.
    fn marked(page: &Page) -> Vec<&str> {
        let areas = find(page);
        let is_marked = |bounds: &Bounds| {
            let y = middle(bounds);
            areas
                .iter()
                .any(|area| area.bottom < y && y < area.top && area.left <= bounds.left)
        };
        let lines = page.lines.iter().map(|line| &line.tokens[0]);
        lines
            .filter(|token| is_marked(&token.bounds))
            .map(|token| &*token.text)
            .collect()
    }

    #[test]
    fn marks_a_row_with_the_rest_of_a_cell_below_it() {
        let table = page(
            "\
TEST                 RESULT  FLAG   UNITS       RANGE     PREVIOUS
SODIUM               138            mmol/L      135-146   140
CREATININE, RANDOM   92             mg/dL       20-320    105
URINE
POTASSIUM            5.4     HIGH   mmol/L      3.5-5.3   5.0
ALBUMIN/CREATININE   93      HIGH   mcg/mg      <30       41
RATIO                               creat
EGFR                 52      LOW    mL/min/     > OR = 60 56
                                    1.73 m2
CHLORIDE             104            mmol/L      98-110",
        );
        assert_eq!(
            marked(&table),
            [
                "CREATININE,",
                "URINE",
                "ALBUMIN/CREATININE",
                "RATIO",
                "EGFR",
                "1.73"
            ]
        );
        let long_name = page(
            "\
FREE THYROXINE       1.4            ng/dL       0.8-1.8
INDEX, CALCULATED
SECOND SAMPLE
SODIUM               138            mmol/L      135-146",
        );
        assert_eq!(marked(&long_name), ["FREE", "INDEX,", "SECOND"]);
        let indented = page(
            "\
CREATININE, RANDOM   92             mg/dL       20-320
   URINE",
        );
        assert_eq!(marked(&indented), ["CREATININE,", "URINE"]);
        // The value stands beside the unit, and the name is on the line above.
        let name_above = page(
            "\
HEMOGLOBIN A1C
                     7.9     HIGH   % of total  <5.7      8.4
                                    Hgb",
        );
        assert_eq!(marked(&name_above), ["7.9", "Hgb"]);
    }

    #[test]
    fn leaves_other_rows_and_text_below_a_row() {
        for text in [
            // The next test has no result.
            "\
SODIUM               138            mmol/L      135-146
POTASSIUM            PENDING        mmol/L      3.5-5.3",
            // This starts far from every cell.
            "\
SODIUM               138            mmol/L      135-146
          URINE",
            // An empty line shows that this is a heading.
            "\
SODIUM               138            mmol/L      135-146

URINE
PROTEIN              12             mg/dL       <30",
            "\
SODIUM               138            mmol/L      135-146
Ask your doctor what these results mean for you.",
            // The rest of the last cell comes directly after it.
            "\
PHOSPHATASE          128     H      U/L         Adults: 40-120
                                                Pregnancy",
            // Not a lab table.
            "\
Metformin 500 mg     1 tablet       2 times a day
with food",
            "\
Heparin              2 or 3 pumps   10 units/hour
with a pump",
        ] {
            let table = page(text);
            assert!(marked(&table).is_empty(), "{text}");
        }
    }

    #[test]
    fn leaves_a_heading_that_looks_different_and_a_cell_that_is_stored_as_a_whole() {
        let text = "\
SODIUM               138            mmol/L      135-146
URINE";
        assert!(!marked(&page(text)).is_empty());
        let mut bold = page(text);
        bold.lines[1].tokens[0].is_bold = true;
        assert!(marked(&bold).is_empty());
        let mut large = page(text);
        large.lines[1].tokens[0].bounds.top += 2.0;
        assert!(marked(&large).is_empty());

        // The other cells of the row are on a line of their own, after both parts of the name.
        let mut whole = page(text);
        let rest = whole.lines[0].tokens.split_off(1);
        let rest = extraction::Line {
            tokens: rest,
            quarter_turns: 0,
        };
        whole.lines.push(rest);
        assert!(marked(&whole).is_empty());
        // They come between the two parts.
        whole.lines.swap(1, 2);
        assert!(!marked(&whole).is_empty());
    }
}
