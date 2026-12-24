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
pub static DATE_ORDER: Pattern = LazyLock::new(|| pattern(r"^(\d+)[/-](\d+)[/-](\d+)$"));

/// "5/6" without a unit could be a date, a score, or a fraction, also inside "3/4–3/5". A whole date
/// inside a range, as in "between 3/1/2026 and 3/5/2026", would lose its explanation.
pub static UNCLEAR_SLASH: Pattern = LazyLock::new(|| {
    let short = r"(?:^|[-–—:^] ?|[a-z] )\d{1,2} ?/ ?\d{1,2}(?:$| ?[-–—:^]| (?:to|or|and)\b)";
    pattern(&format!("{short}|{DATE}"))
});

/// After "1/2", shows that it is an amount.
pub static FRACTION_OF_NEXT: Pattern = LazyLock::new(|| {
    pattern(r"^ (?:of\b|an?\b|tab|pill|cap|teaspoon|tsp|tablespoon|tbsp|cup|patch|dose|dropper)")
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
    let one = format!(
        r"(?:\d+ (?:and )?\d+ ?/ ?\d+|\d+ ?{fraction}|{fraction}|\.?\d+(?:,\d{{3}})*(?:\.\d+)?)"
    );
    // Units after a slash, as in 5 mg/5 mL and mL/min/1.73.
    let per = format!(r"(?: ?/ ?(?:[\d.]+ ?)?(?:{UNIT}|min|kg|hr|h)\b| ?/ ?[\d.]+)");
    format!(
        r"(?:[<>≤≥] ?)?{one}(?: ?[-–—/:^] ?{one})*(?: ?(?:[AP]M\b|[ap]\.m\.))?(?: ?(?:{UNIT}\b{per}*|%|° ?[FC]\b)|/{UNIT}\b|\w+|[ -]half\b)?"
    )
}

/// Medicine names, with the words that tell two forms of one medicine apart.
fn drug() -> String {
    let names = either(include_str!("drugs.txt").split_whitespace());
    let forms = "tartrate|succinate|sodium|potassium|calcium|hydrochloride|HCl|mononitrate\
                 |dinitrate|glargine|lispro|aspart|ER|XR|XL|SR|CR|DR|EC|LA";
    format!(r"\b(?:{names})(?:[ -](?:{forms}))*\b")
}

/// Also matches "twenty four" and "two and one half", which have no explanation, so that they are
/// never explained as two numbers.
fn number_word() -> String {
    let words = either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english));
    format!(r"\b(?:{words})(?:[ -](?:{words}))*\b(?: and (?:a|one)[ -]half\b)?")
}

fn limits() -> String {
    either(glossary::LIMITS.iter().map(|(english, _)| *english))
}

/// One number, or a range such as "1 to 2", "2 or more", "between 70 and 100", and the part after
/// "below" in "below 70 or above 250".
fn amount() -> String {
    let one = format!("(?:{}|{})", number(), number_word());
    let or_more = either(glossary::JOINS.iter().map(|(english, _)| *english).take(2));
    let limits = limits();
    format!(
        r"(?:between {one} and {one}|{one}(?: (?:(?:to|or) (?:(?:{limits}) )?{one}|(?:{or_more})\b))?)"
    )
}

/// The parts of an amount that have an explanation.
pub static AMOUNT_PART: Pattern = LazyLock::new(|| {
    let joins = either(glossary::JOINS.iter().map(|(english, _)| *english));
    pattern(&format!(
        r"(?P<number>{})|(?P<word>{})|\bor (?P<limit>{})\b|\b(?P<join>{joins})\b",
        number(),
        number_word(),
        limits()
    ))
});

/// "6", "4-6", "two", or "4 to 6". Not "twenty-four", which looks like a range.
fn count() -> String {
    let words = either(
        glossary::NUMBER_WORDS
            .iter()
            .map(|(english, _)| *english)
            .filter(|word| !word.contains("half")),
    );
    let one = format!(r"(?:\d+|(?:{words})\b)");
    format!(r"(?:\d+ ?[-–—] ?\d+|{one}(?: (?:to|or) {one})?)")
}

/// "Every 6 hours", "q6h", "3 times a day", and "3x weekly".
fn counted_terms() -> String {
    let count = count();
    let periods = either(glossary::PERIODS.iter().map(|period| period.pattern));
    let per = either(glossary::TIMES_PER.iter().map(|(english, _)| *english));
    format!(
        r"(?:q ?|every )(?P<every>{count}) ?(?P<period>{periods})\b|(?P<times>{count}) ?(?:x|times?) ?(?:(?:a|per|each|every)\b ?|/ ?)?(?P<per>{per})\b"
    )
}

/// Finds which entry of a glossary list a word belongs to.
pub fn is_word(word: &str, choices: &str) -> bool {
    pattern(&format!("^(?:{choices})$")).is_match(word)
}

fn terms() -> String {
    either(glossary::TERMS.iter().map(|term| term.pattern))
}

pub static VALUE: Pattern = LazyLock::new(|| {
    let counted = ["every", "period", "times", "per"]
        .iter()
        .fold(counted_terms(), |text, name| {
            text.replace(&format!("?P<{name}>"), "?:")
        });
    let term = format!("(?:{counted}|{})", terms());
    let limits = limits();
    // The first alternative that matches wins, so the longer forms come first.
    // The last one is a word with a digit in it, such as SpO2 or x3.
    let values = either(
        [
            r"(?P<po_box>\bP\.?O\.? Box\b)",
            &format!(r"(?P<terms>\b{term}(?: {term})*)"),
            &format!("(?P<drug>{})", drug()),
            &format!(r"(?P<triple_dose>\b\d+/\d+/\d+ ?{UNIT}\b)"),
            &format!("(?P<date>{DATE})"),
            &format!("(?P<month_date>{})", month_date()),
            r"(?P<short_date>\b(?:0\d/\d{2}|\d{1,2}/0\d)\b)",
            &format!("(?P<amount>{})", amount()),
            r"(?P<per>\b(?:an?|per) (?:hour|day|week|month)\b)",
            r"(?P<word>\b[A-Z]+\d\w*)",
        ]
        .into_iter(),
    );
    pattern(&format!(r"(?:\b(?P<limit>{limits}) )?(?:{values})"))
});

pub static TERMS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let whole = |term: &glossary::Term| pattern(&format!("^(?:{})$", term.pattern));
    glossary::TERMS.iter().map(whole).collect()
});

pub static TERM_IN_RUN: Pattern =
    LazyLock::new(|| pattern(&format!(r"\b(?:{}|{})", counted_terms(), terms())));

/// After "one", shows that it is not an amount, as in "on one side" and "one of these".
pub static NOT_AN_AMOUNT_NEXT: Pattern = LazyLock::new(|| {
    pattern(r"^ (?:side|arm|leg|eye|ear|hand|foot|knee|hip|breast|lung|kidney|of|or more of)\b")
});

/// "Over 2 hours" can mean "during 2 hours", and "below 2nd" is not an amount.
pub static UNCLEAR_LIMIT: Pattern = LazyLock::new(|| {
    pattern(
        r"\bover \S+(?: (?:to|or) \S+)? ?(?:h|hrs?|hours?|min|mins|minutes?|sec\w*|days?|weeks?|months?|years?)\b|\d(?:h|min|st|nd|rd|th)\b",
    )
});

/// Before "a day", shows that it is how often, as in "1 tablet a day" and "8 glasses of water a
/// day". The words between cannot be ones that start another idea, as in "1 tablet for a day".
pub fn is_amount_before(text: &str) -> bool {
    static AMOUNT: Pattern = LazyLock::new(|| {
        let words = either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english));
        pattern(&format!(
            r"(?:\d\S*|[½¼¾⅓⅔]|\b(?:{words})|\ban? [a-z]+)(?P<between>(?: [a-z]+){{0,5}}) $"
        ))
    });
    static OTHER_IDEA: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:and|or|then|for|in|within|after|before|about|with|without|if|when|until|at|on|by|to|from|than|take|rest|wait)\b",
        )
    });
    AMOUNT
        .captures(text)
        .is_some_and(|found| !OTHER_IDEA.is_match(&found["between"]))
}

/// After "a day", shows that it is how often. "A day before surgery" is a point in time.
pub static HOW_OFTEN_NEXT: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:$|[.,;:)]| (?:for|with|if|in|by|as|to|unless|until|while|when|at|on|and|or|PO|PRN)\b)",
    )
});

/// A limit that is not next to its number, as in "the maximum dose is 4 tablets".
pub static LIMIT_ELSEWHERE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:max(?:imum)?|minimum|exceed\w*)\b|\blimit\w*\b(?:[^.;{]* (?:to|of|is|at))?:? \{(\d+)\}",
    )
});

/// Amounts that `VALUE` does not cover, and numbers that it covered only in part.
pub static UNKNOWN_AMOUNT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:thirteen|fourteen|sixteen|seventeen|eighteen|nineteen|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|dozen|double|triple|quarters?|thirds|fourths)\b|\}/[a-z]|\}(?: ?[-–—/] ?|[:.]| [:.] ?)\{|\}-[a-z]|\} and (?:an? )?\{\d+\} (?:tab|pill|cap)",
    )
});

pub static UNKNOWN_FREQUENCY: Pattern = LazyLock::new(|| pattern(glossary::UNKNOWN_FREQUENCIES));

pub static UNCLEAR: Pattern = LazyLock::new(|| pattern(glossary::UNCLEAR_PHRASES));

pub static HOLD: Pattern = LazyLock::new(|| pattern(r"\bhold\b"));

pub static IN_PLACE: Pattern = LazyLock::new(|| pattern(glossary::IN_PLACE));

pub static SAFE_HOLD: Pattern = LazyLock::new(|| pattern(glossary::SAFE_HOLDS));

/// "Do not hold" and "no longer hold" would turn into a double negative.
pub static HOLD_AFTER_NOT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:not|no|never|stop|without|unless|cannot|\w+n['’]t)\b(?:[^.;]|\.\d)*\b(?:hold\w*|discontinu\w*|NPO)\b",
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
