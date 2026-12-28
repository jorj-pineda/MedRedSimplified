//! Finds phrases that tell the reader to get help, such as "Call 911 right away".
//!
//! "Llame al 911" beside "Do not call 911" would be dangerous, and no list of negations is complete.
//! So a phrase only counts at the start of a sentence. "If you faint, call 911" stays without
//! Spanish, because "If you faint, have someone stay with you, call 911" looks the same to the app.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::{Cell, Explanation, FoundValue, TextLine, ValueKind, overlap};
use crate::glossary::{CONDITIONS, CONTACTS, HOW_SOON, INSTRUCTIONS, Instruction, WHEN_TO};
use crate::is_unsafe_character;
use crate::patterns::{Pattern, either, pattern};

fn contacts() -> String {
    format!("(?:{})", either(CONTACTS.iter().map(|contact| contact.0)))
}

fn with_contacts(instruction: &Instruction) -> String {
    instruction
        .pattern
        .replace("WHO", &format!("(?P<who>{})", contacts()))
}

static EACH: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let whole = |entry| pattern(&format!("^{}$", with_contacts(entry)));
    INSTRUCTIONS.iter().map(whole).collect()
});

static PHRASE: Pattern = LazyLock::new(|| {
    let phrases: Vec<_> = INSTRUCTIONS
        .iter()
        .map(|entry| entry.pattern.replace("WHO", &contacts()))
        .collect();
    let phrases = either(phrases.iter().map(String::as_str));
    let soon = either(HOW_SOON.iter().map(|soon| soon.0));
    pattern(&format!(
        r"\b(?P<lead>(?:please|you should|you must|you need to|then|always|when to|when should (?:i|you)) )?(?P<phrase>{phrases})(?: (?P<soon>{soon}))?\b"
    ))
});

/// A check box is not here, because an instruction beside an empty one may not be for this reader.
static ITEM_MARK: Pattern = LazyLock::new(|| pattern(r"^(?:[•*>–—-]|\d{1,2}[.)])(?: |$)"));
static BOX: Pattern = LazyLock::new(|| pattern(&format!("^{BOX_MARK}")));
static ONLY_BOX: Pattern = LazyLock::new(|| pattern(&format!("^(?:{BOX_MARK} ?)+$")));
/// The same marks as in `src/views/PageView.tsx`.
const BOX_MARK: &str = r"(?:[☐☑☒○◉□■✓✔❏❑▢⬜✅✗✘❌❐❒◯◻◼◽◾⬛☓✕✖⊠⊡\x{E000}-\x{F8FF}]|\[\s*x?\s*\]|\(\s*x?\s*\)|_+\s*x?\s*_+)";

/// Words that can follow a whole phrase. After others, such as "nurse" in "call the clinic nurse",
/// the phrase means something else.
static GOES_ON: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:if|only if|when|unless|for|or|and|at|to|with|about|before|after|until|on|in|by|within|as|so|because|even|the|any|right|first|that|what|how|which|whether|who|where|[-–—(]|\d)(?:\W|\d|$)",
    )
});
/// "Ask for" and "ask to" need another verb in Spanish.
static ASKS_FOR: Pattern = LazyLock::new(|| pattern(r"^(?:for|to)\b"));

/// The end of a line that goes on, whatever letter the next line starts with.
static OPEN_END: Pattern = LazyLock::new(|| {
    pattern(
        r"(?:,|\b(?:or|and|nor|not|cannot|never|to|should|must|can|may|will|the|a|your|someone)|n['’]t)$",
    )
});

/// A line above a list that can change who the items are for, or when, or turn them around, such as
/// "Do not:", "If you feel well, there is no need to:", and "Your caregiver should:".
static CHANGES_ITEMS: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:if|when (?:you|your|the|it|a|an|any|this|he|she))\b|\b(?:not?|never|avoid|stop|cannot|without|unless|instead|should|must|will|can|may|someone|caregiver|family)\b|n['’]ts?\b",
    )
});
static NOT: Pattern = LazyLock::new(|| pattern(r"\b(?:not?|never|avoid|cannot)\b|n['’]ts?\b"));
/// "Do not" and "Things you should not do", without a colon. "Do not drive" is a whole instruction.
static FORBIDDING_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:.*\b(?:not|never|avoid)|.*\b(?:do|should|must|can)n['’]ts?|(?:what|when|things|activities)\b.*(?:\b(?:not|avoid)\b|n['’]t\b)[^.]*)$",
    )
});
/// "Call 911 if you have:" and "Call 911 If"
static OPENS_LIST: Pattern = LazyLock::new(|| pattern(r"(?::|\b(?:if|when))$"));
static POINTS_BELOW: Pattern = LazyLock::new(|| pattern(r"\b(?:following|these|below)\b"));

/// The last phrase before this one in the same cell.
#[derive(Clone, Copy)]
struct Last {
    end: usize,
    is_heading: bool,
}

/// Adds the phrases to the values. A phrase takes the place of the values in it, such as "911".
pub fn add_instructions(cells: &mut [Cell], lines: &[TextLine]) {
    let in_changed_list = in_changed_list(cells);
    for index in 0..cells.len() {
        // Braces would look like placeholders. See `find_values`.
        let source = &lines[cells[index].line].text;
        if in_changed_list[index]
            || is_beside_box(cells, index)
            || source.contains(is_unsafe_character)
            || source.contains(['{', '}'])
        {
            continue;
        }
        let mut end = 0;
        let mut last = None;
        let mut found: Vec<FoundValue> = Vec::new();
        while let Some(phrase) = PHRASE.captures_at(cells[index].text, end) {
            end = phrase.get_match().end();
            if let Some((value, is_heading)) = instruction(cells, index, &phrase, last) {
                last = Some(Last { end, is_heading });
                found.push(value);
            }
        }
        let values = &mut cells[index].values;
        for value in found {
            let is_part = |other: &FoundValue| {
                value.range.start <= other.range.start
                    && other.range.end <= value.range.end
                    && other.explanation != Explanation::Unclear
            };
            let mut touching = values.iter().filter(|v| overlap(&v.range, &value.range));
            if touching.all(is_part) {
                values.retain(|other| !overlap(&other.range, &value.range));
                values.push(value);
            }
        }
        values.sort_by_key(|value| value.range.start);
    }
}

/// The value, and whether it is a heading such as "When to call 911".
fn instruction(
    cells: &[Cell],
    index: usize,
    found: &Captures,
    last: Option<Last>,
) -> Option<(FoundValue, bool)> {
    let cell = &cells[index];
    let place = found.get_match().range();
    let before = cell.text[..place.start].trim_end();
    let is_start = before.is_empty() || ITEM_MARK.replace(before, "").is_empty();
    // "Go to the emergency room or call 911"
    let joined = last.filter(|last| {
        let between = cell.text[last.end..place.start].trim_matches([' ', ',']);
        ["", "or", "and"].contains(&between.to_lowercase().as_str())
    });
    if joined.is_none() {
        let is_capital = cell.text[place.start..].starts_with(char::is_uppercase);
        let is_sentence = is_start || before.ends_with(['.', '!', '?']);
        if !is_capital || !is_sentence || is_start && is_after_open_end(cells, index) {
            return None;
        }
    }

    let has_lead = found
        .name("lead")
        .is_some_and(|lead| lead.as_str().to_lowercase().starts_with("when "));
    // "When to call your doctor or go to the emergency room"
    let is_heading = has_lead || joined.is_some_and(|last| last.is_heading);
    let rest = &cell.text[place.end..];
    // "When should I call 911?"
    let rest = if is_heading {
        rest.trim_end_matches('?')
    } else {
        rest
    };
    let phrase = &found["phrase"];
    let below = goes_on_below(cells, index);
    let next = if rest.is_empty() {
        below.unwrap_or_default()
    } else {
        rest
    };
    if phrase.to_lowercase().starts_with("ask ") && ASKS_FOR.is_match(next.trim_start()) {
        return None;
    }
    let after = after(rest, below, is_heading)?;

    let number = EACH.iter().position(|each| each.is_match(phrase))?;
    let entry = &INSTRUCTIONS[number];
    let mut spanish = if is_heading {
        format!("{WHEN_TO} {}", entry.spanish_when_to)
    } else {
        entry.spanish.to_string()
    };
    if let Some(who) = EACH[number].captures(phrase)?.name("who") {
        spanish = spanish
            .replace("WHO", spanish_for(CONTACTS, who.as_str())?)
            .replace(" a el ", " al ");
    }
    if let Some(soon) = found.name("soon") {
        spanish = format!("{spanish} {}", spanish_for(HOW_SOON, soon.as_str())?);
    }
    // "Chest pain" can be in the column before "Call 911".
    let dots = if cell.start > 0 && is_start {
        "… "
    } else {
        ""
    };
    let value = FoundValue {
        range: found.name("phrase")?.start()..place.end,
        kind: ValueKind::Instruction,
        explanation: Explanation::Known {
            english: String::new(),
            spanish: format!("{dots}{spanish}{after}"),
        },
        is_limit: false,
    };
    Some((value, is_heading))
}

/// An empty box can mean that an instruction is not for this reader. The box can be in another column,
/// or on a line of its own.
fn is_beside_box(cells: &[Cell], index: usize) -> bool {
    let line = cells[index].line;
    let near = |cells: &mut dyn Iterator<Item = &Cell>| {
        cells
            .take_while(|cell| cell.line.abs_diff(line) <= 1)
            .any(|cell| {
                ONLY_BOX.is_match(cell.text) || cell.line == line && BOX.is_match(cell.text)
            })
    };
    near(&mut cells[..index].iter().rev()) || near(&mut cells[index..].iter())
}

/// "DO NOT GO TO THE EMERGENCY ROOM OR" above "CALL 911".
fn is_after_open_end(cells: &[Cell], index: usize) -> bool {
    let line = cells[index].line;
    let above = cells[..index]
        .iter()
        .rev()
        .skip_while(|cell| cell.line == line);
    let mut above = above.take_while(|cell| cell.line + 1 == line);
    above.any(|cell| OPEN_END.is_match(cell.text))
}

fn spanish_for(entries: &[(&'static str, &'static str)], text: &str) -> Option<&'static str> {
    let is_match = |entry: &&(&str, &str)| pattern(&format!("^(?:{})$", entry.0)).is_match(text);
    entries.iter().find(is_match).map(|entry| entry.1)
}

/// What to add for the text after a phrase. Returns nothing if the phrase has no clear end.
fn after(rest: &str, below: Option<&str>, is_heading: bool) -> Option<String> {
    if rest.is_empty() {
        return match below {
            // "If you have a fever, call us" can be a sentence of its own.
            Some(next) if !is_lower(next) && next.contains(',') => Some("…".to_string()),
            Some(next) => after_word(next),
            // The rest can also be in a list or in another column.
            None => Some(if is_heading { "" } else { "…" }.to_string()),
        };
    }
    if rest.starts_with(['.', '!', ')']) {
        return Some(String::new());
    }
    if rest.starts_with([',', ':', ';']) {
        return Some("…".to_string());
    }
    after_word(rest.strip_prefix(' ')?)
}

fn after_word(next: &str) -> Option<String> {
    if !GOES_ON.is_match(next) || next.ends_with('?') {
        return None;
    }
    let condition = condition(next);
    Some(condition.map_or("…".to_string(), |spanish| format!(" {spanish}…")))
}

/// The Spanish for the "if" or "unless" at the start of a text.
fn condition(text: &str) -> Option<&'static str> {
    static EACH: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        let words = CONDITIONS.iter();
        words
            .map(|word| pattern(&format!(r"^{}\b", word.0)))
            .collect()
    });
    let number = EACH.iter().position(|word| word.is_match(text))?;
    Some(CONDITIONS[number].1)
}

fn is_lower(text: &str) -> bool {
    text.starts_with(char::is_lowercase)
}

/// The next line, if the sentence can go on there. "If" can have a capital letter, as in "Call 911"
/// above "If you have any of the following:".
fn goes_on_below<'a>(cells: &[Cell<'a>], index: usize) -> Option<&'a str> {
    let line = cells[index].line;
    let in_line = |number: usize| {
        let near = cells.iter().skip(index.saturating_sub(1)).take(4);
        near.filter(|cell| cell.line == number).count()
    };
    let next = cells.get(index + 1)?;
    // With columns, the next line can belong to another one.
    if in_line(line) > 1 || in_line(next.line) > 1 {
        return None;
    }
    let goes_on = is_lower(next.text) || condition(next.text).is_some();
    goes_on.then_some(next.text)
}

/// How many lines above can hold the start of a heading.
const MOST_LINES_ABOVE: usize = 4;

/// The text of a cell together with the lines above it that it goes on from.
fn with_lines_above(cells: &[Cell], index: usize) -> String {
    let mut text = cells[index].text.to_string();
    let mut first = index;
    while first > 0 && is_lower(cells[first].text) && index - first < MOST_LINES_ABOVE {
        first -= 1;
        text = format!("{} {text}", cells[first].text);
    }
    text
}

/// Whether each cell is in a list below a line such as "Do not:". The list can have items without a
/// mark, so only the next line that opens a list ends it.
fn in_changed_list(cells: &[Cell]) -> Vec<bool> {
    let mut results = Vec::new();
    let mut is_changed = false;
    for (index, cell) in cells.iter().enumerate() {
        let whole = with_lines_above(cells, index);
        let is_item = ITEM_MARK.is_match(&whole) || BOX.is_match(&whole);
        let heading = ITEM_MARK.replace(&whole, "");
        // "Call 911 if you cannot breathe:" is an instruction itself.
        let is_phrase = PHRASE
            .find(&heading)
            .is_some_and(|phrase| phrase.start() == 0);
        let has_item_below = cells[index + 1..]
            .iter()
            .find(|next| next.line != cell.line)
            .is_some_and(|next| ITEM_MARK.is_match(next.text));
        // "Do not do the following" above an item
        let forbids_items = !is_item
            && !is_phrase
            && has_item_below
            && NOT.is_match(&heading)
            && (!cell.text.ends_with('.') || POINTS_BELOW.is_match(&heading));
        if is_item && is_changed {
            // "Call 911 for:" can be an item below "Do not:".
        } else if FORBIDDING_HEADING.is_match(&heading) || forbids_items {
            is_changed = true;
        } else if OPENS_LIST.is_match(&heading)
            && (heading.ends_with(':')
                || goes_on_below(cells, index).is_none_or(|next| !is_lower(next)))
        {
            is_changed = !is_phrase
                && (CHANGES_ITEMS.is_match(&heading)
                    || OPEN_END.is_match(heading.trim_end_matches(':')));
        }
        results.push(is_changed);
    }
    results
}
