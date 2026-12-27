//! Finds rows of a lab table where the rest of a cell comes after the whole row.
//!
//! Many reports store a page row by row. "CREATININE, RANDOM / URINE" in the column of the names then
//! becomes "CREATININE, RANDOM 92 mg/dL 20-320", with "URINE" on the next line. "URINE" could also be
//! the heading of the next rows, so the app does not join the two. It marks the place, and the person
//! must read it on the page itself.

use extraction::{Bounds, Page};

use crate::segments::is_in;
use crate::time_tables::{Cell, height, middle, rows, union};

/// A name can have three lines.
const MOST_LINES_BELOW: usize = 2;

/// The distance between two lines of a cell, compared with the height of the text.
const WIDEST_LINE_GAP: f32 = 1.8;

/// What can stand beside a result.
const FLAGS: &str = "h l hh ll a aa high low abn abnormal critical";

const LIMITS: [char; 4] = ['<', '>', '≤', '≥'];

/// More rows than this, and more than half of all rows, do not have a wrapped name by chance. The
/// report then has a line of its own below each result, such as "Final result".
const MOST_BY_CHANCE: usize = 2;

/// Where the rows are, with the lines that can belong to them.
pub fn find(page: &Page) -> Vec<Bounds> {
    let mut found = Vec::new();
    for quarter_turns in 0..4 {
        let rows = rows(page, quarter_turns);
        let mut results = 0;
        let mut wrapped = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            if let Some(result) = result(row) {
                results += 1;
                wrapped.extend(wrapped_row(page, row, result, &rows[index + 1..]));
            }
        }
        if wrapped.len() <= MOST_BY_CHANCE || wrapped.len() * 2 <= results {
            found.extend(wrapped);
        }
    }
    found
}

/// Where the row is, with the lines below that can belong to it. Nothing if there are none, or if
/// the text of the page has them in the right place.
fn wrapped_row(page: &Page, row: &[Cell], result: &Cell, below: &[Vec<Cell>]) -> Option<Bounds> {
    let mut above = row;
    let rest = below.iter().take(MOST_LINES_BELOW).take_while(|below| {
        let is_rest = is_near(above, below) && are_parts(page, row, result, below);
        above = below;
        is_rest
    });
    let rest: Vec<&Cell> = rest.flatten().collect();
    if rest.iter().all(|cell| follows(page, row, cell)) {
        return None;
    }
    let cells = row.iter().chain(rest);
    cells.map(|cell| cell.on_page).reduce(union)
}

/// The result of a row: a number in a cell of its own, with a unit or a range on its right.
fn result(row: &[Cell]) -> Option<&Cell> {
    let number = row.iter().position(is_number)?;
    let mut right = row[number + 1..].iter();
    let is_lab_row = right.any(|cell| is_unit(&cell.text) || is_range(&cell.text));
    is_lab_row.then_some(&row[number])
}

/// "104", "<0.01", "104 H", and "52 L mL/min/", but not "1 tablet" or "9:00 AM".
fn is_number(cell: &Cell) -> bool {
    let mut words = cell.text.split(' ');
    let first = words.next().unwrap_or_default();
    parse(first.trim_start_matches(LIMITS)).is_some()
        && words.all(|word| is_in(FLAGS, &word.to_lowercase()) || is_unit(word))
}

/// "mg/dL", "10^3/uL", and "% of total", but not "05/01/2026".
fn is_unit(text: &str) -> bool {
    text.starts_with('%') || text.contains('/') && text.contains(char::is_alphabetic)
}

/// "70-99", "<5.7", and "> OR = 60", but not the phone number "555-1234".
fn is_range(text: &str) -> bool {
    if text.starts_with(LIMITS) {
        return text.contains(|c: char| c.is_ascii_digit());
    }
    let Some((low, high)) = text.split_once(['-', '–']) else {
        return false;
    };
    let (low, high) = (low.trim(), high.trim());
    let is_phone = low.len() == 3 && high.len() == 4 && !high.contains('.');
    let numbers = parse(low).zip(parse(high));
    !is_phone && numbers.is_some_and(|(low, high)| low < high)
}

fn parse(number: &str) -> Option<f32> {
    let is_digits = number.starts_with(|c: char| c.is_ascii_digit());
    let number = number.replace(',', "");
    number.parse().ok().filter(|_| is_digits)
}

fn is_near(above: &[Cell], below: &[Cell]) -> bool {
    let distance = middle(&above[0].area) - middle(&below[0].area);
    distance < WIDEST_LINE_GAP * height(&above[0].area)
}

/// Each cell starts below a cell of the row, and looks like it. Text below
/// the result, such as "PENDING", is a result of its own.
fn are_parts(page: &Page, row: &[Cell], result: &Cell, below: &[Cell]) -> bool {
    let is_below_result =
        |cell: &Cell| cell.area.left < result.area.right && result.area.left < cell.area.right;
    let looks_like = |cell: &Cell, other: &Cell| {
        (height(&other.area) / height(&cell.area) - 1.0).abs() < 0.05
            && is_bold(page, other) == is_bold(page, cell)
    };
    let is_part = |cell: &Cell| cell_above(row, cell).is_some_and(|other| looks_like(cell, other));
    // "Collected: 05/01/2026" is not a part of a name.
    let has_label = below.iter().any(|cell| cell.text.contains(": "));
    !has_label && !below.iter().any(is_below_result) && below.iter().all(is_part)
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
        // The flag and the unit are in the same cell as the result.
        let one_cell = page(
            "\
EGFR, CALCULATED     1,052 L mL/min/  >60
FROM CYSTATIN",
        );
        assert_eq!(marked(&one_cell), ["EGFR,", "FROM"]);
        let other_rows = page(
            "\
INR, POINT           1.1            0.9-1.2
OF CARE
D-DIMER, HIGH        <0.27          mg/L
SENSITIVITY
HEMATOCRIT,          35.2           %
SPUN
SODIUM               138            mmol/L
POTASSIUM            4.2            mmol/L
CHLORIDE             104            mmol/L",
        );
        let all = [
            "INR,",
            "OF",
            "D-DIMER,",
            "SENSITIVITY",
            "HEMATOCRIT,",
            "SPUN",
        ];
        assert_eq!(marked(&other_rows), all);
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
Metformin 500 mg     1 tablet       05/01/2026
Take with food",
            "\
Heparin              2 or 3 pumps   10 units/hour
with a pump",
            "\
05/10/2026           9:00 AM        Cardiology    555-0100
Arrive early",
            "\
Cardiology           2              555-1234
Second floor",
            "\
Office visit         1              04/03/2026    $95.00
Paid in full",
            "\
Clinic               3              10-2
Room",
            "\
SODIUM               138            mmol/L        135-146
Collected: 05/01/2026",
            // Every result has a line of its own below it.
            "\
Glucose              92             mg/dL         70-99
Fasting
Sodium               138            mmol/L        135-146
Fasting
Potassium            4.2            mmol/L        3.5-5.3
Fasting",
            "\
Glucose              92             mg/dL
Normal range: 70-99
Sodium               138            mmol/L
Normal range: 135-146
Potassium            4.2            mmol/L
Normal range: 3.5-5.3
Calcium              9.4            mg/dL",
            "\
Metformin 500 mg     60             2/day
Take with food
Lisinopril 5 mg      30             1/day
Take with food
Ibuprofen 200 mg     30             3/day
Take with food",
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
