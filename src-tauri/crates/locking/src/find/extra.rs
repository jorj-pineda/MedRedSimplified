//! Values that `VALUE` splits into parts, but that a reader can still get a reviewed explanation for:
//! "03.04.2026", "x 7 days", and "every 12 (twelve) hours".

use std::borrow::Cow;
use std::ops::Range;

use regex::Captures;

use super::patterns::{
    AFTER_RATE, AMOUNT_NEXT, BARE_NUMBER_BEFORE, DATE_BEFORE, DATE_NEXT, DURATION, END_OF_SENTENCE,
    HOW_OFTEN_AFTER, KNOWN_RATE, LOOSE_DATE, MOMENT, NUMBER_BEFORE, NUMBER_NEXT, Q_DAY,
    RANGE_AFTER_RATE, SAID_TWICE, YEAR_DATE,
};
use super::{Explanation, FoundValue, ValueKind, overlap};
use crate::glossary::{
    FOR_A_TIME, PER_24_HOURS, PER_KILOGRAM, PERIODS, Period, RATES, UNCLEAR_DATE,
};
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

/// Explains rates such as "5 mL/hr", "5 mcg/kg/min", "1 tablet/day", and "4 g/24 hours".
///
/// A slash can also mean "before", "for", or "with", as in "500 mg/1 hour before meals" and
/// "40 mg/5 days". So a rate needs a known unit, a period without a count or 24 hours, and a known
/// text after it. `doubts` marks most other rates as unclear.
pub fn explain_rates(text: &str, values: &mut Vec<FoundValue>) {
    for rate in KNOWN_RATE.captures_iter(text) {
        let range = rate.get_match().range();
        let unit = rate.name("unit").or(rate.name("form")).unwrap().range();
        let before = text[..unit.start].chars().next_back();
        if is_moment(&rate, &text[unit.clone()])
            || before.is_some_and(|c| c.is_alphabetic() || c == '-')
            || text[..unit.start].trim_end().ends_with('/')
            || !may_end_rate(&rate, &text[range.end..])
            || (rate.name("kg").is_some() && text[unit.clone()].eq_ignore_ascii_case("kg"))
        {
            continue;
        }
        let Some((english, spanish)) = rate_explanation(&rate) else {
            continue;
        };

        // "5 mL", "5 mL/hr", and "5 mL/24" are values that hold the unit. "1" in "1 tablet" is not.
        let amount = values
            .iter()
            .position(|value| value.range.start < unit.start && unit.start < value.range.end);
        let count = rate.name("count").map(|count| count.range());
        let is_free = values.iter().enumerate().all(|(index, value)| {
            Some(index) == amount
                || !overlap(&value.range, &range)
                || Some(&value.range) == count.as_ref()
        });
        if !is_free {
            continue;
        }
        let whole = if let Some(index) = amount {
            let value = &values[index];
            let Explanation::Known {
                english: old_english,
                spanish: old_spanish,
            } = &value.explanation
            else {
                continue;
            };
            if value.kind != ValueKind::Amount
                || !old_english.is_empty()
                || value.range.end > range.end
                || value.range.end < unit.end
                || text[..value.range.start].trim_end().ends_with('/')
                || has_other_slash(&text[value.range.start..unit.start])
            {
                continue;
            }
            // "up to 5 mL/24" has the Spanish "hasta 5 mL/24".
            let in_value = &text[unit.end..value.range.end];
            let amount = old_spanish.strip_suffix(in_value).unwrap_or(old_spanish);
            let spanish = match amount {
                "" => spanish,
                amount => format!("{amount}, {spanish}"),
            };
            FoundValue {
                range: value.range.start..range.end,
                explanation: Explanation::Known { english, spanish },
                ..value.clone()
            }
        } else if matches!(&text[unit.clone()], "g" | "G" | "l" | "L" | "u" | "U") {
            // "L/day" alone can be something else.
            continue;
        } else {
            let explanation = Explanation::Known { english, spanish };
            found(range, ValueKind::Term, explanation)
        };
        values.retain(|value| !overlap(&value.range, &whole.range));
        values.push(whole);
        values.sort_by_key(|value| value.range.start);
    }
}

/// Whether the hour is more often a moment, as in "1 tablet/hour before bed" and "10 units/h s". A
/// pump or a lab result has a volume, "units/hr", "mcg/hr", "mm/hr", or a dose for each kilogram.
fn is_moment(rate: &Captures, unit: &str) -> bool {
    let Some(time) = rate.name("time") else {
        return false;
    };
    let unit = unit.to_lowercase();
    let is_flow = matches!(unit.as_str(), "ml" | "l" | "cc" | "mm" | "mcg")
        || (matches!(unit.as_str(), "unit" | "units" | "u") && time.len() > 1);
    !is_flow && rate.name("kg").is_none()
}

/// Whether the text after a rate lets it stay a rate. A period after "hr" can be a short form in the
/// middle of a sentence, as in "1 hr. after meals".
fn may_end_rate(rate: &Captures, rest: &str) -> bool {
    let is_time = rate.name("days").is_none();
    if is_time {
        let is_known = AFTER_RATE.is_match(rest) || RANGE_AFTER_RATE.is_match(rest);
        is_known && !MOMENT.is_match(rest)
    } else {
        AFTER_RATE.is_match(rest) || END_OF_SENTENCE.is_match(rest)
    }
}

/// Whether an amount is more than a number and a unit, such as "100 mg/5 mL". "1/2 mL" is not.
fn has_other_slash(amount: &str) -> bool {
    amount.match_indices('/').any(|(index, _)| {
        let before = amount[..index].trim_end();
        let after = amount[index + 1..].trim();
        !before.ends_with(|c: char| c.is_ascii_digit())
            || !after.chars().all(|c| c.is_ascii_digit())
    })
}

fn rate_explanation(rate: &Captures) -> Option<(String, String)> {
    let (english, spanish) = if rate.name("count").is_some() {
        PER_24_HOURS
    } else {
        let period = rate.name("time").or(rate.name("days"))?;
        let period = period.as_str().to_lowercase();
        let found = RATES.iter().find(|(start, ..)| period.starts_with(start))?;
        (found.1, found.2)
    };
    Some(if rate.name("kg").is_some() {
        (
            format!("{} {english}", PER_KILOGRAM.0),
            format!("{} {spanish}", PER_KILOGRAM.1),
        )
    } else {
        (english.to_string(), spanish.to_string())
    })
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
