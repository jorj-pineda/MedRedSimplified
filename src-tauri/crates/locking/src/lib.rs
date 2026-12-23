//! Protects clinical values while a language model rewrites one segment of a document.
//!
//! `lock` replaces every value with a placeholder such as `{1}`, so that the model never sees it.
//! `LockedSegment::verify` checks what the model wrote and puts the values back.
//! When either one fails, the app must show the original text.
//!
//! Types that hold text do not implement `Debug`, so that it cannot reach a log by accident.

mod checks;
mod glossary;

use std::sync::LazyLock;

use regex::{Captures, Regex};

pub use checks::Rejection;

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
    /// The text has a number that `lock` does not recognize.
    UnknownNumber,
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
        for date in DATE.captures_iter(text) {
            let order = match (date[1].parse::<u8>(), date[2].parse::<u8>()) {
                (Ok(1..=12), Ok(13..=31)) => DateOrder::MonthFirst,
                (Ok(13..=31), Ok(1..=12)) => DateOrder::DayFirst,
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

/// A value copied from the source, with reviewed explanations. An explanation can be empty.
struct Value {
    source: String,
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
    /// A value exactly as the source has it.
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

static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(\d{1,2})[/-](\d{1,2})[/-](?:\d{4}|\d{2})\b").unwrap());

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\d+)\}").unwrap());

static UNCLEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i){}", glossary::UNCLEAR_PHRASES)).unwrap());

static UNCLEAR_ABBREVIATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(glossary::UNCLEAR_ABBREVIATIONS).unwrap());

static SAFE_HOLD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i){}", glossary::SAFE_HOLDS)).unwrap());

static NEGATED_HOLD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:not|never|don't|don’t)\s+(?:\w+\s+)?(?:hold|discontinue)\b").unwrap()
});

/// Medicine names, with the words that tell two forms of one medicine apart.
fn drug_pattern() -> String {
    let names: Vec<&str> = include_str!("drugs.txt").split_whitespace().collect();
    let forms = "tartrate|succinate|sodium|potassium|calcium|hydrochloride|HCl|mononitrate\
                 |dinitrate|glargine|lispro|aspart|ER|XR|XL|SR|CR|DR|EC|LA";
    format!(r"\b(?:{})(?:[ -](?:{forms}))*\b", names.join("|"))
}

static REWORDINGS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    let medicine = format!(
        r"(?:(?:your|the|this|these|all|any) )*(?:{}|(?:(?:next|morning|evening) )?(?:medicines?|medications?|doses?|pills?|tablets?)\b)",
        drug_pattern()
    );
    glossary::REWORDINGS
        .iter()
        .map(|(pattern, plain)| {
            let pattern = pattern.replace("MEDICINE", &medicine);
            (Regex::new(&format!("(?i){pattern}")).unwrap(), *plain)
        })
        .collect()
});

static VALUE: LazyLock<Regex> = LazyLock::new(|| {
    let terms: Vec<&str> = glossary::TERMS.iter().map(|term| term.pattern).collect();
    let term = format!(r"(?:q\d+(?:-\d+)?h(?:rs?)?\b|{})", terms.join("|"));
    let unit = r"(?:(?:mg|mcg|µg|μg|ug|ng|pg|g|kg|mL|dL|L|mEq|mmol|IU|mmHg|bpm|lbs?|oz|cm|mm|fL)(?:/[\w.]*\w)*\b|%|°\s?[FC]\b)";
    // The first alternative that matches wins, so the longer forms come first.
    // The last one is a word with a digit in it, such as SpO2 or x3.
    let pattern = format!(
        r"(?xi)
        (?P<po_box>\bP\.?O\.?\ Box\b)
        | (?P<terms>\b{term}(?:\s+{term})*)
        | (?P<drug>{drug})
        | (?P<date>\b\d{{1,2}}[/-]\d{{1,2}}[/-](?:\d{{4}}|\d{{2}})\b)
        | (?P<number>(?:[<>≤≥]\s?)?
            (?:\d+\ \d+/\d+|\d+\s?[½¼¾⅓⅔]|[½¼¾⅓⅔]|\.?\d+(?:[.,/:^–-]\d+)*)
            (?:\s?(?:[AP]M\b|[ap]\.m\.))?
            (?:\s?{unit}|\w+(?:/\w+)*|/\w+)?)
        | (?P<word>\b[A-Z]+\d\w*)",
        term = term.replace(' ', r"\ "),
        drug = drug_pattern().replace(' ', r"\ "),
    );
    Regex::new(&pattern).unwrap()
});

static TERMS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let whole = |term: &glossary::Term| Regex::new(&format!("^(?i:{})$", term.pattern)).unwrap();
    glossary::TERMS.iter().map(whole).collect()
});

static TERM_RUN: LazyLock<Regex> = LazyLock::new(|| {
    let terms: Vec<&str> = glossary::TERMS.iter().map(|term| term.pattern).collect();
    Regex::new(&format!(
        r"(?i)q(?P<hours>\d+(?:-\d+)?)h(?:rs?)?\b|{}",
        terms.join("|")
    ))
    .unwrap()
});

/// Prepares one segment for the model. `dates` comes from `DateOrder::of_document`.
pub fn lock(source: &str, dates: Option<DateOrder>) -> Result<LockedSegment, LeaveOriginal> {
    if source.contains('\u{FFFD}') {
        return Err(LeaveOriginal::UnknownCharacter);
    }
    if source.contains(['{', '}']) {
        return Err(LeaveOriginal::Braces);
    }
    let reworded = reword(source)?;

    let mut values = Vec::new();
    let masked = VALUE.replace_all(&reworded, |found: &Captures| {
        if found.name("po_box").is_some() {
            return found[0].to_string();
        }
        values.push(explain(found, dates));
        format!("{{{}}}", values.len())
    });
    if PLACEHOLDER
        .replace_all(&masked, "")
        .contains(char::is_numeric)
    {
        return Err(LeaveOriginal::UnknownNumber);
    }
    Ok(LockedSegment {
        masked: masked.into_owned(),
        values,
        source_length: source.chars().count(),
    })
}

fn reword(source: &str) -> Result<String, LeaveOriginal> {
    if NEGATED_HOLD.is_match(source) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    let mut text = source.to_string();
    for (pattern, plain) in REWORDINGS.iter() {
        text = pattern.replace_all(&text, *plain).into_owned();
    }
    if UNCLEAR.is_match(&SAFE_HOLD.replace_all(&text, "")) || UNCLEAR_ABBREVIATION.is_match(&text) {
        return Err(LeaveOriginal::UnclearPhrase);
    }
    let starts_upper = source.starts_with(char::is_uppercase);
    if let Some(first) = text.chars().next().filter(|_| starts_upper) {
        let rest = &text[first.len_utf8()..];
        text = first.to_uppercase().collect::<String>() + rest;
    }
    Ok(text)
}

fn explain(found: &Captures, dates: Option<DateOrder>) -> Value {
    let (english, spanish) = if let Some(terms) = found.name("terms") {
        explain_terms(terms.as_str())
    } else if found.name("date").is_some() {
        let (english, spanish) = match dates {
            Some(DateOrder::MonthFirst) => glossary::MONTH_FIRST,
            Some(DateOrder::DayFirst) => glossary::DAY_FIRST,
            None => glossary::UNCLEAR_DATE,
        };
        (english.to_string(), spanish.to_string())
    } else {
        (String::new(), String::new())
    };
    Value {
        source: found[0].to_string(),
        english,
        spanish,
    }
}

/// Explains a run of terms such as "PO TID".
fn explain_terms(run: &str) -> (String, String) {
    let mut english = Vec::new();
    let mut spanish = Vec::new();
    for found in TERM_RUN.captures_iter(run) {
        if let Some(hours) = found.name("hours") {
            let (in_english, in_spanish) = glossary::EVERY_HOURS;
            english.push(in_english.replace("{}", hours.as_str()));
            spanish.push(in_spanish.replace("{}", hours.as_str()));
            continue;
        }
        let index = TERMS.iter().position(|term| term.is_match(&found[0]));
        let term = &glossary::TERMS[index.expect("TERM_RUN is built from TERMS")];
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
