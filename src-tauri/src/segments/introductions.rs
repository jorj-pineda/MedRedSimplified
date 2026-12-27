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
    EDGE, Link, Place, bottom, groups, has_prose, has_wide_gap, has_word, height, is_heading,
    is_in, is_large, is_measured, is_next_item, joined_text, left, lists, right, starts_item,
    words,
};

/// A line with one of these can change the meaning of a list below it. The list then always stays
/// in English, because its items do not repeat the word.
const GUARDS: &str = "
    after against avoid away banned before cannot cant case delay discontinue discontinued
    discontinuing dont during except fewer forbidden held hold holding holds if instead less limit
    neither never no none nor not nothing once only pause paused postpone prohibited quit refrain
    shouldnt skip stop stopped stopping stops unless unsafe until wait when while without wont
";

/// Only a heading made of these words ends the reach of an introduction. "Pain medicine" or the
/// name of a medicine can be a part of a list, so they are not here.
const SECTIONS: &str = "
    activities activity allergies appointment appointments changes diagnoses diagnosis diet exercise
    follow food hospital labs medication medications medicines nutrition procedures questions reason
    results steps tests visit visits
";

/// A list can have a part with one of these names, such as "Hospital medications" or "Reason" below
/// "Stop". So a heading that has only these ends no introduction with a guard word.
const PARTS_OF_A_LIST: &str = "
    changes hospital medication medications medicines reason visit visits
";

/// Words that a section heading can have as well.
const SECTION_FILLERS: &str = "
    a about and care for in information my next of plan stay test the to up were why you your
";

/// The name of the document has one of these. It says nothing about the lines below it.
const TITLES: &str = "center clinic discharge hospital laboratory report summary";

/// A sentence with one of these points to the lines below it.
const POINTERS: &str = "
    activities below certain examples following follows include includes including list these things
";

/// A line that ends with one of these goes on in the lines below it, as in "Call us if you have".
const OPEN_ENDS: &str = "any for from have if not or this to with";

/// Before a plural, these can stand for a list below, as in "Do not eat some foods yet."
const SOME: &str = "many other several some";

/// What the segments of a document need to know about the lines above them.
pub struct Context {
    /// The closest introduction above the segment.
    pub introduction: Option<Place>,
    /// The segment introduces others and has a guard word.
    pub is_guard: bool,
    /// Nothing above the segment can change what it means.
    pub stands_alone: bool,
}

/// One segment, with what decides if it introduces others.
struct Block {
    place: Place,
    first_line: usize,
    last_line: usize,
    text: String,
    is_item: bool,
    /// The block also has the items that `lists` joined. `text` is only the line above them.
    has_items: bool,
    is_heading: bool,
    is_large: bool,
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
    /// The introduction has a guard word, so its list is dangerous without it.
    is_guard: bool,
    /// How many sentences can come before the list, as in "Things to avoid", "Your wound is still
    /// open.", and then "Activity".
    sentences_left: usize,
    /// Everything below it can depend on it, because it ends with a colon or starts with a word such as
    /// "if": "For one week only:" or "If you cannot reach your surgeon". A list that `lists` joined has
    /// its own end.
    is_condition: bool,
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
    let has_list_below = has_list_below(&blocks);
    let first_heading = first_heading(&blocks);

    let mut found: Vec<Vec<Context>> = pages.iter().map(|_| Vec::new()).collect();
    let mut open: Vec<Open> = Vec::new();
    let mut above_introduces = false;
    for (index, block) in blocks.iter().enumerate() {
        if block.is_section {
            end_reach(&mut open, block.height(pages), &block.text);
        } else if block.is_large && index > 0 && names_section(&block.text) {
            // Directly below a large introduction, this is the first part of its list.
            let above = &blocks[index - 1];
            let is_above = |open: &&mut Open| open.place == above.place && above.is_large;
            for open in open.iter_mut().filter(is_above) {
                open.size = open.size.max(block.height(pages) * 1.1);
            }
        }
        let is_first_heading = first_heading == Some(&block.text);
        // "After" is common in a name, as in "After Visit Summary" and "Going Home After Surgery".
        let has_guard = match is_first_heading {
            true => has_guard(&block.text.to_lowercase().replace("after", "")),
            false => has_guard(&block.text),
        };
        let is_title = is_first_heading && !has_guard && names_document(&block.text);
        let introduces = !is_title && introduces(pages, &blocks, index, has_list_below[index]);
        // A sentence such as "Do not go back to normal life yet." can be in Spanish. If it is not,
        // the lines below it must not be either.
        let is_warning = !introduces
            && !is_title
            && has_guard
            && is_sentence(&block.text)
            && block.first(pages).quarter_turns == 0;
        let stands_alone = block.has_items
            && lists::says_when_to_call_911(&block.text)
            && starts_part(pages, &blocks[..=index], &open, above_introduces);
        above_introduces = introduces;
        found[block.place.page].push(Context {
            introduction: open.last().map(|open| open.place).filter(|_| !stands_alone),
            is_guard: introduces && has_guard,
            stands_alone,
        });
        // An item or another line shows that the list has started.
        if block.is_measured && (block.is_item || !introduces && !is_title) {
            for open in &mut open {
                open.awaits_list &= !block.is_item && !block.has_items && open.sentences_left > 0;
                open.sentences_left = open.sentences_left.saturating_sub(1);
            }
        }
        if introduces || is_warning {
            open.push(Open {
                place: block.place,
                size: match block.is_measured {
                    true => block.height(pages),
                    // Every heading can be smaller than this one.
                    false => f32::INFINITY,
                },
                awaits_list: introduces
                    && !block.has_items
                    && !block.is_section
                    && (block.is_heading || points_below(&block.text)),
                is_guard: introduces && has_guard,
                sentences_left: usize::from(introduces && has_guard && !block.has_items),
                is_condition: !block.has_items
                    && (ends_open(&block.text) || starts_with_guard(&block.text)),
            });
        }
    }
    found
}

/// Whether the last block clearly starts a new part of the document, in large text. In "If you cannot
/// reach your surgeon:" and then "Go to the emergency room if you have:", it does not.
fn starts_part(pages: &[Page], blocks: &[Block], open: &[Open], above_introduces: bool) -> bool {
    let Some((block, earlier)) = blocks.split_last() else {
        return true;
    };
    let size = block.height(pages);
    let reaches = |open: &Open| open.is_condition || open.awaits_list || size < open.size * 0.95;
    let is_above_done =
        |above: &Block| !above_introduces || above.has_items || is_sentence(&above.text);
    block.is_large && earlier.last().is_none_or(is_above_done) && !open.iter().any(reaches)
}

/// A section heading of this size ends every introduction that is not larger.
fn end_reach(open: &mut Vec<Open>, size: f32, name: &str) {
    // "Your next visits" is never a part of a list.
    let is_other = |word: &str| is_in(SECTIONS, word) && !is_in(PARTS_OF_A_LIST, word);
    let is_part = !words(name).any(|word| word == "next" || is_other(&word));
    open.retain_mut(|open| {
        if size < open.size * 0.95 || open.is_guard && is_part {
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
            let has_items = links[page][start] == Link::SameList;
            let is_item = |line: &usize| starts_item(&lines[*line]);
            let items = (start + 1..=end).find(is_item).filter(|_| has_items);
            let text_end = items.map_or(end, |first| first - 1);
            blocks.push(Block {
                place: Place { page, segment },
                first_line: start,
                last_line: end,
                text: joined_text(&lines[start..=text_end]),
                is_item: starts_item(&lines[start]),
                has_items,
                is_heading: is_heading(content, start, body),
                is_large: is_large(&lines[start], body),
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
        let page = &pages[self.place.page];
        let end = page.lines.iter().rposition(|line| is_measured(page, line));
        self.first_line < EDGE || end.is_none_or(|end| self.last_line + EDGE > end)
    }
}

/// Whether a list starts below each block, before the next heading. Every sentence above a list can
/// introduce it, as in "Do not do everything yet. / Your body needs rest. / • Drive".
fn has_list_below(blocks: &[Block]) -> Vec<bool> {
    let mut has_list = vec![false; blocks.len()];
    for index in (1..blocks.len()).rev() {
        let next = &blocks[index];
        // A header can look like a heading.
        let is_header = next.place.page > 0 && next.first_line < EDGE && !next.is_section;
        let is_break = next.is_heading && !is_header;
        has_list[index - 1] = !is_break && (next.is_item || next.has_items || has_list[index]);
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
    let is_greeting = block.text.starts_with("Dear ");
    if is_greeting || is_row && !has_guard(&block.text) {
        return false;
    }
    if block.is_heading || points_below(&block.text) {
        return true;
    }
    let next = blocks[index + 1..].iter().find(|next| next.is_measured);
    if is_sentence(&block.text) {
        let is_indented = |next: &Block| {
            let indent = left(next.first(pages)) - left(first);
            let is_same_page = next.place.page == block.place.page;
            block.is_measured && is_same_page && indent > height(first) / 2.0
        };
        return !block.is_item && has_list_below || next.is_some_and(is_indented);
    }
    if next.is_some_and(|next| is_next_item(first, next.first(pages))) {
        return false;
    }
    has_guard(&block.text) || !is_header_or_footer(pages, blocks, block)
}

/// "GIVEN IN THE HOSPITAL" can also be the first line of a page. So a name counts only at the top
/// of the document, or if another page has it too.
fn is_header_or_footer(pages: &[Page], blocks: &[Block], block: &Block) -> bool {
    let name = |text: &str| text.replace(char::is_numeric, "");
    let is_repeated = || {
        let others = blocks
            .iter()
            .filter(|other| other.place.page != block.place.page);
        others
            .into_iter()
            .any(|other| name(&other.text) == name(&block.text))
    };
    let is_at_top = block.place.page == 0 && block.first_line < EDGE;
    // Without a clear place, it is a form field with only a name in it.
    let is_expected = !block.is_measured || is_at_top || is_repeated();
    block.is_near_edge(pages) && looks_like_name(&block.text) && is_expected
}

/// The line ends with a colon or a dash, or it has a word such as "these".
fn points_below(text: &str) -> bool {
    let words: Vec<String> = words(text).filter(|word| !word.is_empty()).collect();
    let stands_for_list = |pair: &[String]| is_in(SOME, &pair[0]) && pair[1].ends_with('s');
    ends_open(text)
        || words.iter().any(|word| is_in(POINTERS, word))
        || words.windows(2).any(stands_for_list)
        || words.last().is_some_and(|word| is_in(OPEN_ENDS, word))
        // "STOP."
        || words.len() == 1 && has_guard(text)
}

fn starts_with_guard(text: &str) -> bool {
    words(text).next().is_some_and(|word| has_guard(&word))
}

pub fn ends_open(text: &str) -> bool {
    // A hyphen without a space can also split a word in two.
    text.ends_with([':', '–', '—', '…']) || text.ends_with(" -") || text.ends_with("..")
}

/// The text ends like a sentence. It does not matter here if that is only an abbreviation.
fn is_sentence(text: &str) -> bool {
    let text = text.trim_end_matches([')', '"', '”', '\'', '’']);
    text.ends_with(['.', '!', '?'])
}

pub fn has_guard(text: &str) -> bool {
    let is_discontinued = |word: &str| {
        let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
        word.starts_with("d/c") || word.starts_with("dc'") || word.starts_with("dc’")
    };
    // "Don't" can have either kind of apostrophe.
    words(text).any(|word| is_in(GUARDS, &word) || word.contains("n't") || word.contains("n’t"))
        || text.to_lowercase().split(' ').any(is_discontinued)
}

fn names_section(text: &str) -> bool {
    let is_known = |word: String| is_in(SECTIONS, &word) || is_in(SECTION_FILLERS, &word);
    let mut words = words(text).filter(|word| !word.is_empty());
    words.all(is_known) && has_word(text, SECTIONS)
}

/// The first large line. It can be the name of the document, also at the top of every page.
fn first_heading(blocks: &[Block]) -> Option<&str> {
    let mut top = blocks
        .iter()
        .take_while(|block| block.place.page == 0 && block.first_line < EDGE);
    let heading = top.find(|block| block.is_large)?;
    Some(&heading.text)
}

/// "Discharge Summary", but not "Discharge medicines" or "Low Blood Sugar Instructions".
fn names_document(text: &str) -> bool {
    let is_medicine = |word: String| word.starts_with("medicin") || word.starts_with("medicat");
    has_word(text, TITLES) && !words(text).any(is_medicine)
}

/// "Example Hospital" and "Jane Doe, visit 1234", but not "Medicines on pause" or "Allergies".
fn looks_like_name(text: &str) -> bool {
    let is_name = |word: &str| word.len() <= 3 || !word.starts_with(char::is_lowercase);
    let is_section = words(text).any(|word| word != "hospital" && is_in(SECTIONS, &word));
    text.contains(char::is_numeric) || !is_section && text.split(' ').all(is_name)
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
