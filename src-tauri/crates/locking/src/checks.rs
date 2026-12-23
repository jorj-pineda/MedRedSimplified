//! Checks on what the model wrote. A check that is too strict only shows the original more often.

use std::sync::LazyLock;

use regex::Regex;

use crate::{Language, LockedSegment, PLACEHOLDER};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rejection {
    /// A placeholder is missing, repeated, new, or out of order.
    Placeholders,
    /// The model wrote a digit.
    NewNumber,
    /// The number words differ, such as "two" and "tres".
    NumberWords,
    /// A "not" appeared or disappeared.
    Negation,
    /// The rewrite is empty, much longer than the source, or has extra lines.
    Length,
}

/// The same number as an English word and as a Spanish word.
/// "One" is left out, because "un" and "una" also mean "a". Any other number in its place fails.
const NUMBER_WORDS: &[(&str, &str)] = &[
    ("half", "medio|media|mitad"),
    ("two|twice", "dos"),
    ("three", "tres"),
    ("four", "cuatro"),
    ("five", "cinco"),
    ("six", "seis"),
    ("seven", "siete"),
    ("eight", "ocho"),
    ("nine", "nueve"),
    ("ten", "diez"),
    ("eleven", "once"),
    ("twelve", "doce"),
];

static WORD_PATTERNS: LazyLock<Vec<(Regex, Regex)>> = LazyLock::new(|| {
    NUMBER_WORDS
        .iter()
        .map(|(english, spanish)| (words(english), words(spanish)))
        .collect()
});

fn words(pattern: &str) -> Regex {
    Regex::new(&format!(r"(?i)\b(?:{pattern})\b")).unwrap()
}

/// The source tells the reader not to do something, so the rewrite must too.
static ENGLISH_NOT: LazyLock<Regex> = LazyLock::new(|| {
    words(
        r"not|no|never|avoid|cannot|without|stop|stopping|nor|(?:do|does|did|is|are|was|can|should|must)n['’]t",
    )
});
static SPANISH_NOT: LazyLock<Regex> = LazyLock::new(|| {
    words(
        r"no|nunca|jamás|ni|sin|tampoco|ningun[oa]?|ningún|nada|evite|evitar|deje|dejar|pare|suspend[ae]r?|deten(?:ga|er)|interrump[ae]",
    )
});

/// A source without any of these gives the model no reason to write "no".
static ENGLISH_MAY_BE_NOT: LazyLock<Regex> =
    LazyLock::new(|| words(r"unless|until|only|negative|none|less|un\w+|in(?:able|complete)|hard"));
static SPANISH_CLEAR_NOT: LazyLock<Regex> =
    LazyLock::new(|| words(r"no|nunca|jamás|evite|suspenda"));

pub(crate) fn check(
    segment: &LockedSegment,
    rewrite: &str,
    language: Language,
) -> Result<(), Rejection> {
    let length = rewrite.chars().count();
    if length == 0 || length > segment.source_length * 2 + 40 || rewrite.contains('\n') {
        return Err(Rejection::Length);
    }

    let found = PLACEHOLDER
        .captures_iter(rewrite)
        .map(|placeholder| placeholder[1].parse().unwrap_or(0));
    if !found.eq(1..=segment.values.len()) {
        return Err(Rejection::Placeholders);
    }
    let written = PLACEHOLDER.replace_all(rewrite, "");
    if written.contains(char::is_numeric) {
        return Err(Rejection::NewNumber);
    }
    if written.contains(['{', '}']) {
        return Err(Rejection::Placeholders);
    }

    let source = segment.text_for_model();
    let count = |pattern: &Regex, text: &str| pattern.find_iter(text).count();
    for (english, spanish) in WORD_PATTERNS.iter() {
        let pattern = match language {
            Language::English => english,
            Language::Spanish => spanish,
        };
        if count(english, source) != count(pattern, &written) {
            return Err(Rejection::NumberWords);
        }
    }

    let (not, clear_not): (&Regex, &Regex) = match language {
        Language::English => (&ENGLISH_NOT, &ENGLISH_NOT),
        Language::Spanish => (&SPANISH_NOT, &SPANISH_CLEAR_NOT),
    };
    let source_not = ENGLISH_NOT.is_match(source);
    let lost = source_not && !not.is_match(&written);
    let invented =
        !source_not && !ENGLISH_MAY_BE_NOT.is_match(source) && clear_not.is_match(&written);
    if lost || invented {
        return Err(Rejection::Negation);
    }
    Ok(())
}
