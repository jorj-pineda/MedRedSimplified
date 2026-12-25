//! Finds the values in original text, for a reader that shows the text without rewriting it.
//!
//! `lock` refuses a whole segment when one part of it is unclear. Here the text stays as it is, so
//! only the unclear part loses its explanation. The patterns and the explanations are the same.

use std::ops::Range;

use regex::{Captures, Regex};

use crate::patterns::{
    A_PERIOD_ONLY, CONTINUES, COUNT_BEFORE_TERM, ENDS_WITH_DIGIT, HOW_OFTEN_NEXT, LIMIT_ELSEWHERE,
    MONTH_AFTER_VALUE, MONTH_BEFORE_VALUE, NEW_ITEM, RATE, SENTENCE_BREAK, SPLIT_NUMBER,
    STARTS_WITH_DIGIT, UNCLEAR_TIME, UNEXPLAINED_FREQUENCY, UNIT_AFTER_FLAG, UNITS_PER_TIME,
    UNKNOWN_AMOUNT, UNKNOWN_FREQUENCY, VALUE, X_AFTER_VALUE,
};
use crate::{DateOrder, Kind, explain, is_unsafe_character, kind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueKind {
    /// A number with its unit, a range, a time, or a name with a digit in it, such as SpO2.
    Amount,
    Date,
    /// How often, or another term from the glossary.
    Term,
    Medicine,
}

#[derive(Clone, PartialEq)]
pub enum Explanation {
    /// Reviewed text for each language. It is empty when the value needs no explanation.
    Known { english: String, spanish: String },
    /// The app cannot explain this part, and the interface must say so.
    Unclear,
}

#[derive(Clone)]
pub struct FoundValue {
    /// Where the value is in its line, in bytes.
    pub range: Range<usize>,
    pub kind: ValueKind,
    pub explanation: Explanation,
    /// Has a limit such as "more than" in it.
    is_limit: bool,
}

/// Finds the values in each line. `dates` comes from `DateOrder::of_document`.
///
/// A value that seems to continue on the next line is unclear on both lines. It has no explanation,
/// because the two lines can belong to different columns.
pub fn find_values(lines: &[String], dates: Option<DateOrder>) -> Vec<Vec<FoundValue>> {
    let mut found: Vec<_> = lines.iter().map(|line| find_in(line, dates)).collect();

    let mut doubts: Vec<Vec<(Range<usize>, ValueKind)>> = vec![Vec::new(); lines.len()];
    for index in 1..lines.len() {
        let (first, second) = (index - 1, index);
        if NEW_ITEM.is_match(&lines[second]) {
            continue;
        }
        for space in spaces_between(&lines[first], &lines[second]) {
            let joined = format!("{}{space}{}", lines[first], lines[second]);
            let (end, start) = (lines[first].len(), lines[first].len() + space.len());
            let continues = CONTINUES.is_match(&lines[second]);
            for value in find_in(&joined, dates) {
                if is_number_above_unit(&value, &joined, &lines[second]) {
                    continue;
                }
                let is_unclear = value.explanation == Explanation::Unclear;
                let range = value.range;
                if range.start < end && range.end > start {
                    doubts[first].push((range.start..end, value.kind));
                    doubts[second].push((0..range.end - start, value.kind));
                    continue;
                }
                let (line, own) = if range.start < end {
                    (first, range.start..range.end.min(end))
                } else {
                    (second, range.start.max(start) - start..range.end - start)
                };
                let is_new = !found[line].iter().any(|v| overlap(&v.range, &own));
                if is_new || (is_unclear && continues) {
                    doubts[line].push((own, value.kind));
                }
            }
        }
    }

    for ((line, values), doubts) in lines.iter().zip(&mut found).zip(doubts) {
        for (doubt, kind) in doubts {
            // A bracket or a dash alone is not a part of a value.
            if line[doubt.clone()].contains(char::is_alphanumeric) {
                mark_unclear(values, doubt, kind);
            }
        }
        if line.contains(is_unsafe_character) || line.contains(['{', '}']) {
            for value in values.iter_mut() {
                value.explanation = Explanation::Unclear;
            }
        }
        values.sort_by_key(|value| value.range.start);
    }
    found
}

/// What can be between two lines when one value covers both. "Twice-" and "daily" have nothing.
fn spaces_between(first: &str, second: &str) -> &'static [&'static str] {
    if first.ends_with(['-', '–', '—', '/'])
        || (SPLIT_NUMBER.is_match(first) && STARTS_WITH_DIGIT.is_match(second))
    {
        &[" ", ""]
    } else {
        &[" "]
    }
}

/// "104" on one line and "mg/dL" alone on the next are two cells of a table. Each one is shown as it
/// is and has no explanation, so a doubt would only hide the real ones.
fn is_number_above_unit(value: &FoundValue, joined: &str, second: &str) -> bool {
    value.range == (0..joined.len())
        && value.kind == ValueKind::Amount
        && has_nothing_to_explain(value)
        && !second.starts_with(|c: char| c.is_ascii_digit())
}

fn has_nothing_to_explain(value: &FoundValue) -> bool {
    matches!(&value.explanation, Explanation::Known { english, spanish }
        if english.is_empty() && spanish.is_empty())
}

fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// Replaces every value that touches `range` with one unclear value.
fn mark_unclear(values: &mut Vec<FoundValue>, mut range: Range<usize>, mut kind: ValueKind) {
    if let Some(first) = values.iter().find(|value| overlap(&value.range, &range)) {
        kind = first.kind;
    }
    values.retain(|value| {
        let touches = overlap(&value.range, &range);
        if touches {
            range.start = range.start.min(value.range.start);
            range.end = range.end.max(value.range.end);
        }
        !touches
    });
    values.push(FoundValue {
        range,
        kind,
        explanation: Explanation::Unclear,
        is_limit: false,
    });
}

/// Finds the values in one text, without a look at the lines around it.
fn find_in(text: &str, dates: Option<DateOrder>) -> Vec<FoundValue> {
    // Braces would look like placeholders. `find_values` marks every value on such a line.
    let text = &text.replace('{', "(").replace('}', ")");
    let mut values = Vec::new();
    let mut masked = MaskedText::default();
    let mut end = 0;
    for found in VALUE.captures_iter(text) {
        let place = found.get_match();
        let (before, next) = (&text[..place.start()], &text[place.end()..]);
        let Some(value) = found_value(&found, before, next, dates) else {
            continue;
        };
        masked.push_text(&text[end..place.start()], end);
        let value_end = value.range.end;
        masked.push_value(values.len() + 1, value.range.clone());
        values.push(value);
        end = value_end;
    }
    masked.push_text(&text[end..], end);

    for (doubt, kind) in doubts(text, &masked, &values) {
        mark_unclear(&mut values, whole_words(text, doubt), kind);
    }
    values.sort_by_key(|value| value.range.start);
    values
}

/// Returns nothing for text that only looks like a value.
fn found_value(
    found: &Captures,
    before: &str,
    next: &str,
    dates: Option<DateOrder>,
) -> Option<FoundValue> {
    let has = |group: &str| found.name(group).is_some();
    let is_term = has("terms") || has("per");
    let is_clear = match kind(found, before, next) {
        // `lock` lets the model translate "a day" in "1 tablet by mouth a day".
        Kind::PlainText
            if has("per") && HOW_OFTEN_NEXT.is_match(next) && !A_PERIOD_ONLY.is_match(before) =>
        {
            false
        }
        Kind::PlainText => return None,
        Kind::Unclear(_) => false,
        Kind::Value => {
            // "Bi-weekly" is not "weekly", and "x3" can say how often.
            let is_part_of_word = is_term
                && before
                    .strip_suffix('-')
                    .is_some_and(|word| word.ends_with(char::is_alphabetic));
            let is_times = has("word") && found[0].starts_with(['x', 'X']);
            !is_part_of_word && !is_times && (is_term || rates(&found[0]).next().is_none())
        }
    };
    let value = explain(found, dates);
    let mut range = found.get_match().range();
    // In "11.6 L g/dL", the "L" is the flag for a low result and not a liter.
    if found[0].ends_with(" L") && UNIT_AFTER_FLAG.is_match(next) {
        range.end -= " L".len();
    }
    Some(FoundValue {
        range,
        kind: if is_term {
            ValueKind::Term
        } else if has("date") || has("short_date") || has("month_date") {
            ValueKind::Date
        } else if has("drug") {
            ValueKind::Medicine
        } else {
            ValueKind::Amount
        },
        explanation: if is_clear {
            Explanation::Known {
                english: value.english,
                spanish: value.spanish,
            }
        } else {
            Explanation::Unclear
        },
        is_limit: value.is_limit,
    })
}

/// Rates such as "mL/hr". Not the "mL/min" in "mL/min/1.73 m2", which is a lab unit.
fn rates(text: &str) -> impl Iterator<Item = Range<usize>> {
    let found = RATE.find_iter(text).map(|rate| rate.range());
    found.filter(|rate| !text[rate.end..].trim_start().starts_with('/'))
}

/// The parts that `lock` would refuse after it has masked the values, and frequencies that it leaves
/// to the model.
fn doubts(
    text: &str,
    masked: &MaskedText,
    values: &[FoundValue],
) -> Vec<(Range<usize>, ValueKind)> {
    // These are places in the masked text.
    let mut found_masked: Vec<(Range<usize>, ValueKind)> = Vec::new();
    let mut add = |range, kind| found_masked.push((range, kind));

    for (index, digit) in masked.text.match_indices(char::is_numeric) {
        if !masked.is_value(index) {
            add(index..index + digit.len(), ValueKind::Amount);
        }
    }
    for found in UNKNOWN_AMOUNT.find_iter(&masked.text) {
        add(found.range(), ValueKind::Amount);
    }
    let frequencies: [&Regex; 4] = [
        &UNITS_PER_TIME,
        &UNKNOWN_FREQUENCY,
        &UNEXPLAINED_FREQUENCY,
        &UNCLEAR_TIME,
    ];
    for pattern in frequencies {
        for found in pattern.find_iter(&masked.text) {
            let mut range = found.range();
            // In "BID x 7 days", only the "x 7" is unclear. "3 x 7" is unclear as a whole.
            let is_after_term = X_AFTER_VALUE.is_match(found.as_str())
                && values.iter().any(|value| {
                    value.kind == ValueKind::Term
                        && value.explanation != Explanation::Unclear
                        && overlap(&value.range, &masked.original(range.start..range.start + 1))
                });
            if is_after_term {
                range.start += "} ".len();
            }
            add(range, ValueKind::Term);
        }
    }
    for rate in rates(&masked.text) {
        add(rate, ValueKind::Term);
    }

    let value_of = |found: &Captures| {
        let number: Option<usize> = found.get(1)?.as_str().parse().ok();
        values.get(number? - 1)
    };
    let beside_month: [(&Regex, &Regex); 2] = [
        (&MONTH_BEFORE_VALUE, &STARTS_WITH_DIGIT),
        (&MONTH_AFTER_VALUE, &ENDS_WITH_DIGIT),
    ];
    for (month, digit) in beside_month {
        for found in month.captures_iter(&masked.text) {
            if value_of(&found).is_some_and(|value| digit.is_match(&text[value.range.clone()])) {
                add(found.get_match().range(), ValueKind::Date);
            }
        }
    }
    let amounts: Vec<Range<usize>> = values
        .iter()
        .filter(|value| value.kind == ValueKind::Amount)
        .map(|value| value.range.clone())
        .collect();
    let mut limited = Vec::new();
    for found in LIMIT_ELSEWHERE.captures_iter(&masked.text) {
        let range = found.get_match().range();
        let has_limit = match value_of(&found) {
            Some(value) => value.is_limit,
            None => amounts.is_empty(),
        };
        if has_limit {
            continue;
        }
        // The limit in "the maximum dose is 4 tablets" can belong to any number beside it.
        let sentence = sentence_around(text, masked.original(range.clone()));
        let inside = amounts.iter().filter(|amount| overlap(amount, &sentence));
        limited.extend(inside.map(|amount| (amount.clone(), ValueKind::Amount)));
        add(range, ValueKind::Amount);
    }

    let mut doubts: Vec<(Range<usize>, ValueKind)> = found_masked
        .into_iter()
        .map(|(range, kind)| (masked.original(range), kind))
        .collect();
    doubts.extend(limited);
    for found in COUNT_BEFORE_TERM.find_iter(text) {
        doubts.push((found.range(), ValueKind::Term));
    }
    doubts
}

fn sentence_around(text: &str, place: Range<usize>) -> Range<usize> {
    let before = SENTENCE_BREAK.find_iter(&text[..place.start]).last();
    let after = SENTENCE_BREAK.find(&text[place.end..]);
    before.map_or(0, |found| found.start() + 1)
        ..after.map_or(text.len(), |found| place.end + found.start())
}

/// Extends a range that ends inside a word, such as "2 g/d" in "2 g/day".
fn whole_words(text: &str, range: Range<usize>) -> Range<usize> {
    let before = text[..range.start].trim_end_matches(char::is_alphanumeric);
    let after = text[range.end..].trim_start_matches(char::is_alphanumeric);
    before.len()..text.len() - after.len()
}

/// Text with a placeholder such as `{1}` for each value, as `lock` makes it. It remembers where each
/// part was in the original.
#[derive(Default)]
struct MaskedText {
    text: String,
    pieces: Vec<Piece>,
}

struct Piece {
    masked: Range<usize>,
    original: Range<usize>,
    is_value: bool,
}

impl MaskedText {
    fn push_text(&mut self, text: &str, start: usize) {
        self.push(text, start..start + text.len(), false);
    }

    fn push_value(&mut self, number: usize, original: Range<usize>) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LeaveOriginal, glossary, lock};
    use std::path::Path;

    const UNCLEAR: &str = "unclear";

    /// Each value of each line with its Spanish explanation, or `UNCLEAR`.
    fn spanish(lines: &[&str]) -> Vec<Vec<(String, String)>> {
        let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        let dates = DateOrder::of_document(&lines.join("\n"));
        let found = find_values(&lines, dates).into_iter().zip(&lines);
        let of_line = |(values, line): (Vec<FoundValue>, &String)| {
            let text = |value: FoundValue| match value.explanation {
                Explanation::Known { spanish, .. } => (line[value.range].to_string(), spanish),
                Explanation::Unclear => (line[value.range].to_string(), UNCLEAR.to_string()),
            };
            values.into_iter().map(text).collect()
        };
        found.map(of_line).collect()
    }

    fn check(cases: &[(&str, &[(&str, &str)])]) {
        let mut wrong = Vec::new();
        for (line, expected) in cases {
            let found = spanish(&[line]).remove(0);
            let is_same = found.len() == expected.len()
                && found
                    .iter()
                    .zip(*expected)
                    .all(|(a, b)| a.0 == b.0 && a.1 == b.1);
            if !is_same {
                wrong.push((line, found));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Invented sentences from the tests of this workspace.
    fn sentences() -> Vec<String> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |path: &str| std::fs::read_to_string(folder.join(path)).unwrap();
        let mut lines: Vec<String> = Vec::new();
        for name in ["discharge-summary", "lab-report"] {
            let text = read(&format!("../../../tests/fixtures/{name}.txt"));
            lines.extend(text.lines().map(str::to_string));
        }
        for name in ["right-translations", "wrong-translations"] {
            let text = read(&format!("tests/{name}.txt"));
            let english = text.lines().filter_map(|line| line.split_once(" | "));
            lines.extend(english.map(|(english, _)| english.to_string()));
        }
        let text = read("tests/false-alarms.txt");
        let english = text.lines().filter_map(|line| line.strip_prefix("= "));
        lines.extend(english.map(str::to_string));
        // Every quoted text in the other tests, which hold most of the hard cases.
        static QUOTED: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r#""([A-Z0-9][^"\\\n]* [^"\\\n]*)""#).unwrap());
        for path in ["tests/locking.rs", "src/tests.rs"] {
            let text = read(path);
            let quoted = QUOTED
                .captures_iter(&text)
                .map(|found| found[1].to_string());
            lines.extend(quoted.filter(|text| !text.contains(['{', '}'])));
        }
        let single_spaces = |line: &String| line.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut lines: Vec<String> = lines.iter().map(single_spaces).collect();
        lines.sort();
        lines.dedup();
        assert!(lines.len() > 500, "{}", lines.len());
        lines
    }

    #[test]
    fn agrees_with_lock_on_every_test_sentence() {
        let mut wrong = Vec::new();
        for line in sentences() {
            let found = find_values(std::slice::from_ref(&line), None).remove(0);
            let has_unclear = found.iter().any(|v| v.explanation == Explanation::Unclear);
            match lock(&line, None) {
                Err(LeaveOriginal::UnknownNumber | LeaveOriginal::UnknownFrequency) => {
                    if !has_unclear {
                        wrong.push(format!("not marked: {line}"));
                    }
                }
                Err(_) => {}
                Ok(locked) => {
                    for value in found {
                        let source = &line[value.range];
                        let Explanation::Known { english, spanish } = value.explanation else {
                            continue;
                        };
                        let is_same = locked.values.iter().any(|locked| {
                            locked.source.trim_end_matches(" L") == source
                                && locked.english == english
                                && locked.spanish == spanish
                        });
                        if !is_same {
                            wrong.push(format!("{source} in {line}"));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// "Once" is Spanish for eleven, so no English frequency can stay without a word about it.
    #[test]
    fn leaves_no_frequency_without_an_explanation_or_a_mark() {
        let mut lines = sentences();
        // At least one text for each entry in the glossary, alone and in a sentence.
        let terms = "P.O.|PO|S.L.|SL|B.I.D.|BID|T.I.D.|TID|Q.I.D.|QID|Q.H.S.|QHS|Q.O.D.|QOD|Q.D.|QD|QAM|QPM\
            |P.R.N.|PRN|as needed|if necessary|when required|once daily|once a day|once-daily|once per day\
            |twice daily|twice a day|twice-daily|every other day|once weekly|once a week|twice weekly\
            |twice per week|once monthly|once a month|every hour|each hour|hourly|every day|each day|daily\
            |every week|weekly|every month|monthly|every morning|each morning|every night|each evening\
            |nightly|at bedtime|NSAIDs|NSAID|every 6 hours|every 4 to 6 hours|every one hour|q6h|q 8 hrs\
            |q4-6h|every 30 minutes|q15min|every 2 days|q2d|every 3 weeks|q3wks|q2w|every 6 months\
            |3 times a day|3x daily|three times per week|1 time a month|2 x weekly|3 times each day|4x/day\
            |biweekly|bi-weekly|semi-weekly|bimonthly|fortnightly|3 times per hour|once every 6 hours|once\
            |once or twice|twice|thrice|thrice weekly|q12|q|BIW|TIW|MWF|M/W/F|T/Th|every few hours\
            |every couple of days|every second day|every third day|every year|every minute\
            |every afternoon|each time|every 6|x3 daily|5 x daily|per hour|per day|per week|a day|a week\
            |every|every meal|each meal|every Monday|yearly|qwk|qAC|BIDAC|h.s.|HS|OD|AC|3 times\
            |5 mL/hr|10 units/hr|1 tablet/day|2 g/day|5 mcg/kg/min|units/24 hours";
        for term in terms.split('|') {
            lines.push(term.to_string());
            lines.push(format!("Take 1 tablet {term} for pain."));
            lines.push(format!("TAKE 1 TABLET {}", term.to_uppercase()));
        }
        let all = lines.join("\n");
        let mut patterns: Vec<&str> = glossary::TERMS.iter().map(|term| term.pattern).collect();
        patterns.extend(glossary::PERIODS.iter().map(|period| period.pattern));
        patterns.extend(glossary::TIMES_PER.iter().map(|(pattern, _)| *pattern));
        for pattern in patterns {
            let pattern = Regex::new(&format!(r"(?i)\b(?:{pattern})")).unwrap();
            assert!(pattern.is_match(&all), "add a text for {pattern}");
        }

        let left_over = Regex::new(
            r"(?i)\b(?:once|twice|thrice|every|hourly|daily|nightly|(?:\w+-?)?weekly|(?:bi)?monthly|yearly|fortnightly|q ?\d*[dhw]?|[BTQ]ID|QOD|QHS|QAM|QPM|PRN|PO|SL|BIW|TIW|\d+x)\b|/ ?(?:hr|h|day|min)\b(?:[^/]|$)",
        )
        .unwrap();
        // "PO" is also a part of an address.
        let address = Regex::new(r"(?i)\bP\.?O\.? Box\b").unwrap();
        let mut wrong = Vec::new();
        for line in lines {
            let mut rest = String::new();
            let mut end = 0;
            for value in find_values(std::slice::from_ref(&line), None).remove(0) {
                rest.push_str(&line[end..value.range.start]);
                rest.push('#');
                end = value.range.end;
                let is_bare = value.kind == ValueKind::Term
                    && matches!(&value.explanation, Explanation::Known { spanish, .. } if spanish.is_empty());
                if is_bare {
                    wrong.push(format!("no Spanish: {line}"));
                }
            }
            rest.push_str(&line[end..]);
            if left_over.is_match(&address.replace_all(&rest, "")) {
                wrong.push(format!("left over: {line} -> {rest}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn keeps_the_clear_parts_beside_an_unclear_one() {
        check(&[
            (
                "Take 1 tablet TID AC.",
                &[("1", ""), ("TID", "tres veces al día"), ("AC", UNCLEAR)],
            ),
            (
                "Give 5 mL/hr, then 10 units/hr and 5 mg BID.",
                &[
                    ("5 mL/hr", UNCLEAR),
                    ("10", ""),
                    ("units/hr", UNCLEAR),
                    ("5 mg", ""),
                    ("BID", "dos veces al día"),
                ],
            ),
            (
                "Take 1/2 tablet daily. The maximum dose is 4 tablets. Use it for 7 days.",
                &[
                    ("1/2", ""),
                    ("daily", "todos los días"),
                    ("maximum", UNCLEAR),
                    ("4", UNCLEAR),
                    ("7", ""),
                ],
            ),
            (
                "Take 1 tablet once every 6 hours or 2 g/day.",
                &[
                    ("1", ""),
                    ("once every 6 hours", UNCLEAR),
                    ("2 g/day", UNCLEAR),
                ],
            ),
            (
                "Take 1 capsule PO QID x 7d.",
                &[
                    ("1", ""),
                    ("PO QID", "por la boca, cuatro veces al día"),
                    ("x 7d", UNCLEAR),
                ],
            ),
            ("Take x3 daily.", &[("x3 daily", UNCLEAR)]),
            ("Take bi-weekly.", &[("weekly", UNCLEAR)]),
            ("Every day except Sunday.", &[("Every day except", UNCLEAR)]),
        ]);
    }

    #[test]
    fn keeps_lab_results_as_written() {
        check(&[
            (
                "Hemoglobin 11.6 L g/dL 12.0-15.5",
                &[("11.6", ""), ("12.0-15.5", "")],
            ),
            (
                "eGFR >60 mL/min/1.73 m2 >59",
                &[(">60 mL/min/1.73 m2", ""), (">59", "")],
            ),
            ("WBC 11.8 x10³/uL", &[("11.8 x10³/uL", "")]),
            ("Drink 2 L a day.", &[("2 L", ""), ("a day", "al día")]),
        ]);
    }

    #[test]
    fn labels_the_order_of_a_date_or_says_that_it_is_unclear() {
        let clear = spanish(&["Seen 03/04/2026", "Return 03/16/2026"]);
        assert_eq!(clear[0][0].1, "mes/día/año");
        assert_eq!(clear[1][0].1, "mes/día/año");
        let day_first = spanish(&["Seen 03/04/2026", "Return 16/03/2026"]);
        assert_eq!(day_first[0][0].1, "día/mes/año");
        for lines in [
            &["Seen 03/04/2026"][..],
            &["Seen 03/04/2026", "Return 03/16/2026", "Born 16/03/1950"],
        ] {
            assert_eq!(spanish(lines)[0][0].1, glossary::UNCLEAR_DATE.1);
        }
    }

    #[test]
    fn withholds_every_explanation_on_a_line_it_could_not_read() {
        for line in [
            "Take 5\u{FFFD} mg BID",
            "\u{FFFD}",
            "Take {1} BID 03/16/2026",
        ] {
            let found = spanish(&["Take 1 tablet BID.", line, "Take 1 tablet TID."]);
            assert!(found[1].iter().all(|(_, text)| text == UNCLEAR), "{line}");
            assert_eq!(found[0][1].1, "dos veces al día", "{line}");
            assert_eq!(found[2][1].1, "tres veces al día", "{line}");
        }
    }

    #[test]
    fn never_explains_a_value_across_two_lines() {
        for (first, second) in [
            ("Take twice", "a day"),
            ("Take 1 tablet every", "6 hours"),
            ("Take 1 tablet once", "daily"),
            ("Take 1 tablet twice-", "daily"),
            ("Take up to", "3 times a day"),
            ("Take 3 times", "a day"),
            ("Do not take more than", "4 tablets"),
            ("The normal range is 4.0-", "11.0"),
            ("Return March 7,", "2026"),
            ("Return 03/04/", "2026"),
            ("Take 0.", "5 mg"),
            ("Take 500", "mg with food"),
            ("Give 10 units/", "hr"),
            ("TAKE TWICE", "A DAY"),
        ] {
            let found = spanish(&[first, second]);
            let last = found[0].last();
            assert!(
                last.is_some_and(|(_, text)| text == UNCLEAR),
                "{first} / {second}: {found:?}"
            );
            let next = found[1].first();
            assert!(
                next.is_some_and(|(_, text)| text == UNCLEAR),
                "{first} / {second}: {found:?}"
            );
        }
        // The next line can change what the words mean.
        let found = spanish(&["Take 1 tablet a day", "or two before surgery."]);
        assert_eq!(found[0][1].1, UNCLEAR);
        let found = spanish(&["Take 1 tablet", "a day."]);
        assert_eq!(found[1][0].1, UNCLEAR);
    }

    #[test]
    fn keeps_separate_lines_apart() {
        let cells = [
            "Sodium",
            "139",
            "mmol/L",
            "135-145",
            "\u{2611}",
            "BID",
            "Potassium",
        ];
        let found = spanish(&cells);
        assert_eq!(found[1], [("139".to_string(), String::new())]);
        assert_eq!(found[3], [("135-145".to_string(), String::new())]);
        assert_eq!(found[5][0].1, "dos veces al día");
        let found = spanish(&["Take 1 tablet a day", "Metoprolol 25 mg BID"]);
        assert_eq!(found[0][1].1, "al día");
        assert_eq!(found[1][2].1, "dos veces al día");
        let found = spanish(&["- Aspirin 81 mg daily", "- Ticagrelor 90 mg BID"]);
        assert_eq!(found[0][2].1, "todos los días");
        assert_eq!(found[1][0].1, "");
    }
}
