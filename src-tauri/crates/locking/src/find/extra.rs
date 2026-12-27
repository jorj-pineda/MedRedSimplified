//! Values that `VALUE` splits into parts, but that a reader can still get a reviewed explanation for:
//! "03.04.2026", "x 7 days", and "every 12 (twelve) hours".

use std::borrow::Cow;
use std::ops::Range;

use regex::Captures;

use super::patterns::{
    AMOUNT_NEXT, BARE_NUMBER_BEFORE, CHANGES_LIMIT, DATE_BEFORE, DATE_NEXT, DURATION,
    HOW_OFTEN_AFTER, LIMIT_ON, LOOSE_DATE, NUMBER_BEFORE, NUMBER_NEXT, OTHER_IDEA, Q_DAY,
    SAID_TWICE, SENTENCE_BREAK, YEAR_DATE,
};
use super::{Explanation, FoundValue, ValueKind, overlap};
use crate::glossary::{FOR_A_TIME, LIMITS, PERIODS, Period, UNCLEAR_DATE};
use crate::patterns::{DATE_ORDER, VALUE};
use crate::{
    DateOrder, Kind, explain, is_real_date, kind, limits_in, spanish_amount, spanish_word,
};

pub fn extra_values(text: &str, dates: Option<DateOrder>) -> Vec<FoundValue> {
    let mut values = loose_dates(text, dates);
    values.extend(year_dates(text));
    values.extend(durations(text));
    values.extend(counts_said_twice(text, dates));
    values.extend(q_days(text));
    values.extend(limits_on_things(text));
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

/// "Limit fluids to 2 liters" gets the words of "limit to 2 liters". Anything else with a "limit"
/// before a number stays unclear.
fn limits_on_things(text: &str) -> Vec<FoundValue> {
    let mut values = Vec::new();
    for limit in LIMIT_ON.captures_iter(text) {
        let words = limit.name("limit").unwrap().range();
        let Some(amount) = VALUE.captures_at(text, words.end) else {
            continue;
        };
        let place = amount.get_match().range();
        let rest = &text[place.end..];
        let sentence = SENTENCE_BREAK
            .find(rest)
            .map_or(rest, |end| &rest[..end.start()]);
        let is_clear = place.start == words.end
            && amount.name("amount").is_some()
            && limits_in(&amount[0]).next().is_none()
            && !OTHER_IDEA.is_match(&limit["what"])
            && !CHANGES_LIMIT.is_match(sentence)
            && matches!(kind(&amount, &text[..place.start], rest), Kind::Value);
        if !is_clear {
            continue;
        }
        let Some(number) = spanish_amount(&amount[0]) else {
            continue;
        };
        let explanation = Explanation::Known {
            english: String::new(),
            spanish: format!("{} {number}", spanish_word("limit to", LIMITS)),
        };
        values.push(FoundValue {
            is_limit: true,
            ..found(words.start..place.end, ValueKind::Amount, explanation)
        });
    }
    values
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
