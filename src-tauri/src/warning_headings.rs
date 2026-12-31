//! Finds lists that lose their warning heading, such as "Do not take:".
//!
//! The app shows the text in the order that the PDF stores it. If the PDF stores a heading after its
//! list, "Do not take:" can stand right above the medicines of the next heading. If two headings
//! share a line, as in a table with "Take" and "Do not take", nothing tells which list is which. The
//! app does not move the text, because its place does not prove which heading it belongs to. It marks
//! the place, and the person must read it on the page itself.

use extraction::{Bounds, Page};

/// Where the headings are, with the lists that can belong to them.
pub fn find(_page: &Page) -> Vec<Bounds> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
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

    /// The first words of the lines with a mark, in the order of the page.
    fn marked(page: &Page) -> Vec<&str> {
        let areas = find(page);
        let mut words: Vec<_> = page.lines.iter().map(|line| &line.tokens[0]).collect();
        words.sort_by(|a, b| b.bounds.top.total_cmp(&a.bounds.top));
        let is_marked = |word: &Bounds| {
            let mut areas = areas.iter();
            areas.any(|area| {
                area.bottom <= word.bottom && word.top <= area.top && area.left <= word.left
            })
        };
        words
            .into_iter()
            .filter(|word| is_marked(&word.bounds))
            .map(|word| &*word.text)
            .collect()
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
    fn marks_lists_that_share_their_lines() {
        for drawing in [
            "\
Take:               Do not take:
Metformin 500 mg    Ibuprofen 400 mg
Lisinopril 10 mg    Naproxen 250 mg",
            "\
STOP taking         CONTINUE
Ibuprofen           Metformin",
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
        let last = page.lines.last().unwrap().tokens[2].bounds;
        assert_eq!((area.right, area.bottom), (last.right, last.bottom));
        assert_eq!(area.top, page.lines[0].tokens[0].bounds.top);
    }

    #[test]
    fn marks_a_sideways_heading_beside_its_list() {
        let mut page = page(
            "\
      Ibuprofen 400 mg
      Naproxen 250 mg
      Aspirin 325 mg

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
        let tokens = vec![word("DO", 676.0), word("NOT", 688.0), word("TAKE", 700.0)];
        page.lines.push(extraction::Line {
            tokens,
            quarter_turns: 1,
        });
        assert_eq!(marked(&page)[1..], ["Ibuprofen", "Naproxen", "Aspirin"]);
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
            // Sentences.
            "\
Do not stop this medicine.    Call us with questions.
Take it with food.            We are open every day.",
        ] {
            assert_eq!(marked(&page(drawing)), [""; 0], "{drawing}");
        }
        // The end of the page is stored first, and it is far below the list.
        let footer = "Do not take:\nIbuprofen\n\n\n\n\nPage 1";
        assert_eq!(marked(&stored_as(footer, &[2, 0, 1])), [""; 0]);
    }
}
