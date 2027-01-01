//! Values that `VALUE` splits into parts, but that a reader can still get a reviewed explanation for:
//! "03.04.2026", "x 7 days", and "every 12 (twelve) hours".

use std::borrow::Cow;
use std::ops::Range;

use regex::Captures;

use super::patterns::{
    AMOUNT_NEXT, BARE_NUMBER_BEFORE, DATE_BEFORE, DATE_NEXT, DURATION, HOW_OFTEN_AFTER, LOOSE_DATE,
    NUMBER_BEFORE, NUMBER_NEXT, Q_DAY, RATE_AFTER, RATE_PERIOD_AFTER, RATE_PREFIX, RATE_TAIL,
    SAID_TWICE, SPLIT_RATE_HEAD, STANDALONE_RATE, YEAR_DATE,
};
use super::{Explanation, FoundValue, ValueKind, overlap};
use crate::glossary::{FOR_A_TIME, PER, PER_KILOGRAM, PERIODS, Period, RATE_PERIODS, UNCLEAR_DATE};
use crate::patterns::{DATE_ORDER, VALUE};
use crate::{DateOrder, Kind, explain, is_real_date, kind};

pub fn extra_values(text: &str, dates: Option<DateOrder>) -> Vec<FoundValue> {
    let mut values = loose_dates(text, dates);
    values.extend(year_dates(text));
    values.extend(durations(text));
    values.extend(counts_said_twice(text, dates));
    values.extend(q_days(text));
    values.sort_by_key(|value| value.range.start);
    let mut end = 0;
    values.retain(|value| {
        let is_free = value.range.start >= end;
        if is_free {
            end = value.range.end;
        }
        is_free
    });
    values
}

fn found(range: Range<usize>, kind: ValueKind, explanation: Explanation) -> FoundValue {
    FoundValue {
        range,
        kind,
        explanation,
        is_limit: false,
    }
}

/// Writes "03.16.2026" as "03/16/2026", so that it can settle the order of the dates.
pub fn plain_dates(text: &str) -> Cow<'_, str> {
    LOOSE_DATE.replace_all(text, |date: &Captures| {
        plain_date(text, date.get(0).unwrap().range()).unwrap_or_else(|| date[0].to_string())
    })
}

fn plain_date(text: &str, range: Range<usize>) -> Option<String> {
    if is_part_of_more(text, &range) {
        return None;
    }
    let numbers = text[range].split(|c: char| !c.is_ascii_digit());
    let numbers: Vec<&str> = numbers.filter(|number| !number.is_empty()).collect();
    Some(numbers.join("/"))
}

/// "1.03.04.2026" and "5 / 10 / 20 mg" are not dates. A range of two dates is.
fn is_part_of_more(text: &str, range: &Range<usize>) -> bool {
    let (before, next) = (&text[..range.start], &text[range.end..]);
    (NUMBER_BEFORE.is_match(before) && !DATE_BEFORE.is_match(before))
        || (NUMBER_NEXT.is_match(next) && !DATE_NEXT.is_match(next))
        || AMOUNT_NEXT.is_match(next)
}

/// "03/2026" needs no explanation. "2026/03/04" gets the same warning as "03/04/2026".
fn year_dates(text: &str) -> Vec<FoundValue> {
    let mut values = Vec::new();
    for date in YEAR_DATE.captures_iter(text) {
        let range = date.get_match().range();
        if is_part_of_more(text, &range) {
            continue;
        }
        let (english, spanish) = match date.name("year_first") {
            Some(_) => UNCLEAR_DATE,
            None => ("", ""),
        };
        let explanation = Explanation::Known {
            english: english.to_string(),
            spanish: spanish.to_string(),
        };
        values.push(found(range, ValueKind::Date, explanation));
    }
    values
}

fn loose_dates(text: &str, dates: Option<DateOrder>) -> Vec<FoundValue> {
    let mut values = Vec::new();
    for date in LOOSE_DATE.find_iter(text) {
        // `VALUE` already finds "03/04/2026".
        if DATE_ORDER.is_match(date.as_str()) {
            continue;
        }
        let Some(plain) = plain_date(text, date.range()) else {
            continue;
        };
        let is_real = is_real_date(&plain, DateOrder::MonthFirst)
            || is_real_date(&plain, DateOrder::DayFirst);
        let explanation = match VALUE.captures(&plain).filter(|_| is_real) {
            Some(captures) => known(&captures, dates),
            None => Explanation::Unclear,
        };
        values.push(found(date.range(), ValueKind::Date, explanation));
    }
    values
}

fn known(captures: &Captures, dates: Option<DateOrder>) -> Explanation {
    let value = explain(captures, dates);
    Explanation::Known {
        english: value.english,
        spanish: value.spanish,
    }
}

/// "BID x 7 days" gives "x 7 days", with "for 7 days".
fn durations(text: &str) -> Vec<FoundValue> {
    let mut values = Vec::new();
    for captures in DURATION.captures_iter(text) {
        let place = captures.get_match();
        if BARE_NUMBER_BEFORE.is_match(&text[..place.start()])
            || HOW_OFTEN_AFTER.is_match(&text[place.end()..])
        {
            continue;
        }
        let Some(period) = period(&captures["period"]) else {
            continue;
        };
        let count = &captures["count"];
        let (english, spanish) = match count {
            "1" => (period.english.to_string(), period.spanish_one),
            _ => (format!("{}s", period.english), period.spanish_many),
        };
        let spanish_count = count.replace(" to ", " a ");
        let explanation = Explanation::Known {
            english: format!("{} {count} {english}", FOR_A_TIME.0),
            spanish: format!("{} {spanish_count} {spanish}", FOR_A_TIME.1),
        };
        values.push(found(place.range(), ValueKind::Term, explanation));
    }
    values
}

/// "QDay" gets the explanation of "qd". Beside more of a word, as in "x-qday", it stays unclear.
fn q_days(text: &str) -> Vec<FoundValue> {
    let places = Q_DAY.find_iter(text).map(|found| found.range());
    let whole = places
        .filter(|place| !text[..place.start].ends_with('-') && !text[place.end..].starts_with('-'));
    let qd = VALUE.captures("qd").unwrap();
    whole
        .map(|place| found(place, ValueKind::Term, known(&qd, None)))
        .collect()
}

/// Adds reviewed explanations to rates such as "5 mL/hr", "2 g/day", "5 mcg/kg/min",
/// "10 units/hr", "1 tablet/day", and "units/24 hours". Unrecognized rates stay untouched so
/// `doubts` still marks them as unclear.
pub fn explain_rates(text: &str, values: &mut Vec<FoundValue>) {
    let mut absorbed: Vec<Range<usize>> = Vec::new();
    let existing: Vec<FoundValue> = values.clone();

    for value in values.iter_mut() {
        if value.kind != ValueKind::Amount {
            continue;
        }
        let Explanation::Known { english, spanish } = &mut value.explanation else {
            continue;
        };
        if !english.is_empty() || text[..value.range.start].trim_end().ends_with('/') {
            continue;
        }
        let value_text = &text[value.range.clone()];
        if let Some(tail) = RATE_TAIL.captures(value_text) {
            let tail_match = tail.get_match();
            let prefix = &value_text[..tail_match.start()];
            if !text[value.range.end..].trim_start().starts_with('/')
                && is_rate_prefix(prefix)
                && !(tail.name("kg").is_some() && ends_with_kg(prefix))
                && let Some((en, es)) = rate_explanation(&tail)
            {
                if let Some(stripped) = spanish.strip_suffix(tail_match.as_str()) {
                    *spanish = stripped.to_string();
                }
                append_rate(english, spanish, &en, &es);
            }
            continue;
        }
        if let Some(head) = SPLIT_RATE_HEAD.captures(value_text) {
            let head_match = head.get_match();
            let prefix = &value_text[..head_match.start()];
            let rest = &text[value.range.end..];
            if let Some(after) = RATE_PERIOD_AFTER.captures(rest) {
                let new_end = value.range.end + after.get_match().end();
                let tail_range = value.range.end..new_end;
                let per_kg = head.name("kg").is_some();
                if !text[new_end..].trim_start().starts_with('/')
                    && is_rate_prefix(prefix)
                    && !(per_kg && ends_with_kg(prefix))
                    && can_absorb(&existing, &tail_range, None)
                    && let Some((en, es)) =
                        rate_explanation_parts(per_kg, Some(&head["count"]), &after["period"])
                {
                    if let Some(stripped) = spanish.strip_suffix(head_match.as_str()) {
                        *spanish = stripped.to_string();
                    }
                    value.range.end = new_end;
                    append_rate(english, spanish, &en, &es);
                }
                continue;
            }
        }
        if !is_rate_prefix(value_text) {
            continue;
        }
        let rest = &text[value.range.end..];
        let Some(after) = RATE_AFTER.captures(rest) else {
            continue;
        };
        if after.name("kg").is_some() && ends_with_kg(value_text) {
            continue;
        }
        let new_end = value.range.end + after.get_match().end();
        if text[new_end..].trim_start().starts_with('/') {
            continue;
        }
        let Some((en, es)) = rate_explanation(&after) else {
            continue;
        };
        let count_range = after
            .name("count")
            .map(|c| value.range.end + c.start()..value.range.end + c.end());
        let tail_range = value.range.end..new_end;
        if !can_absorb(&existing, &tail_range, count_range.as_ref()) {
            continue;
        }
        if let Some(range) = count_range {
            absorbed.push(range);
        }
        value.range.end = new_end;
        append_rate(english, spanish, &en, &es);
    }

    if !absorbed.is_empty() {
        values.retain(|value| !absorbed.contains(&value.range));
    }

    let mut added = Vec::new();
    let mut standalone_absorbed: Vec<Range<usize>> = Vec::new();
    for found_rate in STANDALONE_RATE.captures_iter(text) {
        let range = found_rate.get_match().range();
        if text[..range.start].trim_end().ends_with('/')
            || text[..range.start].ends_with('-')
            || text[range.end..].trim_start().starts_with('/')
            || (found_rate.name("kg").is_some()
                && ends_with_kg(&text[range.start..found_rate.name("kg").unwrap().start()]))
        {
            continue;
        }
        let Some((english, spanish)) = rate_explanation(&found_rate) else {
            continue;
        };
        let count_range = found_rate.name("count").map(|c| c.start()..c.end());
        if !can_absorb(values, &range, count_range.as_ref())
            || added.iter().any(|v: &FoundValue| overlap(&v.range, &range))
        {
            continue;
        }
        if let Some(count) = count_range {
            standalone_absorbed.push(count);
        }
        added.push(found(
            range,
            ValueKind::Term,
            Explanation::Known { english, spanish },
        ));
    }
    if !standalone_absorbed.is_empty() {
        values.retain(|value| !standalone_absorbed.contains(&value.range));
    }
    values.extend(added);
    values.sort_by_key(|value| value.range.start);
}

fn ends_with_kg(prefix: &str) -> bool {
    prefix.trim_end().to_lowercase().ends_with("kg")
}

/// Whether `prefix` ends with a known unit and contains no non-fraction slash (such as "mg/m2" or
/// "100 mg/5 mL").
fn is_rate_prefix(prefix: &str) -> bool {
    if !RATE_PREFIX.is_match(prefix) {
        return false;
    }
    for (index, _) in prefix.match_indices('/') {
        let before = prefix[..index].trim_end();
        let after = prefix[index + 1..].trim_start();
        let is_fraction = before.ends_with(|c: char| c.is_ascii_digit())
            && after.starts_with(|c: char| c.is_ascii_digit());
        if !is_fraction {
            return false;
        }
    }
    true
}

/// Only a bare positive-integer `count` value inside `range` may be absorbed; any other overlapping
/// value (such as a range "4-6") leaves the rate unexplained.
fn can_absorb(values: &[FoundValue], range: &Range<usize>, count: Option<&Range<usize>>) -> bool {
    values.iter().all(|value| {
        if !overlap(&value.range, range) {
            return true;
        }
        count.is_some_and(|count| {
            value.range == *count
                && value.kind == ValueKind::Amount
                && matches!(
                    &value.explanation,
                    Explanation::Known { english, spanish }
                        if english.is_empty() && spanish.is_empty()
                )
        })
    })
}

fn rate_explanation(captures: &Captures) -> Option<(String, String)> {
    rate_explanation_parts(
        captures.name("kg").is_some(),
        captures.name("count").map(|c| c.as_str()),
        &captures["period"],
    )
}

fn rate_explanation_parts(
    per_kg: bool,
    count: Option<&str>,
    period_word: &str,
) -> Option<(String, String)> {
    let period = rate_period(period_word)?;
    let count = match count {
        Some(text) => {
            let number: u32 = text.parse().ok()?;
            if text.starts_with('0') || !(1..=365).contains(&number) {
                return None;
            }
            Some((text, number))
        }
        None => None,
    };
    let (en_time, es_time) = match count {
        None => (
            format!("{} {}", PER.0, period.english),
            format!("{} {}", PER.1, period.spanish_one),
        ),
        Some((text, 1)) => (
            format!("{} {text} {}", PER.0, period.english),
            format!("{} {text} {}", PER.1, period.spanish_one),
        ),
        Some((text, _)) => (
            format!("{} {text} {}s", PER.0, period.english),
            format!("{} {text} {}", PER.1, period.spanish_many),
        ),
    };
    if per_kg {
        Some((
            format!("{} {en_time}", PER_KILOGRAM.0),
            format!("{} {es_time}", PER_KILOGRAM.1),
        ))
    } else {
        Some((en_time, es_time))
    }
}

fn rate_period(word: &str) -> Option<&'static Period> {
    let lower = word.to_lowercase();
    let name = if lower.starts_with('h') {
        "hour"
    } else if lower.starts_with("min") {
        "minute"
    } else if lower.starts_with('d') {
        "day"
    } else if lower.starts_with('n') {
        "night"
    } else if lower.starts_with('w') {
        "week"
    } else if lower.starts_with("mo") {
        "month"
    } else {
        return None;
    };
    RATE_PERIODS.iter().find(|period| period.english == name)
}

fn append_rate(english: &mut String, spanish: &mut String, en: &str, es: &str) {
    *english = en.to_string();
    if spanish.is_empty() {
        *spanish = es.to_string();
    } else {
        *spanish = format!("{spanish}, {es}");
    }
}

/// "D", "wks", and "mo" are a day, a week, and a month.
fn period(word: &str) -> Option<&'static Period> {
    let first = word.to_lowercase().chars().next();
    let name = match first? {
        'd' => "day",
        'w' => "week",
        _ => "month",
    };
    PERIODS.iter().find(|period| period.english == name)
}

/// "2 (two) times daily" means "2 times daily". Without the "(two)", the reviewed terms fit. If the
/// digits and the word do not agree, the whole term is unclear.
fn counts_said_twice(text: &str, dates: Option<DateOrder>) -> Vec<FoundValue> {
    // The text without the words, and where each cut was.
    let mut short = String::new();
    let mut cuts: Vec<Cut> = Vec::new();
    let mut end = 0;
    for count in SAID_TWICE.captures_iter(text) {
        let get = |a: &str, b: &str| count.name(a).or(count.name(b)).unwrap();
        let digits = get("digits_a", "digits_b");
        let word = get("word_a", "word_b").as_str();
        short.push_str(&text[end..count.get_match().start()]);
        let start = short.len();
        short.push_str(digits.as_str());
        end = count.get_match().end();
        cuts.push(Cut {
            short: start..short.len(),
            original: count.get_match().range(),
            agrees: digits.as_str().parse().ok() == number(word),
        });
    }
    short.push_str(&text[end..]);

    let mut values = Vec::new();
    for captures in VALUE.captures_iter(&short) {
        let place = captures.get_match().range();
        let inside = cuts.iter().filter(|cut| overlap(&cut.short, &place));
        let inside: Vec<&Cut> = inside.collect();
        if inside.is_empty() || captures.name("terms").is_none() {
            continue;
        }
        let is_known = inside.iter().all(|cut| cut.agrees)
            && matches!(
                kind(&captures, &short[..place.start], &short[place.end..]),
                Kind::Value
            );
        let explanation = match is_known {
            true => known(&captures, dates),
            false => Explanation::Unclear,
        };
        let range = original(&cuts, place.start)..original(&cuts, place.end);
        values.push(found(range, ValueKind::Term, explanation));
    }
    values
}

struct Cut {
    short: Range<usize>,
    original: Range<usize>,
    agrees: bool,
}

/// Turns a place in the short text into one in the original. A term never ends inside a cut.
fn original(cuts: &[Cut], index: usize) -> usize {
    let before = cuts.iter().rfind(|cut| cut.short.end <= index);
    before.map_or(index, |cut| cut.original.end + index - cut.short.end)
}

/// "Twelve" is 12, and "twenty-four" is 24.
fn number(word: &str) -> Option<usize> {
    const VALUES: [(&str, usize); 19] = [
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("eleven", 11),
        ("twelve", 12),
        ("fifteen", 15),
        ("eighteen", 18),
        ("twenty", 20),
        ("thirty", 30),
        ("forty", 40),
        ("sixty", 60),
        ("seventy", 70),
    ];
    let word = word.to_lowercase();
    let parts = word.split([' ', '-']);
    let value = |part: &str| VALUES.iter().find(|(name, _)| *name == part);
    let parts: Option<Vec<usize>> = parts.map(|part| Some(value(part)?.1)).collect();
    Some(parts?.iter().sum())
}
