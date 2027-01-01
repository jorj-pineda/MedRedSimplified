//! Finds page numbers such as "1/2", so that the app does not take them for values.
//!
//! "1/2" can also be a date, a score, or half a tablet. So the app calls it not clear, and with it a
//! date at the top of the next page, because a value can go on there. Here the pages of the document
//! must prove that it is a page number: "1/2" on the first page of two, after "Page" or after the
//! address that a browser prints.

use std::ops::Range;

use locking::TextLine;

const ADDRESSES: [&str; 4] = ["http://", "https://", "file://", "about:"];

/// Puts spaces in place of a page number. Only the search for values sees this text. `page` counts
/// from one.
pub fn hide(line: &mut TextLine, page: usize, pages: usize) {
    let ends = line.columns.iter().copied().chain([line.text.len()]);
    let numbers: Vec<Range<usize>> = ends
        .filter_map(|end| number_at_end(&line.text[..end], page, pages))
        .collect();
    for number in numbers {
        let spaces = " ".repeat(number.len());
        line.text.replace_range(number, &spaces);
    }
}

/// Where the page number is, if the text ends with one.
fn number_at_end(text: &str, page: usize, pages: usize) -> Option<Range<usize>> {
    let text = text.trim_end();
    let text = text.strip_suffix('.').unwrap_or(text);
    let forms = [
        format!(" {page}/{pages}"),
        format!(" {page} / {pages}"),
        format!(" {page} of {pages}"),
    ];
    let before = forms.iter().find_map(|form| text.strip_suffix(&**form))?;
    let last_word = before.rsplit(' ').next()?.to_lowercase();
    // Not "pg", which is also a unit in lab reports.
    let has_label = last_word.trim_end_matches(':') == "page";
    let is_address = ADDRESSES.iter().any(|start| before.starts_with(start));
    (has_label || is_address && !before.contains(' ')).then_some(before.len() + 1..text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text on the first page of two. A "|" starts a new column.
    fn hidden(text: &str) -> String {
        let mut line = TextLine {
            text: text.replace('|', " "),
            columns: text.match_indices('|').map(|(at, _)| at + 1).collect(),
        };
        hide(&mut line, 1, 2);
        assert_eq!(line.text.len(), text.len());
        line.text.trim_end().to_string()
    }

    #[test]
    fn hides_a_page_number() {
        for (text, rest) in [
            ("Page 1/2", "Page"),
            ("PAGE 1 / 2", "PAGE"),
            ("Page: 1 of 2.", "Page:             ."),
            ("Jane Doe Page 1/2", "Jane Doe Page"),
            ("Jane Doe|Page 1/2", "Jane Doe Page"),
            ("about:blank 1/2", "about:blank"),
            (
                "https://my.example.org/visit|1/2",
                "https://my.example.org/visit",
            ),
            ("file:///tmp/visit.html|1/2", "file:///tmp/visit.html"),
        ] {
            let words = |text: &str| {
                text.split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>()
            };
            assert_eq!(words(&hidden(text)), words(rest), "{text}");
        }
        assert_eq!(
            hidden("Page 1/2|Printed 7/22/2026"),
            "Page     Printed 7/22/2026"
        );
    }

    #[test]
    fn keeps_everything_that_can_be_a_value() {
        for text in [
            "1/2",
            "Take 1/2",
            "Aspirin|1/2",
            "Page 1/2 tablet",
            "Page 1/2 Printed 7/22/2026",
            "Page 2/2",
            "Page 1/3",
            "Page 11/2",
            "Page 1/22",
            "Homepage 1/2",
            "See https://my.example.org 1/2",
            "Pain 1/2",
            // Picograms, a unit in lab reports.
            "pg 1/2",
            "Vitamin B12 Pg 1/2",
            "Vitamin B12 pg|1/2",
            "pg. 1 of 2",
            "1/2|Page",
            "1 of 2",
        ] {
            assert_eq!(hidden(text), text.replace('|', " "));
        }
    }
}
