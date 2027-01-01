//! Finds page numbers such as "1/2", so that the app does not take them for values.
//!
//! "1/2" can also be a date, a score, or half a tablet. So the app calls it not clear, and with it a
//! date at the top of the next page, because a value can go on there. Here the pages of the document
//! must prove that it is a page number. Each page must have the same line with its own number, such
//! as "Page 1/2" and "Page 2/2". A number with a slash must also stand in a footer.
//! "Dr. Page 1/2" in an appointment list can be a visit.

use std::ops::Range;

use locking::TextLine;

const ADDRESSES: [&str; 4] = ["http://", "https://", "file://", "about:"];

/// Puts letters in place of the page numbers. Only the search for values sees this text. With
/// spaces, the end of a web address could seem to go on in a date on the next page. The spaces in
/// "1 of 2" stay, because the search counts the words of a line.
pub fn hide(pages: &mut [Vec<TextLine>], footers: impl Iterator<Item = Option<usize>>) {
    if pages.len() < 2 {
        return;
    }
    let count = pages.len();
    let numbers: Vec<Vec<PageNumber>> = pages
        .iter()
        .enumerate()
        .zip(footers)
        .map(|((index, lines), footer)| page_numbers(lines, index + 1, count, footer))
        .collect();
    for (lines, on_page) in pages.iter_mut().zip(&numbers) {
        for number in on_page {
            let is_on_page = |page: &Vec<PageNumber>| page.iter().any(|n| n.start == number.start);
            if numbers.iter().all(is_on_page) {
                let text = &mut lines[number.line].text;
                let letters = text[number.range.clone()].replace(|c| c != ' ', "n");
                text.replace_range(number.range.clone(), &letters);
            }
        }
    }
}

struct PageNumber {
    line: usize,
    range: Range<usize>,
    /// The text before the number.
    start: String,
}

/// The lines that end with the number of their page.
fn page_numbers(
    lines: &[TextLine],
    page: usize,
    count: usize,
    footer: Option<usize>,
) -> Vec<PageNumber> {
    let mut numbers = Vec::new();
    for (line, text) in lines.iter().enumerate() {
        if let Some(range) = number_at_end(&text.text, page, count) {
            if text.text[range.clone()].contains('/') && Some(line) != footer {
                continue;
            }
            let start = text.text[..range.start].to_string();
            numbers.push(PageNumber { line, range, start });
        }
    }
    numbers
}

/// Where the page number is, if the text ends with one.
fn number_at_end(text: &str, page: usize, count: usize) -> Option<Range<usize>> {
    let text = text.trim_end();
    let text = text.strip_suffix('.').unwrap_or(text);
    let forms = [
        format!(" {page}/{count}"),
        format!(" {page} / {count}"),
        format!(" {page} of {count}"),
    ];
    let before = forms.iter().find_map(|form| text.strip_suffix(&**form))?;
    let label = if text[before.len()..].contains('/') {
        before
    } else {
        before.rsplit(' ').next()?
    };
    // Not "pg", which is also a unit in lab reports.
    let has_label = label.trim_end_matches(':').eq_ignore_ascii_case("page");
    let is_address = ADDRESSES.iter().any(|start| before.starts_with(start));
    (has_label || is_address && !before.contains(' ')).then_some(before.len() + 1..text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of each page after `hide`. Each page has one line. A "|" starts a
    /// new column.
    fn hidden(pages: &[&str]) -> Vec<String> {
        let line = |text: &&str| TextLine {
            text: text.replace('|', " "),
            columns: text.match_indices('|').map(|(at, _)| at + 1).collect(),
        };
        let mut lines: Vec<Vec<TextLine>> = pages.iter().map(|text| vec![line(text)]).collect();
        hide(&mut lines, std::iter::repeat(Some(0)));
        lines.iter().map(|page| page[0].text.clone()).collect()
    }

    #[test]
    fn hides_a_page_number_that_every_page_has() {
        for (pages, expected) in [
            (["Page 1/2", "Page 2/2"], ["Page nnn", "Page nnn"]),
            (["PAGE 1 / 2", "PAGE 2 / 2"], ["PAGE n n n", "PAGE n n n"]),
            (
                ["Page: 1 of 2.", "Page: 2 of 2."],
                ["Page: n nn n.", "Page: n nn n."],
            ),
            (
                ["José ½ Page 1 of 2", "José ½ Page 2 of 2"],
                ["José ½ Page n nn n", "José ½ Page n nn n"],
            ),
            (
                ["file:///tmp/visit.html|1/2", "file:///tmp/visit.html|2/2"],
                ["file:///tmp/visit.html nnn", "file:///tmp/visit.html nnn"],
            ),
        ] {
            assert_eq!(hidden(&pages), expected);
        }
    }

    #[test]
    fn keeps_everything_that_can_be_a_value() {
        for pages in [
            // Only one page has it, or the pages do not agree.
            &["Dr. Page 1/2", "Rest"][..],
            &["https://visit.example.org 1/2", "Rest"],
            &["Page 1/2", ""],
            &["Page 1/2", "Page 1/2"],
            &["Page 1/2", "Dr. Page 2/2"],
            &["Page 1/3", "Page 2/3"],
            &["Page 1/3", "Page 2/3", "Rest"],
            &["Page 1/1"],
            // Something comes after it.
            &["Page 1/2 tablet", "Page 2/2 tablet"],
            &["Dr. Page|1/2|9:00 AM", "Dr. Page|2/2|9:00 AM"],
            &[
                "https://a.example|1/2|9:00 AM",
                "https://a.example|2/2|9:00 AM",
            ],
            &["https://a.example|1/2|tablet BID", "Rest"],
            // Nothing says that it is a page number. "pg" is also the picogram.
            &["1/2", "2/2"],
            &["Take 1/2", "Take 2/2"],
            &["José ½ Page 1/2", "José ½ Page 2/2"],
            &["Dr. Page|1 / 2", "Dr. Page|2 / 2"],
            &["Vitamin B12 pg 1/2", "Vitamin B12 pg 2/2"],
            &["Homepage 1/2", "Homepage 2/2"],
            &["See https://a.example 1/2", "See https://a.example 2/2"],
        ] {
            let same: Vec<String> = pages.iter().map(|text| text.replace('|', " ")).collect();
            assert_eq!(hidden(pages), same);
        }
    }
}
