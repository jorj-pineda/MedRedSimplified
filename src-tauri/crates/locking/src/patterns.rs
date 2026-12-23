//! The regular expressions that find values and risky phrases. All of them ignore case.

use std::sync::LazyLock;

use regex::Regex;

use crate::glossary;

type Pattern = LazyLock<Regex>;

fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).unwrap()
}

fn either<'a>(choices: impl Iterator<Item = &'a str>) -> String {
    choices.collect::<Vec<_>>().join("|")
}

pub static PLACEHOLDER: Pattern = LazyLock::new(|| pattern(r"\{(\d+)\}"));

const DATE: &str = r"\b\d{1,2}[/-]\d{1,2}[/-](?:\d{4}|\d{2})\b";
pub static DATE_ORDER: Pattern = LazyLock::new(|| pattern(r"^(\d+)[/-](\d+)"));

/// "On 3/4" could be a date in either order, or a fraction.
pub static SHORT_DATE: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:on|until|by|since|before|after|from) \d{1,2}/\d{1,2}(?:[^/\d]|$)")
});

const MONTH: &str = r"(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|June?|July?|Aug(?:ust)?|Sept?(?:ember)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)\b\.?";

fn month_date() -> String {
    format!(
        r"\b(?:(?P<month_a>{MONTH}) (?P<day_a>\d{{1,2}})(?:st|nd|rd|th)?\b(?:,? (?P<year_a>\d{{4}})\b)?|(?P<day_b>\d{{1,2}})(?:st|nd|rd|th)? (?P<month_b>{MONTH})(?:,? (?P<year_b>\d{{4}})\b)?)"
    )
}
pub static MONTH_DATE: Pattern = LazyLock::new(|| pattern(&month_date()));

const UNIT: &str =
    r"(?:mg|mcg|µg|μg|ug|ng|pg|g|kg|mL|dL|uL|µL|μL|L|cc|mEq|mmol|IU|mmHg|bpm|lbs?|oz|cm|mm|fL)";

/// A number, a fraction, a range, a time, or a reading such as 128/76, with its unit.
fn number() -> String {
    let fraction = "[½¼¾⅓⅔]";
    let one =
        format!(r"(?:\d+ \d+ ?/ ?\d+|\d+ ?{fraction}|{fraction}|\.?\d+(?:,\d{{3}})*(?:\.\d+)?)");
    // Units after a slash, as in 5 mg/5 mL and mL/min/1.73.
    let per = format!(r"(?: ?/ ?(?:[\d.]+ ?)?(?:{UNIT}|min|kg|hr|h)\b| ?/ ?[\d.]+)");
    format!(
        r"(?:[<>≤≥] ?)?{one}(?: ?[-–—/:^] ?{one})*(?: ?(?:[AP]M\b|[ap]\.m\.))?(?: ?(?:{UNIT}\b{per}*|%|° ?[FC]\b)|/{UNIT}\b|\w+)?"
    )
}

/// Medicine names, with the words that tell two forms of one medicine apart.
fn drug() -> String {
    let names = either(include_str!("drugs.txt").split_whitespace());
    let forms = "tartrate|succinate|sodium|potassium|calcium|hydrochloride|HCl|mononitrate\
                 |dinitrate|glargine|lispro|aspart|ER|XR|XL|SR|CR|DR|EC|LA";
    format!(r"\b(?:{names})(?:[ -](?:{forms}))*\b")
}

fn number_word() -> String {
    let words = either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english));
    format!(r"\b(?:{words})\b(?: and a half\b)?")
}

const EVERY_HOURS: &str = r"q ?(?P<hours>\d+(?: ?[-–—] ?\d+)?) ?(?:h|hrs?|hours?)\b";

fn terms() -> String {
    either(glossary::TERMS.iter().map(|term| term.pattern))
}

pub static VALUE: Pattern = LazyLock::new(|| {
    let term = format!("(?:{}|{})", EVERY_HOURS.replace("?P<hours>", "?:"), terms());
    // The first alternative that matches wins, so the longer forms come first.
    // The last one is a word with a digit in it, such as SpO2 or x3.
    pattern(&either(
        [
            r"(?P<po_box>\bP\.?O\.? Box\b)",
            &format!(r"(?P<terms>\b{term}(?: {term})*)"),
            &format!("(?P<drug>{})", drug()),
            &format!(r"(?P<triple_dose>\b\d+/\d+/\d+ ?{UNIT}\b)"),
            &format!("(?P<date>{DATE})"),
            &format!("(?P<month_date>{})", month_date()),
            r"(?P<short_date>\b(?:0\d/\d{2}|\d{1,2}/0\d)\b)",
            &format!("(?P<number>{})", number()),
            &format!("(?P<number_word>{})", number_word()),
            r"(?P<word>\b[A-Z]+\d\w*)",
        ]
        .into_iter(),
    ))
});

pub static TERMS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let whole = |term: &glossary::Term| pattern(&format!("^(?:{})$", term.pattern));
    glossary::TERMS.iter().map(whole).collect()
});

pub static TERM_IN_RUN: Pattern =
    LazyLock::new(|| pattern(&format!(r"\b(?:{EVERY_HOURS}|{})", terms())));

/// After "one", shows that it is an amount.
pub static UNIT_NOUN_NEXT: Pattern = LazyLock::new(|| {
    pattern(
        r"^ (?:tab|pill|cap|puff|drop|teaspoon|tablespoon|unit|spray|patch|dose|minute|hour|day|week|month)",
    )
});

/// Amounts that `VALUE` does not cover, and numbers that it covered only in part.
pub static UNKNOWN_AMOUNT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:thirteen|fourteen|sixteen|seventeen|eighteen|nineteen|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|dozen|double|triple|quarter)\b|\}/[a-z]|\} ?[-–—/:.] ?\{|\}-[a-z]",
    )
});

pub static UNKNOWN_FREQUENCY: Pattern = LazyLock::new(|| pattern(glossary::UNKNOWN_FREQUENCIES));

pub static UNCLEAR: Pattern = LazyLock::new(|| pattern(glossary::UNCLEAR_PHRASES));

pub static SAFE_HOLD: Pattern = LazyLock::new(|| pattern(glossary::SAFE_HOLDS));

/// "Do not hold" and "no longer hold" would turn into a double negative.
pub static HOLD_AFTER_NOT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:not|no|never|stop|without|unless|cannot|\w+n['’]t)\b[^.;]*\b(?:hold\w*|discontinu\w*|NPO)\b",
    )
});

pub static REWORDINGS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    let medicine = format!(
        r"(?:(?:your|the|this|these|all|any) )*(?:{}|(?:(?:next|morning|evening) )?(?:medicines?|medications?|doses?)(?: of {0})?\b)",
        drug()
    );
    glossary::REWORDINGS
        .iter()
        .map(|(phrase, plain)| (pattern(&phrase.replace("MEDICINE", &medicine)), *plain))
        .collect()
});
