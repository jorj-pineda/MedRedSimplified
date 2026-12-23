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
    DATE_ORDER, FRACTION_OF_NEXT, HOLD_AFTER_NOT, HOLD_IN_PLACE, MONTH_DATE, NOT_AN_AMOUNT_NEXT,
    PLACEHOLDER, REWORDINGS, SAFE_HOLD, TERM_IN_RUN, TERMS, UNCLEAR, UNCLEAR_SLASH, UNKNOWN_AMOUNT,
    UNKNOWN_FREQUENCY, VALUE, is_word,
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
    /// The text has a number, a date, or an amount that `lock` does not recognize.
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

fn is_real_date(date: &str, order: DateOrder) -> bool {
    let Some(numbers) = DATE_ORDER.captures(date) else {
        return false;
    };
    match order {
        DateOrder::MonthFirst => is_real_day(&numbers[2], &numbers[1], &numbers[3]),
        DateOrder::DayFirst => is_real_day(&numbers[1], &numbers[2], &numbers[3]),
    }
}

/// The year can have two digits, such as 26 for 2026.
fn is_real_day(day: &str, month: &str, year: &str) -> bool {
    let number = |text: &str| text.parse::<u32>().unwrap_or(0);
    let year = number(year);
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match number(month) {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&number(day))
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
    if let Some(problem) = VALUE
        .captures_iter(&reworded)
        .find_map(|value| problem(&value, &reworded[value.get_match().end()..]))
    {
        return Err(problem);
    }

    let mut values = Vec::new();
    let masked = VALUE.replace_all(&reworded, |found: &Captures| {
        let end = found.get_match().end();
        // "One" can also mean "a certain", as in "on one side".
        let is_plain_one =
            found[0].eq_ignore_ascii_case("one") && NOT_AN_AMOUNT_NEXT.is_match(&reworded[end..]);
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

/// Finds values that look right but cannot be explained.
fn problem(value: &Captures, next: &str) -> Option<LeaveOriginal> {
    let text = |group: &str| value.name(group).map(|found| found.as_str());
    if let Some(date) = text("month_date")
        && !is_real_month_date(date)
    {
        return Some(LeaveOriginal::UnknownNumber);
    }
    if let Some(number) = text("number") {
        if UNCLEAR_SLASH.is_match(number) && !FRACTION_OF_NEXT.is_match(next) {
            return Some(LeaveOriginal::UnknownNumber);
        }
        // "3x" without "a day" or "a week".
        if number.ends_with(['x', 'X']) {
            return Some(LeaveOriginal::UnknownFrequency);
        }
    }
    // "q12" without "h".
    let is_frequency = text("word").is_some_and(|word| word.starts_with(['q', 'Q']));
    is_frequency.then_some(LeaveOriginal::UnknownFrequency)
}

/// Characters that are unreadable, invisible, or able to change the order of the text on screen.
fn is_unsafe_character(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{FFFD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

fn reword(source: &str) -> Result<String, LeaveOriginal> {
    if HOLD_AFTER_NOT.is_match(source) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    if HOLD_IN_PLACE.is_match(&SAFE_HOLD.replace_all(source, "")) {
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

/// The day, the number of the month from 1 to 12, and the year of a date such as "March 4, 2026".
fn month_date_parts(date: &str) -> (String, usize, Option<String>) {
    let parts = MONTH_DATE.captures(date).expect("VALUE uses this pattern");
    let part = |name: &str| parts.name(name).map(|part| part.as_str().to_string());
    let month = part("month_a").or(part("month_b")).unwrap_or_default();
    let index = glossary::MONTHS
        .iter()
        .position(|(start, _)| month.to_lowercase().starts_with(start));
    (
        part("day_a").or(part("day_b")).unwrap_or_default(),
        index.map_or(0, |index| index + 1),
        part("year_a").or(part("year_b")),
    )
}

fn is_real_month_date(date: &str) -> bool {
    let (day, month, year) = month_date_parts(date);
    // Without a year, February 29 is possible.
    is_real_day(&day, &month.to_string(), year.as_deref().unwrap_or("2024"))
}

/// "March 4, 2026" becomes "4 de marzo de 2026".
fn spanish_date(date: &str) -> String {
    let (day, month, year) = month_date_parts(date);
    let Some((_, name)) = month
        .checked_sub(1)
        .and_then(|index| glossary::MONTHS.get(index))
    else {
        return String::new();
    };
    match year {
        Some(year) => format!("{day} de {name} de {year}"),
        None => format!("{day} de {name}"),
    }
}

/// "4 to 6 hours" becomes "4 a 6 horas", and "one to two hours" becomes "una a dos horas".
fn spanish_count(count: &str, noun: &str) -> String {
    let is_feminine = ["horas", "semanas", glossary::TIMES.1].contains(&noun);
    let word = |word: &str| match word {
        "to" => "a".to_string(),
        "or" => "o".to_string(),
        "one" if is_feminine => "una".to_string(),
        _ if word.contains(char::is_alphabetic) => spanish_number(word),
        digits => digits.to_string(),
    };
    let lower = count.to_lowercase();
    let count = lower.split(' ').map(word).collect::<Vec<_>>().join(" ");
    format!("{count} {noun}")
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
        if let Some((in_english, in_spanish)) = explain_counted_term(&found) {
            english.extend(in_english);
            spanish.push(in_spanish);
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

/// Explains "every 6 hours", "q6h", "3 times a day", and "3x weekly".
/// The English explanation is missing when the term is already plain English.
fn explain_counted_term(found: &Captures) -> Option<(Option<String>, String)> {
    let is_one = |count: &str| count == "1" || count.eq_ignore_ascii_case("one");
    if let (Some(count), Some(period)) = (found.name("every"), found.name("period")) {
        let count = count.as_str();
        let period = glossary::PERIODS
            .iter()
            .find(|choice| is_word(period.as_str(), choice.pattern))?;
        let (english, spanish) = if is_one(count) {
            (
                format!("every {}", period.english),
                format!("cada {}", period.spanish_one),
            )
        } else {
            (
                format!("every {count} {}s", period.english),
                format!("cada {}", spanish_count(count, period.spanish_many)),
            )
        };
        let is_short = found[0].starts_with(['q', 'Q']);
        return Some((is_short.then_some(english), spanish));
    }
    let (count, per) = (found.name("times")?.as_str(), found.name("per")?.as_str());
    let (_, per) = glossary::TIMES_PER
        .iter()
        .find(|(choices, _)| is_word(per, choices))?;
    let spanish = if is_one(count) {
        format!("una {} {per}", glossary::TIMES.0)
    } else {
        format!("{} {per}", spanish_count(count, glossary::TIMES.1))
    };
    Some((None, spanish))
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
