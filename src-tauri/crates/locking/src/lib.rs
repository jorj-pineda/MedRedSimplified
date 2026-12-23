//! Protects clinical values while a language model rewrites one segment of a document.
//!
//! `lock` replaces every value with a placeholder such as `{1}`, so that the model never sees it.
//! `LockedSegment::verify` checks what the model wrote and puts the values back.
//! When either one fails, the app must show the original text.
//!
//! Types that hold text do not implement `Debug`, so that it cannot reach a log by accident.

mod checks;
mod glossary;
mod patterns;

use regex::Captures;

pub use checks::Rejection;
use patterns::{
    DATE_ORDER, HOLD_AFTER_NOT, MONTH_DATE, PLACEHOLDER, REWORDINGS, SAFE_HOLD, SHORT_DATE,
    TERM_IN_RUN, TERMS, UNCLEAR, UNIT_NOUN_NEXT, UNKNOWN_AMOUNT, UNKNOWN_FREQUENCY, VALUE,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Language {
    English,
    Spanish,
}

/// Why a segment must not go to the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LeaveOriginal {
    /// Part of the text could not be read.
    UnknownCharacter,
    /// The text has braces, which would look like placeholders.
    Braces,
    /// The text has a phrase or abbreviation with more than one meaning, such as "hold" or "AC".
    UnclearPhrase,
    /// The text has a number or an amount that `lock` does not recognize.
    UnknownNumber,
    /// The text has a frequency that the glossary does not explain.
    UnknownFrequency,
}

/// The order of the numbers in dates such as 03/04/2026.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DateOrder {
    MonthFirst,
    DayFirst,
}

impl DateOrder {
    /// Finds the order from dates that allow only one, such as 03/16/2026.
    /// Returns nothing if no date settles it, or if two dates disagree.
    pub fn of_document(text: &str) -> Option<Self> {
        let mut found = None;
        for value in VALUE.captures_iter(text) {
            let Some(date) = value.name("date") else {
                continue;
            };
            let month_first = is_real_date(date.as_str(), DateOrder::MonthFirst);
            let day_first = is_real_date(date.as_str(), DateOrder::DayFirst);
            let order = match (month_first, day_first) {
                (true, false) => DateOrder::MonthFirst,
                (false, true) => DateOrder::DayFirst,
                _ => continue,
            };
            if found.is_some_and(|earlier| earlier != order) {
                return None;
            }
            found = Some(order);
        }
        found
    }
}

/// Accepts February 29 in every year, because the year can have two digits.
fn is_real_date(date: &str, order: DateOrder) -> bool {
    let Some(numbers) = DATE_ORDER.captures(date) else {
        return false;
    };
    let number = |index: usize| numbers[index].parse::<u8>().unwrap_or(0);
    let (month, day) = match order {
        DateOrder::MonthFirst => (number(1), number(2)),
        DateOrder::DayFirst => (number(2), number(1)),
    };
    let days = match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&day)
}

/// A value copied from the source, with reviewed explanations. An explanation can be empty.
struct Value {
    source: String,
    is_number: bool,
    english: String,
    spanish: String,
}

pub struct LockedSegment {
    masked: String,
    values: Vec<Value>,
    source_length: usize,
}

/// A rewrite that passed every check. Only `LockedSegment::verify` can make one.
pub struct VerifiedRewrite {
    parts: Vec<Part>,
}

#[derive(Clone, PartialEq)]
pub enum Part {
    /// Text that the model wrote.
    Text(String),
    /// A value as the source has it.
    Value {
        source: String,
        explanation: Option<String>,
    },
}

impl VerifiedRewrite {
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The whole text, with each explanation in parentheses after its value.
    pub fn text(&self) -> String {
        let part_text = |part: &Part| match part {
            Part::Text(text) => text.clone(),
            Part::Value {
                source,
                explanation: Some(explanation),
            } => format!("{source} ({explanation})"),
            Part::Value { source, .. } => source.clone(),
        };
        self.parts.iter().map(part_text).collect()
    }
}

/// Prepares one segment for the model. `dates` comes from `DateOrder::of_document`.
pub fn lock(source: &str, dates: Option<DateOrder>) -> Result<LockedSegment, LeaveOriginal> {
    let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if source.contains(is_unsafe_character) {
        return Err(LeaveOriginal::UnknownCharacter);
    }
    if source.contains(['{', '}']) {
        return Err(LeaveOriginal::Braces);
    }
    let reworded = reword(&source)?;

    let mut values = Vec::new();
    let masked = VALUE.replace_all(&reworded, |found: &Captures| {
        let end = found.get_match().end();
        // "One" can also mean "a certain", as in "on one side".
        let is_plain_one =
            found[0].eq_ignore_ascii_case("one") && !UNIT_NOUN_NEXT.is_match(&reworded[end..]);
        if found.name("po_box").is_some() || is_plain_one {
            return found[0].to_string();
        }
        values.push(explain(found, dates));
        format!("{{{}}}", values.len())
    });
    let rest = PLACEHOLDER.replace_all(&masked, "");
    if rest.contains(char::is_numeric) || UNKNOWN_AMOUNT.is_match(&masked) {
        return Err(LeaveOriginal::UnknownNumber);
    }
    if UNKNOWN_FREQUENCY.is_match(&masked) {
        return Err(LeaveOriginal::UnknownFrequency);
    }
    Ok(LockedSegment {
        masked: masked.into_owned(),
        values,
        source_length: source.chars().count(),
    })
}

/// Characters that are unreadable, invisible, or able to change the order of the text on screen.
fn is_unsafe_character(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{FFFD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

fn reword(source: &str) -> Result<String, LeaveOriginal> {
    if HOLD_AFTER_NOT.is_match(source) || SHORT_DATE.is_match(source) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    let mut text = source.to_string();
    for (pattern, plain) in REWORDINGS.iter() {
        text = pattern.replace_all(&text, *plain).into_owned();
    }
    if UNCLEAR.is_match(&SAFE_HOLD.replace_all(&text, "")) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    if let Some(first) = text.chars().next()
        && source.starts_with(char::is_uppercase)
    {
        text = first.to_uppercase().collect::<String>() + &text[first.len_utf8()..];
    }
    Ok(text)
}

fn explain(found: &Captures, dates: Option<DateOrder>) -> Value {
    let both = |(english, spanish): (&str, &str)| (english.to_string(), spanish.to_string());
    let has = |group: &str| found.name(group).is_some();
    let source = &found[0];
    let (english, spanish) = if has("terms") {
        explain_terms(source)
    } else if has("date") {
        match dates.filter(|order| is_real_date(source, *order)) {
            Some(DateOrder::MonthFirst) => both(glossary::MONTH_FIRST),
            Some(DateOrder::DayFirst) => both(glossary::DAY_FIRST),
            None => both(glossary::UNCLEAR_DATE),
        }
    } else if has("short_date") {
        both(glossary::UNCLEAR_DATE)
    } else if has("month_date") {
        (String::new(), spanish_date(source))
    } else if has("number_word") {
        (String::new(), spanish_number(source))
    } else {
        (String::new(), String::new())
    };
    Value {
        source: source.to_string(),
        is_number: has("number") || has("number_word"),
        english,
        spanish,
    }
}

/// "March 4, 2026" becomes "4 de marzo de 2026".
fn spanish_date(date: &str) -> String {
    let parts = MONTH_DATE.captures(date).expect("VALUE uses this pattern");
    let part = |name: &str| parts.name(name).map(|part| part.as_str());
    let month = part("month_a").or(part("month_b")).unwrap_or_default();
    let day = part("day_a").or(part("day_b")).unwrap_or_default();
    let name = glossary::MONTHS
        .iter()
        .find(|(start, _)| month.to_lowercase().starts_with(start))
        .map_or("", |(_, spanish)| spanish);
    match part("year_a").or(part("year_b")) {
        Some(year) => format!("{day} de {name} de {year}"),
        None => format!("{day} de {name}"),
    }
}

fn spanish_number(words: &str) -> String {
    let words = words.to_lowercase();
    let (number, half) = match words.strip_suffix(" and a half") {
        Some(number) => (number, true),
        None => (words.as_str(), false),
    };
    let spanish = glossary::NUMBER_WORDS
        .iter()
        .find(|(english, _)| *english == number)
        .map_or("", |(_, spanish)| spanish);
    if half {
        format!("{spanish} {}", glossary::AND_A_HALF)
    } else {
        spanish.to_string()
    }
}

/// Explains a run of terms such as "PO TID".
fn explain_terms(run: &str) -> (String, String) {
    let mut english = Vec::new();
    let mut spanish = Vec::new();
    for found in TERM_IN_RUN.captures_iter(run) {
        if let Some(hours) = found.name("hours") {
            let (in_english, in_spanish) = match hours.as_str() {
                "1" => glossary::EVERY_HOUR,
                _ => glossary::EVERY_HOURS,
            };
            english.push(in_english.replace("{}", hours.as_str()));
            spanish.push(in_spanish.replace("{}", hours.as_str()));
            continue;
        }
        let index = TERMS.iter().position(|term| term.is_match(&found[0]));
        let term = &glossary::TERMS[index.expect("TERM_IN_RUN is built from TERMS")];
        if !term.english.is_empty() {
            english.push(term.english.to_string());
        }
        spanish.push(term.spanish.to_string());
    }
    (english.join(", "), spanish.join(", "))
}

impl LockedSegment {
    /// The text to give to the model. It has no digits except the ones in placeholders.
    pub fn text_for_model(&self) -> &str {
        &self.masked
    }

    /// Checks what the model wrote. No check can prove that the meaning is right, so the app must
    /// always show the original beside the rewrite.
    pub fn verify(&self, rewrite: &str, language: Language) -> Result<VerifiedRewrite, Rejection> {
        let rewrite = rewrite.trim();
        checks::check(self, rewrite, language)?;

        let mut parts = Vec::new();
        let mut end = 0;
        for (placeholder, value) in PLACEHOLDER.find_iter(rewrite).zip(&self.values) {
            if placeholder.start() > end {
                parts.push(Part::Text(rewrite[end..placeholder.start()].to_string()));
            }
            let explanation = match language {
                Language::English => &value.english,
                Language::Spanish => &value.spanish,
            };
            parts.push(Part::Value {
                source: value.source.clone(),
                explanation: Some(explanation.clone()).filter(|text| !text.is_empty()),
            });
            end = placeholder.end();
        }
        if end < rewrite.len() {
            parts.push(Part::Text(rewrite[end..].to_string()));
        }
        Ok(VerifiedRewrite { parts })
    }
}
