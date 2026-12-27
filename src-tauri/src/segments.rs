//! Splits a document into the parts that the app translates one at a time.
//!
//! Half a sentence can say the opposite of the whole, as in "Do not take Advil or / Tylenol". The
//! same is true for an item in a list that starts with "Do not:". So two lines are separate only if
//! there is a clear sign that the first one is complete. Without one, both stay in the original.
//! `introductions` finds the line that an item depends on.

#[cfg(test)]
mod introduction_tests;
mod introductions;
#[cfg(test)]
mod list_tests;
mod lists;

use extraction::{Line, Page, Token, UNKNOWN_CHARACTER};
use serde::Serialize;

use crate::page_view::is_on_page;
use crate::time_tables;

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
    /// The line above that can change the meaning of this segment. If the reader does not see that
    /// one in Spanish, this one must stay in the original too.
    #[serde(skip)]
    pub introduction: Option<Place>,
}

/// Where a segment is, counted from zero.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    pub page: usize,
    pub segment: usize,
}

/// How a line relates to the line below it.
#[derive(Clone, Copy, PartialEq)]
enum Link {
    Separate,
    SameSentence,
    /// Both lines are in a list that `lists` joins with its introduction.
    SameList,
    Unsure,
}

impl Link {
    fn joins(self) -> bool {
        matches!(self, Link::SameSentence | Link::SameList)
    }
}

/// A sentence that continues on the next page can have headers and footers in the middle. This is
/// how many lines at the top and bottom of a page may be one of those.
const EDGE: usize = 3;

/// A line that starts with one of these can change the meaning of the line above.
const CONTINUES: &[&str] = &[
    "and", "but", "except", "nor", "only", "or", "unless", "until",
];

/// These end with a period in the middle of a sentence.
const ABBREVIATIONS: &[&str] = &[
    "appt", "approx", "apr", "apt", "aug", "ave", "blvd", "cap", "caps", "cc", "cm", "dec", "dept",
    "dr", "drs", "etc", "ext", "feb", "fig", "fl", "fri", "ft", "gal", "hr", "hrs", "inc", "inj",
    "jan", "jr", "jul", "jun", "kg", "lb", "lbs", "mar", "max", "mcg", "med", "meds", "mg", "min",
    "mins", "ml", "mm", "mo", "mon", "mos", "mr", "mrs", "ms", "mt", "no", "nov", "oct", "oz",
    "pkg", "pt", "pts", "qt", "rd", "rx", "sep", "sept", "sq", "sr", "st", "ste", "supp", "susp",
    "tab", "tabs", "tbsp", "tel", "temp", "thu", "thur", "thurs", "tsp", "tue", "tues", "vit",
    "vol", "vs", "wed", "wk", "wks", "wt", "yr", "yrs",
];

/// These are abbreviations only with a capital letter, because "the sun." can end a sentence.
const DAYS: &[&str] = &["Sat", "Sun", "SAT", "SUN"];

/// Returns the segments of each page. They follow each other and cover every line. All pages go
/// together, because a sentence can continue on the next one.
pub fn split(pages: &[Page]) -> Vec<Vec<Segment>> {
    let body = body_height(pages);
    let links: Vec<Vec<Link>> = pages.iter().map(|page| link_lines(page, body)).collect();
    let is_out_of_order: Vec<Vec<bool>> = pages.iter().map(introductions::out_of_order).collect();
    let section_starts = introductions::section_starts(pages, &is_out_of_order, body);
    let mut keep = is_out_of_order;
    for ((page, links), keep) in pages.iter().zip(&links).zip(&mut keep) {
        for (keep, is_unsure) in keep.iter_mut().zip(unsure_lines(page, links)) {
            *keep |= is_unsure;
        }
        for (keep, is_row) in keep.iter_mut().zip(rows_of_times(page)) {
            *keep |= is_row;
        }
    }
    let from_page_above = keep_sentences_across_pages(pages, &links, &section_starts, &mut keep);

    let mut segments: Vec<Vec<Segment>> = Vec::new();
    // The segments whose lists must stay in the original.
    let mut keeps_list: Vec<Vec<bool>> = Vec::new();
    let contexts = introductions::find(pages, &links, &section_starts, body);
    for (page, contexts) in contexts.into_iter().enumerate() {
        segments.push(Vec::new());
        keeps_list.push(Vec::new());
        for ((start, end), context) in groups(&links[page]).into_iter().zip(contexts) {
            let introduction = context.introduction;
            let is_introduction_kept =
                introduction.is_some_and(|place| keeps_list[place.page][place.segment]);
            let is_kept = keep[page][start..=end].contains(&true)
                || !context.stands_alone && from_page_above[page][start..=end].contains(&true);
            let is_list = links[page][start] == Link::SameList;
            let can_translate = !is_kept && (!context.is_guard || is_list) && !is_introduction_kept;
            // Other lines below this one can be a part of the same list.
            keeps_list[page].push(!can_translate || context.is_guard);
            segments[page].push(Segment {
                start,
                end: end + 1,
                can_translate,
                introduction,
            });
        }
    }
    segments
}

/// The line runs from left to right, and the app knows where it is. All other lines stay in the
/// original, and nothing is measured by them.
fn is_measured(page: &Page, line: &Line) -> bool {
    line.quarter_turns == 0 && line.tokens.iter().all(|token| is_on_page(page, token))
}

/// Returns one link for each line of a page. The last one has no line below it.
fn link_lines(page: &Page, body: f32) -> Vec<Link> {
    let page_right = page_right(page);
    let is_lone_box = |line: &usize| is_lone_check_box(&page.lines[*line]);
    let link = |line: usize| {
        // The box can stand between two lines of its instruction.
        let Some(below) = (line + 1..page.lines.len()).find(|below| !is_lone_box(below)) else {
            return Link::Separate;
        };
        if !is_measured(page, &page.lines[line]) || !is_measured(page, &page.lines[below]) {
            return Link::Unsure;
        }
        link(page, line, below, page_right, body)
    };
    let mut links: Vec<Link> = (0..page.lines.len()).map(link).collect();
    // If a joined sentence never ends, its lines may be a list.
    for (start, end) in groups(&links) {
        if start < end && !is_finished(&page.lines[end]) {
            links[start..end].fill(Link::Unsure);
        }
    }
    lists::join(page, &mut links, body);
    links
}

/// Compares a line with the next one that has words.
fn link(page: &Page, line: usize, next: usize, page_right: f32, body: f32) -> Link {
    let (above, below) = (&page.lines[line], &page.lines[next]);
    let below_continues = continues(below) && !has_bullet(below);
    if below_continues {
        let is_joined = is_long(above, page_right)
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
    } else if is_table_row(above) || is_heading(page, line, body) || is_heading(page, next, body) {
        Link::Separate
    } else if has_wide_gap(above) {
        // The end of the line is not the end of every column.
        Link::Unsure
    } else if is_finished(above)
        || has_bullet(below) && !is_lone_check_box(above)
        || is_next_item(above, below)
    {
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
        if !link.joins() {
            groups.push((start, line));
            start = line + 1;
        }
    }
    groups
}

/// Finds the lines of one page that must stay in the original.
fn unsure_lines(page: &Page, links: &[Link]) -> Vec<bool> {
    let lines = &page.lines;
    let is_unsure = |line: usize| {
        let above = line.checked_sub(1).map(|above| links[above]);
        links[line] == Link::Unsure
            || !is_measured(page, &lines[line])
            || cannot_stand_alone(&lines[line])
            || above == Some(Link::Unsure)
            || has_wide_gap(&lines[line])
            || has_mark(&lines[line])
            || is_near_unread_area(page, &lines[line])
            || !has_prose(&lines[line].text())
    };
    let mut keep: Vec<bool> = (0..lines.len()).map(is_unsure).collect();
    // A wrapped sentence can end with a line that has only a number.
    for (start, end) in groups(links).into_iter().filter(|(start, end)| start < end) {
        // `lists` found clear ends in another way.
        let is_list = links[start] == Link::SameList;
        let has_unsure_edge = !is_list
            && (links[end] == Link::Unsure || start > 0 && links[start - 1] == Link::Unsure)
            || lines[start..=end].iter().any(has_wide_gap)
            || lines[start..=end].iter().any(has_mark)
            || lines[start..=end]
                .iter()
                .any(|line| is_near_unread_area(page, line))
            || lines[start..=end].iter().any(cannot_stand_alone);
        keep[start..=end].fill(has_unsure_edge);
    }
    for line in lines_beside_check_boxes(page, links) {
        keep[line] = true;
    }
    keep
}

/// Finds the paragraphs that have a check box of a form beside them. The box can stand beside any
/// line of its instruction, so nothing shows where the instruction starts or ends.
fn lines_beside_check_boxes(page: &Page, links: &[Link]) -> Vec<usize> {
    let lines = &page.lines;
    let with_words: Vec<usize> = (0..lines.len())
        .filter(|line| !is_lone_check_box(&lines[*line]))
        .collect();
    let is_below_box = |line: &usize| {
        *line > 0 && is_lone_check_box(&lines[line - 1]) && links[line - 1] == Link::Unsure
    };
    with_words
        .chunk_by(|above, below| is_next_line_of_paragraph(&lines[*above], &lines[*below]))
        .filter(|paragraph| paragraph.iter().any(is_below_box))
        .flatten()
        .copied()
        .collect()
}

/// A sentence can continue on the next page, with headers and footers in the middle. Marks the lines
/// before the end of the page in `keep`, and returns the marks for the lines after it.
fn keep_sentences_across_pages(
    pages: &[Page],
    links: &[Vec<Link>],
    section_starts: &[Vec<bool>],
    keep: &mut [Vec<bool>],
) -> Vec<Vec<bool>> {
    let mut from_page_above: Vec<Vec<bool>> =
        keep.iter().map(|page| vec![false; page.len()]).collect();
    // A note at the side of the page is not a part of the sentence.
    let measured = |page: &Page| -> Vec<usize> {
        let lines = 0..page.lines.len();
        lines
            .filter(|line| is_measured(page, &page.lines[*line]))
            .collect()
    };
    for next in 1..pages.len() {
        let (above, below) = (&pages[next - 1].lines, &pages[next].lines);
        let (lines_above, lines_below) = (measured(&pages[next - 1]), measured(&pages[next]));
        let edge = &lines_above[lines_above.len().saturating_sub(EDGE)..];
        // Joined lines form a sentence that starts and ends on its own page.
        let joins_next = |page: usize, line: usize| links[page][line].joins();
        let is_end = |line: &usize| {
            let text = &above[*line];
            is_finished(text) || is_page_number(text) || joins_next(next - 1, *line)
        };
        let is_middle =
            |line: &usize| continues(&below[*line]) && !(*line > 0 && joins_next(next, line - 1));
        let is_clear = !lines_above.is_empty()
            && !lines_below.is_empty()
            && edge.iter().all(is_end)
            && !lines_below.iter().take(EDGE).any(is_middle);
        if is_clear {
            continue;
        }
        for line in edge {
            keep[next - 1][*line] = true;
        }
        // The rest of the sentence may take more lines than the edge. A new section ends it.
        let mut has_end = false;
        for (index, line) in lines_below.iter().enumerate() {
            if has_end || section_starts[next][*line] {
                break;
            }
            from_page_above[next][*line] = true;
            has_end = index + 1 >= EDGE && is_finished(&below[*line]);
        }
    }
    from_page_above
}

fn joined_text(lines: &[Line]) -> String {
    let texts: Vec<String> = lines.iter().map(Line::text).collect();
    texts.join(" ")
}

/// The words of a text in small letters, without the punctuation around them.
pub fn words(text: &str) -> impl Iterator<Item = String> {
    text.split([' ', '/', '-', '‐', '‑', '–', '—']).map(|word| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    })
}

/// Whether a list of words, with spaces between them, has this one.
pub fn is_in(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|other| other == word)
}

pub fn has_word(text: &str, list: &str) -> bool {
    words(text).any(|word| is_in(list, &word))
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
    let is_abbreviation =
        ABBREVIATIONS.contains(&last.to_lowercase().as_str()) || DAYS.contains(&last);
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
/// The interface warns about the same marks. See `checkBox` in `src/views/PageView.tsx`.
fn cannot_stand_alone(line: &Line) -> bool {
    let text: String = line.tokens.iter().map(|token| &*token.text).collect();
    let text = text.to_lowercase();
    text.contains(|c| c == UNKNOWN_CHARACTER || is_private(c) || CHECK_BOXES.contains(c))
        || ["[]", "[x]", "()", "(x)", "__", "_x_"]
            .iter()
            .any(|mark| text.contains(mark))
}

/// The check box of a form is a line of its own.
fn is_lone_check_box(line: &Line) -> bool {
    cannot_stand_alone(line) && !line.text().contains(char::is_alphanumeric)
}

const CHECK_BOXES: &str = "☐☑☒○◉□■✓✔❏❑▢⬜✅✗✘❌❐❒◯◻◼◽◾⬛☓✕✖⊠⊡";

/// Each font can draw something else for these characters. In Wingdings, many are check boxes.
fn is_private(c: char) -> bool {
    ('\u{E000}'..='\u{F8FF}').contains(&c)
}

/// The line starts with a symbol that is not a letter, a number, a dash, a quote, or a part of a
/// value. A dash can be part of a sentence.
fn has_bullet(line: &Line) -> bool {
    let is_symbol = |c: char| {
        !c.is_ascii()
            && !c.is_alphanumeric()
            && c != UNKNOWN_CHARACTER
            && !"‐‑‒–—−“”‘’„…¿¡≤≥±≈≠×÷°µ€£§©®™†‡".contains(c)
    };
    first_word(line).starts_with(is_symbol)
}

/// Finds a bullet, a dash, or a label such as "2." or "(b)" at the start of a line. There may be no
/// space after it.
fn starts_item(line: &Line) -> bool {
    let first = first_word(line);
    let rest = first.trim_start_matches(|c: char| c.is_ascii_digit() || "(-‐‑–—−*+>.)".contains(c));
    let has_mark = rest.len() < first.len();
    let is_joined = rest.starts_with(char::is_uppercase) && !first.starts_with('(');
    has_bullet(line)
        || label(line).is_some()
        || has_mark && is_joined
        || has_mark && rest.is_empty() && !first.contains(|c: char| c.is_ascii_digit() || c == '.')
}

/// The two lines are items of the same list: "• a" and "• b", or "1. a" and "2. b".
fn is_next_item(above: &Line, below: &Line) -> bool {
    let is_same_level = (left(above) - left(below)).abs() < height(below) / 2.0;
    let is_next = match (label(above), label(below)) {
        (Some(above), Some(below)) => above + 1 == below,
        (None, None) => {
            let mark = |line: &Line| first_word(line).chars().next();
            starts_item(above) && starts_item(below) && mark(above) == mark(below)
        }
        _ => false,
    };
    is_same_level && is_next
}

/// "2." and "(2)" are 2, "iv." is 4, and "b." is the code of the letter b.
fn label(line: &Line) -> Option<u32> {
    let first = first_word(line);
    let label = first.trim_start_matches('(').strip_suffix(['.', ')'])?;
    // The place in this list is the number.
    let roman = ["", "", "ii", "iii", "iv", "", "vi", "vii", "viii", "ix"];
    let is_same = |number: &&str| !label.is_empty() && number.eq_ignore_ascii_case(label);
    if let Some(number) = roman.iter().position(is_same) {
        return u32::try_from(number).ok();
    }
    let mut characters = label.chars();
    match (characters.next(), characters.next()) {
        (Some(letter), None) if letter.is_alphabetic() => Some(letter.into()),
        _ if label.len() <= 2 => label.parse().ok(),
        _ => None,
    }
}

/// A heading is a short line in larger text, and the line above it is complete. A large check box is
/// not a heading.
fn is_heading(page: &Page, line: usize, body: f32) -> bool {
    let lines = &page.lines;
    let heading = &lines[line];
    let is_large = |line: &Line| is_large(line, body);
    let is_above_finished = line.checked_sub(1).is_none_or(|above| {
        let above = &lines[above];
        let gap = bottom(above) - bottom(heading);
        is_finished(above)
            || is_table_row(above)
            || is_large(above) && line == 1 && !is_lone_check_box(above)
            || starts_item(above) && gap > 1.5 * height(heading)
    });
    is_measured(page, heading)
        && is_large(heading)
        && !is_lone_check_box(heading)
        && heading.tokens.len() <= 8
        && !has_wide_gap(heading)
        && !continues(heading)
        && !heading.text().ends_with([',', '-', '‐'])
        && lines.get(line + 1).is_none_or(|below| !is_large(below))
        && is_above_finished
}

fn is_large(line: &Line, body: f32) -> bool {
    let mut tokens = line.tokens.iter();
    tokens.all(|token| token_height(token) > body * 1.08)
}

/// The height that most characters of the document have.
fn body_height(pages: &[Page]) -> f32 {
    let mut counts: Vec<(f32, usize)> = Vec::new();
    let lines = pages.iter().flat_map(measured_lines);
    for token in lines.flat_map(|line| &line.tokens) {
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

/// Two columns can share a line, as can the cells of a table. A gap after a bullet is normal. Boxes
/// can keep two words apart also without a wide gap.
fn has_wide_gap(line: &Line) -> bool {
    let start = usize::from(starts_item(line));
    line.tokens[start..].windows(2).any(|pair| {
        let gap = pair[1].bounds.left - pair[0].bounds.right;
        pair[1].may_be_apart || gap > token_height(&pair[1])
    })
}

/// Unlike `has_wide_gap`, this also sees a mark on the first word. It must not decide what a heading
/// is, because a heading with a mark still introduces the lines below it.
fn has_mark(line: &Line) -> bool {
    line.tokens.iter().any(|token| token.may_be_apart)
}

/// A line through a word, or "STOP" written by hand beside it, can change what the text says. It can
/// also be just above or below, but not more than the height of the text away.
fn is_near_unread_area(page: &Page, line: &Line) -> bool {
    page.unread.iter().any(|area| {
        line.tokens.iter().any(|token| {
            let height = token_height(token);
            area.bottom < token.bounds.top + height && token.bounds.bottom - height < area.top
        })
    })
}

/// The rows of tables that lose their times. Unlike near an unread area, nothing is missing beside
/// the table, so a line above or below it, such as the heading of the next part, is not one of them.
fn rows_of_times(page: &Page) -> Vec<bool> {
    let tables = time_tables::find(page);
    let is_row = |line: &Line| {
        tables.iter().any(|table| {
            let mut tokens = line.tokens.iter().map(|token| token.bounds);
            tokens.any(|token| {
                let middle = (token.top + token.bottom) / 2.0;
                table.bottom < middle && middle < table.top
            })
        })
    };
    page.lines.iter().map(is_row).collect()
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

fn measured_lines(page: &Page) -> impl Iterator<Item = &Line> {
    page.lines.iter().filter(|line| is_measured(page, line))
}

fn page_right(page: &Page) -> f32 {
    measured_lines(page).map(right).fold(0.0, f32::max)
}

/// The line goes on almost to the right edge, so its sentence probably wraps.
fn is_long(line: &Line, page_right: f32) -> bool {
    right(line) - left(line) > (page_right - left(line)) * 2.0 / 3.0
}

fn bottom(line: &Line) -> f32 {
    let bottoms = line.tokens.iter().map(|token| token.bounds.bottom);
    bottoms.fold(f32::MAX, f32::min)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use extraction::Bounds;

    /// Lays out one page. Every character is 5 points wide, and lines are 15 points apart.
    /// "#" starts a line of large text, and "##" is larger. "^" makes one word large, "|" leaves a
    /// wide gap, spaces at the start indent the line, and "" leaves an empty space above the next
    /// line. "@500 " puts the line at that height.
    fn page(rows: &[&str]) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut bottom = 1900.0;
        for row in rows {
            bottom -= if row.is_empty() { 60.0 } else { 15.0 };
            let mut row = *row;
            if let Some((place, rest)) = row.strip_prefix('@').and_then(|r| r.split_once(' ')) {
                bottom = place.parse().unwrap();
                row = rest;
            }
            let size = match row.chars().take_while(|c| *c == '#').count() {
                0 => 10.0,
                1 => 14.0,
                _ => 18.0,
            };
            let text = row.trim_start_matches([' ', '#']);
            let mut left = 50.0 + 10.0 * row.chars().take_while(|c| *c == ' ').count() as f32;
            let mut tokens = Vec::new();
            for word in text.split_whitespace() {
                if word == "|" {
                    left += 60.0;
                    continue;
                }
                let size = if word.starts_with('^') { 14.0 } else { size };
                let text = word.trim_start_matches('^').to_string();
                let right = left + 5.0 * text.chars().count() as f32;
                let bounds = Bounds {
                    left,
                    bottom,
                    right,
                    top: bottom + size,
                };
                left = right + 3.0;
                tokens.push(Token {
                    text,
                    bounds,
                    hidden: false,
                    may_be_apart: false,
                    is_bold: false,
                });
            }
            if !tokens.is_empty() {
                lines.push(Line {
                    tokens,
                    quarter_turns: 0,
                });
            }
        }
        lines
    }

    pub fn layout(pages: &[&[&str]]) -> Vec<Page> {
        let page = |rows: &&[&str]| Page {
            // Tall and wide enough for every test.
            width: 2000.0,
            height: 2000.0,
            lines: page(rows),
            unread: Vec::new(),
            changed_rows: Vec::new(),
        };
        pages.iter().map(page).collect()
    }

    /// The segments of every page that the model may see.
    pub fn sent(pages: &[&[&str]]) -> Vec<String> {
        sent_from(&layout(pages))
    }

    pub fn sent_from(pages: &[Page]) -> Vec<String> {
        let mut sent = Vec::new();
        for (page, segments) in pages.iter().zip(split(pages)) {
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
    fn keeps_a_line_with_words_that_boxes_may_keep_apart() {
        let item = "• Rest in bed. Drink water every day.";
        // The mark can be on the bullet, the word after it, or any other word.
        for token in [0, 1, 4] {
            let mut pages = layout(&[&["Take with food.", item]]);
            assert_eq!(sent_from(&pages), ["Take with food.", item]);
            pages[0].lines[1].tokens[token].may_be_apart = true;
            assert_eq!(sent_from(&pages), ["Take with food."]);
        }
        let mut pages = layout(&[&["Activity"]]);
        pages[0].lines[0].tokens[0].may_be_apart = true;
        assert!(sent_from(&pages).is_empty());

        // A heading that stays in English also keeps its list in English.
        let rows = ["# Medicines to stop", "• Rest in bed.", "• Drink water."];
        let mut pages = layout(&[&rows]);
        pages[0].lines[0].tokens[0].may_be_apart = true;
        assert!(sent_from(&pages).is_empty());
        let word = pages[0].lines[0].tokens[0].bounds;
        pages[0].unread = vec![word];
        assert!(sent_from(&pages).is_empty());
    }

    /// The place of a check box can be beside any line of a wrapped instruction.
    #[test]
    fn keeps_an_instruction_that_a_check_box_parts() {
        let lines = [
            "Return to your usual activities",
            "only after your doctor confirms",
            "that you have healed.",
        ];
        for mark in ["☑", "☐"] {
            for rows in [
                &[lines[0], mark, lines[1], lines[2]][..],
                &[lines[0], lines[1], mark, lines[2]],
                &[mark, lines[0], lines[1], lines[2]],
            ] {
                let sent = sent_from(&layout(&[rows]));
                assert!(sent.is_empty(), "{rows:?}: {sent:?}");
            }
            // The line above is whole.
            let sent = sent_from(&layout(&[&["Drink water.", mark, "Rest in bed today."]]));
            assert_eq!(sent, ["Drink water."]);
        }
        // A bullet, or a box with its own text, starts another item.
        for below in ["•", "☐ Stop aspirin"] {
            let sent = sent_from(&layout(&[&["Walk around the house", below, "Rest."]]));
            assert_eq!(sent[0], "Walk around the house", "{below}");
        }
    }

    /// The box is at the height of the line after it, so the lines have normal spacing.
    #[test]
    fn keeps_the_whole_paragraph_beside_a_check_box() {
        for mark in ["☑", "☐", "\u{FFFD}"] {
            for rows in [
                &[
                    mark,
                    "@1885 Return to work.",
                    "@1870 Only after your doctor confirms",
                    "@1855 that you have healed.",
                ][..],
                &[
                    "@1885 Return to work.",
                    mark,
                    "@1870 Only after your doctor confirms",
                    "@1855 that you have healed.",
                ],
                &[
                    "@1885 Return to work.",
                    "@1870 Only after your doctor confirms",
                    mark,
                    "@1855 that you have healed.",
                ],
                &[
                    "@1885 Walk every day.",
                    mark,
                    "@1870 Ask your doctor first.",
                    "@1855 Rest today.",
                ],
                &[mark, "@1885 • Walk every day.", "@1870 Rest today."],
                &[
                    "@1885 Activity:",
                    mark,
                    "@1870 Walk every day.",
                    mark,
                    "@1855 Rest today.",
                ],
            ] {
                let sent = sent_from(&layout(&[rows]));
                assert!(sent.is_empty(), "{rows:?}: {sent:?}");
            }
            // Another paragraph is free.
            let rows = [
                "@1885 Eat fruit.",
                mark,
                "@1850 Walk every day.",
                "@1800 Drink water.",
            ];
            let sent = sent_from(&layout(&[&rows]));
            assert_eq!(sent, ["Eat fruit.", "Drink water."]);
        }
        // A large box is not a heading, and neither is the instruction beside it.
        for mark in ["#☑", "#☐"] {
            for rows in [
                &[
                    "#Wash your hands.",
                    mark,
                    "@1865 Walk around the house.",
                    "@1845 Call the office with questions.",
                ][..],
                &[
                    mark,
                    "@1885 #Walk around the house",
                    "@1850 Call the office with any questions about your care.",
                ],
            ] {
                let sent = sent_from(&layout(&[rows]));
                let is_boxed = |text: &String| text.starts_with("Walk");
                assert!(!sent.iter().any(is_boxed), "{rows:?}: {sent:?}");
            }
        }
        // A heading below the last box is free too.
        let rows = ["Eat fruit and rice.", "☐", "@1840 #Wound care"];
        assert_eq!(
            sent_from(&layout(&[&rows])),
            ["Eat fruit and rice.", "Wound care"]
        );
    }

    /// The reader puts the check box of a form on the line before its instruction.
    #[test]
    fn keeps_an_instruction_below_its_check_box() {
        let wrapped = [
            "Do not drive a car or use any heavy machines at home or at work until",
            "you have talked with your doctor.",
        ];
        for mark in ["☑", "☐", "\u{FFFD}"] {
            for rows in [
                &[mark, "Rest in bed today.", "Eat fruit and rice."][..],
                &[mark, "Rest in bed today.", mark, "Eat fruit and rice."],
                &[mark, wrapped[0], wrapped[1], mark, "Eat fruit and rice."],
                &["Drink water.", mark, wrapped[0], wrapped[1]],
            ] {
                let sent = sent_from(&layout(&[rows]));
                let is_free =
                    |text: &String| ["Eat fruit and rice.", "Drink water."].contains(&&**text);
                let last_has_mark = rows[rows.len() - 2] == mark;
                assert!(sent.iter().all(is_free), "{rows:?}: {sent:?}");
                assert!(!last_has_mark || sent.is_empty(), "{rows:?}: {sent:?}");
            }
        }
    }

    #[test]
    fn keeps_a_line_near_an_area_that_the_app_could_not_read() {
        let rows = [
            "Rest in bed today.",
            "",
            "",
            "",
            "Drink a glass of water.",
            "",
            "",
            "",
            "Eat fruit and rice.",
        ];
        let mut pages = layout(&[&rows]);
        assert_eq!(sent_from(&pages).len(), 3);

        // The area is on the same row, far to the right.
        let word = pages[0].lines[1].tokens[0].bounds;
        let area = |bottom: f32, top: f32| Bounds {
            left: 900.0,
            bottom,
            right: 950.0,
            top,
        };
        // A row with its lines in another order is not missing anything.
        pages[0].changed_rows = vec![area(word.bottom, word.top)];
        assert_eq!(sent_from(&pages).len(), 3);
        pages[0].unread = vec![area(word.bottom, word.top)];
        assert_eq!(sent_from(&pages), [rows[0], rows[8]]);

        // It is just below the line.
        pages[0].unread = vec![area(word.bottom - 6.0, word.bottom - 2.0)];
        assert_eq!(sent_from(&pages), [rows[0], rows[8]]);

        // The app could not check the page.
        pages[0].unread = vec![area(0.0, 2000.0)];
        assert!(sent_from(&pages).is_empty());
    }

    #[test]
    fn keeps_a_table_that_loses_its_times_but_not_the_text_around_it() {
        let rows = |last_row| {
            [
                "Rest in bed today.",
                "Medicine | Morning | Night",
                "Iron 325 mg | 1 | 1",
                "Take it with a full glass of water.",
                last_row,
                "#Wound care",
                "Wash your hands first.",
                "Keep the wound dry.",
            ]
        };
        let complete = rows("Zinc 50 mg | 1 | 1");
        let note = complete[3];
        let around = ["Rest in bed today.", "Wound care", complete[6], complete[7]];
        let expected = [&around[..1], &[note], &around[1..]].concat();
        assert_eq!(sent(&[&complete]), expected);

        // Zinc only at night. The note between the rows is part of the table.
        assert_eq!(sent(&[&rows("Zinc 50 mg | | 1")]), around);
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

    /// The interface warns about the same marks, and its tests read the same file.
    #[test]
    fn keeps_items_with_a_check_box() {
        let marks = include_str!("../../tests/check-boxes.json");
        let marks: serde_json::Value = serde_json::from_str(marks).unwrap();
        let texts = |name: &str| marks[name].as_array().unwrap().clone();
        for mark in texts("checkBoxes") {
            let mark = mark.as_str().unwrap();
            let item = format!("{mark} Stay in bed for 3 days.");
            assert!(sent(&[&[&item]]).is_empty(), "{mark}");
            // The box can be on a line of its own.
            assert!(sent(&[&[mark, "Stay in bed for 3 days."]]).is_empty());
        }
        for text in texts("otherText") {
            let text = format!("{} Stay in bed for 3 days.", text.as_str().unwrap());
            assert!(!sent(&[&[&text]]).is_empty(), "{text}");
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
            assert!(sent(&[&no_bullets]).is_empty(), "{intro} without bullets");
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
        let expected = [
            "Avoid: • Alcohol",
            "Activity",
            "• Do not drive",
            "• Rest every afternoon",
        ];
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
