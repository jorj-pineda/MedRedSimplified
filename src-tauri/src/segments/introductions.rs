//! Finds the introduction of each segment: the closest line above that can change its meaning.
//!
//! "Take 1 tablet every evening" means the opposite below "STOP taking these medicines". So a
//! segment can be in Spanish only if its introduction is too. An introduction can have one of its
//! own, and then the same is true for that one.
//!
//! An introduction reaches every line below it, also on the next pages, until a heading with the
//! name of a common section, such as "Activity". A list of words that introduce something can never
//! be complete. A list of headings that end something can, because a missing one is only a loss.

use extraction::{Line, Page};

use super::{
    EDGE, Link, Place, bottom, groups, has_prose, has_wide_gap, height, is_heading, is_long,
    is_measured, is_next_item, is_page_number, joined_text, left, page_right, right, starts_item,
    words,
};

/// A line with one of these can change the meaning of a list below it. The list then always stays
/// in English, because its items do not repeat the word.
const GUARDS: &[&str] = &[
    "after",
    "against",
    "avoid",
    "away",
    "banned",
    "before",
    "cannot",
    "cant",
    "case",
    "delay",
    "discontinue",
    "discontinued",
    "discontinuing",
    "dont",
    "during",
    "except",
    "fewer",
    "forbidden",
    "held",
    "hold",
    "holding",
    "holds",
    "if",
    "instead",
    "less",
    "limit",
    "neither",
    "never",
    "no",
    "none",
    "nor",
    "not",
    "nothing",
    "once",
    "only",
    "pause",
    "paused",
    "postpone",
    "prohibited",
    "quit",
    "refrain",
    "shouldnt",
    "skip",
    "stop",
    "stopped",
    "stopping",
    "stops",
    "unless",
    "unsafe",
    "until",
    "wait",
    "when",
    "while",
    "without",
    "wont",
];

/// Only a heading made of these words ends the reach of an introduction. "Pain medicine" or the
/// name of a medicine can be a part of a list, so they are not here.
const SECTIONS: &[&str] = &[
    "activities",
    "activity",
    "allergies",
    "appointment",
    "appointments",
    "changes",
    "diagnoses",
    "diagnosis",
    "diet",
    "exercise",
    "follow",
    "food",
    "hospital",
    "labs",
    "medication",
    "medications",
    "medicines",
    "nutrition",
    "procedures",
    "questions",
    "reason",
    "results",
    "steps",
    "tests",
    "visit",
    "visits",
];

/// Words that a section heading can have as well.
const SECTION_FILLERS: &[&str] = &[
    "a",
    "about",
    "and",
    "care",
    "for",
    "in",
    "information",
    "my",
    "next",
    "of",
    "plan",
    "stay",
    "test",
    "the",
    "to",
    "up",
    "were",
    "why",
    "you",
    "your",
];

/// The name of the document has one of these. It says nothing about the lines below it.
const TITLES: &[&str] = &[
    "center",
    "clinic",
    "hospital",
    "instructions",
    "laboratory",
    "report",
    "summary",
];

/// A sentence with one of these points to the lines below it.
const POINTERS: &[&str] = &[
    "activities",
    "below",
    "certain",
    "examples",
    "following",
    "follows",
    "include",
    "includes",
    "including",
    "list",
    "these",
    "things",
];

/// Before a plural, these can stand for a list below, as in "Do not eat some foods yet."
const SOME: &[&str] = &["many", "other", "several", "some"];

/// "2 weeks" never stands for a list, but "Your doctor stopped 2 medicines" does.
const MEDICINES: &[&str] = &["drugs", "medications", "medicines"];

/// A sentence with one of these still talks about the introduction, as in "Your doctor stopped
/// them." The list comes later.
const PRONOUNS: &[&str] = &["it", "them", "these", "they", "this", "those"];

/// What the segments of a document need to know about the lines above them.
pub struct Context {
    /// The closest introduction above the segment.
    pub introduction: Option<Place>,
    /// The segment introduces others and has a guard word.
    pub is_guard: bool,
}

/// One segment, with what decides if it introduces others.
struct Block {
    place: Place,
    first_line: usize,
    last_line: usize,
    text: String,
    is_item: bool,
    is_heading: bool,
    is_section: bool,
    is_measured: bool,
}

/// An introduction whose reach has not ended.
struct Open {
    place: Place,
    /// Only a heading of at least this size can end the reach.
    size: f32,
    /// The list has not started yet. A heading here is a part of the list, as in "Things to avoid"
    /// and then "Activity", and so are all headings of that size.
    awaits_list: bool,
}

/// Finds the headings that clearly start a new section. `is_out_of_order` marks the lines that the
/// PDF does not store in reading order.
pub fn section_starts(pages: &[Page], is_out_of_order: &[Vec<bool>], body: f32) -> Vec<Vec<bool>> {
    let mut names = Vec::new();
    for line in pages.iter().flat_map(|page| &page.lines) {
        let text = line.text();
        if names_section(&text) {
            names.push(text.to_lowercase());
        }
    }
    // A title at the top of every page is not the start of a section.
    let is_repeated = |name: &str| names.iter().filter(|other| *other == name).count() > 1;
    let mut starts = Vec::new();
    for (page, is_out_of_order) in pages.iter().zip(is_out_of_order) {
        let is_start = |line: usize| {
            let text = page.lines[line].text();
            names_section(&text)
                && is_heading(page, line, body)
                && !is_out_of_order[line]
                && !is_repeated(&text.to_lowercase())
        };
        starts.push((0..page.lines.len()).map(is_start).collect());
    }
    starts
}

/// Returns the context of each segment of each page.
pub fn find(
    pages: &[Page],
    links: &[Vec<Link>],
    section_starts: &[Vec<bool>],
    body: f32,
) -> Vec<Vec<Context>> {
    let blocks = blocks(pages, links, section_starts, body);
    let has_list_below = has_list_below(pages, &blocks);
    let title = title(&blocks);

    let mut found: Vec<Vec<Context>> = pages.iter().map(|_| Vec::new()).collect();
    let mut open: Vec<Open> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if block.is_section {
            end_reach(&mut open, block.height(pages));
        }
        let is_title = title.as_ref() == Some(&block.text);
        let introduces = !is_title && introduces(pages, &blocks, index, has_list_below[index]);
        found[block.place.page].push(Context {
            introduction: open.last().map(|open| open.place),
            is_guard: introduces && has_guard(&block.text),
        });
        // An item or a whole sentence shows that the list has started.
        let has_pronoun = || words(&block.text).any(|word| PRONOUNS.contains(&word.as_str()));
        let is_content = block.is_item || !introduces && !is_title && !has_pronoun();
        if is_content && block.is_measured {
            for open in &mut open {
                open.awaits_list = false;
            }
        }
        if introduces {
            open.push(Open {
                place: block.place,
                size: match block.is_measured {
                    true => block.height(pages),
                    // Every heading can be smaller than this one.
                    false => f32::INFINITY,
                },
                awaits_list: !block.is_section && (block.is_heading || points_below(&block.text)),
            });
        }
    }
    found
}

/// A section heading of this size ends every introduction that is not larger.
fn end_reach(open: &mut Vec<Open>, size: f32) {
    open.retain_mut(|open| {
        if size < open.size * 0.95 {
            return true;
        }
        if open.awaits_list {
            open.size = size * 1.1;
        }
        open.awaits_list
    });
}

fn blocks(
    pages: &[Page],
    links: &[Vec<Link>],
    section_starts: &[Vec<bool>],
    body: f32,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    for (page, content) in pages.iter().enumerate() {
        let lines = &content.lines;
        for (segment, (start, end)) in groups(&links[page]).into_iter().enumerate() {
            blocks.push(Block {
                place: Place { page, segment },
                first_line: start,
                last_line: end,
                text: joined_text(&lines[start..=end]),
                is_item: starts_item(&lines[start]) || starts_with_number(&lines[start]),
                is_heading: is_heading(content, start, body),
                is_section: section_starts[page][start],
                is_measured: is_measured(content, &lines[start]),
            });
        }
    }
    blocks
}

impl Block {
    fn first<'a>(&self, pages: &'a [Page]) -> &'a Line {
        &pages[self.place.page].lines[self.first_line]
    }

    fn last<'a>(&self, pages: &'a [Page]) -> &'a Line {
        &pages[self.place.page].lines[self.last_line]
    }

    fn height(&self, pages: &[Page]) -> f32 {
        height(self.first(pages))
    }

    /// Headers and footers are here.
    fn is_near_edge(&self, pages: &[Page]) -> bool {
        self.first_line < EDGE || self.is_near_end(pages)
    }

    fn is_near_end(&self, pages: &[Page]) -> bool {
        let page = &pages[self.place.page];
        let end = page.lines.iter().rposition(|line| is_measured(page, line));
        end.is_none_or(|end| self.last_line + EDGE > end)
    }
}

/// Finds "1 Drive", "1 - Drive" and "Step 1: Drive". A number can also be a part of a wrapped
/// sentence, so this is not a sure sign of a new item.
fn starts_with_number(line: &Line) -> bool {
    let word = |index: usize| line.tokens.get(index).map_or("", |token| &*token.text);
    let is_number = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_digit());
    let is_word = |word: &str| !word.is_empty() && word.chars().all(char::is_alphabetic);
    let is_label = word(1).strip_suffix(['.', ')', ':']).is_some_and(is_number);
    is_number(word(0)) && !word(1).starts_with(char::is_lowercase) || is_word(word(0)) && is_label
}

/// Whether a list starts below each block, before the next heading. Every sentence above a list can
/// introduce it, as in "Do not do everything yet. / Your body needs rest. / • Drive".
fn has_list_below(pages: &[Page], blocks: &[Block]) -> Vec<bool> {
    let mut has_list = vec![false; blocks.len()];
    for index in (1..blocks.len()).rev() {
        let next = &blocks[index];
        if !next.is_measured {
            has_list[index - 1] = has_list[index];
            continue;
        }
        // A header can look like a heading.
        let is_header = next.place.page > 0 && next.first_line < EDGE && !next.is_section;
        let is_break = next.is_heading && !is_header;
        let starts_list = next.is_item || ends_open(&next.text);
        has_list[index - 1] =
            !is_break && (starts_list && !has_wide_gap(next.first(pages)) || has_list[index]);
    }
    has_list
}

/// Whether the lines below a block can depend on it.
fn introduces(pages: &[Page], blocks: &[Block], index: usize, has_list_below: bool) -> bool {
    let block = &blocks[index];
    let (first, last) = (block.first(pages), block.last(pages));
    if first.quarter_turns != 0 {
        // A note at the side of the page. The text that it points to can only be on the next one.
        return points_below(&block.text) || has_guard(&block.text) && !is_sentence(&block.text);
    }
    let is_row = has_wide_gap(first) || has_wide_gap(last) || !has_prose(&block.text);
    if is_page_number(last) || is_row && !has_guard(&block.text) {
        return false;
    }
    if block.is_heading || points_below(&block.text) {
        return true;
    }
    let next = blocks[index + 1..].iter().find(|next| next.is_measured);
    let is_sibling = |next: &Block| is_next_item(first, next.first(pages));
    if is_sentence(&block.text) {
        if !block.is_item {
            let is_indented = |next: &Block| {
                let is_same_page = next.place.page == block.place.page;
                let indent = left(next.first(pages)) - left(first);
                block.is_measured && is_same_page && indent > height(first) / 2.0
            };
            return has_list_below || next.is_some_and(is_indented);
        }
        // An item can have a list of its own, also at the top of the next page.
        let next_item = match block.is_near_end(pages) {
            true => blocks[index + 1..]
                .iter()
                .take_while(|next| next.place.page <= block.place.page + 1 && !next.is_section)
                .find(|next| next.is_item),
            false => next.filter(|next| next.is_item || ends_open(&next.text)),
        };
        return next_item.is_some_and(|next| {
            !is_sibling(next) && left(next.first(pages)) > left(first) - height(first) / 2.0
        });
    }
    // "• Medicines on hold" can have the same bullet as the medicines.
    let mut first_words = words(&block.text).filter(|word| !word.is_empty()).take(2);
    if first_words.any(|word| MEDICINES.contains(&word.as_str())) {
        return true;
    }
    if next.is_some_and(is_sibling) {
        return false;
    }
    let above = index.checked_sub(1).map(|above| &blocks[above]);
    let is_last_item = above.is_some_and(|above| is_next_item(above.first(pages), first));
    if is_last_item && next.is_none_or(|next| next.is_heading) {
        return false;
    }
    if next.is_some_and(|next| next.is_item) || has_guard(&block.text) {
        return true;
    }
    // A long line is the start of a wrapped sentence, and a comma is not the end of anything.
    let is_wrapped = is_long(last, page_right(&pages[block.place.page]));
    let is_header = block.is_near_edge(pages) && looks_like_name(&block.text);
    !is_last_item && !is_wrapped && !is_header && !block.text.ends_with(',')
}

/// The line ends with a colon or a dash, or it has a word such as "these".
fn points_below(text: &str) -> bool {
    let words: Vec<String> = words(text).filter(|word| !word.is_empty()).collect();
    let is_number = |word: &str| {
        word.chars().all(char::is_numeric) || ["two", "three", "four", "five"].contains(&word)
    };
    let stands_for_list = |pair: &[String]| {
        SOME.contains(&&*pair[0]) && pair[1].ends_with('s')
            || is_number(&pair[0]) && MEDICINES.contains(&&*pair[1])
    };
    ends_open(text)
        // The answer is below the question.
        || text.ends_with('?')
        || words.iter().any(|word| POINTERS.contains(&word.as_str()))
        || words.windows(2).any(stands_for_list)
        || words.last().is_some_and(|word| word == "this")
        // "STOP."
        || words.len() == 1 && has_guard(text)
}

fn ends_open(text: &str) -> bool {
    // A hyphen without a space can also split a word in two.
    text.ends_with([':', '–', '—', '…']) || text.ends_with(" -") || text.ends_with("..")
}

/// The text ends like a sentence. It does not matter here if that is only an abbreviation.
fn is_sentence(text: &str) -> bool {
    let text = text.trim_end_matches([')', '"', '”', '\'', '’']);
    text.ends_with(['.', '!', '?'])
}

fn has_guard(text: &str) -> bool {
    let is_discontinued = |word: &str| {
        let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
        word.starts_with("d/c") || word.starts_with("dc'") || word.starts_with("dc’")
    };
    // "Don't" can have either kind of apostrophe.
    words(text)
        .any(|word| GUARDS.contains(&word.as_str()) || word.contains("n't") || word.contains("n’t"))
        || text.to_lowercase().split(' ').any(is_discontinued)
}

fn names_section(text: &str) -> bool {
    let mut has_name = false;
    for word in words(text).filter(|word| !word.is_empty()) {
        let is_name = SECTIONS.contains(&word.as_str());
        if !is_name && !SECTION_FILLERS.contains(&word.as_str()) {
            return false;
        }
        has_name |= is_name;
    }
    has_name
}

/// The first heading, if it is the name of the document. It can be at the top of every page.
fn title(blocks: &[Block]) -> Option<String> {
    let mut top = blocks
        .iter()
        .take_while(|block| block.place.page == 0 && block.first_line < EDGE);
    let first = top.find(|block| block.is_heading)?;
    let has_title = words(&first.text).any(|word| TITLES.contains(&word.as_str()));
    let is_about_medicine =
        words(&first.text).any(|word| word.starts_with("medicin") || word.starts_with("medicat"));
    let is_title = has_title && !is_about_medicine && !has_guard(&first.text);
    is_title.then(|| first.text.clone())
}

/// "Example Hospital", "123 Main Street" and "Page 2 of 5", but not "Medicines on pause" or
/// "Allergies".
fn looks_like_name(text: &str) -> bool {
    if words(text).any(|word| word != "hospital" && SECTIONS.contains(&word.as_str())) {
        return false;
    }
    let is_name = |word: &str| word.len() <= 3 || !word.starts_with(char::is_lowercase);
    text.contains(char::is_numeric) || text.split(' ').all(is_name)
}

/// Finds the lines that the PDF stores before a line above them. Such a line can belong to a list
/// that starts later in the file, so nothing is known about it. A new column also goes up again.
pub fn out_of_order(page: &Page) -> Vec<bool> {
    let mut is_out_of_order = vec![false; page.lines.len()];
    let mut earlier: Vec<(usize, &Line)> = Vec::new();
    for (index, line) in page.lines.iter().enumerate() {
        if !is_measured(page, line) {
            continue;
        }
        let is_above = |other: &Line| bottom(line) - bottom(other) > height(line) / 2.0;
        if earlier.last().is_some_and(|(_, last)| is_above(last)) {
            // Another column stands beside the new one. A heading has nothing beside it.
            let has_column_beside = earlier.iter().any(|(_, other)| {
                right(other) < left(line) && (bottom(other) - bottom(line)).abs() < height(line)
            });
            for (other_index, other) in &earlier {
                let is_beside = has_column_beside && right(other) < left(line);
                if is_above(other) && !is_beside {
                    is_out_of_order[*other_index] = true;
                }
            }
        }
        earlier.push((index, line));
    }
    is_out_of_order
}
