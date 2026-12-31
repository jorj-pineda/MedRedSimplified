//! Compares what the reader shows with the expected answers in `tests/development`, and prints a
//! report. The documents are invented, so the report can hold their text.
//!
//! Run from `src-tauri`: `cargo test --locked --bin medred-simplified development -- --nocapture`
//!
//! The report lists every known failure. The test itself only checks what works today.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use extraction::{Bounds, Page, UNKNOWN_CHARACTER};
use serde::Deserialize;

use crate::document::tests::{DOCUMENTS, read_pages};
use crate::page_view::{PageView, add_outlines};

const DOCUMENT_NAMES: [&str; 13] = [
    "summary-prose",
    "summary-table",
    "summary-columns",
    "lab-table",
    "lab-fixed-width",
    "lab-panels",
    "going-home-form",
    "mixed-pages",
    "locked",
    "portal-summary",
    "portal-results",
    "typed-summary",
    "typed-results",
];

#[derive(Deserialize)]
struct Answers {
    refused: Option<String>,
    date_order: String,
    pages: Vec<PageAnswers>,
    values: Vec<Value>,
}

#[derive(Deserialize)]
struct PageAnswers {
    /// Headings, paragraphs and table rows, in reading order.
    parts: Vec<String>,
    unread: Vec<Area>,
}

#[derive(Deserialize)]
struct Area {
    what: String,
    left: f32,
    bottom: f32,
    right: f32,
    top: f32,
}

impl Area {
    fn bounds(&self) -> Bounds {
        Bounds {
            left: self.left,
            bottom: self.bottom,
            right: self.right,
            top: self.top,
        }
    }
}

#[derive(Deserialize)]
struct Value {
    kind: String,
    text: String,
    page: usize,
    part: usize,
    /// In characters, from the start of the part.
    start: usize,
    of: Option<usize>,
    column: Option<String>,
    region: Option<usize>,
}

impl Value {
    /// The text of these values holds other values.
    fn holds_others(&self) -> bool {
        ["warning", "instruction", "heading"].contains(&self.kind.as_str())
    }
}

/// The parts of all pages, joined with spaces, and where each value is in that text.
struct ExpectedText {
    text: String,
    values: Vec<Range<usize>>,
}

impl ExpectedText {
    fn new(answers: &Answers) -> Self {
        let mut text = String::new();
        let mut starts = HashMap::new();
        for (page, answers) in (1..).zip(&answers.pages) {
            for (part, words) in (1..).zip(&answers.parts) {
                starts.insert((page, part), text.len());
                text.push_str(words);
                text.push(' ');
            }
        }
        let place = |value: &Value| {
            let part = starts[&(value.page, value.part)];
            let before = text[part..].chars().take(value.start);
            let start = part + before.map(char::len_utf8).sum::<usize>();
            let end = start + value.text.len();
            assert_eq!(text[start..end], value.text, "wrong place in the answers");
            start..end
        };
        let values = answers.values.iter().map(place).collect();
        Self { text, values }
    }
}

struct ShownToken {
    range: Range<usize>,
    page: usize,
    bounds: Bounds,
    may_be_apart: bool,
}

struct ShownValue {
    range: Range<usize>,
    /// Missing when the app says that the value is not clear.
    spanish: Option<String>,
}

/// The text that the app shows. The lines of all pages are joined with spaces.
struct Shown {
    text: String,
    pages: Vec<Range<usize>>,
    lines: Vec<Range<usize>>,
    tokens: Vec<ShownToken>,
    values: Vec<ShownValue>,
    unread: Vec<Vec<Bounds>>,
    /// The text of each page that the app leaves out. A note on the page tells about it.
    hidden: Vec<Vec<Bounds>>,
}

impl Shown {
    /// `pages` and `views` come from the same document. Only `pages` has the place of each word.
    fn new(pages: &[Page], views: &[PageView]) -> Self {
        let mut shown = Self {
            text: String::new(),
            pages: Vec::new(),
            lines: Vec::new(),
            tokens: Vec::new(),
            values: Vec::new(),
            unread: pages.iter().map(|page| page.unread.clone()).collect(),
            hidden: Vec::new(),
        };
        for (number, (page, view)) in pages.iter().zip(views).enumerate() {
            let page_start = shown.text.len();
            let tokens = page.lines.iter().flat_map(|line| &line.tokens);
            let hidden = tokens.filter(|token| token.hidden);
            shown
                .hidden
                .push(hidden.map(|token| token.bounds).collect());
            assert_eq!(view.has_hidden_text, !shown.hidden[number].is_empty());
            assert_eq!(view.unread.len(), page.unread.len(), "an area is not shown");
            // The view leaves out the same lines.
            let lines = page
                .lines
                .iter()
                .filter(|line| line.tokens.iter().any(|token| !token.hidden));
            let mut lines = lines.peekable();
            for parts in &view.lines {
                let line_start = shown.text.len();
                for part in parts {
                    let start = shown.text.len();
                    shown.text.push_str(&part.text);
                    if let Some(value) = &part.value {
                        shown.values.push(ShownValue {
                            range: start..shown.text.len(),
                            spanish: value.explanation.as_ref().map(|text| text.es.clone()),
                        });
                    }
                }
                let mut start = line_start;
                for token in &lines.next().expect("a line without tokens").tokens {
                    let length = if token.hidden {
                        UNKNOWN_CHARACTER.len_utf8()
                    } else {
                        token.text.len()
                    };
                    shown.tokens.push(ShownToken {
                        range: start..start + length,
                        page: number,
                        bounds: token.bounds,
                        may_be_apart: token.may_be_apart,
                    });
                    start += length + 1;
                }
                assert_eq!(start, shown.text.len() + 1, "the tokens do not fit");
                shown.lines.push(line_start..shown.text.len());
                shown.text.push(' ');
            }
            assert!(lines.next().is_none(), "the app does not show a line");
            shown.pages.push(page_start..shown.text.len());
        }
        shown
    }

    fn line_of(&self, place: &Range<usize>) -> Range<usize> {
        let line = self.lines.iter().find(|line| line.end > place.start);
        line.expect("the place is in the text").clone()
    }

    /// Whether the app tells the reader that this place is not certain.
    fn has_shown_mark(&self, place: &Range<usize>) -> bool {
        let is_unclear =
            |value: &ShownValue| value.spanish.is_none() && overlap(&value.range, place);
        self.values.iter().any(is_unclear)
            || self.text[self.line_of(place)].contains(UNKNOWN_CHARACTER)
            || self.is_in_unread_area(place)
    }

    /// The app marks these areas on the page image, with a note.
    fn is_in_unread_area(&self, place: &Range<usize>) -> bool {
        let mut tokens = self.tokens.iter();
        tokens.any(|token| {
            overlap(&token.range, place)
                && self.unread[token.page]
                    .iter()
                    .any(|area| touch(area, &token.bounds))
        })
    }

    /// Whether the app marks that it left something out in a line with these words.
    fn has_gap_beside(&self, words: &str, page: Range<usize>) -> bool {
        places(&self.text, words, page)
            .iter()
            .any(|place| self.text[self.line_of(place)].contains(UNKNOWN_CHARACTER))
    }

    /// Whether the reader found a doubt here that the app does not show yet.
    fn has_silent_mark(&self, place: &Range<usize>) -> bool {
        let line_start = self.line_of(place).start;
        self.tokens
            .iter()
            .any(|token| token.may_be_apart && overlap(&token.range, &(line_start..place.end)))
    }
}

fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn touch(a: &Bounds, b: &Bounds) -> bool {
    a.left < b.right && b.left < a.right && a.bottom < b.top && b.bottom < a.top
}

/// The places of `wanted` that are not a part of a longer word or number.
fn places(text: &str, wanted: &str, within: Range<usize>) -> Vec<Range<usize>> {
    let is_number_sign = |c: char| ".,/:-–".contains(c);
    let is_apart = |place: &Range<usize>| {
        let mut before = text[..place.start].chars().rev();
        let mut after = text[place.end..].chars();
        let (last, one_before) = (before.next(), before.next());
        let (next, one_after) = (after.next(), after.next());
        let is_digit = |c: Option<char>| c.is_some_and(char::is_numeric);
        let goes_on = |c: Option<char>, beyond: Option<char>| {
            c.is_some_and(char::is_alphanumeric)
                || c.is_some_and(is_number_sign) && is_digit(beyond)
        };
        let starts_inside = wanted.starts_with(char::is_alphanumeric) && goes_on(last, one_before);
        let ends_inside = wanted.ends_with(char::is_alphanumeric) && goes_on(next, one_after);
        // The 1/2 in "1 1/2 tablets" is not the whole amount.
        let is_mixed = wanted.starts_with("1/2") && last == Some(' ') && is_digit(one_before);
        !starts_inside && !ends_inside && !is_mixed
    };
    text[within.clone()]
        .match_indices(wanted)
        .map(|(start, _)| within.start + start..within.start + start + wanted.len())
        .filter(is_apart)
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    /// The exact text, together with what it belongs to.
    Found,
    /// The nearest name is still the right one, but other cells stand in between.
    Mixed,
    /// The exact text, but nothing beside it shows what it belongs to, or it is beside another name.
    Lost,
    /// All of its words, but other text stands between them.
    Split,
    /// Other text with the same digits.
    Wrong,
    Missing,
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Shown,
    Silent,
    None,
}

struct Finding {
    outcome: Outcome,
    mark: Mark,
    text: String,
}

#[derive(Default)]
struct Report {
    name: String,
    /// Values outside the areas that the reader must mark as unread.
    values: usize,
    found: usize,
    findings: Vec<Finding>,
    /// Words that the app shows and the page does not, by line.
    extra: Vec<(Mark, usize, String)>,
    parts: usize,
    broken_parts: Vec<String>,
    ordered_parts: usize,
    moved_parts: Vec<String>,
    unread: Vec<UnreadArea>,
    false_alarms: Vec<String>,
    dates: usize,
    wrong_dates: Vec<String>,
    highlighted: usize,
    /// Values without a highlight, and values that the app calls not clear.
    plain: Vec<String>,
    unclear_values: Vec<String>,
}

struct UnreadArea {
    about: String,
    marked: Marked,
    /// Whether the app tells the person about it.
    is_shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Marked {
    Yes,
    Partly,
    No,
}

struct Comparison<'a> {
    answers: &'a Answers,
    expected: ExpectedText,
    shown: Shown,
}

impl Comparison<'_> {
    /// Whether the value at `place` still belongs to its owner for someone who reads the text.
    fn context(&self, index: usize, place: &Range<usize>) -> Outcome {
        let value = &self.answers.values[index];
        let line = &self.shown.text[self.shown.line_of(place)];
        if value
            .column
            .as_ref()
            .is_some_and(|name| !line.contains(name))
        {
            return Outcome::Lost;
        }
        let Some(owner_index) = value.of else {
            return Outcome::Found;
        };
        let owner = &self.answers.values[owner_index];
        let (expected, expected_owner) = (
            &self.expected.values[index],
            &self.expected.values[owner_index],
        );

        // The same words stand between the two as on the page.
        let start = expected.start.min(expected_owner.start);
        let end = expected.end.max(expected_owner.end);
        let is_same = (place.start + start)
            .checked_sub(expected.start)
            .and_then(|from| self.shown.text.get(from..from + end - start))
            .is_some_and(|text| text == &self.expected.text[start..end]);
        if is_same {
            return Outcome::Found;
        }

        let is_owner_first = expected_owner.start < expected.start;
        let page = &self.shown.pages[value.page - 1];
        let owners = places(&self.shown.text, &owner.text, page.clone());
        let nearest = if is_owner_first {
            owners.into_iter().rfind(|owner| owner.end <= place.start)
        } else {
            owners.into_iter().find(|owner| owner.start >= place.end)
        };
        let Some(nearest) = nearest else {
            return Outcome::Lost;
        };
        let between = place.end.min(nearest.end)..place.start.max(nearest.start);
        let class = |kind: &str| match kind {
            "medicine" | "test" | "label" => "name",
            "heading" => "heading",
            "instruction" => "instruction",
            _ => "",
        };
        let is_other_between = self.answers.values.iter().any(|other| {
            other.page == value.page
                && other.text != owner.text
                && class(&other.kind) == class(&owner.kind)
                && !places(&self.shown.text, &other.text, between.clone()).is_empty()
        });
        if is_other_between {
            Outcome::Lost
        } else if overlap(&self.shown.line_of(place), &nearest) {
            Outcome::Found
        } else {
            Outcome::Mixed
        }
    }

    /// Finds one place in the shown text for each value. Values that are still beside their owner
    /// choose first.
    fn place_values(&self) -> Vec<(Outcome, Option<Range<usize>>)> {
        let values = &self.answers.values;
        let mut placed = vec![(Outcome::Missing, None); values.len()];
        let mut used: Vec<Range<usize>> = Vec::new();
        for wanted in [Outcome::Found, Outcome::Mixed, Outcome::Lost] {
            for (index, value) in values.iter().enumerate() {
                if value.region.is_some() || placed[index].1.is_some() {
                    continue;
                }
                let page = self.shown.pages[value.page - 1].clone();
                let place = places(&self.shown.text, &value.text, page)
                    .into_iter()
                    .filter(|place| {
                        value.holds_others() || !used.iter().any(|used| overlap(used, place))
                    })
                    .find(|place| self.context(index, place) == wanted);
                if let Some(place) = place {
                    if !value.holds_others() {
                        used.push(place.clone());
                    }
                    placed[index] = (wanted, Some(place));
                }
            }
        }
        placed
    }

    fn mark(&self, place: &Range<usize>) -> Mark {
        if self.shown.has_shown_mark(place) {
            Mark::Shown
        } else if self.shown.has_silent_mark(place) {
            Mark::Silent
        } else {
            Mark::None
        }
    }

    /// Whether the words of a value follow each other in one line and the line below it, with other
    /// text in between.
    fn has_every_word(&self, value: &Value) -> bool {
        let page = &self.shown.pages[value.page - 1];
        let mut words = value.text.split(' ');
        let first = words.next().unwrap_or_default();
        let mut starts = places(&self.shown.text, first, page.clone()).into_iter();
        starts.any(|start| {
            let line = self
                .shown
                .lines
                .iter()
                .position(|line| overlap(line, &start));
            let lines = &self.shown.lines[line.expect("the word is in a line")..];
            let end = lines[lines.len().min(2) - 1].end;
            let mut from = start.end;
            words.clone().all(|word| {
                let next = places(&self.shown.text, word, from..end).into_iter().next();
                from = next.as_ref().map_or(from, |next| next.end);
                next.is_some()
            })
        })
    }

    /// Words that the app shows more often than the page does. Lines that the page has as a whole
    /// use up its words first.
    fn extra_words(&self) -> Vec<(usize, Range<usize>)> {
        let mut extra = Vec::new();
        for (page, answers) in self.answers.pages.iter().enumerate() {
            let mut expected: HashMap<&str, usize> = HashMap::new();
            for word in answers.parts.iter().flat_map(|part| part.split(' ')) {
                *expected.entry(word).or_default() += 1;
            }
            let mut tokens: Vec<_> = self
                .shown
                .tokens
                .iter()
                .filter(|token| token.page == page)
                .collect();
            tokens.sort_by_key(|token| {
                let line = &self.shown.text[self.shown.line_of(&token.range)];
                !answers.parts.iter().any(|part| part.contains(line))
            });
            for token in tokens {
                let word = &self.shown.text[token.range.clone()];
                match expected.get_mut(word) {
                    Some(left) if *left > 0 => *left -= 1,
                    _ => extra.push((page, token.range.clone())),
                }
            }
        }
        extra
    }

    fn report(&self, name: &str) -> Report {
        let mut report = Report {
            name: name.to_string(),
            ..Report::default()
        };
        let extra = self.extra_words();
        self.report_values(&extra, &mut report);
        self.report_extra(&extra, &mut report);
        self.report_order(&mut report);
        self.report_unread(&mut report);
        report
    }

    fn report_values(&self, extra: &[(usize, Range<usize>)], report: &mut Report) {
        let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
        for (value, (outcome, place)) in self.answers.values.iter().zip(self.place_values()) {
            if value.region.is_some() {
                continue;
            }
            report.values += 1;
            let owner = value
                .of
                .map(|index| self.answers.values[index].text.as_str());
            let mut about = format!("page {}: {} \"{}\"", value.page, value.kind, value.text);
            if let Some(owner) = owner {
                about += &format!(" of \"{owner}\"");
            }
            if let Some(column) = &value.column {
                about += &format!(", column \"{column}\"");
            }
            if let Some(place) = &place {
                self.report_highlight(value, place, report);
            }
            let (outcome, mark, line) = match (outcome, place) {
                (Outcome::Found, _) => {
                    report.found += 1;
                    continue;
                }
                (outcome, Some(place)) => {
                    // The app has a note for each page with check boxes.
                    let is_box = value.kind == "box";
                    let mark = if is_box {
                        Mark::Shown
                    } else {
                        self.mark(&place)
                    };
                    (outcome, mark, Some(self.shown.line_of(&place)))
                }
                (_, None) => {
                    let wanted = digits(&value.text);
                    let wrong = extra.iter().find(|(page, word)| {
                        page + 1 == value.page
                            && !wanted.is_empty()
                            && digits(&self.shown.text[word.clone()]) == wanted
                    });
                    match wrong {
                        Some((_, word)) => (
                            Outcome::Wrong,
                            self.mark(word),
                            Some(self.shown.line_of(word)),
                        ),
                        None if owner.is_some_and(|owner| {
                            let page = self.shown.pages[value.page - 1].clone();
                            self.shown.has_gap_beside(owner, page)
                        }) =>
                        {
                            (Outcome::Missing, Mark::Shown, None)
                        }
                        None if self.has_every_word(value) => (Outcome::Split, Mark::None, None),
                        None => (Outcome::Missing, Mark::None, None),
                    }
                }
            };
            if let Some(line) = line {
                about += &format!(", shown in \"{}\"", &self.shown.text[line]);
            }
            report.findings.push(Finding {
                outcome,
                mark,
                text: about,
            });
        }
    }

    fn report_highlight(&self, value: &Value, place: &Range<usize>, report: &mut Report) {
        let not_marked = [
            "status",
            "negation",
            "warning",
            "instruction",
            "heading",
            "label",
            "test",
            "box",
            "flag",
            "identifier",
            "phone",
            "page_number",
            "list_mark",
        ];
        if not_marked.contains(&value.kind.as_str()) {
            return;
        }
        let shown = |shown: &&ShownValue| overlap(&shown.range, place);
        let mut parts = self.shown.values.iter().filter(shown).peekable();
        let is_numeric_date = value.kind == "date" && value.text.contains('/');
        if is_numeric_date {
            report.dates += 1;
            let wanted = match self.answers.date_order.as_str() {
                "month_first" => "mes/día/año",
                "day_first" => "día/mes/año",
                _ => "no está claro qué número es el mes",
            };
            let shown = parts.peek().and_then(|part| part.spanish.as_deref());
            if shown != Some(wanted) {
                report.wrong_dates.push(format!(
                    "page {}: {} says {shown:?}, expected {wanted:?}",
                    value.page, value.text
                ));
            }
        }
        let about = format!("page {}: {} \"{}\"", value.page, value.kind, value.text);
        if parts.peek().is_none() {
            report.plain.push(about);
        } else if parts.any(|part| part.spanish.is_none()) {
            report.unclear_values.push(about);
        } else {
            report.highlighted += 1;
        }
    }

    fn report_extra(&self, extra: &[(usize, Range<usize>)], report: &mut Report) {
        for line in &self.shown.lines {
            let words: Vec<_> = extra
                .iter()
                .filter(|(_, word)| overlap(word, line))
                .collect();
            let Some((page, _)) = words.first() else {
                continue;
            };
            let marks: Vec<Mark> = words.iter().map(|(_, word)| self.mark(word)).collect();
            let mark = [Mark::None, Mark::Silent, Mark::Shown]
                .into_iter()
                .find(|mark| marks.contains(mark));
            let list: Vec<&str> = words
                .iter()
                .map(|(_, word)| &self.shown.text[word.clone()])
                .collect();
            let about = format!(
                "page {}: \"{}\" in \"{}\"",
                page + 1,
                list.join(" "),
                &self.shown.text[line.clone()]
            );
            report
                .extra
                .push((mark.expect("the line has a word"), words.len(), about));
        }
    }

    fn report_order(&self, report: &mut Report) {
        for (page, answers) in self.answers.pages.iter().enumerate() {
            let is_whole_page = |value: &&Value| {
                value.page == page + 1 && value.region.is_some() && value.kind != "box"
            };
            let unread: Vec<usize> = self
                .answers
                .values
                .iter()
                .filter(is_whole_page)
                .map(|value| value.part)
                .collect();
            let is_scan = self.shown.pages[page].is_empty();
            let mut starts: Vec<(usize, &str)> = Vec::new();
            for (number, part) in (1..).zip(&answers.parts) {
                // The reader must mark the text of these, and not read it.
                if is_scan || unread.contains(&number) {
                    continue;
                }
                // `Value` "box" covers the box itself.
                let words = part.trim_start_matches(['☑', '☐', ' ']);
                report.parts += 1;
                let found = places(&self.shown.text, words, self.shown.pages[page].clone());
                let is_once = answers.parts.iter().filter(|other| *other == part).count() == 1;
                match found.as_slice() {
                    [] => report
                        .broken_parts
                        .push(format!("page {}: \"{words}\"", page + 1)),
                    [place] if is_once => starts.push((place.start, words)),
                    _ => {}
                }
            }
            report.ordered_parts += starts.len();
            let kept = longest_rise(&starts.iter().map(|(start, _)| *start).collect::<Vec<_>>());
            for (index, (_, words)) in starts.iter().enumerate() {
                if !kept.contains(&index) {
                    report
                        .moved_parts
                        .push(format!("page {}: \"{words}\"", page + 1));
                }
            }
        }
    }

    fn report_unread(&self, report: &mut Report) {
        for (page, answers) in self.answers.pages.iter().enumerate() {
            let found = &self.shown.unread[page];
            let text = &self.shown.text[self.shown.pages[page].clone()];
            for area in &answers.unread {
                let is_inside = |bounds: &Bounds| is_middle_inside(bounds, &area.bounds());
                let inside = self
                    .shown
                    .tokens
                    .iter()
                    .filter(|token| token.page == page && is_inside(&token.bounds));
                let mut inside = inside.map(|token| &self.shown.text[token.range.clone()]);
                let has_gap = inside.any(|word| word.contains(UNKNOWN_CHARACTER));
                let is_left_out = has_gap || self.shown.hidden[page].iter().any(is_inside);
                let is_marked = found.iter().any(|mark| touch(mark, &area.bounds()));
                let is_shown = text.is_empty() || is_left_out || is_marked;
                let words: Vec<Bounds> = self
                    .shown
                    .tokens
                    .iter()
                    .filter(|token| token.page == page)
                    .filter(|token| is_inside(&token.bounds))
                    .map(|token| token.bounds)
                    .collect();
                report.unread.push(UnreadArea {
                    about: format!("page {}: {}", page + 1, area.what),
                    marked: marked(&area.bounds(), &words, found),
                    is_shown,
                });
            }
            for area in found {
                let is_expected = answers
                    .unread
                    .iter()
                    .any(|expected| touch(area, &expected.bounds()));
                if !is_expected {
                    report.false_alarms.push(format!(
                        "page {}: from {:.0},{:.0} to {:.0},{:.0}",
                        page + 1,
                        area.left,
                        area.bottom,
                        area.right,
                        area.top
                    ));
                }
            }
        }
    }
}

/// Whether the marks that the reader found reach over an area, and over each of the `words` that the
/// app shows from there.
fn marked(area: &Bounds, words: &[Bounds], found: &[Bounds]) -> Marked {
    let marks: Vec<&Bounds> = found.iter().filter(|mark| touch(mark, area)).collect();
    if marks.is_empty() {
        return Marked::No;
    }
    let left = marks.iter().map(|mark| mark.left).fold(f32::MAX, f32::min);
    let right = marks.iter().map(|mark| mark.right).fold(f32::MIN, f32::max);
    let is_wide = right.min(area.right) - left.max(area.left) >= (area.right - area.left) / 2.0;
    let has_every_word = words
        .iter()
        .all(|word| marks.iter().any(|mark| touch(mark, word)));
    if is_wide && has_every_word {
        Marked::Yes
    } else {
        Marked::Partly
    }
}

fn is_middle_inside(word: &Bounds, area: &Bounds) -> bool {
    let (x, y) = (
        (word.left + word.right) / 2.0,
        (word.bottom + word.top) / 2.0,
    );
    area.left < x && x < area.right && area.bottom < y && y < area.top
}

/// The positions of the longest part of the list that only goes up. The others are out of order.
fn longest_rise(numbers: &[usize]) -> Vec<usize> {
    let mut best: Vec<Vec<usize>> = Vec::new();
    for (index, number) in numbers.iter().enumerate() {
        let before = best
            .iter()
            .filter(|rise| rise.last().is_some_and(|last| numbers[*last] < *number))
            .max_by_key(|rise| rise.len());
        let mut rise = before.cloned().unwrap_or_default();
        rise.push(index);
        best.push(rise);
    }
    best.into_iter()
        .max_by_key(|rise| rise.len())
        .unwrap_or_default()
}

fn count(findings: &[Finding], outcome: Outcome, mark: Mark) -> usize {
    let is_wanted = |finding: &&Finding| finding.outcome == outcome && finding.mark == mark;
    findings.iter().filter(is_wanted).count()
}

const PROBLEMS: [(Outcome, &str); 5] = [
    (Outcome::Wrong, "wrong"),
    (Outcome::Missing, "missing"),
    (Outcome::Lost, "without its context"),
    (Outcome::Split, "split up"),
    (Outcome::Mixed, "with other cells in between"),
];

const MARKS: [(Mark, &str); 3] = [
    (Mark::None, "no mark"),
    (
        Mark::Silent,
        "the reader has a mark, the app does not show it",
    ),
    (Mark::Shown, "the app shows a mark"),
];

fn print_report(reports: &[Report]) {
    println!(
        "\n| Document | Values | Found | Mixed | Lost | Split | Wrong | Missing | Extra words | Parts broken | Parts moved | Unread areas marked | shown |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for report in reports {
        let of = |outcome| {
            let findings = report.findings.iter();
            findings.filter(|found| found.outcome == outcome).count()
        };
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} of {} | {} of {} | {} of {} | {} |",
            report.name,
            report.values,
            report.found,
            of(Outcome::Mixed),
            of(Outcome::Lost),
            of(Outcome::Split),
            of(Outcome::Wrong),
            of(Outcome::Missing),
            report
                .extra
                .iter()
                .map(|(_, words, _)| words)
                .sum::<usize>(),
            report.broken_parts.len(),
            report.parts,
            report.moved_parts.len(),
            report.ordered_parts,
            report
                .unread
                .iter()
                .filter(|area| area.marked == Marked::Yes)
                .count(),
            report.unread.len(),
            report.unread.iter().filter(|area| area.is_shown).count(),
        );
    }

    let total = |number: fn(&Report) -> usize| reports.iter().map(number).sum::<usize>();
    println!(
        "\nValues: {}, found with their context: {}",
        total(|r| r.values),
        total(|r| r.found)
    );
    for (outcome, name) in PROBLEMS {
        for (mark, mark_name) in MARKS {
            let number: usize = reports
                .iter()
                .map(|report| count(&report.findings, outcome, mark))
                .sum();
            println!("  {name}, {mark_name}: {number}");
        }
    }
    println!(
        "Numeric dates: {}, with a wrong note about their order: {}",
        total(|r| r.dates),
        total(|r| r.wrong_dates.len())
    );
    println!(
        "Values that the app should highlight: {} highlighted, {} called not clear, {} plain",
        total(|r| r.highlighted),
        total(|r| r.unclear_values.len()),
        total(|r| r.plain.len())
    );
    for report in reports {
        println!("\n## {}", report.name);
        for (outcome, name) in PROBLEMS {
            for (mark, mark_name) in MARKS {
                let is_wanted = |found: &&Finding| found.outcome == outcome && found.mark == mark;
                for finding in report.findings.iter().filter(is_wanted) {
                    println!("- {name} ({mark_name}): {}", finding.text);
                }
            }
        }
        for (mark, _, text) in &report.extra {
            let mark = MARKS.iter().find(|(other, _)| other == mark).unwrap().1;
            println!("- not on the page ({mark}): {text}");
        }
        for area in &report.unread {
            let (about, marked, shown) = (&area.about, area.marked, area.is_shown);
            println!("- unread area: {about}: marked {marked:?}, shown {shown}");
        }
        let lists = [
            ("part broken up", &report.broken_parts),
            ("part out of order", &report.moved_parts),
            ("date order", &report.wrong_dates),
            ("marked as unread for no reason", &report.false_alarms),
            ("called not clear", &report.unclear_values),
            ("not highlighted", &report.plain),
        ];
        for (name, list) in lists {
            for text in list {
                println!("- {name}: {text}");
            }
        }
    }
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/development")
}

fn compare(name: &str) -> Option<Report> {
    let answers = std::fs::read(folder().join(format!("{name}.json"))).unwrap();
    let answers: Answers = serde_json::from_slice(&answers).unwrap();
    let pdf = folder().join(format!("{name}.pdf"));

    let documents = DOCUMENTS.lock().unwrap();
    let view = match (documents.open_now(&pdf), &answers.refused) {
        (Ok(view), None) => view,
        (Err(error), Some(expected)) => {
            assert_eq!(serde_json::to_value(error).unwrap(), **expected, "{name}");
            return None;
        }
        (Ok(_), Some(_)) => panic!("the app opens {name}"),
        (Err(error), None) => panic!("the app refuses {name}: {error:?}"),
    };
    let mut pages = read_pages(&documents, &pdf);
    pages.iter_mut().for_each(add_outlines);
    documents.close();
    assert_eq!(pages.len(), answers.pages.len(), "{name}");
    let comparison = Comparison {
        expected: ExpectedText::new(&answers),
        shown: Shown::new(&pages, &view.pages),
        answers: &answers,
    };
    Some(comparison.report(name))
}

#[test]
fn reports_what_the_reader_finds_in_the_development_documents() {
    let reports: Vec<Report> = DOCUMENT_NAMES
        .iter()
        .filter_map(|name| compare(name))
        .collect();
    print_report(&reports);

    // Known failures are in the report. These things work today and must not break.
    for report in &reports {
        let name = &report.name;
        let has = |outcome| report.findings.iter().any(|found| found.outcome == outcome);
        let is_missing =
            |found: &Finding| found.outcome == Outcome::Missing && found.mark != Mark::Shown;
        // A narrow column cuts this name in the middle of a word.
        let is_cut = |found: &Finding| {
            name == "typed-summary"
                && found
                    .text
                    .ends_with(": medicine \"Amoxicillin-clavulanate\"")
        };
        assert!(
            !report
                .findings
                .iter()
                .any(|found| is_missing(found) && !is_cut(found)),
            "{name} misses a value"
        );
        assert!(!has(Outcome::Wrong), "{name} has a wrong value");
        // Nothing else tells when to take these.
        let is_silent =
            |found: &Finding| found.text.contains(", column ") && found.mark != Mark::Shown;
        assert!(
            !report.findings.iter().any(is_silent),
            "{name} loses a column"
        );
        // The "½" above this date makes it unclear, so it has no note.
        let known = r#"page 2: 7/22/2026 says None, expected "mes/día/año""#;
        let is_new = |date: &String| name != "portal-summary" || date != known;
        assert!(!report.wrong_dates.iter().any(is_new), "{name}: date order");
        for area in &report.unread {
            assert!(area.marked == Marked::Yes && area.is_shown, "{name}");
        }
        if [
            "summary-prose",
            "summary-columns",
            "lab-table",
            "lab-panels",
            "portal-results",
            "typed-results",
        ]
        .contains(&name.as_str())
        {
            assert_eq!(report.found, report.values, "{name} loses a value");
            assert!(report.extra.is_empty(), "{name} shows other text");
        }
    }
}

#[test]
fn looks_for_whole_values_only() {
    let all = |text: &str, wanted| places(text, wanted, 0..text.len()).len();
    assert_eq!(all("Take 5 mg, then 5 mg.", "5 mg"), 2);
    assert_eq!(all("Take 12.5 mg or 15 mg", "5 mg"), 0);
    assert_eq!(all("range 0.90-1.10", "0.90"), 0);
    assert_eq!(all("Take 1 1/2 tablets", "1/2 tablets"), 0);
    assert_eq!(all("glucose 162 HIGH mg/dL <200", "<200"), 1);
    assert_eq!(longest_rise(&[1, 5, 2, 3]), [0, 2, 3]);
}
