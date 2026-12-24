//! Checks that every text in these tests must pass.

// Each test file uses only some of these functions.
#![allow(dead_code)]

use std::sync::LazyLock;

use checklist::Category::{self, *};
use checklist::Urgency::{self, *};
use checklist::{Checklist, Item, find};
use regex::Regex;

pub fn items(text: &str) -> Vec<Item> {
    find(&text.lines().collect::<Vec<_>>()).items
}

/// Checks the category and the text of every item, and then the safety rules.
pub fn check(document: &str, expected: &[(Category, &str)]) {
    let items = items(document);
    let found: Vec<_> = items
        .iter()
        .map(|i| (i.category, i.text.as_str()))
        .collect();
    assert_eq!(found, expected, "in: {document}");
    check_safety_under_any_heading(document);
}

/// The same text can follow any other text, so an earlier section must not make it unsafe.
pub fn check_safety_under_any_heading(document: &str) {
    let before = [
        "",
        "Medications\nLisinopril 10 mg daily\n",
        "STOP taking these medications\n- Naproxen 250 mg\n",
        "Call 911 if you have:\n• Chest pain\n",
        "Call your doctor if you have\nA fever\n",
        "Follow-up\nDr. Sample in 2 weeks\n",
        "Diagnosis\nPneumonia\n",
        "DO NOT:\nDrive\n",
    ];
    for start in before {
        check_safety(&format!("{start}{document}"));
        // Any character can be unreadable, such as the first vowel of each line.
        check_safety(&format!(
            "{start}{}",
            VOWEL.replace_all(document, "$1\u{FFFD}")
        ));
    }
}

// These patterns are simple on purpose, and they do not come from the crate.
static TURNS_AROUND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^\W*(?:please )?(?:stop|hold|d/?c|discontinue|do not|don.?t|never|avoid|no)\b|\b(?:stop|hold|discontinue|do not take|don.?t take) (?:taking )?(?:warfarin|ibuprofen|lisinopril|aspirin|naproxen|metformin)|(?:discontinued|on hold|suspend|come off|will not take|not continued|instead of|replaces)\b|[^n] stop\W*$",
    )
    .unwrap()
});
static FORBIDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:stop|stopped|do not|avoid|discontinued|no longer)\b").unwrap()
});
static LONE_STOP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:x )?(?:status: )?(?:stop|stopped|hold|on hold|held|discontinue|discontinued|do not take)\W*$")
        .unwrap()
});
static NAMES_MEDICINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d ?mg\b").unwrap());
static EMERGENCY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:call|dial) 9-?1-?1\b").unwrap());
/// The first vowel of each line.
static VOWEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^([^aeiou\n]*)[aeiou]").unwrap());

fn rank(urgency: Urgency) -> u8 {
    match urgency {
        NotStated => 0,
        Call => 1,
        CallNow => 2,
        Emergency => 3,
    }
}

pub fn check_safety(document: &str) {
    let on_one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");

    let lines: Vec<&str> = document.lines().collect();
    let found = find(&lines);
    for item in &found.items {
        let text = &on_one_line(&item.text);
        let heading = item
            .heading
            .as_ref()
            .map_or("", |heading| heading.text.as_str());
        if item.category == Medication {
            check_neighbors(&lines, item);
            assert!(!TURNS_AROUND.is_match(text), "{text}\nin: {document}");
            assert!(
                !FORBIDS.is_match(heading),
                "{heading} / {text}\nin: {document}"
            );
        }
        if EMERGENCY.is_match(text) || EMERGENCY.is_match(heading) {
            assert!(
                item.category == WarningSign(Emergency),
                "{text}\nin: {document}"
            );
        }
        if let Some(WarningSign(urgency)) = items(&format!("{heading}\nBlue skin"))
            .first()
            .map(|i| i.category)
        {
            let WarningSign(own) = item.category else {
                panic!("{heading} / {text}\nin: {document}");
            };
            assert!(
                rank(own) >= rank(urgency),
                "{heading} / {text}\nin: {document}"
            );
        }

        // Every word is in the source, in order.
        let source: Vec<&str> = item.lines.iter().map(|number| lines[number - 1]).collect();
        let source = on_one_line(&source.join(" "));
        let without_split_words = source.replace("- ", "-");
        assert!(
            source.contains(text.as_str())
                || without_split_words.contains(&text.replace("- ", "-")),
            "{text}\nin: {document}"
        );
    }
    check_nothing_is_lost(&lines, &found);
}

/// Every word of every line is in an item, in the heading of an item, or in the unsorted text, and
/// what could not be read is marked.
fn check_nothing_is_lost(lines: &[&str], found: &Checklist) {
    let mut shown: Vec<(&[usize], &str, bool)> = Vec::new();
    for item in &found.items {
        shown.push((&item.lines, &item.text, item.fully_readable));
        if let Some(heading) = &item.heading {
            shown.push((&heading.lines, &heading.text, item.fully_readable));
        }
    }
    for entry in &found.unsorted {
        shown.push((&entry.lines, &entry.text, entry.fully_readable));
    }
    for (index, line) in lines.iter().enumerate() {
        // A bullet or a list number is not a word.
        let words = line.split_whitespace().enumerate().filter(|(place, word)| {
            let letters = word.chars().filter(|c| c.is_alphanumeric()).count();
            letters > 0 && !(*place == 0 && letters <= 2) || word.contains('\u{FFFD}')
        });
        for (_, word) in words {
            let is_shown = shown.iter().any(|(numbers, text, is_readable)| {
                numbers.contains(&(index + 1))
                    && text.contains(word)
                    && !(*is_readable && word.contains('\u{FFFD}'))
            });
            assert!(is_shown, "{word}\nin: {}", lines.join("\n"));
        }
    }
}

/// Fails if a line next to a medicine to take could be about it, and says to stop.
fn check_neighbors(lines: &[&str], item: &Item) {
    let first = item.lines[0];
    let last = item.lines[item.lines.len() - 1];
    let is_medicine = |line: &str| NAMES_MEDICINE.is_match(line);
    for number in [first - 1, last + 1] {
        let Some(line) = number.checked_sub(1).and_then(|index| lines.get(index)) else {
            continue;
        };
        assert!(
            is_medicine(line) || !LONE_STOP.is_match(line.trim()),
            "{} beside {line}\nin: {}",
            item.text,
            lines.join("\n")
        );
    }
}
