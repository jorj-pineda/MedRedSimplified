//! Finds follow-up checklist items in the lines of an English discharge document.
//!
//! The work has three steps. `blocks` joins lines that wrap. `rules` decides what a heading or
//! a sentence means from its words. This file combines the two and builds the items.
//!
//! Item text is always a copy of the source. The code guarantees these things for every document:
//! - Every word with a letter or digit is in an item, in an item's heading, or in
//!   `Checklist::unsorted`. Bullets and list numbers are left out. See `Draft::finish`.
//! - A medicine is one to take only if `rules::guard` finds no doubt in its text or its heading, and
//!   `rules::casts_doubt` finds none in the text right before and after it. That second check skips
//!   text about another medicine, headings of the list below, and sentences of more than 15 words.
//! - An item under a heading for warning signs is a warning sign, with at least the urgency that the
//!   rules read in the heading.
//!
//! These checks know a list of words. Other words for "stop" or for an emergency can still get past
//! them, and a heading that they do not know can leave the list above it open. The rules are not good
//! enough to show on a screen yet. See `tests/summaries.rs` for the measured results.
//!
//! Types that hold document text do not implement `Debug`, so that it cannot reach a log by accident.

use std::collections::HashSet;

mod blocks;
mod rules;

use blocks::Block;
use rules::{Guard, Style};

/// Stands in for a character that could not be read. The `extraction` crate uses the same mark.
const UNKNOWN_CHARACTER: char = '\u{FFFD}';

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Category {
    /// A medicine to take, or a change in how to take it.
    Medication,
    /// A medicine, but the document does not clearly say whether to take it or to stop it.
    /// Show it as a question for the doctor, and never as a medicine to take.
    UnclearMedication,
    /// A medicine that the patient must stop or pause. Never show it as a medicine to take.
    StopMedication,
    /// A visit, a test, or a call to schedule one.
    Appointment,
    /// What the patient may or may not do, such as driving, lifting, and walking.
    Restriction,
    /// Other care instructions, such as diet and wound care, and every "do not" that fits
    /// no other category.
    Precaution,
    /// A sign that needs medical help.
    WarningSign(Urgency),
}

/// How fast the document says to get help.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Urgency {
    /// Call 911, go to an emergency room, or get medical help immediately.
    Emergency,
    /// Call the doctor right away.
    CallNow,
    /// Call the doctor.
    Call,
    /// The document does not say, or that part could not be read. Do not show this as "not urgent".
    NotStated,
}

pub struct Item {
    pub category: Category,
    /// Copied from the source, without the bullet or list number.
    /// A line break in a wrapped sentence becomes a space, or nothing after a hyphen, so that
    /// "follow-" and "up" become "follow-up".
    pub text: String,
    /// Line numbers, counted from 1.
    pub lines: Vec<usize>,
    /// The heading that the item belongs to. Show it with the item, because a list under
    /// "Do not:" or "Call 911 if you have" makes no sense without it.
    pub heading: Option<Heading>,
    /// False if a line of the item or of its heading has a character that could not be read.
    pub fully_readable: bool,
}

#[derive(Clone)]
pub struct Heading {
    pub text: String,
    pub lines: Vec<usize>,
}

pub struct Checklist {
    pub items: Vec<Item>,
    /// All other text of the document, in order. The app must show it, because it can hold an
    /// instruction that the rules do not understand.
    pub unsorted: Vec<Unsorted>,
}

/// Text that no rule could sort.
pub struct Unsorted {
    pub text: String,
    pub lines: Vec<usize>,
    pub heading: Option<Heading>,
    pub fully_readable: bool,
}

/// What the text under a heading is about.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Topic {
    Unknown,
    /// Text about the stay or the patient, such as "Reason for your stay" and lab results.
    Background,
    /// Lines are items of this category, unless their own words say otherwise.
    Items(Category),
}

struct Section {
    topic: Topic,
    heading: Option<Heading>,
    /// "Do not:" and "STOP" turn every line below them around.
    guard: Guard,
    /// Whether the first line under the heading has a bullet, and how it is written.
    first_line: Option<(bool, Style)>,
    has_items: bool,
}

/// A sentence or a heading of the document, in order.
struct Segment {
    text: String,
    lines: Vec<usize>,
    /// The heading above it.
    heading: Option<Heading>,
    /// Whether an item shows it, in its text or as its heading.
    in_item: bool,
    /// A heading that is clearly about the lines below it, such as "STOP taking these medicines".
    is_clear_heading: bool,
}

/// The work so far. `items` and `sources` have the same length.
struct Draft {
    segments: Vec<Segment>,
    items: Vec<Item>,
    /// The first and last segment of each item.
    sources: Vec<(usize, usize)>,
}

/// An item of the block that is being read: its place in the text, and its segments.
struct Part {
    category: Category,
    start: usize,
    end: usize,
    first: usize,
    last: usize,
}

/// Finds the items in the lines of one document, in reading order.
pub fn find(lines: &[&str]) -> Checklist {
    let mut draft = Draft {
        segments: Vec::new(),
        items: Vec::new(),
        sources: Vec::new(),
    };
    let mut section = start_section(Topic::Unknown, None);
    let blocks = blocks::read(lines);

    for (index, block) in blocks.iter().enumerate() {
        let whole = block.whole();
        let next = blocks.get(index + 1);
        // "Take 1 tablet daily" and "Status: Stopped" are never headings.
        let is_detail = rules::is_medicine_detail(&whole.text) && draft.ends_with(is_medicine);
        if !is_detail {
            if let Some(next_section) = section_below(block, next, &section, &draft) {
                draft.keep_unused_heading(&section);
                draft.add_segment(&whole, None, !rules::is_lone_status(&whole.text));
                section = next_section;
                continue;
            }
            // "Diet: low salt" and "Call 911 if: chest pain" are a heading and text in one line.
            if let Some((prefix, topic)) = rules::inline_heading(&whole.text) {
                draft.keep_unused_heading(&section);
                section = start_section(topic, None);
                section.guard = rules::guard(prefix);
                draft.add_block(block, &mut section);
                section = below_inline_heading(topic, block, prefix);
                continue;
            }
        }
        if ends_section(block, &section) {
            section = start_section(Topic::Unknown, None);
        }
        if is_beside_the_list(block, &section) {
            draft.add_segment(&whole, section.heading.clone(), false);
            continue;
        }
        let style = rules::style(&block.text);
        section.first_line.get_or_insert((block.bulleted, style));
        draft.add_block(block, &mut section);
    }
    draft.keep_unused_heading(&section);
    draft.doubt_medicines();
    draft.finish(lines)
}

fn start_section(topic: Topic, heading: Option<Heading>) -> Section {
    Section {
        topic,
        guard: heading
            .as_ref()
            .map_or(Guard::None, |heading| rules::guard(&heading.text)),
        heading,
        first_line: None,
        has_items: false,
    }
}

fn is_medicine(category: Category) -> bool {
    use Category::*;
    matches!(category, Medication | UnclearMedication | StopMedication)
}

fn is_care(topic: Topic) -> bool {
    matches!(
        topic,
        Topic::Items(Category::Restriction | Category::Precaution)
    )
}

/// The section that starts below this block, if the block is a heading.
fn section_below(
    block: &Block,
    next: Option<&Block>,
    current: &Section,
    draft: &Draft,
) -> Option<Section> {
    let text = &block.text;
    let heading = Some(block.whole());
    // "- Driving" below "Activities to avoid" is an entry, not a heading.
    let is_in_list = block.bulleted || current.guard != Guard::None;
    if is_care(current.topic)
        && is_in_list
        && !text.ends_with(':')
        && rules::heading(text).is_some_and(is_care)
    {
        return None;
    }
    if let Some(topic) = rules::heading(text) {
        let mut section = start_section(topic, heading);
        // "STOP" between two medicines can be about either one.
        if rules::is_lone_status(text) && draft.ends_with(is_medicine) {
            section.topic = Topic::Items(Category::UnclearMedication);
            section.guard = Guard::Forbids;
        }
        return Some(section);
    }
    // Part of this heading could not be read, so it could say "STOP" or "911".
    if text.contains(UNKNOWN_CHARACTER) && rules::could_introduce_list(text) {
        let is_warning = matches!(current.topic, Topic::Items(Category::WarningSign(_)));
        let topic = if is_warning || rules::could_introduce_signs(text) {
            Topic::Items(Category::WarningSign(Urgency::NotStated))
        } else {
            Topic::Items(Category::UnclearMedication)
        };
        let mut section = start_section(topic, heading);
        section.guard = Guard::Forbids;
        return Some(section);
    }

    // From here on, only the place or the style of the line shows that it is a heading.
    // That is not enough to end a list of warning signs.
    if matches!(current.topic, Topic::Items(Category::WarningSign(_))) {
        return None;
    }
    // "7) RED ZONE" is the next heading, not the first entry of a list.
    let starts_list =
        |next: &Block| next.bulleted && rules::heading(&next.text).is_none_or(is_care);
    let before_bullets = !block.bulleted && next.is_some_and(starts_list);
    let list_style = current.first_line.map(|(_, style)| style);
    let is_numbered_title = rules::style(text) == Style::Capitals;
    // "Example Heart Clinic" is a visit.
    let is_clinic =
        current.topic == Topic::Items(Category::Appointment) && rules::looks_like_visit(text);
    let looks_like_heading = (!block.bulleted || is_numbered_title)
        && !is_clinic
        && rules::looks_like_heading(text, list_style);
    let topic = if before_bullets || looks_like_heading {
        rules::heading_by_place(text, before_bullets)
    } else {
        None
    };
    if topic.is_none() && !looks_like_heading {
        return None;
    }
    let mut section = start_section(topic.unwrap_or(Topic::Unknown), heading);
    // The list above says "stop", and this heading does not clearly end it.
    if current.guard != Guard::None && section.guard == Guard::None {
        section.guard = Guard::Forbids;
    }
    Some(section)
}

/// The section for the lines below "Call 911 if: chest pain".
fn below_inline_heading(topic: Topic, block: &Block, prefix: &str) -> Section {
    if !rules::inline_heading_continues(topic) {
        return start_section(Topic::Unknown, None);
    }
    let mut section = start_section(topic, Some(block.excerpt(0, prefix.len())));
    // The list after "Do not take: ibuprofen" can end with its line.
    if topic == Topic::Items(Category::StopMedication) {
        section.topic = Topic::Items(Category::UnclearMedication);
        section.guard = Guard::Forbids;
    }
    section.has_items = true;
    section
}

/// Whether a line without a heading of its own no longer belongs to the list above it.
fn ends_section(block: &Block, section: &Section) -> bool {
    match section.topic {
        Topic::Items(Category::WarningSign(_)) => {
            rules::ends_warning_list(&block.text, block.bulleted)
        }
        Topic::Items(Category::StopMedication) => rules::is_new_medicine(&block.text),
        _ => false,
    }
}

/// Whether a line stands between the entries of a list without being one, such as the name of the
/// hospital at the top of a page. The list continues after it.
fn is_beside_the_list(block: &Block, section: &Section) -> bool {
    if block.bulleted || section.topic == Topic::Items(Category::Appointment) {
        return false;
    }
    let is_warning = matches!(section.topic, Topic::Items(Category::WarningSign(_)));
    let was_bulleted = section.first_line.is_some_and(|(bulleted, _)| bulleted);
    let is_plain = rules::category(&block.text).is_none() && !rules::names_symptom(&block.text);
    rules::is_facility(&block.text) || is_warning && was_bulleted && is_plain
}

impl Draft {
    /// Adds a segment that no item shows yet, and returns its index.
    fn add_segment(
        &mut self,
        source: &Heading,
        heading: Option<Heading>,
        is_clear_heading: bool,
    ) -> usize {
        self.segments.push(Segment {
            text: source.text.clone(),
            lines: source.lines.clone(),
            heading,
            in_item: false,
            is_clear_heading,
        });
        self.segments.len() - 1
    }

    /// Adds an item that covers the segments from `first` to `last`.
    fn add_item(
        &mut self,
        category: Category,
        source: Heading,
        heading: Option<Heading>,
        first: usize,
        last: usize,
    ) {
        if let Some(heading) = &heading {
            let mut above = self.segments.iter_mut().rev();
            let is_same = |segment: &&mut Segment| {
                segment.lines == heading.lines && segment.text == heading.text
            };
            if let Some(segment) = above.find(is_same) {
                segment.in_item = true;
            }
        }
        for segment in &mut self.segments[first..=last] {
            segment.in_item = true;
        }
        self.items.push(Item {
            category,
            text: source.text,
            lines: source.lines,
            heading,
            fully_readable: true,
        });
        self.sources.push((first, last));
    }

    /// Adds "Phone: 555-0142" to the visit above it, or "Take 1 tablet daily" to the medicine.
    fn extend_last_item(&mut self, source: Heading) {
        let segment = self.add_segment(&source, None, false);
        if let (Some(item), Some(range)) = (self.items.last_mut(), self.sources.last_mut()) {
            self.segments[segment].in_item = true;
            range.1 = segment;
            item.text = format!("{} {}", item.text, source.text);
            for line in source.lines {
                if !item.lines.contains(&line) {
                    item.lines.push(line);
                }
            }
        }
    }

    /// Whether the text so far ends with an item of a category that `test` accepts.
    fn ends_with(&self, test: fn(Category) -> bool) -> bool {
        let (Some(item), Some((_, last))) = (self.items.last(), self.sources.last()) else {
            return false;
        };
        last + 1 == self.segments.len() && test(item.category)
    }

    /// A line such as "CALL 911 RIGHT AWAY" can look like a heading but have nothing below it.
    fn keep_unused_heading(&mut self, section: &Section) {
        let Some(heading) = &section.heading else {
            return;
        };
        // "When to get help" says nothing without the lines below it.
        let is_general =
            rules::category(&heading.text) == Some(Category::WarningSign(Urgency::NotStated));
        if section.has_items || is_general {
            return;
        }
        let place = self
            .segments
            .iter()
            .rposition(|segment| segment.lines == heading.lines && segment.text == heading.text);
        if let (Some(place), Some(category)) = (place, rules::category(&heading.text)) {
            self.add_item(category, heading.clone(), None, place, place);
        }
    }

    /// Adds the items of one block. A sentence that is not an instruction of its own stays with
    /// the item before it.
    fn add_block(&mut self, block: &Block, section: &mut Section) {
        let mut found: Vec<Part> = Vec::new();
        // A sentence without a category that names a symptom, as in "Chest pain. Call 911."
        let mut symptom = None;

        for (start, end) in rules::sentences(&block.text) {
            let sentence = &block.text[start..end];
            let source = block.excerpt(start, end);
            let own = rules::category(sentence);

            if found.is_empty() && self.is_detail_of_last_item(sentence, own, section) {
                self.extend_last_item(source);
                continue;
            }
            let segment = self.add_segment(&source, section.heading.clone(), false);

            if let Some(urgency) = rules::bare_call(sentence) {
                if let Some(part) = found.last_mut()
                    && let Category::WarningSign(earlier) = part.category
                {
                    part.category = Category::WarningSign(rules::more_urgent(earlier, urgency));
                    part.end = end;
                    part.last = segment;
                    continue;
                }
                if let Some((start, first)) = symptom {
                    found.push(Part {
                        category: Category::WarningSign(urgency),
                        start,
                        end,
                        first,
                        last: segment,
                    });
                    continue;
                }
            }
            if let Some(part) = found.last_mut()
                && part.last + 1 == segment
            {
                // A sentence that names another medicine is not about the one before it.
                let is_note = own.is_none()
                    && (rules::starts_with_pronoun(sentence)
                        || !rules::names_one_medicine(sentence))
                    && !(is_medicine(part.category) && rules::casts_doubt(sentence));
                if is_note || rules::belongs_to_previous(part.category, own, sentence) {
                    part.end = end;
                    part.last = segment;
                    continue;
                }
            }
            symptom = None;
            match category_in_section(sentence, own, section) {
                Some(category) => found.push(Part {
                    category,
                    start,
                    end,
                    first: segment,
                    last: segment,
                }),
                None if rules::names_symptom(sentence) => symptom = Some((start, segment)),
                None => {}
            }
        }

        for part in found {
            let mut category = part.category;
            if block.unmarked && category == Category::Medication {
                category = Category::UnclearMedication;
            }
            section.has_items = true;
            let source = block.excerpt(part.start, part.end);
            let heading = section.heading.clone();
            self.add_item(category, source, heading, part.first, part.last);
        }
    }

    fn is_detail_of_last_item(
        &self,
        sentence: &str,
        own: Option<Category>,
        section: &Section,
    ) -> bool {
        if !section.has_items || matches!(own, Some(Category::WarningSign(_))) {
            return false;
        }
        self.ends_with(|category| category == Category::Appointment)
            && rules::is_visit_detail(sentence)
            || self.ends_with(is_medicine) && rules::is_medicine_detail(sentence)
    }

    /// The last check of every medicine to take. It stays one only if nothing in its text or
    /// beside it raises a doubt. `category_in_section` has already checked its heading.
    fn doubt_medicines(&mut self) {
        for index in 0..self.items.len() {
            let item = &self.items[index];
            if item.category != Category::Medication {
                continue;
            }
            let (first, last) = self.sources[index];
            // "Do not stop aspirin. Stopping it can cause a stroke." is about aspirin only.
            let is_about_another = |neighbor: Option<&Item>| {
                neighbor.is_some_and(|item| rules::names_one_medicine(&item.text))
            };
            let is_doubtful =
                |segment: &Segment| !segment.is_clear_heading && rules::casts_doubt(&segment.text);
            let item_before = index
                .checked_sub(1)
                .filter(|before| self.sources[*before].1 + 1 == first);
            let item_after = self
                .sources
                .get(index + 1)
                .filter(|(start, _)| *start == last + 1);
            let doubt_before = self.segments[..first].last().is_some_and(is_doubtful)
                && !is_about_another(item_before.map(|before| &self.items[before]));
            let doubt_after = self.segments.get(last + 1).is_some_and(is_doubtful)
                && !is_about_another(item_after.map(|_| &self.items[index + 1]));

            let category = match rules::guard(&item.text) {
                Guard::Stops => Category::StopMedication,
                Guard::Forbids => Category::UnclearMedication,
                Guard::None if doubt_before || doubt_after => Category::UnclearMedication,
                Guard::None => Category::Medication,
            };
            self.items[index].category = category;
        }
    }

    /// Lists everything that no item shows, and marks what could not be read.
    fn finish(self, lines: &[&str]) -> Checklist {
        let mut items = self.items;
        let mut unsorted: Vec<Unsorted> = Vec::new();
        for segment in self.segments {
            if !segment.in_item && has_words(&segment.text) {
                unsorted.push(Unsorted {
                    text: segment.text,
                    lines: segment.lines,
                    heading: segment.heading,
                    fully_readable: true,
                });
            }
        }
        // This step promises that nothing disappears, so it reads the source again and does not
        // trust the steps above. It also adds the page headers.
        for number in lines_with_missing_words(lines, &items, &unsorted) {
            unsorted.push(Unsorted {
                text: lines[number - 1].trim().to_string(),
                lines: vec![number],
                heading: heading_above(&items, &unsorted, number),
                fully_readable: true,
            });
        }
        unsorted.sort_by_key(|entry| entry.lines[0]);

        let is_readable = |own: &[usize], heading: &Option<Heading>| {
            let heading_lines = heading.iter().flat_map(|heading| &heading.lines);
            !own.iter()
                .chain(heading_lines)
                .any(|number| lines[number - 1].contains(UNKNOWN_CHARACTER))
        };
        for item in &mut items {
            item.fully_readable = is_readable(&item.lines, &item.heading);
        }
        for entry in &mut unsorted {
            entry.fully_readable = is_readable(&entry.lines, &entry.heading);
        }
        Checklist { items, unsorted }
    }
}

fn has_words(text: &str) -> bool {
    text.contains(|c: char| c.is_alphanumeric() || c == UNKNOWN_CHARACTER)
}

/// The heading of the text just above a line.
fn heading_above(items: &[Item], unsorted: &[Unsorted], number: usize) -> Option<Heading> {
    let from_items = items.iter().map(|item| (item.lines[0], &item.heading));
    let from_unsorted = unsorted
        .iter()
        .map(|entry| (entry.lines[0], &entry.heading));
    from_items
        .chain(from_unsorted)
        .filter(|(line, _)| *line < number)
        .max_by_key(|(line, _)| *line)
        .and_then(|(_, heading)| heading.clone())
}

/// The lines with a word that no item, no heading of an item, and no unsorted text shows.
fn lines_with_missing_words(lines: &[&str], items: &[Item], unsorted: &[Unsorted]) -> Vec<usize> {
    let mut texts: Vec<(&[usize], &str)> = Vec::new();
    for item in items {
        texts.push((&item.lines, &item.text));
        if let Some(heading) = &item.heading {
            texts.push((&heading.lines, &heading.text));
        }
    }
    for entry in unsorted {
        texts.push((&entry.lines, &entry.text));
    }

    // The words of each text, and which texts show a part of each line.
    let mut words: Vec<HashSet<&str>> = Vec::new();
    let mut texts_of_line: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
    for (index, (numbers, text)) in texts.iter().enumerate() {
        words.push(text.split_whitespace().collect());
        for number in *numbers {
            texts_of_line[number - 1].push(index);
        }
    }

    let mut missing = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let texts = &texts_of_line[index];
        // The text joins "follow-" and "up", so a word can also be a part of a shown word.
        let is_shown = |word: &str| {
            texts.iter().any(|index| words[*index].contains(word))
                || texts
                    .iter()
                    .any(|index| words[*index].iter().any(|shown| shown.contains(word)))
        };
        let (_, text) = rules::split_bullet(line.trim());
        if text
            .split_whitespace()
            .any(|word| has_words(word) && !is_shown(word))
        {
            missing.push(index + 1);
        }
    }
    missing
}

/// Combines what a sentence says with the heading above it. Text that no rule understands gives
/// nothing here, and `finish` lists it as unsorted.
fn category_in_section(
    sentence: &str,
    own: Option<Category>,
    section: &Section,
) -> Option<Category> {
    use Category::*;
    let is_vague = rules::is_background(sentence)
        || rules::is_visit_detail(sentence)
        || rules::names_symptom(sentence) && section.topic != Topic::Items(StopMedication);
    let category = match (section.topic, own) {
        (Topic::Unknown, own) => own?,
        (Topic::Background, own) => {
            own.filter(|own| rules::is_clear_instruction(sentence, *own))?
        }
        (Topic::Items(WarningSign(urgency)), Some(WarningSign(own))) => {
            WarningSign(rules::more_urgent(urgency, own))
        }
        (Topic::Items(WarningSign(urgency)), _) => WarningSign(urgency),
        // Lists of stopped medicines often repeat the old instructions, such as "Take 1 tablet".
        (Topic::Items(StopMedication), Some(Medication | UnclearMedication)) => StopMedication,
        (Topic::Items(UnclearMedication), Some(Medication)) => UnclearMedication,
        // A strength under "Medications" is enough, because `doubt_medicines` looks for doubts.
        (Topic::Items(Medication), Some(UnclearMedication))
            if rules::guard(sentence) == Guard::None =>
        {
            Medication
        }
        (Topic::Items(Restriction), Some(Precaution)) => Restriction,
        // "Go to Example Eye Center on 04/02/2026".
        (Topic::Items(Appointment), Some(Precaution))
            if rules::guard(sentence) == Guard::None && rules::looks_like_visit(sentence) =>
        {
            Appointment
        }
        // "Bathing: sponge bath only until staples are out".
        (Topic::Items(care @ (Restriction | Precaution)), Some(Appointment))
            if section.heading.is_none() =>
        {
            care
        }
        (Topic::Items(_), Some(own)) => own,
        // "You were taking 20 mg" is the old dose.
        (Topic::Items(Medication), None)
            if rules::names_one_medicine(sentence) && !rules::is_background(sentence) =>
        {
            Medication
        }
        // "Bathing: none until Friday", and "Drive if you feel weak" below "Do not:".
        (Topic::Items(care @ (Restriction | Precaution)), None)
            if section.heading.is_none() || section.guard != Guard::None =>
        {
            care
        }
        // "Breathing test in 8 weeks" names a symptom, but it is a visit.
        (Topic::Items(Appointment), None)
            if rules::looks_like_visit(sentence) && !rules::is_visit_detail(sentence) =>
        {
            Appointment
        }
        (Topic::Items(_), None) if is_vague => return None,
        // A name that no list has. It could also be something else.
        (Topic::Items(Medication), None) if sentence.split_whitespace().count() <= 3 => {
            UnclearMedication
        }
        (Topic::Items(Medication), None) => return None,
        (Topic::Items(Appointment), None) => return None,
        (Topic::Items(category), None) => category,
    };
    if category != Medication {
        return Some(category);
    }
    let could_hide_a_word =
        sentence.contains(UNKNOWN_CHARACTER) && !rules::starts_with_instruction(sentence);
    // Under a heading in unknown words, a dose alone does not prove that it is one to take.
    let has_no_proof = section.topic == Topic::Unknown
        && section.heading.is_some()
        && !rules::tells_to_take(sentence);
    Some(match section.guard {
        Guard::Stops => StopMedication,
        // "Take ibuprofen" under "Do not:".
        Guard::Forbids if section.topic == Topic::Items(Precaution) => Precaution,
        Guard::Forbids => UnclearMedication,
        Guard::None if could_hide_a_word || has_no_proof => UnclearMedication,
        Guard::None => Medication,
    })
}
