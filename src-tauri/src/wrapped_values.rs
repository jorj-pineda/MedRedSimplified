//! Tells whether a text goes on at the start of the next line, as a paragraph or a cell of a table
//! does when it has no room left.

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
            ("Your sugar over 3", "months.", ["3", "months"], ""),
            (
                "Before, you took 1 tablet once a",
                "day.",
                ["once a", "day"],
                "una vez al día",
            ),
            (
                "Take 1 tablet twice",
                "a day with food",
                ["twice", "a day"],
                "dos veces al día",
            ),
            (
                "Take 1 tablet by mouth 2 (two)",
                "times daily with meals",
                ["2 (two)", "times daily"],
                "dos veces al día",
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

    /// Only a line without room for the next word shows why the text goes on below.
    #[test]
    fn a_short_line_does_not_go_on() {
        let found = values(page(&[
            (100.0, 0.0, "This line shows how wide the paragraph is"),
            (100.0, 1.0, "Take 1 tablet twice"),
            (100.0, 2.0, "a day"),
        ]));
        assert!(
            are_unclear(&found[1][1..]) && are_unclear(&found[2]),
            "{found:?}"
        );
        // Two lines alone do not show how wide the paragraph is.
        let found = values(page(&[
            (100.0, 1.0, "Take 1 tablet twice"),
            (100.0, 2.0, "a day"),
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
            (100.0, 1.0, "Take 1 tablet twice"),
        ];
        // Another column, a wider space, the same line, and a line above.
        for (left, row) in [
            (60.0, 2.0),
            (112.0, 2.0),
            (100.0, 3.0),
            (100.0, 0.5),
            (300.0, 1.0),
        ] {
            let found = values(page(&[above[0], above[1], (left, row, "a day")]));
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
            (100.0, 1.0, "Take 1 tablet twice"),
            (100.0, 2.0, "a day"),
        ];
        let change: [fn(&mut Page); 4] = [
            |page| page.lines[1].tokens[3].may_be_apart = true,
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
