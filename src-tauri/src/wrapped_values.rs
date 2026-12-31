//! Tells whether a text goes on at the start of the next line, as a paragraph or a cell of a table
//! does when it has no room left.

use extraction::{Bounds, Line, Page, Token, UNKNOWN_CHARACTER};

use crate::page_view::{is_next_word, is_on_page};
use crate::segments::starts_item;

/// The distance between two lines of a paragraph, compared with the height of the text.
const LINE_DISTANCES: std::ops::Range<f32> = 0.8..1.6;

/// The width of a space, compared with the height of the text.
const SPACE: f32 = 0.25;

/// How far apart the left edges of two lines of a paragraph can be, compared with the height of the
/// text.
const LEFT_EDGES: f32 = 0.15;

/// How much shorter another line must be at most to show how wide a paragraph or a column is, compared
/// with the height of the text. It ends where a word had no room.
const RAGGED_EDGE: f32 = 3.5;

/// The words of a line without a column between them.
struct Cell<'a> {
    tokens: &'a [Token],
    /// Where its other lines can start: at a bullet or a number such as "1.", or at the text after it.
    lefts: Vec<f32>,
}

/// Returns for each line whether its last column goes on at the start of the next line. The next word
/// must have had no room, because an author can also put two texts below each other. `touched` are the
/// lines that an unread area covers. It can hide a part of the value, so they stand alone.
pub fn find(page: &Page, touched: &[bool]) -> Vec<bool> {
    let cells: Vec<Vec<Cell>> = page.lines.iter().map(|line| cells(page, line)).collect();
    let goes_on = |line: usize| {
        let below = cells.get(line + 1).and_then(|cells| cells.first());
        let (Some(above), Some(below)) = (cells[line].last(), below) else {
            return false;
        };
        !touched[line]
            && !touched[line + 1]
            && is_same_text(above, below)
            && !has_room(page, &cells, above, below)
    };
    (0..cells.len()).map(goes_on).collect()
}

/// Returns nothing for a line that does not run from left to right.
fn cells<'a>(page: &Page, line: &'a Line) -> Vec<Cell<'a>> {
    if line.quarter_turns != 0 || !line.tokens.iter().all(|token| is_on_page(page, token)) {
        return Vec::new();
    }
    let columns = line
        .tokens
        .chunk_by(|before, next| is_next_word(line, &before.bounds, &next.bounds));
    let cell = |(index, tokens): (usize, &'a [Token])| {
        let texts = if index == 0 && starts_item(line) {
            2
        } else {
            1
        };
        let starts = tokens.iter().take(texts);
        Cell {
            tokens,
            lefts: starts.map(|token| token.bounds.left).collect(),
        }
    };
    columns.enumerate().map(cell).collect()
}

fn is_same_text(above: &Cell, below: &Cell) -> bool {
    let mut tokens = above.tokens.iter().chain(below.tokens);
    if tokens.any(|token| token.may_be_apart || token.text.contains(UNKNOWN_CHARACTER)) {
        return false;
    }
    let (last, first) = (end(above), &below.tokens[0]);
    let size = height(&first.bounds);
    let distance = (last.bounds.bottom - first.bounds.bottom) / size;
    // A capital letter or a number can start another item.
    first.text.starts_with(char::is_lowercase)
        && (height(&last.bounds) / size - 1.0).abs() < 0.05
        && LINE_DISTANCES.contains(&distance)
        && starts_at(above, first.bounds.left, size)
}

/// Whether the first word below had room after the last one above. The next column on the right ends
/// the room, and so does the longest line that starts at the same place, if another one is as long.
fn has_room(page: &Page, cells: &[Vec<Cell>], above: &Cell, below: &Cell) -> bool {
    let (last, first) = (end(above).bounds, below.tokens[0].bounds);
    let size = height(&first);
    let needed = last.right + SPACE * size + first.right - first.left;
    let is_beside = |other: &Bounds| {
        other.left > last.right && other.bottom < last.top && last.bottom < other.top
    };
    let mut tokens = page.lines.iter().flat_map(|line| &line.tokens);
    if tokens.any(|token| is_beside(&token.bounds) && token.bounds.left < needed) {
        return false;
    }
    let same_start = cells.iter().flatten().filter(|cell| {
        let mut lefts = cell.lefts.iter();
        lefts.any(|left| starts_at(above, *left, size))
    });
    let ends: Vec<f32> = same_start.map(|cell| end(cell).bounds.right).collect();
    let long = ends
        .iter()
        .filter(|end| **end > last.right - RAGGED_EDGE * size);
    // One of them is the line itself.
    long.count() < 2 || ends.iter().any(|end| *end >= needed)
}

fn starts_at(cell: &Cell, left: f32, size: f32) -> bool {
    let mut lefts = cell.lefts.iter();
    lefts.any(|other| (other - left).abs() < LEFT_EDGES * size)
}

fn end<'a>(cell: &Cell<'a>) -> &'a Token {
    &cell.tokens[cell.tokens.len() - 1]
}

fn height(bounds: &Bounds) -> f32 {
    bounds.top - bounds.bottom
}

#[cfg(test)]
mod tests {
    use extraction::{Bounds, Line, Page, Token};

    use crate::page_view::page_views;

    /// Text 10 points high, where every character is 5 points wide. Each text has its left edge and
    /// the place of its line, 13 points apart, counted from the top.
    fn page(texts: &[(f32, f32, &str)]) -> Page {
        let line = |(left, row, text): &(f32, f32, &str)| {
            let bottom = 700.0 - row * 13.0;
            let mut left = *left;
            let token = |word: &str| {
                let right = left + word.chars().count() as f32 * 5.0;
                let bounds = Bounds {
                    left,
                    bottom,
                    right,
                    top: bottom + 10.0,
                };
                left = right + 3.0;
                Token {
                    text: word.to_string(),
                    bounds,
                    hidden: false,
                    is_bold: false,
                    may_be_apart: false,
                }
            };
            Line {
                tokens: text.split(' ').map(token).collect(),
                quarter_turns: 0,
            }
        };
        Page {
            width: 612.0,
            height: 792.0,
            lines: texts.iter().map(line).collect(),
            unread: Vec::new(),
            changed_rows: Vec::new(),
        }
    }

    /// The values of each line with their Spanish explanation, or "unclear".
    fn values(page: Page) -> Vec<Vec<(String, String)>> {
        let view = page_views(vec![page]).remove(0);
        let of_line = |parts: Vec<crate::page_view::Part>| {
            let parts = parts.into_iter();
            parts
                .filter_map(|part| {
                    let explanation = part.value?.explanation;
                    let explanation = explanation.map_or("unclear".to_string(), |text| text.es);
                    Some((part.text, explanation))
                })
                .collect()
        };
        view.lines.into_iter().map(of_line).collect()
    }

    /// The last value of the first text and the first one of the second, in a paragraph with a full
    /// line above them.
    fn in_paragraph(first: &str, second: &str) -> [(String, String); 2] {
        let start = 100.0;
        let filler = "x".repeat(first.chars().count());
        let found = values(page(&[
            (start, 0.0, &filler),
            (start, 1.0, first),
            (start, 2.0, second),
        ]));
        [
            found[1].last().unwrap().clone(),
            found[2].first().unwrap().clone(),
        ]
    }

    fn are_unclear(found: &[(String, String)]) -> bool {
        found.iter().all(|value| value.1 == "unclear")
    }

    #[test]
    fn a_value_that_wraps_in_a_paragraph_is_clear() {
        for (first, second, parts, explanation) in [
            ("Take ½ tablet (5", "mg) at night", ["5", "mg"], ""),
            ("Take metformin 1,000", "mg tablet", ["1,000", "mg"], ""),
            (
                "Take 1 tablet every",
                "other day",
                ["every", "other day"],
                "un día sí y un día no",
            ),
            (
                "Before, you took 1 tablet once a",
                "day.",
                ["once a", "day"],
                "una vez al día",
            ),
            (
                "Take 1 tablet every 6 hours as",
                "needed for pain",
                ["every 6 hours as", "needed"],
                "cada 6 horas, solo si lo necesita",
            ),
            (
                "Take 1 tablet by mouth 2 (two)",
                "times daily with meals",
                ["2 (two)", "times daily"],
                "2 veces al día",
            ),
        ] {
            let expected = parts.map(|part| (part.to_string(), explanation.to_string()));
            assert_eq!(in_paragraph(first, second), expected, "{first} / {second}");
        }
    }

    #[test]
    fn a_value_that_wraps_in_a_cell_is_clear() {
        // The next column starts at 200, so "mg)" has no room after "(5".
        let found = values(page(&[
            (20.0, 0.0, "Lisinopril"),
            (120.0, 0.0, "½ tablet (5"),
            (120.0, 1.0, "mg)"),
            (200.0, 0.0, "Once a day"),
            (20.0, 4.0, "Medicine"),
            (120.0, 4.0, "Dose"),
        ]));
        assert_eq!(found[1].last().unwrap(), &("5".into(), String::new()));
        assert_eq!(found[2], [("mg".to_string(), String::new())]);
    }

    #[test]
    fn a_value_can_wrap_twice() {
        let found = values(page(&[
            (100.0, 0.0, "Kidneys 58"),
            (100.0, 1.0, "mL/min/1.73"),
            (100.0, 2.0, "m² today"),
        ]));
        let expected = ["58", "mL/min/1.73", "m²"].map(|part| (part.to_string(), String::new()));
        assert_eq!(found.concat(), expected);
    }

    /// The first line can be a whole order, so the next one can be another order.
    #[test]
    fn a_whole_order_does_not_go_on() {
        for (first, second) in [
            ("give aspirin 325 mg once", "daily weights"),
            ("give aspirin 325 mg once", "weekly labs"),
            ("give aspirin 325 mg once", "a week later repeat CBC"),
            ("give aspirin 325 mg once", "a day later check BP"),
            ("call the clinic twice", "a day later rest"),
            ("take 1 tablet of each", "morning labs at 8 AM"),
            ("apply 1 drop to each", "night shield required"),
            ("repeat 10 times each", "day 2: add stairs"),
            ("do 3 sets x 3", "day 2: add stairs"),
        ] {
            let found = in_paragraph(first, second);
            assert!(are_unclear(&found), "{found:?}");
        }
        for (second, explanation) in [
            ("as needed oxygen", "solo si lo necesita"),
            ("every 4 hours vitals", "cada 4 horas"),
        ] {
            let found = in_paragraph("take 1 tablet daily", second);
            let explanations = found.map(|value| value.1);
            assert_eq!(explanations, ["todos los días", explanation]);
        }
        // The other lines are far shorter, so they do not show where the text ends.
        let found = values(page(&[
            (100.0, 0.0, "Plan"),
            (100.0, 1.0, "Take 1 tablet once a"),
            (100.0, 2.0, "day"),
        ]));
        assert!(
            are_unclear(&found[1][1..]) && are_unclear(&found[2]),
            "{found:?}"
        );
    }

    #[test]
    fn a_wrapped_unit_beside_a_result_stays_in_its_line() {
        for (unit, rest) in [("mL/min/1.73", "m2"), ("ng/mL", "feu")] {
            let found = values(page(&[
                (300.0, 0.0, "Units"),
                (300.0, 1.0, "mL/min/1.73"),
                (54.0, 2.0, "eGFR"),
                (130.0, 2.0, "58"),
                (300.0, 2.0, unit),
                (300.0, 3.0, rest),
            ]));
            assert!(found.concat().iter().any(|value| value.0.starts_with("58")));
        }
        let mut row = page(&[
            (54.0, 1.0, "eGFR"),
            (200.0, 0.0, "Test-units"),
            (200.0, 1.0, "mL/min/1.73"),
            (200.0, 2.0, "m2"),
        ]);
        let result = page(&[(130.0, 1.0, "58")]).lines.remove(0);
        let unit = row.lines.remove(2);
        row.lines[0].tokens.extend(result.tokens);
        row.lines[0].tokens.extend(unit.tokens);
        row.lines.swap(0, 1);
        let found = values(row);
        assert_eq!(found[1], [("58 mL/min/1.73".to_string(), String::new())]);
    }

    /// Only a line without room for the next word shows why the text goes on below.
    #[test]
    fn a_short_line_does_not_go_on() {
        let found = values(page(&[
            (100.0, 0.0, "This line shows how wide the paragraph is"),
            (100.0, 1.0, "Take 1 tablet once a"),
            (100.0, 2.0, "day"),
        ]));
        assert!(
            are_unclear(&found[1][1..]) && are_unclear(&found[2]),
            "{found:?}"
        );
        // Two lines alone do not show how wide the paragraph is.
        let found = values(page(&[
            (100.0, 1.0, "Take 1 tablet once a"),
            (100.0, 2.0, "day"),
        ]));
        assert!(
            are_unclear(&found[0][1..]) && are_unclear(&found[1]),
            "{found:?}"
        );
    }

    #[test]
    fn a_line_in_another_place_does_not_go_on() {
        let above = [
            (100.0, 0.0, "xxxxxxxxxxxxxxxxxxx"),
            (100.0, 1.0, "Take 1 tablet once a"),
        ];
        // Another column, a wider space, the same line, and a line above.
        for (left, row) in [
            (60.0, 2.0),
            (112.0, 2.0),
            (100.0, 3.0),
            (100.0, 0.5),
            (300.0, 1.0),
        ] {
            let found = values(page(&[above[0], above[1], (left, row, "day")]));
            assert!(
                are_unclear(&found[1][1..]) && are_unclear(&found[2]),
                "{left} {row}: {found:?}"
            );
        }
    }

    #[test]
    fn text_with_a_mark_or_another_size_does_not_go_on() {
        let lines = [
            (100.0, 0.0, "xxxxxxxxxxxxxxxxxxx"),
            (100.0, 1.0, "Take 1 tablet once a"),
            (100.0, 2.0, "day with food"),
        ];
        let change: [fn(&mut Page); 6] = [
            |page| page.unread = vec![page.lines[1].tokens[4].bounds],
            |page| page.unread = vec![page.lines[2].tokens[1].bounds],
            |page| page.lines[1].tokens[4].may_be_apart = true,
            |page| page.lines[2].tokens[0].may_be_apart = true,
            |page| page.lines[2].tokens[0].bounds.top += 2.0,
            |page| page.lines[2].quarter_turns = 1,
        ];
        for (index, change) in change.iter().enumerate() {
            let mut page = page(&lines);
            change(&mut page);
            let found = values(page);
            assert!(are_unclear(&found[1][1..]), "{index}: {found:?}");
            assert!(are_unclear(&found[2]), "{index}: {found:?}");
        }
    }

    /// A line with a capital letter or a number can be an item or a sentence of its own.
    #[test]
    fn a_line_that_can_start_something_new_does_not_go_on() {
        for (first, second) in [
            ("Take 1 tablet twice", "Daily weight"),
            ("Take 1 tablet every", "6 hours"),
            ("Your visit is on Jul", "30"),
            ("Take 1", "½ tablet"),
        ] {
            let found = in_paragraph(first, second);
            assert!(are_unclear(&found), "{found:?}");
        }
        // What the whole text means is unclear on one line too.
        let found = in_paragraph("Take 2 tablets 3", "times in a row");
        assert!(are_unclear(&found), "{found:?}");
    }
}
