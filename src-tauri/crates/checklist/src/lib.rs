//! Finds follow-up checklist items in the lines of an English discharge document.
//!
//! The work has three steps. `blocks` joins lines that wrap. `rules` decides what a heading or
//! a sentence means from its words. This file combines the two and builds the items.
//!
//! Item text is always a copy of the source. For every document, the code does these checks:
//! - `source_check` compares the result with the raw lines. If a word with a letter or digit is in no
//!   item, no heading of an item, and no unsorted text, its whole line is added to
//!   `Checklist::unsorted`. If only the number or letter at the start of the line is missing, that mark
//!   is added alone. It is left out if it starts or continues a count and the text above it, if there
//!   is any, ends with a period, a colon, or another sentence ending. A box and "o" are left out too.
//! - A medicine is one to take only if `rules::guard` finds no doubt in its text or its heading, and
//!   `rules::casts_doubt` finds none in the text after it, up to the next medicine with a strength, the
//!   next heading that a rule knows, or a blank line. The text right after the medicine always counts,
//!   even below a blank line or if it names another medicine. So does the rest of the line of the next
//!   medicine. Only a row that starts with its own medicine and strength, such as "amlodipine 5 mg
//!   daily STOP", the heading of the next list, and the reason after a "do not stop" do not count. A
//!   doubt in the sentence before it counts too, unless that one names another medicine.
//! - A line right above a medicine that no rule knows makes the medicines below it unclear, up to the
//!   next heading that a rule knows. If the line is a sentence with a period and does not mention
//!   medicines, only the next medicine is unclear. Known headings, column titles, page headers, names
//!   of hospitals, other items, and entries that name a symptom but no medicines do not count.
//! - An item under a heading for warning signs is a warning sign, with at least the urgency that the
//!   rules read in the heading.
//! - A zone line that names its own sign, such as "RED ZONE: Call 911 if you have chest pain", is a
//!   warning sign itself. Only lines that look like more signs belong to it.
//!
//! These checks know a list of words. Other words, such as "finished" for a stopped medicine, can
//! still get past them, and an item can have a wrong heading. The rules are not good enough to show
//! on a screen yet. See `tests/summaries.rs` for the measured results.
//!
//! Types that hold document text do not implement `Debug`, so that it cannot reach a log by accident.

mod blocks;
mod rules;
mod source_check;

use blocks::Block;
use rules::{Guard, Style};
use source_check::has_letter_or_digit;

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
    /// The heading is already a warning with its own sign. Only more signs belong to it.
    has_own_sign: bool,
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

/// What a segment means for the medicine above it.
struct Note {
    casts_doubt: bool,
    /// The reason for a "do not stop" just before it.
    is_reason: bool,
    is_heading: bool,
    names_strength: bool,
    /// Whether it starts on the line where the segment before it ends.
    is_same_line: bool,
    is_after_gap: bool,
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
            // "RED ZONE: Call 911 if you have chest pain" is a warning, and more signs can follow.
            if rules::is_zone_with_sign(&whole.text)
                && let Some(urgency) = rules::urgent_heading(&whole.text)
            {
                draft.keep_unused_heading(&section);
                let topic = Topic::Items(Category::WarningSign(urgency));
                let guard_above = section.guard;
                section = start_section(topic, None);
                draft.add_block(block, &mut section);
                section = start_section(topic, Some(whole));
                section.guard = guard_above;
                section.has_items = true;
                section.has_own_sign = true;
                continue;
            }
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
            draft.keep_unused_heading(&section);
            // A one-line warning does not clearly end the list of stopped medicines above it.
            let is_in_doubt = section.has_own_sign && section.guard != Guard::None;
            section = start_section(Topic::Unknown, None);
            if is_in_doubt {
                section.guard = Guard::Forbids;
            }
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
    draft.doubt_medicines(lines);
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
        has_own_sign: false,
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

/// Whether a block starts with a medicine.
fn is_medicine_entry(block: &Block) -> bool {
    let first = rules::sentences(&block.text)
        .first()
        .map_or("", |(start, end)| &block.text[*start..*end]);
    rules::heading(&block.text).is_none()
        && (rules::names_one_medicine(first) || rules::category(first).is_some_and(is_medicine))
}

/// Whether a line about a zone, 911, or the emergency room has a list of signs below it.
fn starts_signs(block: &Block, next: &Block) -> bool {
    if rules::starts_with_zone(&block.text) {
        return rules::urgent_heading(&next.text).is_none();
    }
    // In a list, "Lips turn blue - call 911" is an entry with its own sign.
    if block.bulleted {
        return false;
    }
    if next.bulleted {
        return !rules::is_whole_warning(&block.text);
    }
    let is_sign = matches!(
        rules::category(&next.text),
        None | Some(Category::WarningSign(_))
    );
    is_sign && rules::heading(&next.text).is_none() && rules::introduces_list(&block.text)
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
    // "RED ZONE - call 911 or go to the nearest emergency room" always starts a new list.
    if let Some(urgency) = rules::urgent_heading(text)
        && next.is_some_and(|next| starts_signs(block, next))
    {
        return Some(start_section(
            Topic::Items(Category::WarningSign(urgency)),
            heading,
        ));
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

    // "Drive" below "Do not:" is an entry, even if the next entry is about pills.
    let is_forbidden_entry =
        is_care(current.topic) && current.guard != Guard::None && !rules::names_medicine_list(text);
    // So is "Pain that does not go away with medicine" in a list of warning signs.
    let is_sign = matches!(current.topic, Topic::Items(Category::WarningSign(_)))
        && rules::names_own_symptom(text);
    if next.is_some_and(is_medicine_entry)
        && !is_forbidden_entry
        && !is_sign
        && rules::could_be_about_medicines_below(text, block.bulleted)
    {
        // "HOLDING:" does not name medicines, but the list below it does.
        let is_about_medicines =
            rules::names_medicine_list(text) || rules::guard(text) != Guard::None;
        let topic = if is_about_medicines {
            Topic::Items(Category::UnclearMedication)
        } else {
            Topic::Unknown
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
    if section.has_own_sign && !rules::is_another_sign(&block.text, block.bulleted) {
        return true;
    }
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
    fn doubt_medicines(&mut self, lines: &[&str]) {
        let notes = self.notes(lines);
        for index in 0..self.items.len() {
            let item = &self.items[index];
            if item.category != Category::Medication {
                continue;
            }
            let (first, last) = self.sources[index];
            let before = self.segments[..first].last();
            let doubt_after = has_doubt_after(&notes[last + 1..]);
            // "Do not stop aspirin. Stopping it can cause a stroke." is about aspirin only.
            let is_about_another = |before: &Segment| {
                let item_before = index.checked_sub(1).map(|before| &self.items[before]);
                rules::names_one_medicine(&before.text)
                    || before.in_item
                        && item_before.is_some_and(|item| rules::names_one_medicine(&item.text))
            };
            let doubt_before = before.is_some_and(|before| {
                let is_doubtful = !before.is_clear_heading && rules::casts_doubt(&before.text);
                let is_unknown = !before.in_item && !rules::is_known_note(&before.text);
                is_unknown || is_doubtful && !is_about_another(before)
            });

            let category = match rules::guard(&item.text) {
                Guard::Stops => Category::StopMedication,
                Guard::Forbids => Category::UnclearMedication,
                Guard::None if doubt_before || doubt_after => Category::UnclearMedication,
                Guard::None => Category::Medication,
            };
            self.items[index].category = category;
        }
    }

    /// What `has_doubt_after` needs to know about each segment. Checking the words once per segment
    /// keeps a long document fast.
    fn notes(&self, lines: &[&str]) -> Vec<Note> {
        let mut notes = Vec::new();
        for (index, segment) in self.segments.iter().enumerate() {
            let above = index.checked_sub(1).map(|above| &self.segments[above]);
            let end_above = above.and_then(|above| above.lines.last()).copied();
            let start = segment.lines.first().copied();
            let is_same_line = end_above.is_some() && end_above == start;
            let is_after_gap = match (end_above, start) {
                (Some(end), Some(start)) if end < start => lines[end..start - 1]
                    .iter()
                    .any(|line| line.trim().is_empty()),
                _ => false,
            };
            // "Do not stop aspirin. Stopping it can cause a stroke."
            let is_reason =
                is_same_line && above.is_some_and(|above| rules::says_not_to_stop(&above.text));
            notes.push(Note {
                casts_doubt: !segment.is_clear_heading
                    && rules::casts_doubt(&segment.text)
                    && !rules::is_medicine_row(&segment.text),
                is_reason,
                // A line that only looks like a heading, such as "For Diabetes", is not one here.
                is_heading: segment.is_clear_heading && rules::heading(&segment.text).is_some(),
                names_strength: rules::names_strength(&segment.text),
                is_same_line,
                is_after_gap,
            });
        }
        notes
    }

    /// Lists everything that no item shows, and marks what could not be read.
    fn finish(self, lines: &[&str]) -> Checklist {
        let mut unsorted: Vec<Unsorted> = Vec::new();
        for segment in self.segments {
            if !segment.in_item && has_letter_or_digit(&segment.text) {
                unsorted.push(Unsorted {
                    text: segment.text,
                    lines: segment.lines,
                    heading: segment.heading,
                    fully_readable: true,
                });
            }
        }
        let mut found = Checklist {
            items: self.items,
            unsorted,
        };
        // The steps above can lose a word, so this compares the result with the raw lines. It adds
        // every line with a missing word, such as a page header. A line can then be shown twice.
        // If only the number at its start is missing, it adds the number.
        for (number, text) in source_check::missing_text(lines, &found) {
            let heading = heading_above(&found.items, &found.unsorted, number);
            found.unsorted.push(Unsorted {
                text: text.to_string(),
                lines: vec![number],
                heading,
                fully_readable: true,
            });
        }
        found.unsorted.sort_by_key(|entry| entry.lines[0]);

        let is_readable = |own: &[usize], heading: &Option<Heading>| {
            let heading_lines = heading.iter().flat_map(|heading| &heading.lines);
            !own.iter()
                .chain(heading_lines)
                .any(|number| lines[number - 1].contains(UNKNOWN_CHARACTER))
        };
        for item in &mut found.items {
            item.fully_readable = is_readable(&item.lines, &item.heading);
        }
        for entry in &mut found.unsorted {
            entry.fully_readable = is_readable(&entry.lines, &entry.heading);
        }
        found
    }
}

/// Whether the text after a medicine says to stop it. The text can name another medicine, as in
/// "STOP - replaced by insulin", and other lines can stand between, such as "For diabetes".
/// The search ends at the next medicine with a strength, at a heading, or at a blank line.
fn has_doubt_after(notes: &[Note]) -> bool {
    let mut is_on_own_line = true;
    let mut is_past_medicine = false;
    for (index, note) in notes.iter().enumerate() {
        is_on_own_line &= note.is_same_line;
        // The line of the next medicine can stop this one in its second sentence.
        if is_past_medicine && !note.is_same_line {
            return false;
        }
        // The first text after the medicine counts even below a blank line.
        if index > 0 && note.is_after_gap {
            return false;
        }
        if note.casts_doubt && (index == 0 || !note.is_reason) {
            return true;
        }
        if note.is_heading || note.names_strength && is_on_own_line {
            return false;
        }
        is_past_medicine |= note.names_strength;
    }
    false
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
        (Topic::Items(Medication | UnclearMedication), None)
            if sentence.split_whitespace().count() <= 3 =>
        {
            UnclearMedication
        }
        (Topic::Items(Medication | UnclearMedication), None)
            if !rules::names_one_medicine(sentence) =>
        {
            return None;
        }
        (Topic::Items(Appointment), None) => return None,
        (Topic::Items(category), None) => category,
    };
    if category != Medication {
        return Some(category);
    }
    let could_hide_a_word =
        sentence.contains(UNKNOWN_CHARACTER) && !rules::starts_with_instruction(sentence);
    // A heading in unknown words could say that these are old medicines.
    let has_no_proof = section.topic == Topic::Unknown && section.heading.is_some();
    Some(match section.guard {
        Guard::Stops => StopMedication,
        // "Take ibuprofen" under "Do not:".
        Guard::Forbids if section.topic == Topic::Items(Precaution) => Precaution,
        Guard::Forbids => UnclearMedication,
        Guard::None if could_hide_a_word || has_no_proof => UnclearMedication,
        Guard::None => Medication,
    })
}
