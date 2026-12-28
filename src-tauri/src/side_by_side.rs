//! Finds two lab tables side by side whose rows share their lines.
//!
//! If a PDF stores such a page row by row, a line has a result of each table: "HDL cholesterol
//! 44 mg/dL >39 Free T4 0.9 ng/dL 0.8-1.8". The app cannot always tell where the first table ends, so
//! it does not take the line apart. It marks the tables, and the person must read them on the page.

use extraction::{Bounds, Page};

use crate::time_tables::{Cell, WIDEST_ROW_GAP, bottom, height, rows, top, union};
use crate::wrapped_cells::{NAMES, RESULTS, is_heading, is_heading_of};

/// Where the tables are, from their headings to the last line with cells of both.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut found = Vec::new();
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        for (heading, row) in rows.iter().enumerate() {
            let Some(second) = second_table(row) else {
                continue;
            };
            let mut end = heading;
            for (index, row) in rows.iter().enumerate().skip(heading + 1) {
                let gap = bottom(&rows[index - 1]) - top(row);
                if gap > WIDEST_ROW_GAP * height(&row[0].area) || is_heading(row) {
                    break;
                }
                // One table can be longer than the other.
                if shares_a_line(row, second) {
                    end = index;
                }
            }
            if end > heading {
                let cells = rows[heading..=end].iter().flatten();
                found.extend(cells.map(|cell| cell.on_page).reduce(union));
            }
        }
    }
    found
}

/// Where the second table starts, if this row has the headings of two: "Test Result Range Test
/// Result Range". One table does not have two columns with the same name for its tests.
fn second_table(row: &[Cell]) -> Option<f32> {
    let mut cells: Vec<&Cell> = row.iter().collect();
    cells.sort_by(|a, b| a.area.left.total_cmp(&b.area.left));
    let is_name = |cell: &&Cell| is_heading_of(NAMES, cell);
    let first = cells.iter().position(is_name)?;
    let is_same = |cell: &&Cell| cell.text.eq_ignore_ascii_case(&cells[first].text);
    let second = first + 1 + cells[first + 1..].iter().position(is_same)?;
    let has_results = |cells: &[&Cell]| cells.iter().any(|cell| is_heading_of(RESULTS, cell));
    let is_two = has_results(&cells[first..second]) && has_results(&cells[second..]);
    // A cell can start a little to the left of its heading.
    is_two.then(|| (cells[second - 1].area.right + cells[second].area.left) / 2.0)
}

/// If one line of the page has cells on both sides of the place where the second table starts.
fn shares_a_line(row: &[Cell], second: f32) -> bool {
    row.iter().any(|left| {
        let is_same_line = |right: &Cell| right.line == left.line && right.area.left > second;
        left.area.left < second && row.iter().any(is_same_line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_tables::tests::page;

    /// The first words of the lines with a mark.
    fn marked(page: &Page) -> Vec<&str> {
        let areas = find(page);
        let words = page.lines.iter().map(|line| &line.tokens[0]);
        let is_marked = |word: &Bounds| {
            let mut areas = areas.iter();
            areas.any(|area| area.bottom <= word.bottom && word.top <= area.top)
        };
        words
            .filter(|word| is_marked(&word.bounds))
            .map(|word| &*word.text)
            .collect()
    }

    const TABLES: &str = "\
Lipids                                 Thyroid
Test          Result  Units  Range     Test         Result   Units   Range
Cholesterol   228 H   mg/dL  <200      TSH          6.82 H   uIU/mL  0.40-4.50
HDL           44      mg/dL  >39       Free T4      0.9      ng/dL   0.8-1.8
LDL           152     mg/dL  <100
Fibrinogen    300     mg/dL  <400     Antibodies    Negative
Triglyceride  160     mg/dL  <150

H = above the range.";

    #[test]
    fn marks_two_tables_that_share_their_lines() {
        let expected = ["Test", "Cholesterol", "HDL", "LDL", "Fibrinogen"];
        assert_eq!(marked(&page(TABLES)), expected);
        assert_eq!(find(&page(TABLES)).len(), 1);
    }

    #[test]
    fn marks_each_pair_of_tables() {
        let page = page(
            "\
Component   Value   Component   Value
Sodium      138     TSH         6.82
Component   Value   Component   Value
Glucose     98      Ferritin    11",
        );
        let [first, second] = find(&page)[..] else {
            panic!("not two areas");
        };
        assert!(first.bottom > second.top);
    }

    #[test]
    fn ends_at_the_next_table() {
        let page = page(
            "\
Test          Result    Test          Result
Cholesterol   228       Ferritin      11

Test          Result    Units         Range
Sodium        138       mmol/L        135-146",
        );
        assert_eq!(marked(&page), ["Test", "Cholesterol"]);
    }

    #[test]
    fn does_not_mark_one_table_or_tables_with_lines_of_their_own() {
        for drawing in [
            "\
Test          Result  Units  Range     Previous result
Cholesterol   228 H   mg/dL  <200      210",
            "\
Test          Result  Test code   Range
Cholesterol   228 H   1234        <200",
            // The headings have two lines.
            "\
Test          Test          Result
Code          Name
1234          Cholesterol   228",
            "\
Test          Result        Test
                            Code
Cholesterol   228           1234",
            // Two lists of tests, without results.
            "\
Test          Date      Test          Date
Cholesterol   June 1    Ferritin      June 2",
            // Only the headings share a line.
            "\
Test          Result    Test          Result
Cholesterol   228",
            // Far below the tables.
            "\
Test          Result    Test          Result



Cholesterol   228       Ferritin      11",
        ] {
            assert_eq!(marked(&page(drawing)), [""; 0], "{drawing}");
        }
        // The PDF stores the second table after the first one.
        let mut own_lines = page(TABLES);
        let lines = std::mem::take(&mut own_lines.lines);
        for mut line in lines {
            let starts_second = |token: &extraction::Token| token.bounds.left > 36.0 * 5.0;
            let second = line.tokens.iter().position(starts_second);
            let second = line.tokens.split_off(second.unwrap_or(line.tokens.len()));
            own_lines.lines.push(line);
            if !second.is_empty() {
                own_lines.lines.push(extraction::Line {
                    tokens: second,
                    quarter_turns: 0,
                });
            }
        }
        assert_eq!(marked(&own_lines), [""; 0]);
    }
}
