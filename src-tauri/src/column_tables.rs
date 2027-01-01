//! Finds tables that the PDF stores column by column.
//!
//! The app shows the text in the order that the PDF stores it. It then shows all names of such a
//! table, and after them all doses or results: "Sodium", "Potassium", "138", "5.9 H". Nothing tells
//! which result belongs to which test. The app does not put the rows together, because the lines of
//! two lists can stand beside each other by chance. It marks the table, and the person must read it on
//! the page itself.

use extraction::{Bounds, Page};

/// Where the tables are, with their headings.
pub fn find(_page: &Page) -> Vec<Bounds> {
    Vec::new()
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
