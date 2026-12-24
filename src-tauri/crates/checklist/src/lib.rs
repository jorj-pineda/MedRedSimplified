//! Finds follow-up checklist items in the lines of an English discharge document.
//!
//! The work has three steps. `blocks` joins lines that wrap. `rules` decides what a heading or
//! a sentence means from its words. This file combines the two and builds the items.
//!
//! Item text is always a copy of the source. When a rule is unsure, it shows the text in the most
//! cautious category that fits. An extra item costs the reader a moment, but a lost warning or a
//! lost "do not" can cause harm.
//!
//! Types that hold document text do not implement `Debug`, so that it cannot reach a log by accident.

mod blocks;
mod rules;

use blocks::{Block, Excerpt};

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
    /// A line break in a wrapped sentence becomes a space.
    pub text: String,
    /// Line numbers, counted from 1.
    pub lines: Vec<usize>,
    /// The heading that the item belongs to. Show it with the item, because a list under
    /// "Do not:" or "Call 911 if you have" makes no sense without it.
    pub heading: Option<Heading>,
    /// False if the item or its heading has a character that could not be read.
    pub fully_readable: bool,
}

#[derive(Clone)]
pub struct Heading {
    pub text: String,
    pub lines: Vec<usize>,
}

pub struct Checklist {
    pub items: Vec<Item>,
    /// Lines with an unreadable character that are in no item and no item's heading.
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
    /// Whether the first line under the heading has a bullet.
    bulleted: Option<bool>,
    has_items: bool,
}

/// Finds the items in the lines of one document, in reading order.
pub fn find(lines: &[&str]) -> Checklist {
    let mut items = Vec::new();
    let mut section = start_section(Topic::Unknown, None);

    for block in blocks::read(lines) {
        let whole = block.whole();
        if let Some(topic) = heading_topic(&block, section.topic) {
            keep_unused_heading(&section, &mut items);
            section = start_section(topic, Some(as_heading(&whole)));
            continue;
        }

        // A plain line after a list of bullets ends the list, unless it also names a symptom.
        let bulleted = *section.bulleted.get_or_insert(block.bulleted);
        let is_warning = matches!(section.topic, Topic::Items(Category::WarningSign(_)));
        if is_warning && bulleted && !block.bulleted && !rules::names_symptom(&whole.text) {
            section = start_section(Topic::Unknown, None);
        }

        // "Diet: low salt" and "Call 911 if: chest pain" have the heading and the text in one line.
        if let Some((prefix, topic)) = rules::inline_heading(&whole.text) {
            let mut inline = start_section(topic, None);
            add_items(&block, &mut inline, &mut items);
            if rules::inline_heading_continues(topic) {
                inline.heading = Some(as_heading(&block.excerpt(0, prefix.len())));
                section = inline;
            }
            continue;
        }
        add_items(&block, &mut section, &mut items);
    }
    keep_unused_heading(&section, &mut items);

    let unreadable_lines = (1..=lines.len())
        .filter(|number| lines[number - 1].contains(UNKNOWN_CHARACTER))
        .filter(|number| !items.iter().any(|item| shows_line(item, *number)))
        .collect();
    Checklist {
        items,
        unreadable_lines,
    }
}

fn start_section(topic: Topic, heading: Option<Heading>) -> Section {
    Section {
        topic,
        heading,
        bulleted: None,
        has_items: false,
    }
}

fn as_heading(excerpt: &Excerpt) -> Heading {
    Heading {
        text: excerpt.text.clone(),
        lines: excerpt.lines.clone(),
    }
}

fn shows_line(item: &Item, number: usize) -> bool {
    let heading = item.heading.as_ref();
    item.lines.contains(&number) || heading.is_some_and(|heading| heading.lines.contains(&number))
}

/// The topic of the text below this block, if the block is a heading.
fn heading_topic(block: &Block, current: Topic) -> Option<Topic> {
    if let Some(topic) = rules::heading(&block.text) {
        return Some(topic);
    }
    // Part of this heading could not be read, so it could say "STOP" or "911".
    if block.text.contains(UNKNOWN_CHARACTER) && rules::could_introduce_list(&block.text) {
        return Some(match current {
            Topic::Items(Category::WarningSign(_)) => {
                Topic::Items(Category::WarningSign(Urgency::NotStated))
            }
            Topic::Items(Category::Medication | Category::StopMedication) => {
                Topic::Items(Category::Precaution)
            }
            _ => Topic::Unknown,
        });
    }
    if block.bulleted || !rules::looks_like_heading(&block.text) {
        return None;
    }
    match current {
        // These lists hold short lines such as "CHEST PAIN" and "IBUPROFEN 200 MG:".
        // Ending the list too early would lose a warning or a "stop".
        Topic::Items(Category::WarningSign(_) | Category::StopMedication) => None,
        _ if rules::names_medicine(&block.text) => None,
        _ => Some(Topic::Unknown),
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
    if let Some(category) = rules::category(&heading.text) {
        items.push(Item {
            category,
            text: heading.text.clone(),
            lines: heading.lines.clone(),
            heading: None,
            fully_readable: !heading.text.contains(UNKNOWN_CHARACTER),
        });
    }
}

/// Adds the items of one block. A sentence that is not an instruction of its own, such as
/// "Phone: 555-0142", stays with the item before it.
fn add_items(block: &Block, section: &mut Section, items: &mut Vec<Item>) {
    let whole = block.whole();
    let is_detail = section.topic == Topic::Items(Category::Appointment)
        && section.has_items
        && rules::is_visit_detail(&whole.text);
    if is_detail && let Some(visit) = items.last_mut() {
        visit.text = format!("{} {}", visit.text, whole.text);
        visit.lines.extend(whole.lines);
        visit.fully_readable &= !whole.text.contains(UNKNOWN_CHARACTER);
        return;
    }

    // The category, start, and end of each item in the block.
    let mut found: Vec<(Category, usize, usize)> = Vec::new();
    for (start, end) in rules::sentences(&block.text) {
        let sentence = &block.text[start..end];
        let own = rules::category(sentence);
        if let Some((category, _, previous_end)) = found.last_mut()
            && *category == Category::WarningSign(Urgency::NotStated)
            && let Some(warning) = rules::bare_call(sentence)
        {
            // "Do not wait if you have chest pain. Call 911."
            *category = warning;
            *previous_end = end;
            continue;
        }
        if let Some((category, _, previous_end)) = found.last_mut()
            && (own.is_none() || rules::belongs_to_previous(*category, own, sentence))
        {
            *previous_end = end;
            continue;
        }
        if let Some(category) = category_in_section(sentence, own, section.topic) {
            found.push((category, start, end));
        }
    }

    for (category, start, end) in found {
        let excerpt = block.excerpt(start, end);
        let heading_text = section.heading.as_ref().map_or("", |h| h.text.as_str());
        let fully_readable =
            !excerpt.text.contains(UNKNOWN_CHARACTER) && !heading_text.contains(UNKNOWN_CHARACTER);
        section.has_items = true;
        items.push(Item {
            category,
            text: excerpt.text,
            lines: excerpt.lines,
            heading: section.heading.clone(),
            fully_readable,
        });
    }
}

/// Combines what a sentence says with the heading above it.
fn category_in_section(sentence: &str, own: Option<Category>, topic: Topic) -> Option<Category> {
    use Category::*;
    let section = match topic {
        Topic::Unknown => return own.map(|own| cautious_if_unreadable(sentence, own)),
        Topic::Background => return own.filter(|own| rules::is_clear_instruction(sentence, *own)),
        Topic::Items(section) => section,
    };
    let category = match (section, own) {
        (WarningSign(_), Some(WarningSign(urgency))) if urgency != Urgency::NotStated => {
            WarningSign(urgency)
        }
        (WarningSign(_), Some(own)) if rules::starts_with_instruction(sentence) => match own {
            WarningSign(_) => section,
            _ => own,
        },
        (WarningSign(_), _) => section,
        // Lists of stopped medicines often repeat the old instructions, such as "Take 1 tablet".
        (StopMedication, Some(Medication)) if !rules::is_new_medicine(sentence) => StopMedication,
        (Restriction, Some(Precaution)) => Restriction,
        (_, Some(own)) => own,
        (_, None) if rules::is_background(sentence) => return None,
        (_, None) => section,
    };
    Some(cautious_if_unreadable(sentence, category))
}

/// An unreadable character can hide "STOP" or "not", so the text must not become a medicine to
/// take unless it starts with a clear instruction.
fn cautious_if_unreadable(sentence: &str, category: Category) -> Category {
    let is_unclear =
        sentence.contains(UNKNOWN_CHARACTER) && !rules::starts_with_instruction(sentence);
    if category == Category::Medication && is_unclear {
        return Category::Precaution;
    }
    category
}
