//! Splits a document into the parts that the app translates one at a time.
//!
//! Half a sentence can say the opposite of the whole, as in "Do not take Advil or / Tylenol". The
//! same is true for an item in a list that starts with "Do not:". So two lines are separate only if
//! there is a clear sign that the first one is complete. Without one, both stay in the original.

use extraction::{Line, Page, Token, UNKNOWN_CHARACTER};
use serde::Serialize;

/// Lines of one page that belong together. It has no text of its own, so that it cannot differ from
/// the lines.
#[derive(Clone, Copy, Serialize)]
pub struct Segment {
    /// The first line, counted from zero.
    pub start: usize,
    /// The line after the last one.
    pub end: usize,
    /// If this is false, the segment must stay in the original.
    #[serde(skip)]
    pub can_translate: bool,
}

/// How a line relates to the line below it.
#[derive(Clone, Copy, PartialEq)]
enum Link {
    Separate,
    SameSentence,
    Unsure,
}

/// A sentence that continues on the next page can have headers and footers in the middle. This is
/// how many lines at the top and bottom of a page may be one of those.
const EDGE: usize = 3;

/// A line that starts with one of these can change the meaning of the line above.
const CONTINUES: &[&str] = &[
    "and", "but", "except", "nor", "only", "or", "unless", "until",
];

/// A line with one of these can change the meaning of a list below it.
const GUARDS: &[&str] = &[
    "after",
    "avoid",
    "before",
    "cannot",
    "discontinue",
    "during",
    "except",
    "if",
    "instead",
    "limit",
    "neither",
    "never",
    "no",
    "none",
    "nor",
    "not",
    "nothing",
    "only",
    "refrain",
    "skip",
    "stop",
    "stopped",
    "stopping",
    "unless",
    "until",
    "when",
    "while",
    "without",
];

/// These end with a period in the middle of a sentence.
const ABBREVIATIONS: &[&str] = &[
    "appt", "approx", "apt", "ave", "blvd", "dept", "dr", "drs", "etc", "ext", "fig", "hr", "hrs",
    "inc", "jr", "max", "min", "mins", "mr", "mrs", "ms", "mt", "no", "pt", "pts", "rd", "sr",
    "st", "ste", "tab", "tabs", "tbsp", "tel", "tsp", "vs", "wk", "wks",
];

/// Returns the segments of each page. They follow each other and cover every line. All pages go
/// together, because a sentence can continue on the next one.
pub fn split(pages: &[Page]) -> Vec<Vec<Segment>> {
    let pages: Vec<&[Line]> = pages.iter().map(|page| page.lines.as_slice()).collect();
    let pages = pages.as_slice();
    let body = body_height(pages);
    let mut links = Vec::new();
    let mut keep = Vec::new();
    for page in pages {
        let page_links = link_lines(page, body);
        keep.push(unsure_lines(page, &page_links));
        links.push(page_links);
    }
    keep_sentences_across_pages(pages, &links, &mut keep);
    keep_guarded_lists(pages, &links, body, &mut keep);

    let mut segments = Vec::new();
    for page in 0..pages.len() {
        let groups = groups(&links[page]).into_iter();
        let segment = |(start, end): (usize, usize)| Segment {
            start,
            end: end + 1,
            can_translate: !keep[page][start..=end].contains(&true),
        };
        segments.push(groups.map(segment).collect());
    }
    segments
}

/// Returns one link for each line of a page. The last one has no line below it.
fn link_lines(page: &[Line], body: f32) -> Vec<Link> {
    let page_right = page.iter().map(right).fold(0.0, f32::max);
    let mut links: Vec<Link> = (0..page.len())
        .map(|line| match page.get(line + 1) {
            Some(_) => link(page, line, page_right, body),
            None => Link::Separate,
        })
        .collect();
    // If a joined sentence never ends, its lines may be a list.
    for (start, end) in groups(&links) {
        if start < end && !is_finished(&page[end]) {
            links[start..end].fill(Link::Unsure);
        }
    }
    links
}

/// Compares a line with the one below it.
fn link(page: &[Line], line: usize, page_right: f32, body: f32) -> Link {
    let (above, below) = (&page[line], &page[line + 1]);
    let below_continues = continues(below) && !has_bullet(below);
    if below_continues {
        let is_long = right(above) - left(above) > (page_right - left(above)) * 2.0 / 3.0;
        let is_joined = is_long
            && !is_finished(above)
            && !above.text().ends_with(['-', '‐'])
            && !has_wide_gap(above)
            && !has_wide_gap(below)
            && is_next_line_of_paragraph(above, below);
        if is_joined {
            Link::SameSentence
        } else {
            Link::Unsure
        }
    } else if is_table_row(above)
        || is_heading(page, line, body)
        || is_heading(page, line + 1, body)
    {
        Link::Separate
    } else if has_wide_gap(above) {
        // The end of the line is not the end of every column.
        Link::Unsure
    } else if is_finished(above) || has_bullet(below) || is_next_item(above, below) {
        Link::Separate
    } else {
        Link::Unsure
    }
}

/// Joined lines, as the first and last line of each group.
fn groups(links: &[Link]) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut start = 0;
    for (line, link) in links.iter().enumerate() {
        if *link != Link::SameSentence {
            groups.push((start, line));
            start = line + 1;
        }
    }
    groups
}

/// Finds the lines of one page that must stay in the original.
fn unsure_lines(page: &[Line], links: &[Link]) -> Vec<bool> {
    let is_unsure = |line: usize| {
        let above = line.checked_sub(1).map(|above| links[above]);
        links[line] == Link::Unsure
            || cannot_stand_alone(&page[line])
            || above == Some(Link::Unsure)
            || has_wide_gap(&page[line])
            || !has_prose(&page[line].text())
    };
    let mut keep: Vec<bool> = (0..page.len()).map(is_unsure).collect();
    // A wrapped sentence can end with a line that has only a number.
    for (start, end) in groups(links).into_iter().filter(|(start, end)| start < end) {
        let has_unsure_edge = links[end] == Link::Unsure
            || start > 0 && links[start - 1] == Link::Unsure
            || page[start..=end].iter().any(has_wide_gap)
            || page[start..=end].iter().any(cannot_stand_alone);
        keep[start..=end].fill(has_unsure_edge);
    }
    keep
}

/// A sentence can continue on the next page, with headers and footers in the middle.
fn keep_sentences_across_pages(pages: &[&[Line]], links: &[Vec<Link>], keep: &mut [Vec<bool>]) {
    for next in 1..pages.len() {
        let (above, below) = (pages[next - 1], pages[next]);
        let edge = above.len().saturating_sub(EDGE);
        // Joined lines form a sentence that starts and ends on its own page.
        let joins_next = |page: usize, line: usize| links[page][line] == Link::SameSentence;
        let is_end = |line: usize| {
            let text = &above[line];
            is_finished(text) || is_page_number(text) || joins_next(next - 1, line)
        };
        let is_middle =
            |line: usize| continues(&below[line]) && !(line > 0 && joins_next(next, line - 1));
        let is_clear = !above.is_empty()
            && !below.is_empty()
            && (edge..above.len()).all(is_end)
            && !(0..below.len().min(EDGE)).any(is_middle);
        if is_clear {
            continue;
        }
        keep[next - 1][edge..].fill(true);
        // The rest of the sentence may take more lines than the edge.
        let first_end = below.iter().skip(EDGE - 1).position(is_finished);
        let end = first_end.map_or(below.len(), |line| EDGE + line);
        keep[next][..end].fill(true);
    }
}

/// Keeps every list with a "not" or an "if" in the line that introduces it, because the items do
/// not repeat it. Such a list ends at the next heading.
fn keep_guarded_lists(pages: &[&[Line]], links: &[Vec<Link>], body: f32, keep: &mut [Vec<bool>]) {
    let mut is_guarded = false;
    for number in 0..pages.len() {
        let page = pages[number];
        for (start, end) in groups(&links[number]) {
            // A header or footer can look like a heading.
            let is_header = number > 0 && start < EDGE;
            let is_footer = number + 1 < pages.len() && start + EDGE >= page.len();
            if is_heading(page, start, body) && !is_header && !is_footer {
                is_guarded = false;
            }
            let text = joined_text(&page[start..=end]);
            // If the page ends here, the list can start on the next one.
            let is_near_end = end + EDGE >= page.len();
            let next_page = pages.get(number + 1).filter(|_| is_near_end);
            let next_lines = next_page
                .into_iter()
                .flat_map(|page| page.iter().take(EDGE));
            let mut lines_below = page.iter().skip(end + 1).take(1).chain(next_lines);
            let is_item = starts_item(&page[start]);
            let introduces = if is_finished(&page[end]) && !text.ends_with(':') {
                !is_item && lines_below.any(starts_item)
                    || words(&text).any(|word| ["below", "following", "these"].contains(&&*word))
            } else {
                // The next item of the same list does not belong to this one.
                let next = page.get(end + 1);
                text.ends_with(':') || !next.is_some_and(|next| is_next_item(&page[start], next))
            };
            if introduces && has_guard(&text) {
                is_guarded = true;
            }
            if is_guarded {
                keep[number][start..=end].fill(true);
            }
        }
    }
}

fn joined_text(lines: &[Line]) -> String {
    let texts: Vec<String> = lines.iter().map(Line::text).collect();
    texts.join(" ")
}

/// The words of a text in small letters, without the punctuation around them.
fn words(text: &str) -> impl Iterator<Item = String> {
    text.split([' ', '/']).map(|word| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    })
}

fn has_guard(text: &str) -> bool {
    words(text).any(|word| {
        // "Don't" can have either kind of apostrophe.
        GUARDS.contains(&word.as_str()) || word.contains("n't") || word.contains("n’t")
    })
}

/// The line ends with a colon or with the end of a sentence.
fn is_finished(line: &Line) -> bool {
    let text = line.text();
    let text = text.trim_end_matches([')', '"', '”', '\'', '’']);
    let Some(rest) = text.strip_suffix('.') else {
        return text.ends_with(['!', '?', ':']);
    };
    let last = rest.split([' ', '(']).next_back().unwrap_or_default();
    let is_letter = last.chars().count() == 1 && last.chars().all(char::is_alphabetic);
    // "p.m." has a period inside, and so does "3.5".
    let is_short_form = last.contains('.') && last.contains(char::is_alphabetic);
    let is_abbreviation = ABBREVIATIONS.contains(&last.to_lowercase().as_str());
    !is_letter && !is_short_form && !is_abbreviation
}

fn continues(line: &Line) -> bool {
    let text = line.text();
    let first = words(&text).next().unwrap_or_default();
    // What the app could not read may be the end of the sentence above.
    text.starts_with(|c: char| c.is_lowercase() || c == UNKNOWN_CHARACTER)
        || CONTINUES.contains(&first.as_str())
}

/// The app could not read a part of the line, or the line has a check box or a round button. A
/// translation can lose the box, and then an item that nobody marked looks like an instruction.
fn cannot_stand_alone(line: &Line) -> bool {
    let text = line.text();
    let text = text.to_lowercase();
    text.contains(UNKNOWN_CHARACTER)
        || text.contains(|c| "☐☑☒○◉□■✓✔".contains(c))
        || ["[]", "[ ]", "[x]", "[x ]", "[ x]", "[ x ]"]
            .iter()
            .any(|mark| text.contains(mark))
}

/// A bullet that cannot be anything else. A dash can be part of a sentence.
fn has_bullet(line: &Line) -> bool {
    let first = first_word(line);
    !first.is_empty() && first.chars().all(|c| "•●○◦▪■□☐·".contains(c))
}

/// Finds a bullet, a dash, or a label such as "2." or "(b)" at the start of a line.
fn starts_item(line: &Line) -> bool {
    has_bullet(line) || ["-", "–", "—", "*"].contains(&&*first_word(line)) || label(line).is_some()
}

/// The two lines are items of the same list: "• a" and "• b", or "1. a" and "2. b".
fn is_next_item(above: &Line, below: &Line) -> bool {
    let is_same_level = (left(above) - left(below)).abs() < height(below) / 2.0;
    let is_next = match (label(above), label(below)) {
        (Some(above), Some(below)) => above + 1 == below,
        (None, None) => starts_item(above) && first_word(above) == first_word(below),
        _ => false,
    };
    is_same_level && is_next
}

/// "2." and "(2)" are 2, and "b." is the code of the letter b.
fn label(line: &Line) -> Option<u32> {
    let first = first_word(line);
    let label = first.trim_start_matches('(').strip_suffix(['.', ')'])?;
    let mut characters = label.chars();
    match (characters.next(), characters.next()) {
        (Some(letter), None) if letter.is_alphabetic() => Some(letter.into()),
        _ if label.len() <= 2 => label.parse().ok(),
        _ => None,
    }
}

/// A heading is a short line in larger text, and the line above it is complete.
fn is_heading(page: &[Line], line: usize, body: f32) -> bool {
    let heading = &page[line];
    let is_large = |line: &Line| {
        line.tokens
            .iter()
            .all(|token| token_height(token) > body * 1.08)
    };
    let is_above_finished = line.checked_sub(1).is_none_or(|above| {
        let above = &page[above];
        let gap = bottom(above) - bottom(heading);
        is_finished(above)
            || is_table_row(above)
            || is_large(above) && line == 1
            || starts_item(above) && gap > 1.5 * height(heading)
    });
    is_large(heading)
        && heading.tokens.len() <= 8
        && !has_wide_gap(heading)
        && !continues(heading)
        && !heading.text().ends_with([',', '-', '‐'])
        && page.get(line + 1).is_none_or(|below| !is_large(below))
        && is_above_finished
}

/// The height that most characters of the document have.
fn body_height(pages: &[&[Line]]) -> f32 {
    let mut counts: Vec<(f32, usize)> = Vec::new();
    for token in pages
        .iter()
        .copied()
        .flatten()
        .flat_map(|line| &line.tokens)
    {
        let height = token_height(token);
        let length = token.text.chars().count();
        match counts
            .iter_mut()
            .find(|(other, _)| (other - height).abs() < 0.2)
        {
            Some((_, count)) => *count += length,
            None => counts.push((height, length)),
        }
    }
    let most = counts.iter().max_by_key(|(_, count)| *count);
    most.map_or(0.0, |(height, _)| *height)
}

/// The lines have normal spacing and the same size where they meet. A larger bullet or word
/// elsewhere in the line does not matter.
fn is_next_line_of_paragraph(above: &Line, below: &Line) -> bool {
    let (Some(last), Some(first)) = (above.tokens.last(), below.tokens.first()) else {
        return false;
    };
    let size = token_height(first);
    let distance = last.bounds.bottom - first.bounds.bottom;
    // A wrapped item lines up with its text or with its bullet.
    let text_start = usize::from(starts_item(above) && above.tokens.len() > 1);
    let text_left = above.tokens[text_start].bounds.left;
    let indent = left(below) - left(above);
    let is_aligned = indent.abs() < 3.0 * size || (left(below) - text_left).abs() < size;
    (token_height(last) / size - 1.0).abs() < 0.05
        && (0.5 * size..1.8 * size).contains(&distance)
        && is_aligned
}

/// Two columns can share a line, as can the cells of a table. A gap after a bullet is normal.
fn has_wide_gap(line: &Line) -> bool {
    let start = usize::from(starts_item(line));
    line.tokens[start..]
        .windows(2)
        .any(|pair| pair[1].bounds.left - pair[0].bounds.right > token_height(&pair[1]))
}

/// A number that ends a sentence can be alone on a line, so a row needs more than that.
fn is_table_row(line: &Line) -> bool {
    line.tokens.len() > 3 && !has_prose(&line.text())
}

fn is_page_number(line: &Line) -> bool {
    let is_part =
        |word: String| ["", "page", "of"].contains(&&*word) || word.chars().all(char::is_numeric);
    words(&line.text()).all(is_part)
}

/// A row of a lab table has at least two numbers, and no more words than other text.
fn has_prose(text: &str) -> bool {
    let is_word = |token: &&str| {
        let token = token.trim_matches(|c: char| c.is_ascii_punctuation() && c != '%');
        token.chars().count() > 1
            && token
                .chars()
                .all(|c| c.is_alphabetic() || "-'’".contains(c))
    };
    let is_number = |token: &&str| {
        token
            .trim_start_matches(['<', '>', '≤', '≥', '(', '-', '+'])
            .starts_with(char::is_numeric)
    };
    let words = text.split(' ').filter(is_word).count();
    let numbers = text.split(' ').filter(is_number).count();
    let others = text.split(' ').count() - words;
    words > 0 && (numbers < 2 || words > others)
}

fn first_word(line: &Line) -> String {
    line.tokens
        .first()
        .map_or(String::new(), |token| token.text.clone())
}

fn token_height(token: &Token) -> f32 {
    token.bounds.top - token.bounds.bottom
}

fn height(line: &Line) -> f32 {
    line.tokens.iter().map(token_height).fold(0.0, f32::max)
}

fn left(line: &Line) -> f32 {
    let lefts = line.tokens.iter().map(|token| token.bounds.left);
    lefts.fold(f32::MAX, f32::min)
}

fn right(line: &Line) -> f32 {
    let rights = line.tokens.iter().map(|token| token.bounds.right);
    rights.fold(0.0, f32::max)
}

fn bottom(line: &Line) -> f32 {
    let bottoms = line.tokens.iter().map(|token| token.bounds.bottom);
    bottoms.fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use extraction::Bounds;

    /// Lays out one page. Every character is 5 points wide, and lines are 15 points apart.
    /// "#" starts a line of large text, "^" makes one word large, "|" leaves a wide gap,
    /// spaces at the start indent the line, and "" leaves an empty space above the next line.
    fn page(rows: &[&str]) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut bottom = 700.0;
        for row in rows {
            bottom -= if row.is_empty() { 60.0 } else { 15.0 };
            let text = row.trim_start_matches([' ', '#']);
            let mut left = 50.0 + 10.0 * row.chars().take_while(|c| *c == ' ').count() as f32;
            let mut tokens = Vec::new();
            for word in text.split_whitespace() {
                if word == "|" {
                    left += 60.0;
                    continue;
                }
                let is_large = row.starts_with('#') || word.starts_with('^');
                let text = word.trim_start_matches('^').to_string();
                let right = left + 5.0 * text.chars().count() as f32;
                let bounds = Bounds {
                    left,
                    bottom,
                    right,
                    top: bottom + if is_large { 14.0 } else { 10.0 },
                };
                left = right + 3.0;
                tokens.push(Token {
                    text,
                    bounds,
                    hidden: false,
                });
            }
            if !tokens.is_empty() {
                lines.push(Line { tokens });
            }
        }
        lines
    }

    /// The segments of every page that the model may see.
    fn sent(pages: &[&[&str]]) -> Vec<String> {
        let page = |rows: &&[&str]| Page {
            width: 612.0,
            height: 792.0,
            lines: page(rows),
        };
        let pages: Vec<Page> = pages.iter().map(page).collect();
        let mut sent = Vec::new();
        for (page, segments) in pages.iter().zip(split(&pages)) {
            let mut next = 0;
            for segment in segments {
                assert_eq!(segment.start, next);
                next = segment.end;
                if segment.can_translate {
                    sent.push(joined_text(&page.lines[segment.start..segment.end]));
                }
            }
            assert_eq!(next, page.lines.len());
        }
        sent
    }

    #[test]
    fn keeps_text_that_the_app_could_not_read_and_what_it_belongs_to() {
        let sentence = "Drink a glass of water with every tablet.";
        for rows in [
            &["Take 5\u{FFFD} mg with food."][..],
            &["Do not take \u{FFFD} with alcohol."],
            // The end of the sentence is not on the page as text.
            &["Take one tablet every day.", "\u{FFFD} your doctor agrees."],
            &["Do not drive for \u{FFFD}", "after your surgery."],
            &[
                "Rest at home and drink a glass of",
                "water with \u{FFFD} meal.",
            ],
        ] {
            assert!(sent(&[rows]).is_empty(), "{rows:?}");
            let more = [&[sentence][..], &["", "# Notes"], rows].concat();
            assert_eq!(sent(&[&more]), [sentence, "Notes"], "{rows:?}");
        }
    }

    #[test]
    fn keeps_items_with_a_check_box() {
        for mark in [
            "☐", "☑", "☒", "○", "◉", "□", "■", "✓", "✔", "[ ]", "[x]", "[X]",
        ] {
            let item = format!("{mark} Stay in bed for 3 days.");
            assert!(sent(&[&[&item]]).is_empty(), "{mark}");
            // The box can be on a line of its own.
            assert!(sent(&[&[mark, "Stay in bed for 3 days."]]).is_empty());
        }
    }

    #[test]
    fn joins_a_wrapped_sentence() {
        let wrapped = [
            "• Do not stop taking apixaban unless your",
            "  doctor tells you to. Stopping it can raise",
            "  your risk of a stroke.",
        ];
        let joined = "• Do not stop taking apixaban unless your doctor tells you to. \
            Stopping it can raise your risk of a stroke.";
        assert_eq!(sent(&[&wrapped]), [joined]);
        let wide_bullet = wrapped[0].replace('•', "• |");
        assert_eq!(
            sent(&[&[
                &wide_bullet,
                "       doctor tells you to. Stopping it can raise",
                "       your risk of a stroke."
            ]]),
            [joined]
        );
        let large_bullet = wrapped[0].replace('•', "^•");
        assert_eq!(sent(&[&[&large_bullet, wrapped[1], wrapped[2]]]), [joined]);
        let large_word = [
            "Do ^NOT take aspirin with alcohol, or",
            "take Tylenol while you drink alcohol.",
        ];
        let joined = "Do NOT take aspirin with alcohol, or take Tylenol while you drink alcohol.";
        assert_eq!(sent(&[&large_word]), [joined]);
        // The period belongs to the abbreviation, so the condition is part of the sentence.
        let condition = [
            "Take one tablet of metoprolol every morning at 8 a.m.",
            "only if your blood pressure is high.",
        ];
        assert_eq!(sent(&[&condition]), [condition.join(" ")]);
    }

    #[test]
    fn translates_whole_sentences_headings_and_items() {
        let whole = [
            "# Medications",
            "Take one tablet with food in the morning.",
            "Drink a glass of water with every tablet.",
            "Bring these to your next visit:",
            "• Your list of medicines",
            "• Your insurance card",
            "",
            "# Activity",
            "1. Walk every day",
            "2. Rest every afternoon",
        ];
        let expected: Vec<&str> = whole
            .iter()
            .map(|line| line.trim_start_matches("# "))
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(sent(&[&whole]), expected);
    }

    #[test]
    fn keeps_every_piece_of_a_sentence_with_an_unsure_end() {
        let cases: [(&str, &[&str]); 19] = [
            (
                "larger word before a capital letter",
                &[
                    "^Do ^NOT take aspirin, ibuprofen, or",
                    "Tylenol while you drink alcohol.",
                ],
            ),
            (
                "abbreviation before a small letter",
                &[
                    "Do not take ibuprofen after your last dose at 8 p.m.",
                    "or drink alcohol before 8 a.m.",
                ],
            ),
            (
                "abbreviation before a capital letter",
                &[
                    "Do not take ibuprofen until you see Dr.",
                    "Sample and take Tylenol.",
                ],
            ),
            (
                "condition with a capital letter",
                &[
                    "Take one tablet of metoprolol every morning.",
                    "Only if your blood pressure is high.",
                ],
            ),
            (
                "narrow text",
                &[
                    "Do not take Advil, Motrin, or",
                    "Aleve while you take apixaban.",
                    "Talk to your pharmacist before you start any new medicine or vitamin.",
                ],
            ),
            (
                "narrow text without a comma",
                &[
                    "Do not take Advil with",
                    "Aleve while you take apixaban.",
                    "Talk to your pharmacist before you start any new medicine or vitamin.",
                ],
            ),
            (
                "word that looks like a label",
                &[
                    "While you take warfarin, do not add any vitamin",
                    "C. Ask us first.",
                ],
            ),
            (
                "dash that is not a bullet",
                &["Do not take Advil", "- Motrin is the same medicine."],
            ),
            (
                "number alone",
                &["Your blood thinner test must not be more than", "3.5."],
            ),
            (
                "number in the middle",
                &[
                    "Do not take more than",
                    "2",
                    "Tylenol tablets while you drink alcohol.",
                ],
            ),
            (
                "start of a dose",
                &["Take no more than", "2 tablets in one day, even with pain."],
            ),
            (
                "large words that look like a heading",
                &[
                    "Do not take",
                    "# ASPIRIN",
                    "Tylenol while you drink alcohol.",
                ],
            ),
            (
                "larger second line",
                &[
                    "Do not take it if you feel dizzy or if your",
                    "# blood pressure is lower than 100.",
                ],
            ),
            (
                "word split in two",
                &["Do not take any medicine that has ibupro-", "fen in it."],
            ),
            (
                "paragraphs without a period",
                &[
                    "Take one tablet of metoprolol every evening at home",
                    "",
                    "stop taking ibuprofen and naproxen.",
                ],
            ),
            (
                "columns",
                &[
                    "Do not take ibuprofen or | Take acetaminophen for pain",
                    "naproxen this week. | if you need it.",
                ],
            ),
            (
                "column that starts with a label",
                &[
                    "Do not take any vitamin | Take acetaminophen for pain",
                    "C. | Aleve is safe.",
                    "Ask us first.",
                ],
            ),
            (
                "columns of different lengths",
                &[
                    "Do not take ibuprofen or | Take acetaminophen for pain.",
                    "Naproxen this week.",
                ],
            ),
            (
                "list without periods",
                &[
                    "Call us for any of these problems at home",
                    "fever that lasts for more than a day",
                    "chest pain that spreads to your arm",
                ],
            ),
        ];
        let mut wrong = Vec::new();
        for (name, rows) in cases {
            // Whole sentences far from the problem can still be translated.
            let found = sent(&[rows]);
            let pieces = found.iter().filter(|text| !text.starts_with("Talk to"));
            if pieces.count() > 0 {
                wrong.push((name, found));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Wraps the same text in every way, and breaks the page after every line.
    #[test]
    fn never_sends_part_of_a_sentence() {
        let hard = [
            "Do not take Advil, Motrin, or Aleve while you take Eliquis.",
            "Take 1 tablet of Tylenol at 8 a.m. or 8 p.m. only if Dr. Sample tells you to.",
            "Your INR must not be more than 3.5.",
            "Do not add vitamin C. or K. before 6 weeks unless Dr. Sample agrees.",
            "Stop Advil - Motrin is the same medicine.",
            "Do not take more than 3 to 4 Tylenol tablets.",
        ];
        let plain = [
            "Do not take aspirin or ibuprofen while you take this medicine.",
            "Drink a glass of water with every tablet.",
            "Do not drive or drink alcohol until your doctor says that it is safe.",
            "Rest.",
            "Take the tablet only if you have pain.",
        ];
        for sentences in [&hard[..], &plain[..]] {
            let mut whole = Vec::new();
            for start in 0..sentences.len() {
                for end in start..sentences.len() {
                    whole.push(sentences[start..=end].join(" "));
                }
            }
            for width in 10..150 {
                let lines = wrap(&sentences.join(" "), width);
                let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                for page_break in 1..=lines.len() {
                    let (first, second) = lines.split_at(page_break);
                    for segment in sent(&[first, second]) {
                        assert!(whole.contains(&segment), "{segment}\n{lines:#?}");
                    }
                }
            }
        }
        // The test would mean nothing if every line stayed in the original.
        let text = plain.join(" ");
        for width in 30..150 {
            let lines = wrap(&text, width);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            assert_eq!(sent(&[&lines]).join(" "), text, "width {width}");
        }
    }

    fn wrap(text: &str, width: usize) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split(' ') {
            let line = lines.last_mut().unwrap();
            if line.is_empty() {
                line.push_str(word);
            } else if line.len() + 1 + word.len() <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                lines.push(word.to_string());
            }
        }
        lines
    }

    #[test]
    fn keeps_a_sentence_that_continues_on_the_next_page() {
        let end = "Do not take aspirin, ibuprofen, naproxen, or any other";
        let small = "medicine for pain, or take Tylenol while you drink alcohol.";
        let capital = "Tylenol while you drink alcohol.";
        let large_footer = "# Example Valley Hospital";
        let cases: [[&[&str]; 2]; 7] = [
            [&[end], &[small]],
            [&[end], &[capital]],
            [&[end, "Page 1 of 2"], &["Jane Doe", capital]],
            [
                &[end, "Call 911 in an emergency."],
                &[large_footer, capital],
            ],
            [
                &[end, large_footer, "1"],
                &[large_footer, "Page 2", capital],
            ],
            // The period belongs to the abbreviation.
            [
                &["Do not take ibuprofen after 8 p.m."],
                &["or drink alcohol."],
            ],
            [&["Do not take ibuprofen after 8 p.m."], &[capital]],
        ];
        for pages in cases {
            let found = sent(&pages);
            let mut pieces = found.iter().filter(|text| !text.starts_with("Call 911"));
            assert!(pieces.next().is_none(), "{found:?}");
        }
        // A page without text can hide the middle of a sentence.
        assert!(sent(&[&["Do not drive."], &[], &["Tylenol is safe."]]).is_empty());
        // Wrapped lines at the edge of a page are fine when their sentences end there.
        let wrapped: [&[&str]; 2] = [
            &[
                "Rest at home and drink a glass of",
                "water with every meal.",
            ],
            &["Walk around your house for a few", "minutes every day."],
        ];
        assert_eq!(sent(&wrapped), wrapped.map(|lines| lines.join(" ")));
        // Nothing is lost when the page ends with a sentence.
        let whole: [&[&str]; 2] = [&["Do not drive.", "Page 1 of 2"], &["# Activity", "Rest."]];
        assert_eq!(sent(&whole), ["Do not drive.", "Activity", "Rest."]);
    }

    #[test]
    fn keeps_a_list_whose_first_line_changes_its_meaning() {
        let items = ["• Drink alcohol", "• Take ibuprofen", "• Drive"];
        for intro in [
            "Do not:",
            "Don’t:",
            "Avoid:",
            "Stop taking:",
            "Never:",
            "Call your doctor if:",
            "Call your doctor if you have",
            "# Things to avoid",
            "Do not do any of the following.",
            "For two weeks you should not do some things.",
        ] {
            let one_page = [intro, items[0], items[1], items[2]];
            assert!(sent(&[&one_page]).is_empty(), "{intro}");
            let first = [intro, items[0], "Page 1 of 2"];
            let second = ["# Example Valley Hospital", items[1], items[2]];
            assert!(sent(&[&first, &second]).is_empty(), "{intro} on two pages");
            assert!(sent(&[&[intro], &second]).is_empty(), "{intro} at the end");
            let no_bullets = [intro, "Drink alcohol.", "Drive."];
            let has_plain_intro = intro.starts_with("For two weeks");
            assert!(
                has_plain_intro || sent(&[&no_bullets]).is_empty(),
                "{intro} without bullets"
            );
        }
        let nested = [
            "• For one week, do not",
            "    • Drive",
            "    • Drink alcohol",
        ];
        assert!(sent(&[&nested]).is_empty());

        // Large text right below an item can be part of it.
        let large_word = ["Avoid:", "• Do not take", "# ASPIRIN", "Tylenol is safe."];
        assert!(sent(&[&large_word]).is_empty());

        // The next heading ends the list. An item can have its own "not".
        let page = [
            "Avoid:",
            "• Alcohol",
            "",
            "# Activity",
            "• Do not drive",
            "• Rest every afternoon",
        ];
        let expected = ["Activity", "• Do not drive", "• Rest every afternoon"];
        assert_eq!(sent(&[&page]), expected);
    }

    #[test]
    fn leaves_table_rows_without_prose() {
        let rows = [
            "WBC 11.8 H 10^3/uL 4.0-11.0",
            "MCV 83.6 fL 80.0-100.0",
            "Alkaline phosphatase 90 U/L 40-129",
            "eGFR >60 mL/min/1.73 m2 >59",
            "Troponin I <0.01 ng/mL <0.04",
            "Admitted: 03/04/2026 Discharged: 03/07/2026",
            "555-0142",
        ];
        assert!(rows.iter().all(|row| !has_prose(row)));
        let prose = [
            "Medications",
            "Lisinopril 10 mg q12h",
            "Metoprolol 25 mg BID",
            "Do not take more than 3,000 mg of acetaminophen in 24 hours.",
        ];
        assert!(prose.iter().all(|line| has_prose(line)));
    }
}
