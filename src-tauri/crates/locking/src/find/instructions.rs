//! Finds phrases that tell the reader to get help, such as "Call 911 right away".
//!
//! "Llame al 911" beside "Do not call 911" would be dangerous. So a phrase only counts when the text
//! before it shows that it is an instruction. In all other cases it stays without Spanish.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::{Cell, Explanation, FoundValue, TextLine, ValueKind, overlap};
use crate::glossary::{
    CONDITIONS, CONTACTS, HOW_SOON, IN_THAT_CASE, INSTRUCTIONS, Instruction, WHEN_TO,
};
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

/// What can come before the first word of an item. A check box is not here, because an instruction
/// beside an empty one may not be for this reader.
static ITEM_MARK: Pattern = LazyLock::new(|| pattern(r"^(?:[•*>–—-]|\d{1,2}[.)])$"));
static ITEM: Pattern = LazyLock::new(|| pattern(r"^(?:[•*>–—-]|\d{1,2}[.)]) "));

/// Words that can follow a whole phrase. After others, such as "nurse" in "call the clinic nurse",
/// the phrase means something else.
static GOES_ON: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:if|only if|when|unless|for|or|and|at|to|with|about|before|after|until|on|in|by|within|as|so|because|even|the|any|right|first|that|what|how|which|whether|who|where|[-–—(]|\d)(?:\W|\d|$)",
    )
});

static NEGATION: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:not?|never|none|nor|neither|cannot|without|unless|avoid|instead|rather|stop|until|before)\b|n['’]t\b",
    )
});
/// A negation that is an instruction of its own, as in "If you feel well, do not call 911".
static FORBIDS: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:and|or|then|please) )*(?:do not|don['’]t|never|avoid|stop|no|not)\b|\byou (?:do not|don['’]t) (?:need|have) to\b|\b(?:should|must|may|need)(?: not|n['’]t)\b",
    )
});
/// Negations in a condition that cannot be an instruction, such as "if you do not feel better".
static NOT_WELL: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:you (?:do not|don['’]t|are not|aren['’]t)|(?:does|is|are) not|(?:does|is|are)n['’]t|ha(?:ve|s) (?:no|not)|cannot|can['’]t)\b",
    )
});
static CANNOT: Pattern = LazyLock::new(|| pattern(r"\b(?:cannot|can['’]t)\b"));
/// After the condition, someone can act who is not the reader, as in "your wife should drive".
static SOMEONE_ELSE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:should|must|will|told|asked|(?:your|the|a) (?:wife|husband|partner|spouse|son|daughter|child|mother|father|parent|family|friend|caregiver|nurse|doctor))\b",
    )
});
/// "For one day, your wife should watch you" is about someone else.
static MODAL: Pattern =
    LazyLock::new(|| pattern(r"\b(?:should|must|will|can|may|needs?|has|have)\b"));
/// The start of an instruction to the reader.
static ACTION: Pattern = LazyLock::new(|| {
    pattern(r"^(?:stop|take|use|sit|lie|stay|press|apply|remove|give|keep|put|hold|check)\b")
});
/// The end of a line that goes on, whatever letter the next line starts with.
static OPEN_END: Pattern = LazyLock::new(|| {
    pattern(
        r"(?:,|\b(?:or|and|nor|not|cannot|never|to|should|must|can|may|will|the|a|your)|n['’]t)$",
    )
});
static STARTS_WITH_LIMIT: Pattern = LazyLock::new(|| pattern(r"^(?:only if|unless)\b"));
static ASKS_FOR: Pattern = LazyLock::new(|| pattern(&format!(r"^ask {} (?:for|to)\b", contacts())));
static NOT: Pattern = LazyLock::new(|| pattern(r"\b(?:not?|never|avoid|cannot)\b|n['’]t\b"));
/// "Do not" and "Things you should not do", without a colon. "Do not drive" is a whole instruction.
static FORBIDDING_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:.*\b(?:not|never|avoid)|.*\b(?:do|should|must|can)n['’]ts?|(?:what|when|things|activities)\b.*(?:\b(?:not|avoid)\b|n['’]t\b)[^.]*)$",
    )
});
/// "Call 911 if you have:" and "Call 911 If"
static OPENS_LIST: Pattern = LazyLock::new(|| pattern(r"(?::|\b(?:if|for|when))$"));
static POINTS_BELOW: Pattern = LazyLock::new(|| pattern(r"\b(?:following|these|below)\b"));
static BOX: Pattern = LazyLock::new(|| pattern(r"^(?:\[ ?x?\s*\]|[☐☑☒□■❏❑])"));
static CONDITION: Pattern =
    LazyLock::new(|| pattern(r"^(?:if|whenever|when (?:you|your|the|it|a|an|any|this|he|she))\b"));

/// What the text before a phrase says about it.
#[derive(Clone, Copy, PartialEq)]
enum Before {
    Nothing,
    /// "If you have chest pain, call 911."
    Condition,
    /// "Chest pain - call 911"
    Other,
}

/// The list that a line is in.
#[derive(Clone, Copy, PartialEq)]
enum List {
    Other,
    /// Below "Do not:". It can have items without a mark, so only the next line with a colon ends it.
    Forbidden,
    /// Below "If you have a fever:".
    Condition,
}

/// Adds the phrases to the values. A phrase takes the place of the values in it, such as "911".
pub fn add_instructions(cells: &mut [Cell], lines: &[TextLine]) {
    let lists = lists(cells);
    for index in 0..cells.len() {
        // Braces would look like placeholders. See `find_values`.
        let source = &lines[cells[index].line].text;
        if source.contains(is_unsafe_character) || source.contains(['{', '}']) {
            continue;
        }
        let mut end = 0;
        let mut last = None;
        let mut refused = None;
        let mut found: Vec<FoundValue> = Vec::new();
        while let Some(phrase) = PHRASE.captures_at(cells[index].text, end) {
            end = phrase.get_match().end();
            // "Go to the emergency room or call 911"
            // "There is no need to go to the emergency room, call 911, or"
            let is_same_sentence = |refused: usize| {
                !cells[index].text[refused..phrase.get_match().start()].contains(['.', '!', '?'])
            };
            if refused.is_some_and(is_same_sentence) {
                continue;
            }
            refused = Some(end);
            if let Some((value, is_heading)) =
                instruction(cells, index, &phrase, lists[index], last)
            {
                refused = None;
                last = Some(Last {
                    end: value.range.end,
                    is_heading,
                });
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

/// The last phrase before this one in the same cell.
#[derive(Clone, Copy)]
struct Last {
    end: usize,
    is_heading: bool,
}

fn instruction(
    cells: &[Cell],
    index: usize,
    found: &Captures,
    list: List,
    last_phrase: Option<Last>,
) -> Option<(FoundValue, bool)> {
    let cell = &cells[index];
    let place = found.get_match().range();
    let above = text_above(cells, index)?;
    let own = &cell.text[..place.start];
    let is_joined = last_phrase.is_some_and(|last| {
        let between = cell.text[last.end..place.start].trim_matches([' ', ',']);
        ["", "or", "and"].contains(&between.to_lowercase().as_str())
    });
    let has_lead = found
        .name("lead")
        .is_some_and(|lead| lead.as_str().to_lowercase().starts_with("when "));
    // "When to call your doctor or go to the emergency room"
    let is_heading = has_lead || is_joined && last_phrase.is_some_and(|last| last.is_heading);
    let is_capital = cell.text[place.start..].starts_with(char::is_uppercase);
    let before = if is_joined {
        Before::Nothing
    } else {
        before(
            format!("{above}{own}").trim_end(),
            is_capital,
            last_phrase.is_some(),
        )?
    };
    // A phrase before this one that has no Spanish, also when it goes on over two lines.
    let all_before = format!("{above}{own}");
    let is_refused = last_phrase.is_none() && PHRASE.is_match(last_sentence(&all_before));
    if is_refused || last_sentence(own) == own && is_after_open_end(cells, index) {
        return None;
    }
    if list == List::Forbidden || has_lead && before != Before::Nothing {
        return None;
    }
    let rest = &cell.text[place.end..];
    // "When should I call 911?"
    let rest = if is_heading {
        rest.trim_end_matches('?')
    } else {
        rest
    };
    let after = after(cells, index, rest)?;

    let phrase = &found["phrase"];
    // "Ask for" and "ask to" need another verb in Spanish.
    if ASKS_FOR.is_match(&cell.text[found.name("phrase")?.start()..]) {
        return None;
    }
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
    let is_item = ITEM.is_match(cell.text);
    let is_in_other_column = cell.start > 0;
    let start = match before {
        Before::Condition => format!("{IN_THAT_CASE} "),
        Before::Nothing if is_item && list == List::Condition => format!("{IN_THAT_CASE} "),
        Before::Other => "… ".to_string(),
        Before::Nothing if is_in_other_column && !is_joined => "… ".to_string(),
        Before::Nothing => String::new(),
    };
    let value = FoundValue {
        range: found.name("phrase")?.start()..place.end,
        kind: ValueKind::Instruction,
        explanation: Explanation::Known {
            english: String::new(),
            spanish: format!("{start}{spanish}{after}"),
        },
        is_limit: false,
    };
    Some((value, is_heading))
}

/// "DO NOT GO TO THE EMERGENCY ROOM OR" above "CALL 911". A line that starts with a small letter is
/// read together with the line above it instead.
fn is_after_open_end(cells: &[Cell], index: usize) -> bool {
    let line = cells[index].line;
    let above = cells[..index]
        .iter()
        .rev()
        .skip_while(|cell| cell.line == line);
    let mut above = above.take_while(|cell| cell.line + 1 == line);
    !is_lower(cells[index].text) && above.any(|cell| OPEN_END.is_match(cell.text))
}

fn spanish_for(entries: &[(&'static str, &'static str)], text: &str) -> Option<&'static str> {
    let is_match = |entry: &&(&str, &str)| pattern(&format!("^(?:{})$", entry.0)).is_match(text);
    entries.iter().find(is_match).map(|entry| entry.1)
}

/// Reads what comes before a phrase. Returns nothing unless it has a form that is known to be safe,
/// because no list of negations is complete, and the text can also be about another person.
fn before(text: &str, is_capital: bool, has_phrase_before: bool) -> Option<Before> {
    if text.is_empty() || ITEM_MARK.is_match(text) || text.ends_with(['.', '!', '?']) {
        return is_capital.then_some(Before::Nothing);
    }
    let sentence = ITEM.replace(last_sentence(text), "").to_lowercase();
    let is_condition = CONDITION.is_match(&sentence);
    let what = if is_condition {
        Before::Condition
    } else {
        Before::Other
    };
    if let Some(start) = sentence.strip_suffix(" and") {
        // "Call 911 if you have chest pain, and call the clinic if"
        if has_phrase_before && start.ends_with(',') {
            return (!NEGATION.is_match(start)).then_some(what);
        }
        // "Stop the cream and call us" and "If you have a fever, stop the cream and call us". With
        // more commas, someone else can be the one who acts.
        let (condition, action) = match start.split_once(',') {
            Some((condition, action)) if is_condition => (condition, action.trim()),
            Some(_) => return None,
            None => ("", start),
        };
        let is_action = ACTION.is_match(action)
            && !action.contains(',')
            && !NEGATION.is_match(&ACTION.replace(action, ""));
        return (is_action && is_safe_start(condition, true)).then_some(what);
    }
    if let Some(start) = sentence.strip_suffix(',') {
        // "Use your inhaler, then call 911" and "For chest pain, call 911"
        let is_known = sentence.starts_with("for ") || ACTION.is_match(start);
        let is_short = !start.contains(',') && !MODAL.is_match(start);
        let is_known = is_condition || is_known && is_short;
        return (is_known && is_safe_start(start, is_condition)).then_some(what);
    }
    let start = sentence.strip_suffix([':', ';', '-', '–', '—'])?;
    is_safe_start(start, is_condition).then_some(what)
}

/// "If you do not feel better, have a fever, or cannot eat" says when. "If you feel well, there is no
/// need to worry" does not.
fn is_safe_start(text: &str, is_condition: bool) -> bool {
    if !is_condition {
        return !NEGATION.is_match(text);
    }
    let (first, rest) = text
        .split_once([',', ':', ';', '–', '—'])
        .unwrap_or((text, ""));
    !NOT.is_match(&NOT_WELL.replace_all(first, ""))
        && !NEGATION.is_match(&CANNOT.replace_all(rest, ""))
        && !SOMEONE_ELSE.is_match(rest)
}

/// The end of "Dr." is not the end of a sentence, so a short word does not count.
fn last_sentence(text: &str) -> &str {
    static END: Pattern = LazyLock::new(|| pattern(r"(?:[^\W\d_]{4,}|(?-i:[a-z]{3}))\. "));
    let end = END.find_iter(text).last().map_or(0, |end| end.end());
    &text[end..]
}

/// What to add for the text after a phrase. Returns nothing if the phrase has no clear end.
fn after(cells: &[Cell], index: usize, text: &str) -> Option<String> {
    let next = text.trim_start();
    if next.is_empty() {
        let below = goes_on_below(cells, index);
        return below.map_or(Some(String::new()), after_word);
    }
    if text.starts_with(['.', '!', ')']) {
        return Some(String::new());
    }
    if text.starts_with([',', ':', ';']) {
        return Some("…".to_string());
    }
    if !text.starts_with(' ') {
        return None;
    }
    after_word(next)
}

fn after_word(next: &str) -> Option<String> {
    static EACH: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        let words = CONDITIONS.iter();
        words
            .map(|word| pattern(&format!(r"^{}\b", word.0)))
            .collect()
    });
    if !GOES_ON.is_match(next) || next.ends_with('?') {
        return None;
    }
    let condition = EACH.iter().position(|word| word.is_match(next));
    Some(condition.map_or("…".to_string(), |number| {
        format!(" {}…", CONDITIONS[number].1)
    }))
}

fn has_one_column(cells: &[Cell], index: usize) -> bool {
    let line = cells[index].line;
    cells
        .iter()
        .skip(index.saturating_sub(1))
        .take(3)
        .filter(|cell| cell.line == line)
        .count()
        == 1
}

fn is_lower(text: &str) -> bool {
    text.starts_with(char::is_lowercase)
}

/// The next line, if the sentence can go on there.
fn goes_on_below<'a>(cells: &[Cell<'a>], index: usize) -> Option<&'a str> {
    let next = cells.get(index + 1)?;
    let is_line = next.line != cells[index].line;
    // "CALL 911" above "IF YOU HAVE CHEST PAIN"
    let are_capitals = !cells[index].text.contains(char::is_lowercase)
        && !next.text.contains(char::is_lowercase)
        && CONDITION.is_match(next.text);
    (is_line && (is_lower(next.text) || are_capitals || STARTS_WITH_LIMIT.is_match(next.text)))
        .then_some(next.text)
}

/// How many lines above can hold the start of a sentence.
const MOST_LINES_ABOVE: usize = 4;

/// The start of the sentence, if it is on the lines above. Returns nothing if it is not certain.
fn text_above(cells: &[Cell], index: usize) -> Option<String> {
    let mut text = String::new();
    let mut first = index;
    while is_lower(cells[first].text) {
        if first == 0 || index - first == MOST_LINES_ABOVE {
            return None;
        }
        if !has_one_column(cells, first) || !has_one_column(cells, first - 1) {
            return None;
        }
        first -= 1;
        let line = cells[first].text;
        if line.contains(is_unsafe_character) {
            return None;
        }
        text = format!("{line} {text}");
    }
    Some(text)
}

/// The list that each cell is in.
fn lists(cells: &[Cell]) -> Vec<List> {
    let mut lists = Vec::new();
    let mut list = List::Other;
    for (index, cell) in cells.iter().enumerate() {
        let above = text_above(cells, index).unwrap_or_default();
        let whole = format!("{above}{}", cell.text);
        let sentence = ITEM.replace(last_sentence(&whole), "");
        let is_condition = CONDITION.is_match(&sentence);
        let is_item = ITEM.is_match(&whole) || BOX.is_match(&whole);
        let has_item_below = cells[index + 1..]
            .iter()
            .find(|next| next.line != cell.line)
            .is_some_and(|next| ITEM.is_match(next.text));
        // "Do not do the following" above an item
        let opens_items = !is_item
            && has_item_below
            && NOT.is_match(&sentence)
            && !is_condition
            && (!cell.text.ends_with('.') || POINTS_BELOW.is_match(&sentence));
        if is_item && list == List::Forbidden {
            // "Call 911 for:" can be an item below "Do not:".
        } else if FORBIDDING_HEADING.is_match(&sentence) || opens_items {
            list = List::Forbidden;
        } else if OPENS_LIST.is_match(&sentence) {
            let forbids = sentence
                .split(',')
                .any(|part| FORBIDS.is_match(part.trim()));
            list = if forbids || NOT.is_match(&sentence) && !is_condition {
                List::Forbidden
            } else if is_condition {
                List::Condition
            } else {
                List::Other
            };
        } else if list == List::Condition && !is_item && !is_lower(cell.text) {
            list = List::Other;
        }
        lists.push(list);
    }
    lists
}
