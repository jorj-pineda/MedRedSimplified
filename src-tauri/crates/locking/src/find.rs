//! Finds the values in original text, for a reader that shows the text without rewriting it.
//!
//! `lock` refuses a whole segment when one part of it is unclear. Here the text stays as it is, so
//! only the unclear part loses its explanation. The patterns and the explanations are the same.

mod doubts;
mod extra;
mod patterns;
#[cfg(test)]
mod tests;

use std::ops::Range;

use regex::Captures;

use crate::patterns::{
    HOW_OFTEN_NEXT, STARTS_WITH_DIGIT, VALUE, can_start_in_name, may_be_nitro_bid,
};
use crate::{DateOrder, Kind, explain, is_unsafe_character, kind};
use doubts::{MaskedText, Reading, doubts};
use extra::{explain_rates, extra_values, plain_dates};
use patterns::{
    A_PERIOD_ONLY, AMOUNT_NEXT, CONTINUES, CONTINUES_RATE, HAS_PERIOD, KIDNEY_RESULT,
    LIMIT_NEEDS_MORE, NEEDS_MORE, NEW_ITEM, NUMBER_AND_PERIOD, SPLIT_NUMBER, STARTS_WITH_NUMBER,
    STARTS_WITH_POWER, UNIT_AFTER_FLAG, YEAR_LAST,
};

/// A line of original text.
pub struct TextLine {
    pub text: String,
    /// Where a new column starts, in bytes. A row of a table is one line with several columns.
    pub columns: Vec<usize>,
}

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

impl FoundValue {
    /// "5 mL/hr" has the explanation "per hour". No other explanation starts like this.
    fn is_rate(&self) -> bool {
        matches!(&self.explanation, Explanation::Known { english, .. } if english.starts_with("per "))
    }
}

/// One column of one line. Most lines have one cell.
struct Cell<'a> {
    text: &'a str,
    line: usize,
    /// Where the cell starts in its line.
    start: usize,
    values: Vec<FoundValue>,
}

/// Finds the values in each line of a whole document.
///
/// A value that seems to go on in the next column or on the next line is unclear in both places. It
/// has no explanation, because the two texts may not belong together.
pub fn find_values(lines: &[TextLine]) -> Vec<Vec<FoundValue>> {
    let mut cells = cells(lines);
    let texts: Vec<_> = cells.iter().map(|cell| plain_dates(cell.text)).collect();
    let dates = DateOrder::of_document(&texts.join("\n"));
    for cell in &mut cells {
        cell.values = find_in(cell.text, dates);
    }

    let mut doubts = terms_below_open_columns(&cells);
    let mut results = Vec::new();
    for (first, second) in neighbors(&cells) {
        match compare(&cells[first], &cells[second], dates) {
            Together::Doubts(in_first, in_second) => {
                doubts.extend(in_first.into_iter().map(|doubt| (first, doubt)));
                doubts.extend(in_second.into_iter().map(|doubt| (second, doubt)));
            }
            Together::ResultAndUnit(value) => results.push((cells[first].line, value)),
        }
    }
    for (cell, (range, kind)) in doubts {
        // A bracket or a dash alone is not a part of a value.
        if cells[cell].text[range.clone()].contains(char::is_alphanumeric) {
            mark_unclear(&mut cells[cell].values, range, kind);
        }
    }

    let mut found: Vec<Vec<FoundValue>> = lines.iter().map(|_| Vec::new()).collect();
    for cell in cells {
        found[cell.line].extend(cell.values.into_iter().map(|mut value| {
            value.range = value.range.start + cell.start..value.range.end + cell.start;
            value
        }));
    }
    for (line, result) in results {
        let is_clear = |value: &FoundValue| value.explanation != Explanation::Unclear;
        let mut parts = found[line].iter();
        if parts.all(|part| is_clear(part) || !overlap(&part.range, &result.range)) {
            found[line].retain(|part| !overlap(&part.range, &result.range));
            found[line].push(result);
        }
    }
    for (line, values) in lines.iter().zip(&mut found) {
        if line.text.contains(is_unsafe_character) || line.text.contains(['{', '}']) {
            for value in values.iter_mut() {
                value.explanation = Explanation::Unclear;
            }
        }
        values.sort_by_key(|value| value.range.start);
    }
    found
}

fn cells(lines: &[TextLine]) -> Vec<Cell<'_>> {
    let mut cells = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        let starts = std::iter::once(0).chain(line.columns.iter().copied());
        let ends = line.columns.iter().copied().chain([line.text.len()]);
        for (start, end) in starts.zip(ends) {
            cells.push(Cell {
                text: line.text[start..end].trim_end(),
                line: number,
                start,
                values: Vec::new(),
            });
        }
    }
    cells
}

/// Pairs of cells where a value could go on: one after the other, and the same column of the next
/// line. A line without words does not count, such as the check box beside an instruction with two
/// lines.
fn neighbors(cells: &[Cell]) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize)> = (1..cells.len()).map(|cell| (cell - 1, cell)).collect();
    let mut start = 0;
    let mut above = 0..0;
    for line in cells.chunk_by(|a, b| a.line == b.line) {
        let here = start..start + line.len();
        start = here.end;
        if !line
            .iter()
            .any(|cell| cell.text.contains(char::is_alphanumeric))
        {
            continue;
        }
        if !above.is_empty() {
            pairs.push((above.end - 1, here.start));
            pairs.extend(above.zip(here.clone()));
        }
        above = here;
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// How many lines below an open column "daily" can be.
const FARTHEST_REST: usize = 3;

/// "Twice" can end the middle column of one line, and "daily" can be the only text of a line below.
/// Nothing shows which column "daily" belongs to, so it is unclear at the start of any column. The
/// PDF can store other short cells between the two, such as "PO" or the number of refills.
fn terms_below_open_columns(cells: &[Cell]) -> Vec<(usize, Place)> {
    let mut doubts = Vec::new();
    let mut lines_left = 0;
    let mut first = 0;
    for line in cells.chunk_by(|a, b| a.line == b.line) {
        let mut has_rest = false;
        for (index, cell) in (first..).zip(line) {
            let term = cell.values.first().filter(|value| {
                lines_left > 0 && value.kind == ValueKind::Term && value.range.start == 0
            });
            if let Some(term) = term {
                doubts.push((index, (term.range.clone(), term.kind)));
                has_rest |= HAS_PERIOD.is_match(&cell.text[term.range.clone()]);
            }
        }
        first += line.len();
        let words: usize = line.iter().map(|cell| cell.text.split(' ').count()).sum();
        lines_left = if line.iter().any(needs_more) {
            FARTHEST_REST
        } else if has_rest || words > 2 {
            0
        } else {
            lines_left.saturating_sub(1)
        };
    }
    doubts
}

fn needs_more(cell: &Cell) -> bool {
    let end = cell.text.trim_end_matches(['-', '–', '—']).len();
    if LIMIT_NEEDS_MORE.is_match(&cell.text[..end]) {
        return true;
    }
    cell.values.last().is_some_and(|value| {
        value.explanation == Explanation::Unclear
            && value.range.end >= end
            && NEEDS_MORE.is_match(&cell.text[..end])
    })
}

/// What two neighboring cells show when they are read as one text.
enum Together {
    /// The parts of each cell that are unclear.
    Doubts(Vec<Place>, Vec<Place>),
    /// "4.21" and "10^6/uL" in one row of a lab table. The range is in the line.
    ResultAndUnit(FoundValue),
}

type Place = (Range<usize>, ValueKind);

fn compare(first: &Cell, second: &Cell, dates: Option<DateOrder>) -> Together {
    let (mut in_first, mut in_second) = (Vec::new(), Vec::new());
    if NEW_ITEM.is_match(second.text) {
        return Together::Doubts(in_first, in_second);
    }
    let continues = CONTINUES.is_match(second.text);
    for space in spaces_between(first.text, second.text) {
        let joined = format!("{}{space}{}", first.text, second.text);
        let (end, start) = (first.text.len(), first.text.len() + space.len());
        // The comma in "on 03/16/2026," and "10:00 AM" ends a phrase. It is not in a number.
        if space.is_empty()
            && first.text.ends_with(',')
            && !VALUE
                .find_iter(&joined)
                .any(|value| value.start() < end && value.end() > start)
        {
            continue;
        }
        for value in find_in(&joined, dates) {
            let range = value.range.clone();
            if range.start < end && range.end > start {
                if is_result_and_unit(&value, &joined, second.text) {
                    // In a column of its own, "L" is the flag for a low result.
                    if first.line == second.line && second.text != "L" {
                        let in_line = first.start + range.start..second.start + range.end - start;
                        return Together::ResultAndUnit(FoundValue {
                            range: in_line,
                            ..value
                        });
                    }
                } else if !NUMBER_AND_PERIOD.is_match(&joined[range.clone()])
                    && !are_two_terms(&value, first, second, start)
                {
                    in_first.push((range.start..end, value.kind));
                    in_second.push((0..range.end - start, value.kind));
                }
                continue;
            }
            let (cell, places, own) = if range.start < end {
                (first, &mut in_first, range.start..range.end.min(end))
            } else {
                let own = range.start.max(start) - start..range.end - start;
                (second, &mut in_second, own)
            };
            // The other cell can change what the words mean, as in "a day" and "or two before".
            let is_new = !cell.values.iter().any(|v| overlap(&v.range, &own));
            // "500 mg/day" can go on with "1, then 250 mg/day".
            let is_rate = range.start < end
                && CONTINUES_RATE.is_match(second.text)
                && cell
                    .values
                    .iter()
                    .any(|v| overlap(&v.range, &own) && v.is_rate());
            if is_new || (value.explanation == Explanation::Unclear && (continues || is_rate)) {
                places.push((own, value.kind));
            }
        }
    }
    Together::Doubts(in_first, in_second)
}

/// What can be between two cells when one value covers both. "Twice-" and "daily" have nothing.
fn spaces_between(first: &str, second: &str) -> &'static [&'static str] {
    if first.ends_with(['-', '–', '—', '/'])
        || (SPLIT_NUMBER.is_match(first) && STARTS_WITH_DIGIT.is_match(second))
    {
        &[" ", ""]
    } else {
        &[" "]
    }
}

/// "104" and "mg/dL" are two cells of a table. Each one is shown as it is and has no explanation, so
/// a doubt would only hide the real ones.
fn is_result_and_unit(value: &FoundValue, joined: &str, second: &str) -> bool {
    let has_no_explanation = matches!(&value.explanation, Explanation::Known { english, spanish }
        if english.is_empty() && spanish.is_empty());
    value.kind == ValueKind::Amount
        && (value.range.end == joined.len() || KIDNEY_RESULT.is_match(joined))
        && has_no_explanation
        && (!STARTS_WITH_NUMBER.is_match(second) || STARTS_WITH_POWER.is_match(second))
}

/// "PO" and "BID" each have a whole explanation, and together they mean nothing else.
fn are_two_terms(joined: &FoundValue, first: &Cell, second: &Cell, start: usize) -> bool {
    let (Some(a), Some(b)) = (first.values.last(), second.values.first()) else {
        return false;
    };
    let is_split = a.range == (joined.range.start..first.text.len())
        && b.range == (0..joined.range.end - start);
    match (&a.explanation, &b.explanation, &joined.explanation) {
        (
            Explanation::Known { spanish: a, .. },
            Explanation::Known { spanish: b, .. },
            Explanation::Known { spanish, .. },
        ) => is_split && *spanish == format!("{a}, {b}"),
        _ => false,
    }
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

/// Finds the values in one text, without a look at the texts around it.
fn find_in(text: &str, dates: Option<DateOrder>) -> Vec<FoundValue> {
    // Braces would look like placeholders. `find_values` marks every value on such a line.
    let text = &text.replace('{', "(").replace('}', ")");
    let mut values = extra_values(text, dates);
    let extra: Vec<Range<usize>> = values.iter().map(|value| value.range.clone()).collect();
    let mut start = 0;
    while let Some(found) = VALUE.captures_at(text, start) {
        let place = found.get_match().range();
        if let Some(taken) = extra.iter().find(|taken| overlap(taken, &place)) {
            start = taken.end;
            continue;
        }
        start = place.end;
        values.extend(found_value(
            &found,
            &text[..place.start],
            &text[place.end..],
            dates,
        ));
    }
    values.sort_by_key(|value| value.range.start);
    explain_rates(text, &mut values);

    let mut masked = MaskedText::default();
    let mut end = 0;
    for (index, value) in values.iter().enumerate() {
        masked.push_text(&text[end..value.range.start], end);
        masked.push_value(index + 1, value.range.clone());
        end = value.range.end;
    }
    masked.push_text(&text[end..], end);

    let reading = Reading {
        text,
        masked: &masked,
        values: &values,
    };
    for doubt in doubts(&reading) {
        mark_unclear(&mut values, whole_words(text, doubt.range), doubt.kind);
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
            // "Dec 10 mg" is a dose.
            let is_dose =
                has("month_date") && AMOUNT_NEXT.is_match(next) && !YEAR_LAST.is_match(&found[0]);
            let is_in_name =
                can_start_in_name(&found[0], before, next) || may_be_nitro_bid(&found[0], before);
            !is_part_of_word && !is_times && !is_dose && !is_in_name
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

/// Extends a range that ends inside a word, such as "2 g/d" in "2 g/day".
fn whole_words(text: &str, range: Range<usize>) -> Range<usize> {
    let before = text[..range.start].trim_end_matches(char::is_alphanumeric);
    let after = text[range.end..].trim_start_matches(char::is_alphanumeric);
    before.len()..text.len() - after.len()
}
