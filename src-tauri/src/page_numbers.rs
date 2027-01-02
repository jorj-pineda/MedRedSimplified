//! A footer such as "Page 1/2" can make the value search doubt a clear date on the
//! next page. Only ignore it when every footer agrees on the label and number format.

use locking::TextLine;

/// Only the value search sees the letters in place of the numbers. Spaces alone
/// could join a web address ending in digits to the date on the next page.
/// Keep the spaces in "1 of 2" because the search counts words.
pub fn hide(footers: &mut [&mut TextLine]) {
    let count = footers.len();
    if count < 2 {
        return;
    }
    let Some((label, separator)) = format_of(&footers[0].text, 1, count) else {
        return;
    };
    for (index, line) in footers.iter().enumerate().skip(1) {
        if format_of(&line.text, index + 1, count) != Some((label, separator)) {
            return;
        }
    }
    let start = label.len() + 1;
    for line in footers {
        let end = without_period(&line.text).len();
        let letters = line.text[start..end].replace(|c| c != ' ', "n");
        line.text.replace_range(start..end, &letters);
    }
}

fn without_period(text: &str) -> &str {
    let text = text.trim_end();
    text.strip_suffix('.').unwrap_or(text)
}

fn format_of(text: &str, page: usize, count: usize) -> Option<(&str, &'static str)> {
    let text = without_period(text);
    for separator in ["/", " / ", " of "] {
        let Some(label) = text.strip_suffix(&format!(" {page}{separator}{count}")) else {
            continue;
        };
        // "Dr. Page" can be a name and "pg" a lab unit.
        let page_label = label.trim_end_matches(':').eq_ignore_ascii_case("page");
        let address = ["http://", "https://", "file://", "about:"]
            .iter()
            .any(|start| label.starts_with(start));
        if page_label || address && !label.contains(' ') {
            return Some((label, separator));
        }
    }
    None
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
        let mut lines: Vec<_> = pages.iter().map(line).collect();
        hide(&mut lines.iter_mut().collect::<Vec<_>>());
        lines.into_iter().map(|line| line.text).collect()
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
            &["Page 1/2", "Page 2 of 2"],
            &["Page 1 / 2", "Page 2/2"],
            &[
                "Infusion with Dr. Page 1 of 2",
                "Infusion with Dr. Page 2 of 2",
            ],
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
            &["José ½ Page 1 of 2", "José ½ Page 2 of 2"],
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
