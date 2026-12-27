//! Protects clinical values while a language model rewrites one segment of a document.
//!
//! `lock` replaces every value with a placeholder such as `{1}`, so that the model never sees it.
//! `LockedSegment::verify` checks what the model wrote and puts the values back.
//! When either one fails, the app must show the original text.
//!
//! `find_values` is for a reader that shows the original text without a model. It changes nothing,
//! and only finds and explains the values.
//!
//! Types that hold text do not implement `Debug`, so that it cannot reach a log by accident.

mod checks;
mod find;
mod glossary;
mod patterns;
#[cfg(test)]
mod tests;

use regex::{Captures, Regex};

pub use checks::Rejection;
pub use find::{Explanation, FoundValue, TextLine, ValueKind, find_values};
use patterns::{
    AMOUNT_PART, AS_REQUIRED, AS_REQUIRED_NEXT, BLEEDING, DATE_ORDER, DOSE_BEFORE, ENDS_WITH_DIGIT,
    FRACTION_OF_NEXT, HOLD, HOLD_AFTER_NOT, HOW_OFTEN_NEXT, IN_PLACE, LIMIT_ELSEWHERE,
    MONTH_AFTER_VALUE, MONTH_BEFORE_VALUE, MONTH_DATE, NOT_AN_AMOUNT_NEXT, NOT_BLEEDING,
    NOT_ONE_AMOUNT, ORDINAL, OTHER_FLUIDS, PLACEHOLDER, POSITION, REWORDINGS, SAFE_HOLD,
    SOAKED_PAD, STARTS_WITH_DIGIT, TERM_IN_RUN, TERMS, UNCLEAR, UNCLEAR_SLASH, UNITS_PER_TIME,
    UNKNOWN_AMOUNT, UNKNOWN_FREQUENCY, VALUE, compares_with_the_past, is_amount_before,
    is_clear_month, is_limit_changed_by, is_part_of_number, is_reading, is_word,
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
#[derive(Clone)]
struct Value {
    source: String,
    is_number: bool,
    /// A number without its own unit, such as the 2 in "2 weeks".
    is_bare_number: bool,
    /// How often, or another term from the glossary.
    is_term: bool,
    /// Has a limit such as "more than" in it.
    is_limit: bool,
    english: String,
    spanish: String,
}

pub struct LockedSegment {
    masked: String,
    values: Vec<Value>,
    source_length: usize,
}

/// A rewrite that passed every check. Only `LockedSegment::verify` can make one.
#[derive(Clone)]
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
    if UNITS_PER_TIME.is_match(&reworded) {
        return Err(LeaveOriginal::UnknownFrequency);
    }

    let mut values: Vec<Value> = Vec::new();
    let mut problem = None;
    let masked = VALUE.replace_all(&reworded, |found: &Captures| {
        let place = found.get_match();
        match kind(found, &reworded[..place.start()], &reworded[place.end()..]) {
            Kind::Value => {
                values.push(explain(found, dates));
                format!("{{{}}}", values.len())
            }
            Kind::PlainText => found[0].to_string(),
            Kind::Unclear(reason) => {
                problem = problem.or(Some(reason));
                String::new()
            }
        }
    });
    if let Some(problem) = problem {
        return Err(problem);
    }
    let rest = PLACEHOLDER.replace_all(&masked, "");
    if rest.contains(char::is_numeric) || UNKNOWN_AMOUNT.is_match(&masked) {
        return Err(LeaveOriginal::UnknownNumber);
    }
    let is_beside_a_month = |month: &Regex, digit: &Regex| {
        month.captures_iter(&masked).any(|found| {
            let index: Option<usize> = found[1].parse().ok();
            index.is_some_and(|index| digit.is_match(&values[index - 1].source))
        })
    };
    if is_beside_a_month(&MONTH_BEFORE_VALUE, &STARTS_WITH_DIGIT)
        || is_beside_a_month(&MONTH_AFTER_VALUE, &ENDS_WITH_DIGIT)
    {
        return Err(LeaveOriginal::UnknownNumber);
    }
    let has_number = values.iter().any(|value| value.is_number);
    let loses_a_limit = LIMIT_ELSEWHERE.captures_iter(&masked).any(|found| {
        // "Limit salt to {1}" is fine when the value is "less than 2,000 mg".
        let limit = found.get(1).and_then(|index| index.as_str().parse().ok());
        limit.map_or(has_number, |index: usize| !values[index - 1].is_limit)
    });
    if loses_a_limit {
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

/// What to do with a match of `VALUE`.
enum Kind {
    Value,
    /// Looks like a value but is not one, so the model can translate it.
    PlainText,
    /// Cannot be explained.
    Unclear(LeaveOriginal),
}

/// `before` and `next` are the text around the match.
fn kind(found: &Captures, before: &str, next: &str) -> Kind {
    let unknown_number = Kind::Unclear(LeaveOriginal::UnknownNumber);
    let unknown_frequency = Kind::Unclear(LeaveOriginal::UnknownFrequency);
    let text = |group: &str| found.name(group).map(|part| part.as_str());

    if is_part_of_number(&found[0], next) {
        return unknown_number;
    }
    if let Some(terms) = text("terms") {
        if let Some(limit) = text("limit")
            && (is_limit_changed_by(before, limit) || !starts_with_count(terms))
        {
            return unknown_frequency;
        }
        let is_rule = AS_REQUIRED.is_match(terms)
            && !(DOSE_BEFORE.is_match(before) && AS_REQUIRED_NEXT.is_match(next));
        if is_rule {
            return unknown_frequency;
        }
    }
    if text("po_box").is_some() {
        return Kind::PlainText;
    }
    if text("month_date")
        .is_some_and(|date| !is_real_month_date(date) || !is_clear_month(date, before, next))
    {
        return unknown_number;
    }
    if let Some(amount) = text("amount") {
        // "One" can also mean "a certain", as in "on one side".
        if NOT_AN_AMOUNT_NEXT.is_match(next) && amount.to_lowercase().ends_with("one") {
            return match amount.eq_ignore_ascii_case("one") {
                true => Kind::PlainText,
                false => unknown_number,
            };
        }
        if NOT_ONE_AMOUNT.is_match(amount)
            || (UNCLEAR_SLASH.is_match(amount) && !FRACTION_OF_NEXT.is_match(next))
            || (POSITION.is_match(amount) && !is_reading(amount, before, next))
        {
            return unknown_number;
        }
        let limits: Vec<&str> = limits_in(amount).collect();
        let is_unclear = |limit: &&str| {
            is_limit_changed_by(before, limit)
                || compares_with_the_past(amount, limit, before, next)
        };
        if limits.iter().any(is_unclear)
            || (!limits.is_empty() && ORDINAL.is_match(amount))
            // "5 or more than 10".
            || next.to_lowercase().starts_with(" than ")
        {
            return unknown_number;
        }
        // "3x" without "a day" or "a week".
        if amount.ends_with(['x', 'X']) {
            return unknown_frequency;
        }
        // "Twenty four" and "1 half".
        if spanish_amount(amount).is_none() {
            return unknown_number;
        }
    }
    if let Some(per) = text("per") {
        let has_article = !per.to_lowercase().starts_with("per");
        // "For a day" is not how often.
        if has_article && !is_amount_before(before) {
            return Kind::PlainText;
        }
        if per.to_lowercase().ends_with("hour") {
            // "2 tablets an hour before meals" is clear, but "2 tablets an hour" has no entry.
            let is_time = [" before", " after", " prior"];
            return match is_time.iter().any(|word| next.starts_with(word)) {
                true => Kind::PlainText,
                false => unknown_frequency,
            };
        }
        if has_article && !HOW_OFTEN_NEXT.is_match(next) {
            return unknown_frequency;
        }
    }
    // "q12" without "h".
    if text("word").is_some_and(|word| word.starts_with(['q', 'Q'])) {
        return unknown_frequency;
    }
    Kind::Value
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
    if HOLD.is_match(&SAFE_HOLD.replace_all(source, "")) && IN_PLACE.is_match(source) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    if SOAKED_PAD.is_match(source) && !is_about_bleeding(source) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    let mut text = source.to_string();
    for (pattern, plain) in REWORDINGS.iter() {
        let reworded = pattern.replace_all(&text, |found: &Captures| {
            let mut new = String::new();
            found.expand(plain, &mut new);
            let before = text[..found.get_match().start()].trim_end();
            let is_start = before.is_empty() || before.ends_with(['•', '.', '!', '?', ':', ';']);
            if is_start && found[0].starts_with(char::is_uppercase) {
                capitalize(&new)
            } else {
                new
            }
        });
        text = reworded.into_owned();
    }
    if UNCLEAR.is_match(&SAFE_HOLD.replace_all(&text, "")) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    Ok(text)
}

fn capitalize(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(letters).collect()
}

fn is_about_bleeding(text: &str) -> bool {
    BLEEDING.is_match(&NOT_BLEEDING.replace_all(text, "")) && !OTHER_FLUIDS.is_match(text)
}

fn explain(found: &Captures, dates: Option<DateOrder>) -> Value {
    let both = |(english, spanish): (&str, &str)| (english.to_string(), spanish.to_string());
    let has = |group: &str| found.name(group).is_some();
    let source = &found[0];
    let (english, spanish) = if let Some(terms) = found.name("terms") {
        explain_terms(
            terms.as_str(),
            found.name("limit").map(|limit| limit.as_str()),
        )
    } else if let Some(amount) = found.name("amount") {
        let spanish = spanish_amount(amount.as_str()).unwrap_or_default();
        // A number alone needs no explanation.
        let is_copy = spanish == amount.as_str();
        (String::new(), if is_copy { String::new() } else { spanish })
    } else if has("per") {
        (String::new(), spanish_per(source))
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
    } else {
        (String::new(), String::new())
    };
    let amount = found.name("amount").map(|amount| amount.as_str());
    Value {
        source: source.to_string(),
        is_number: amount.is_some(),
        is_bare_number: amount.is_some_and(|amount| !has_own_unit(amount)),
        is_term: has("terms") || has("per"),
        is_limit: has("limit") || amount.is_some_and(|amount| limits_in(amount).next().is_some()),
        english,
        spanish,
    }
}

/// The limits in an amount, such as "below" and "above" in "below 70 or above 250".
fn limits_in(amount: &str) -> impl Iterator<Item = &str> {
    let parts = AMOUNT_PART.captures_iter(amount);
    parts.filter_map(|part| part.name("limit").map(|limit| limit.as_str()))
}

/// Whether the last number has its unit, as in "5 mg" and "1 to 2 mL".
fn has_own_unit(amount: &str) -> bool {
    let last = AMOUNT_PART
        .captures_iter(amount)
        .filter_map(|part| part.name("number"))
        .last();
    last.is_some_and(|number| {
        let number = number.as_str();
        number.contains(|c: char| c.is_alphabetic() || c == '%') && !number.contains(" and ")
    })
}

/// Finds a word or phrase in a glossary list of English patterns and Spanish text.
fn spanish_word(word: &str, list: &'static [(&str, &str)]) -> &'static str {
    list.iter()
        .find(|(choices, _)| is_word(word, choices))
        .map_or("", |(_, spanish)| spanish)
}

/// "A day" becomes "al día".
fn spanish_per(words: &str) -> String {
    let period = words.split(' ').next_back().unwrap_or_default();
    spanish_word(period, glossary::TIMES_PER).to_string()
}

/// "1 to 2" becomes "1 a 2", and "two or more" becomes "dos o más". Copies every number with digits.
/// Returns nothing if a part has no explanation, such as "twenty four".
fn spanish_amount(amount: &str) -> Option<String> {
    let mut is_known = true;
    let spanish = AMOUNT_PART.replace_all(amount, |part: &Captures| {
        let text = &part[0];
        let spanish = if part.name("number").is_some() {
            is_known &= !text.to_lowercase().ends_with("half");
            // "1 and 1/2".
            text.replace(" and ", " y ")
        } else if part.name("word").is_some() {
            spanish_number(text)
        } else if let Some(limit) = part.name("limit") {
            let list = match POSITION.is_match(limit.as_str()) {
                true => glossary::POSITIONS,
                false => glossary::LIMITS,
            };
            let or = if part.name("or").is_some() { "o " } else { "" };
            format!("{or}{} ", spanish_word(limit.as_str(), list))
        } else if part.name("or_more").is_some() {
            spanish_word(text, glossary::OR_MORE).to_string()
        } else {
            spanish_word(text, glossary::JOINS).to_string()
        };
        is_known &= !spanish.trim().is_empty();
        spanish
    });
    is_known.then(|| spanish.into_owned())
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
    let spanish = spanish_word(number, glossary::NUMBER_WORDS);
    if half && !spanish.is_empty() {
        format!("{spanish} {}", glossary::AND_A_HALF)
    } else {
        spanish.to_string()
    }
}

/// Whether the first term says how many times, so that "up to" can come before it. "Up to every 4
/// hours" and "up to PO BID" are not clear.
fn starts_with_count(run: &str) -> bool {
    TERM_IN_RUN.captures(run).is_some_and(|first| {
        let term = TERMS.iter().position(|term| term.is_match(&first[0]));
        first.name("times").is_some() || term.is_some_and(|index| glossary::TERMS[index].is_count)
    })
}

/// Explains a run of terms such as "PO TID". The limit belongs only to the first term.
fn explain_terms(run: &str, limit: Option<&str>) -> (String, String) {
    let mut english = Vec::new();
    let mut spanish = Vec::new();
    for (index, found) in TERM_IN_RUN.captures_iter(run).enumerate() {
        let (mut in_english, mut in_spanish) =
            explain_counted_term(&found).unwrap_or_else(|| explain_term(&found[0]));
        if let Some(limit) = limit.filter(|_| index == 0) {
            in_spanish = format!("{} {in_spanish}", spanish_word(limit, glossary::LIMITS));
            in_english = in_english.map(|text| format!("{} {text}", limit.to_lowercase()));
        }
        english.extend(in_english);
        spanish.push(in_spanish);
    }
    (english.join(", "), spanish.join(", "))
}

/// The English explanation is missing when the term is already plain English.
fn explain_term(text: &str) -> (Option<String>, String) {
    let index = TERMS.iter().position(|term| term.is_match(text));
    let term = &glossary::TERMS[index.expect("TERM_IN_RUN is built from TERMS")];
    let english = Some(term.english.to_string()).filter(|text| !text.is_empty());
    (english, term.spanish.to_string())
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

    /// One item of a list. `values_before` is the number of values in the items above it.
    fn part(&self, masked: &str, values_before: usize) -> LockedSegment {
        let count = PLACEHOLDER.find_iter(masked).count();
        let values = self.values[values_before..values_before + count].to_vec();
        let length = |text: &str| text.chars().count();
        let values_length: usize = values.iter().map(|value| length(&value.source)).sum();
        LockedSegment {
            masked: checks::renumber(masked, values_before),
            source_length: length(&PLACEHOLDER.replace_all(masked, "")) + values_length,
            values,
        }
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
