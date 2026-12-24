//! Finds follow-up checklist items in the lines of an English discharge document.
//!
//! The work has three steps. `blocks` joins lines that wrap. `rules` decides what a heading or
//! a sentence means from its words. This file combines the two and builds the items.
//!
//! Item text is always a copy of the source. Two rules hold for every item, whatever the patterns say:
//! - Text with a "stop" or a "do not" about a medicine, or under such a heading, never becomes a
//!   medicine to take. See `never_less_cautious`.
//! - A warning sign is never less urgent than its heading or its own words.
//!
//! The rules miss some instructions, so an empty checklist does not mean that there is nothing to do.
//!
//! Types that hold document text do not implement `Debug`, so that it cannot reach a log by accident.

mod blocks;
mod rules;

use blocks::{Block, Excerpt};
use rules::{Guard, Style};

/// Stands in for a character that could not be read. The `extraction` crate uses the same mark.
const UNKNOWN_CHARACTER: char = '\u{FFFD}';

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Category {
    /// A medicine to take, or a change in how to take it.
    Medication,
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
    /// Lines with an unreadable word that no item and no item's heading shows.
    /// They could hide an instruction, so the app must point them out.
    pub unreadable_lines: Vec<usize>,
}

/// What the text under a heading is about.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Topic {
    Unknown,
    /// Text about the stay or the patient, such as "Reason for your stay" and lab results.
    Background,
    /// Every line is an item of this category, unless its own words say otherwise.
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

/// Finds the items in the lines of one document, in reading order.
pub fn find(lines: &[&str]) -> Checklist {
    let mut items = Vec::new();
    let mut section = start_section(Topic::Unknown, None);

    for block in blocks::read(lines) {
        let whole = block.whole();
        if let Some(next) = section_below(&block, &section) {
            keep_unused_heading(&section, &mut items);
            section = next;
            continue;
        }

        // "Diet: low salt" and "Call 911 if: chest pain" have the heading and the text in one line.
        if let Some((prefix, topic)) = rules::inline_heading(&whole.text) {
            keep_unused_heading(&section, &mut items);
            let heading = as_heading(&block.excerpt(0, prefix.len()));
            section = start_section(topic, Some(heading));
            // The first item has the heading in its own text.
            let heading = section.heading.take();
            add_items(&block, &mut section, &mut items);
            section.heading = heading;
            if !rules::inline_heading_continues(topic) {
                section = start_section(Topic::Unknown, None);
            }
            continue;
        }

        if ends_section(&block, &section) {
            section = start_section(Topic::Unknown, None);
        }
        let style = rules::style(&block.text);
        section.first_line.get_or_insert((block.bulleted, style));
        add_items(&block, &mut section, &mut items);
    }
    keep_unused_heading(&section, &mut items);

    for item in &mut items {
        let heading_lines = item.heading.iter().flat_map(|heading| &heading.lines);
        item.fully_readable = !item
            .lines
            .iter()
            .chain(heading_lines)
            .any(|number| lines[number - 1].contains(UNKNOWN_CHARACTER));
    }
    let unreadable_lines = (1..=lines.len())
        .filter(|number| !shows_unreadable_words(&items, *number, lines[number - 1]))
        .collect();
    Checklist {
        items,
        unreadable_lines,
    }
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

fn as_heading(excerpt: &Excerpt) -> Heading {
    Heading {
        text: excerpt.text.clone(),
        lines: excerpt.lines.clone(),
    }
}

/// Whether every unreadable word of a line is in an item or a heading that the reader sees.
fn shows_unreadable_words(items: &[Item], number: usize, line: &str) -> bool {
    line.split_whitespace()
        .filter(|word| word.contains(UNKNOWN_CHARACTER))
        .all(|word| {
            items.iter().any(|item| {
                let in_heading = item.heading.as_ref().is_some_and(|heading| {
                    heading.lines.contains(&number) && heading.text.contains(word)
                });
                in_heading || item.lines.contains(&number) && item.text.contains(word)
            })
        })
}

/// The section that starts below this block, if the block is a heading.
fn section_below(block: &Block, current: &Section) -> Option<Section> {
    let text = &block.text;
    let heading = Some(as_heading(&block.whole()));
    if let Some(topic) = rules::heading(text) {
        return Some(start_section(topic, heading));
    }
    // Part of this heading could not be read, so it could say "STOP" or "911".
    if text.contains(UNKNOWN_CHARACTER) && rules::could_introduce_list(text) {
        let is_warning = matches!(current.topic, Topic::Items(Category::WarningSign(_)));
        let topic = if is_warning || rules::could_introduce_signs(text) {
            Topic::Items(Category::WarningSign(Urgency::NotStated))
        } else {
            Topic::Items(Category::Precaution)
        };
        let mut section = start_section(topic, heading);
        section.guard = Guard::Forbids;
        return Some(section);
    }
    let is_visit_list = current.topic == Topic::Items(Category::Appointment);
    // "Example Heart Clinic" is a visit.
    let is_clinic = is_visit_list && rules::style(text) == Style::TitleCase && !text.ends_with(':');
    let list_style = current.first_line.map(|(_, style)| style);
    if block.bulleted || is_clinic || !rules::looks_like_heading(text, list_style) {
        return None;
    }
    let mut section = start_section(Topic::Unknown, heading);
    // This could also be an entry of the list, such as a brand name. The next medicine could
    // still be one to stop, so it must not become one to take.
    if current.guard != Guard::None && !text.ends_with(':') {
        section.guard = Guard::Forbids;
    }
    Some(section)
}

/// Whether a line without a heading of its own no longer belongs to the list above it.
fn ends_section(block: &Block, section: &Section) -> bool {
    match section.topic {
        Topic::Items(Category::WarningSign(_)) => {
            let was_bulleted = section.first_line.is_some_and(|(bulleted, _)| bulleted);
            let leaves_bullets =
                was_bulleted && !block.bulleted && !rules::names_symptom(&block.text);
            leaves_bullets || rules::ends_warning_list(&block.text, block.bulleted)
        }
        Topic::Items(Category::StopMedication) => rules::is_new_medicine(&block.text),
        _ => false,
    }
}

/// A line such as "CALL 911 FOR CHEST PAIN" can look like a heading but have nothing below it.
fn keep_unused_heading(section: &Section, items: &mut Vec<Item>) {
    let Some(heading) = &section.heading else {
        return;
    };
    // "When to get help" alone does not say anything that the reader can act on.
    if section.has_items || section.topic == Topic::Items(Category::WarningSign(Urgency::NotStated))
    {
        return;
    }
    if turn_last_medicine(heading.clone(), items) {
        return;
    }
    if let Some(category) = rules::category(&heading.text) {
        items.push(new_item(category, heading.clone(), None));
    }
}

/// What a medicine becomes when the text after it says "stop" or "do not take" without a name.
fn turned_category(text: &str) -> Option<Category> {
    match rules::turns_previous_medicine(text) {
        Guard::Stops => Some(Category::StopMedication),
        Guard::Forbids => Some(Category::Precaution),
        Guard::None => None,
    }
}

/// Adds "HOLD until Friday" to the medicine on the line above it.
fn turn_last_medicine(source: Heading, items: &mut [Item]) -> bool {
    let (Some(category), Some(item)) = (turned_category(&source.text), items.last_mut()) else {
        return false;
    };
    if item.category != Category::Medication {
        return false;
    }
    item.category = category;
    item.text = format!("{} {}", item.text, source.text);
    item.lines.extend(source.lines);
    true
}

/// `find` sets `fully_readable` for all items at the end.
fn new_item(category: Category, source: Heading, heading: Option<Heading>) -> Item {
    Item {
        category,
        text: source.text,
        lines: source.lines,
        heading,
        fully_readable: true,
    }
}

/// Adds the items of one block. A sentence that is not an instruction of its own stays with the
/// item before it.
fn add_items(block: &Block, section: &mut Section, items: &mut Vec<Item>) {
    // The category, start, and end of each item in the block.
    let mut found: Vec<(Category, usize, usize)> = Vec::new();
    // Where a sentence without a category names a symptom, as in "Chest pain. Call 911."
    let mut symptom_start = None;

    for (start, end) in rules::sentences(&block.text) {
        let sentence = &block.text[start..end];
        let own = rules::category(sentence);

        if found.is_empty()
            && section.has_items
            && section.topic == Topic::Items(Category::Appointment)
            && matches!(own, None | Some(Category::Appointment))
            && rules::is_visit_detail(sentence)
            && let Some(visit) = items.last_mut()
        {
            // "Phone: 555-0142" on the line below a visit.
            let detail = block.excerpt(start, end);
            visit.text = format!("{} {}", visit.text, detail.text);
            visit.lines.extend(detail.lines);
            continue;
        }

        if let Some(urgency) = rules::bare_call(sentence) {
            if let Some((Category::WarningSign(earlier), _, previous_end)) = found.last_mut() {
                *earlier = rules::more_urgent(*earlier, urgency);
                *previous_end = end;
                continue;
            }
            if let Some(symptom) = symptom_start {
                found.push((Category::WarningSign(urgency), symptom, end));
                continue;
            }
        }

        let turned = turned_category(sentence);
        if found.is_empty()
            && section.has_items
            && turn_last_medicine(as_heading(&block.excerpt(start, end)), items)
        {
            continue;
        }
        if let Some((category, _, previous_end)) = found.last_mut()
            && (own.is_none()
                || *category == Category::Medication && turned.is_some()
                || rules::belongs_to_previous(*category, own, sentence))
        {
            // "Warfarin 5 mg daily. This was stopped."
            if *category == Category::Medication {
                *category = turned.unwrap_or(*category);
            }
            *previous_end = end;
            continue;
        }
        match category_in_section(sentence, own, section) {
            Some(category) => found.push((category, start, end)),
            None if rules::names_symptom(sentence) => symptom_start = Some(start),
            None => symptom_start = None,
        }
    }

    for (category, start, end) in found {
        section.has_items = true;
        let source = as_heading(&block.excerpt(start, end));
        items.push(new_item(category, source, section.heading.clone()));
    }
}

/// Combines what a sentence says with the heading above it.
fn category_in_section(
    sentence: &str,
    own: Option<Category>,
    section: &Section,
) -> Option<Category> {
    use Category::*;
    let category = match (section.topic, own) {
        (Topic::Unknown, own) => own?,
        (Topic::Background, own) => {
            own.filter(|own| rules::is_clear_instruction(sentence, *own))?
        }
        // An item is never less urgent than its heading.
        (Topic::Items(WarningSign(urgency)), Some(WarningSign(own))) => {
            WarningSign(rules::more_urgent(urgency, own))
        }
        (Topic::Items(WarningSign(urgency)), _) => WarningSign(urgency),
        // Lists of stopped medicines often repeat the old instructions, such as "Take 1 tablet".
        (Topic::Items(StopMedication), Some(Medication)) => StopMedication,
        (Topic::Items(Restriction), Some(Precaution)) => Restriction,
        (Topic::Items(_), Some(own)) => own,
        (Topic::Items(_), None) if rules::is_background(sentence) => return None,
        (Topic::Items(Medication), None) if rules::is_visit_detail(sentence) => return None,
        (Topic::Items(category), None) => category,
    };
    Some(never_less_cautious(sentence, category, section.guard))
}

/// The last step for every item. A medicine is one to take only if nothing in its sentence or its
/// heading turns that around, and if no unreadable character could hide such a word.
fn never_less_cautious(sentence: &str, category: Category, heading: Guard) -> Category {
    if category != Category::Medication {
        return category;
    }
    let could_hide_a_word =
        sentence.contains(UNKNOWN_CHARACTER) && !rules::starts_with_instruction(sentence);
    match (rules::guard(sentence), heading) {
        (Guard::Stops, _) | (_, Guard::Stops) => Category::StopMedication,
        (Guard::None, Guard::None) if !could_hide_a_word => Category::Medication,
        _ => Category::Precaution,
    }
}
