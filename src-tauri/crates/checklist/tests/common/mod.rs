//! Checks that every text in these tests must pass.

// Each test file uses only some of these functions.
#![allow(dead_code)]

use std::sync::LazyLock;

use checklist::Category::{self, *};
use checklist::Urgency::{self, *};
use checklist::{Item, find};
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
        r"(?i)^\W*(?:please )?(?:stop|hold|d/?c|discontinue|do not|don.?t|never|avoid|no)\b|\b(?:stop|hold|discontinue|do not take|don.?t take) (?:taking )?(?:warfarin|ibuprofen|lisinopril|aspirin|naproxen|metformin)|(?:discontinued|on hold)\b",
    )
    .unwrap()
});
static FORBIDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:stop|stopped|do not|avoid|discontinued|no longer)\b").unwrap()
});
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

fn check_safety(document: &str) {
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
    // Every unreadable word is in an item that says so, or its line is reported.
    for (index, line) in lines.iter().enumerate() {
        for word in line
            .split_whitespace()
            .filter(|word| word.contains('\u{FFFD}'))
        {
            let shown = found.items.iter().any(|item| {
                let heading = item
                    .heading
                    .as_ref()
                    .map_or("", |heading| heading.text.as_str());
                !item.fully_readable && (item.text.contains(word) || heading.contains(word))
            });
            assert!(
                shown || found.unreadable_lines.contains(&(index + 1)),
                "{word}\nin: {document}"
            );
        }
    }
}
