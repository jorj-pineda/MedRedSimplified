//! Finds the parts of a text that the app cannot explain.
//!
//! Many checks look at the masked text, as `lock` does. "Take 5 mg once every 6 hours" becomes
//! "Take {1} once {2}", so that a pattern can find "once {2}". Every check returns places in the
//! original text.

use std::ops::Range;

use regex::{Captures, Regex};

use super::patterns::{
    ABOUT_A_LINE, CLOCK_TIME, COUNT_BEFORE_TERM, DAYS_A_WEEK_NEXT, KIDNEY_RESULT, NOT_HOW_OFTEN,
    ONCE_AS_WHEN, Q_WORD, RATE, REST_OF_LAB_UNIT, RUN_ON, SENTENCE_BREAK, SL, THOUSAND_IN_UNIT,
    TIME_BEFORE_VALUE, TIME_LABEL, UNCLEAR_TIME, UNEXPLAINED, UNKNOWN_SHORT_FORM, X_AFTER_VALUE,
};
use super::{Explanation, FoundValue, ValueKind, overlap};
use crate::patterns::{
    ENDS_WITH_DIGIT, LIMIT_ELSEWHERE, MONTH_AFTER_VALUE, MONTH_BEFORE_VALUE, STARTS_WITH_DIGIT,
    UNITS_PER_TIME, UNKNOWN_AMOUNT, UNKNOWN_FREQUENCY, is_part_of_number,
};

pub struct Doubt {
    pub range: Range<usize>,
    pub kind: ValueKind,
}

/// A text with the values found in it. Placeholder `{1}` in `masked` is the first value.
pub struct Reading<'a> {
    pub text: &'a str,
    pub masked: &'a MaskedText,
    pub values: &'a [FoundValue],
}

pub fn doubts(reading: &Reading) -> Vec<Doubt> {
    let amounts = [
        unknown_digits(reading),
        unknown_amounts(reading),
        split_numbers(reading),
        limits_away_from_numbers(reading),
    ];
    let terms = [
        unknown_frequencies(reading),
        run_on_words(reading),
        counts_before_terms(reading),
        not_every_day(reading),
        rates_of_values(reading),
        saline_locks(reading),
    ];
    let mut doubts = Vec::new();
    let groups = [
        (ValueKind::Amount, amounts.concat()),
        (ValueKind::Date, days_beside_months(reading)),
        (ValueKind::Term, terms.concat()),
    ];
    for (kind, ranges) in groups {
        let of_kind = ranges.into_iter().map(|range| Doubt { range, kind });
        doubts.extend(of_kind);
    }
    doubts
}

/// "Ⅳ": a digit that is not in a value.
fn unknown_digits(reading: &Reading) -> Vec<Range<usize>> {
    let digits = reading.masked.text.match_indices(char::is_numeric);
    let places = digits.map(|(start, digit)| start..start + digit.len());
    let left = places.filter(|place| !reading.masked.is_value(place.start));
    left.map(|place| reading.masked.original(place)).collect()
}

/// "A dozen", and "5 mg-2": an amount with more beside it.
fn unknown_amounts(reading: &Reading) -> Vec<Range<usize>> {
    let masked = &reading.masked.text;
    let found = UNKNOWN_AMOUNT.find_iter(masked).filter(|amount| {
        !THOUSAND_IN_UNIT.is_match(&masked[amount.start()..])
            // "Two thousand/uL".
            || masked[..amount.start()].trim_end().ends_with('}')
    });
    found
        .map(|amount| reading.masked.original(amount.range()))
        .collect()
}

/// "Take12" and ".5 mg", which are two values for one number. The range touches both of them.
fn split_numbers(reading: &Reading) -> Vec<Range<usize>> {
    let ends = reading.values.windows(2).filter_map(|pair| {
        let (first, second) = (&pair[0].range, &pair[1].range);
        let value = &reading.text[first.clone()];
        is_part_of_number(value, &reading.text[first.end..]).then_some(first.start..second.end)
    });
    ends.collect()
}

/// "Biweekly", "every meal", "EOD", "AC", and "once every 6 hours".
fn unknown_frequencies(reading: &Reading) -> Vec<Range<usize>> {
    let patterns: [&Regex; 5] = [
        &UNITS_PER_TIME,
        &UNKNOWN_FREQUENCY,
        &UNEXPLAINED,
        &UNKNOWN_SHORT_FORM,
        &UNCLEAR_TIME,
    ];
    let masked = &reading.masked.text;
    let mut ranges = Vec::new();
    for pattern in patterns {
        for found in pattern.find_iter(masked) {
            let is_when = ONCE_AS_WHEN
                .find_iter(masked)
                .any(|when| when.range().contains(&found.start()) && !found.as_str().contains('{'));
            if is_when
                || is_label_after_date(reading, &found.range())
                || is_heading_of_time(reading, &masked[found.start()..])
            {
                continue;
            }
            let mut range = found.range();
            // In "BID x 7", only the "x 7" is unclear. "3 x 7" is unclear as a whole.
            let first = reading.masked.original(range.start..range.start + 1);
            if X_AFTER_VALUE.is_match(found.as_str()) && reading.is_inside_known_term(&first) {
                range.start += "} ".len();
            }
            ranges.push(reading.masked.original(range));
        }
    }
    ranges.extend(rates(masked).map(|rate| reading.masked.original(rate)));
    ranges
}

/// The "Time" in "Date: 03/04/2026 Time: 9:00", which is not a "time" as in "3 times". In
/// "03/14/2026 time 3 per day", it can be.
fn is_label_after_date(reading: &Reading, found: &Range<usize>) -> bool {
    let before = reading.masked.original(found.start..found.start + 1);
    let is_clear_date = |value: &FoundValue| {
        value.kind == ValueKind::Date
            && value.explanation != Explanation::Unclear
            && value.range == before
    };
    let Some(label) = TIME_LABEL.captures(&reading.masked.text[found.start..]) else {
        return false;
    };
    let is_clock_time = match reading.value_in(&label) {
        Some(value) => CLOCK_TIME.is_match(&reading.text[value.range.clone()]),
        None => true,
    };
    is_clock_time && reading.values.iter().any(is_clear_date)
}

/// The heading "Time" above "10:20 AM". In "time 3 per day", it can be a "time" as in "3 times".
fn is_heading_of_time(reading: &Reading, masked: &str) -> bool {
    let heading = TIME_BEFORE_VALUE.captures(masked);
    let value = heading.and_then(|heading| reading.value_in(&heading));
    value.is_some_and(|value| CLOCK_TIME.is_match(&reading.text[value.range.clone()]))
}

/// "BIDx7days", "QHSprn", and "qDaily": a frequency that goes on without a space.
fn run_on_words(reading: &Reading) -> Vec<Range<usize>> {
    let found = RUN_ON.find_iter(reading.text);
    let found = found.chain(Q_WORD.find_iter(reading.text));
    let unknown = found.filter(|word| !NOT_HOW_OFTEN.is_match(word.as_str()));
    let ranges = unknown.map(|word| word.range());
    // "3xday" and "q6h" have an explanation.
    ranges
        .filter(|range| !reading.is_inside_known_term(range))
        .collect()
}

/// "8 hourly" and "x3 daily", where the last word alone has another meaning.
fn counts_before_terms(reading: &Reading) -> Vec<Range<usize>> {
    let found = COUNT_BEFORE_TERM.find_iter(reading.text);
    let ranges = found.map(|count| count.range());
    // Not the "5 weekly" in "2.5 weekly".
    let whole = ranges.filter(|range| !reading.text[..range.start].ends_with(['.', ',']));
    whole.collect()
}

/// The "daily" in "daily 5 days a week", which is not "todos los días", and the same for the other
/// words that mean every day.
fn not_every_day(reading: &Reading) -> Vec<Range<usize>> {
    const EVERY_DAY: [&str; 4] = [
        "todos los días",
        "cada mañana",
        "cada tarde o noche",
        "cada noche",
    ];
    let says_every_day = |value: &&FoundValue| {
        matches!(&value.explanation, Explanation::Known { spanish, .. }
            if EVERY_DAY.iter().any(|words| spanish.contains(words)))
    };
    let values = reading.values.iter().filter(says_every_day);
    let ranges = values.map(|value| value.range.clone());
    ranges
        .filter(|range| DAYS_A_WEEK_NEXT.is_match(&reading.text[range.end..]))
        .collect()
}

/// Unexplained rates inside a value that `lock` matched as one amount (such as "5 mg/m2/min" or
/// "5 mL/hr/kg"), or split across an amount ending in "/<count>" and a following period word (such
/// as "5 mL/0 hours" or "5 mL/1.5 hours").
fn rates_of_values(reading: &Reading) -> Vec<Range<usize>> {
    let amounts = reading.values.iter().filter(|value| {
        is_amount(value)
            && matches!(
                &value.explanation,
                Explanation::Known { english, .. } if english.is_empty()
            )
    });
    let mut found = Vec::new();
    for value in amounts {
        if KIDNEY_RESULT.is_match(reading.text) {
            continue;
        }
        let slice = &reading.text[value.range.start..];
        let value_len = value.range.end - value.range.start;
        for rate in RATE.find_iter(slice) {
            if rate.start() >= value_len {
                break;
            }
            let is_lab_unit = REST_OF_LAB_UNIT.is_match(&slice[rate.end()..]);
            // Do not treat a fraction before a length of time (such as "10 1/2 minutes") as a rate.
            let is_fraction_before_period = rate.end() > value_len
                && slice[rate.start()..rate.end()]
                    .split_once('/')
                    .is_some_and(|(before, _)| !before.contains(char::is_alphabetic));
            if !is_lab_unit && !is_fraction_before_period {
                let end = value.range.end.max(value.range.start + rate.end());
                found.push(value.range.start..end);
                break;
            }
        }
    }
    found
}

/// Not the "L/min" in "L/min/m2", and not "mL/min/" alone, which is the first part of an eGFR unit.
fn rates(text: &str) -> impl Iterator<Item = Range<usize>> {
    let found = RATE.find_iter(text).map(|rate| rate.range());
    found.filter(|rate| {
        let after = &text[rate.end..];
        // The match can start with other marks, as in "(mL/min/". A placeholder can hold "1.73" or "m2".
        let unit = text[rate.clone()].to_lowercase();
        let is_first_part = (unit.ends_with("l/min") || unit.ends_with("l/minute"))
            && after.trim_start().strip_prefix('/').is_some_and(|after| {
                let after = after.trim_start();
                after.is_empty() || after.starts_with(['{', '<', '>'])
            });
        !is_first_part && !REST_OF_LAB_UNIT.is_match(after)
    })
}

/// "Saline lock SL", where "SL" is not "under the tongue".
fn saline_locks(reading: &Reading) -> Vec<Range<usize>> {
    if !ABOUT_A_LINE.is_match(reading.text) {
        return Vec::new();
    }
    SL.find_iter(reading.text).map(|sl| sl.range()).collect()
}

/// "12-May" and "May 5mg": a month beside a number that is not a clear date.
fn days_beside_months(reading: &Reading) -> Vec<Range<usize>> {
    let patterns: [(&Regex, &Regex); 2] = [
        (&MONTH_BEFORE_VALUE, &STARTS_WITH_DIGIT),
        (&MONTH_AFTER_VALUE, &ENDS_WITH_DIGIT),
    ];
    let mut ranges = Vec::new();
    for (month, digit) in patterns {
        for found in month.captures_iter(&reading.masked.text) {
            let value = reading.value_in(&found);
            if value.is_some_and(|value| digit.is_match(&reading.text[value.range.clone()])) {
                ranges.push(reading.masked.original(found.get_match().range()));
            }
        }
    }
    ranges
}

/// "The maximum dose is 4 tablets": a limit that can belong to any number in its sentence.
fn limits_away_from_numbers(reading: &Reading) -> Vec<Range<usize>> {
    let amounts = reading.values.iter().filter(|value| is_amount(value));
    let amounts: Vec<Range<usize>> = amounts.map(|value| value.range.clone()).collect();
    let mut ranges = Vec::new();
    for found in LIMIT_ELSEWHERE.captures_iter(&reading.masked.text) {
        // "Limit salt to {1}" is fine when the value is "less than 2,000 mg".
        let is_fine = match reading.value_in(&found) {
            Some(value) => value.is_limit,
            None => amounts.is_empty(),
        };
        if is_fine {
            continue;
        }
        let limit = reading.masked.original(found.get_match().range());
        let sentence = sentence_around(reading.text, &limit);
        let inside = amounts.iter().filter(|amount| overlap(amount, &sentence));
        ranges.extend(inside.cloned());
        ranges.push(limit);
    }
    ranges
}

fn is_amount(value: &FoundValue) -> bool {
    value.kind == ValueKind::Amount
}

fn sentence_around(text: &str, place: &Range<usize>) -> Range<usize> {
    // The capital letter of a break can be the first one of the place.
    let breaks = SENTENCE_BREAK.find_iter(text);
    let before = breaks
        .take_while(|found| found.start() < place.start)
        .last();
    let after = SENTENCE_BREAK.find(&text[place.end..]);
    before.map_or(0, |found| found.start() + 1)
        ..after.map_or(text.len(), |found| place.end + found.start())
}

impl Reading<'_> {
    /// The value of the placeholder in the first group of a pattern.
    fn value_in(&self, found: &Captures) -> Option<&FoundValue> {
        let number: usize = found.get(1)?.as_str().parse().ok()?;
        self.values.get(number - 1)
    }

    fn is_inside_known_term(&self, range: &Range<usize>) -> bool {
        self.values.iter().any(|value| {
            value.kind == ValueKind::Term
                && value.explanation != Explanation::Unclear
                && value.range.start <= range.start
                && range.end <= value.range.end
        })
    }
}

/// Text with a placeholder such as `{1}` for each value, as `lock` makes it. It remembers where each
/// part was in the original.
#[derive(Default)]
pub struct MaskedText {
    text: String,
    pieces: Vec<Piece>,
}

struct Piece {
    masked: Range<usize>,
    original: Range<usize>,
    is_value: bool,
}

impl MaskedText {
    pub fn push_text(&mut self, text: &str, start: usize) {
        self.push(text, start..start + text.len(), false);
    }

    pub fn push_value(&mut self, number: usize, original: Range<usize>) {
        self.push(&format!("{{{number}}}"), original, true);
    }

    fn push(&mut self, text: &str, original: Range<usize>, is_value: bool) {
        let start = self.text.len();
        self.text.push_str(text);
        self.pieces.push(Piece {
            masked: start..self.text.len(),
            original,
            is_value,
        });
    }

    fn is_value(&self, index: usize) -> bool {
        let mut pieces = self.pieces.iter();
        pieces.any(|piece| piece.is_value && piece.masked.contains(&index))
    }

    /// Turns a range of the masked text into one of the original. A part of a placeholder stands for
    /// the whole value.
    fn original(&self, range: Range<usize>) -> Range<usize> {
        let touched = self.pieces.iter().filter(|p| overlap(&p.masked, &range));
        let ranges = touched.map(|piece| {
            if piece.is_value {
                return piece.original.clone();
            }
            let place = |index: usize| {
                let index = index.clamp(piece.masked.start, piece.masked.end);
                piece.original.start + index - piece.masked.start
            };
            place(range.start)..place(range.end)
        });
        ranges
            .reduce(|first, last| first.start..last.end)
            .unwrap_or(0..0)
    }
}
