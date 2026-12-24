//! Eleven invented summaries in different styles, in `tests/summaries`. Each file lists its
//! expected items above "---". The author of the rules wrote all of them, so real documents can
//! give worse results.
//!
//! Files 1 to 6 found many faults in the first version, and the rules were fixed for them.
//!
//! Files 7 to 11 were written before the rules changed to "in doubt, say so", and run once after
//! that. This is the only fair measure here: of 74 items, 44 were right (59%), 12 were shown as
//! unclear, 8 were unsorted, 8 were wrong, and 2 were dangerous. The dangerous ones were two signs
//! under "CALL ORTHO STAT", shown as an ordinary call. Only that fault was then fixed.
//!
//! An independent tester then ran ten other summaries once. Of 176 items, 133 were right (76%), 11
//! were unclear, 8 were unsorted, 20 were wrong, and 4 were dangerous. The rules were then changed
//! for the causes of those 4. They now show doubt more often, so the counts below are a little lower.
//!
//! The rules must not be used on a screen until new summaries give 90% and no dangerous result.

mod common;

use checklist::Category::{self, *};
use checklist::Urgency::*;

fn letter(category: Category) -> char {
    match category {
        Medication => 'M',
        UnclearMedication => 'U',
        StopMedication => 'S',
        Appointment => 'A',
        Restriction => 'R',
        Precaution => 'P',
        WarningSign(Emergency) => 'E',
        WarningSign(CallNow) => 'N',
        WarningSign(Call) => 'C',
        WarningSign(NotStated) => '?',
    }
}

fn rank(letter: char) -> usize {
    "?CNE".find(letter).unwrap_or(0)
}

/// How many expected items the rules sort correctly, and what they do with the others.
#[derive(Debug, Default, PartialEq)]
struct Score {
    right: usize,
    /// Shown as a medicine of unclear status, or as a sign of unknown urgency.
    unclear: usize,
    unsorted: usize,
    wrong: usize,
    /// Wrong in a way that could cause harm: something else shown as a medicine to take, or a
    /// warning sign shown as less urgent, as no warning sign, or nowhere.
    dangerous: usize,
}

fn score(file: &str) -> Score {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/summaries");
    let file = std::fs::read_to_string(folder.join(file)).unwrap();
    let file = file.replace("\r\n", "\n");
    let (expected, document) = file.split_once("---\n").unwrap();
    common::check_safety_under_any_heading(document);
    let found = checklist::find(&document.lines().collect::<Vec<_>>());

    let mut score = Score::default();
    for line in expected.lines() {
        let (wanted, text) = line.split_once('|').unwrap();
        let wanted = wanted.chars().next().unwrap();
        let shown: Vec<char> = found
            .items
            .iter()
            .filter(|item| item.text.contains(text))
            .map(|item| letter(item.category))
            .collect();
        let is_unsorted = found.unsorted.iter().any(|entry| entry.text.contains(text));
        let is_sign = "CNE".contains(wanted);
        let is_less_urgent = |found: &char| rank(*found) < rank(wanted) && *found != '?';

        if !shown.is_empty() && shown.iter().all(|found| *found == wanted) {
            score.right += 1;
        } else if wanted != 'M' && shown.contains(&'M')
            || is_sign && shown.iter().any(is_less_urgent)
            || is_sign && shown.is_empty() && !is_unsorted
        {
            println!("dangerous: {line} {shown:?}");
            score.dangerous += 1;
        } else if shown.contains(&'U') || shown.contains(&'?') {
            println!("unclear: {line}");
            score.unclear += 1;
        } else if shown.is_empty() && is_unsorted {
            println!("unsorted: {line}");
            score.unsorted += 1;
        } else {
            println!("wrong: {line} {shown:?}");
            score.wrong += 1;
        }
    }
    score
}

fn total(files: &[&str]) -> Score {
    let mut total = Score::default();
    for file in files {
        println!("{file}");
        let score = score(file);
        total.right += score.right;
        total.unclear += score.unclear;
        total.unsorted += score.unsorted;
        total.wrong += score.wrong;
        total.dangerous += score.dangerous;
    }
    total
}

// If a change to the rules makes these counts better, update them.

#[test]
fn scores_the_summaries_that_were_used_to_fix_the_rules() {
    let total = total(&[
        "1-clinic-letter.txt",
        "2-terse-notes.txt",
        "3-question-headings.txt",
        "4-portal-print.txt",
        "5-numbered-surgery.txt",
        "6-table-and-boxes.txt",
    ]);
    let expected = Score {
        right: 61,
        unclear: 4,
        unsorted: 2,
        wrong: 4,
        dangerous: 0,
    };
    assert_eq!(total, expected);
}

#[test]
fn scores_the_newest_summaries() {
    let total = total(&[
        "7-heart-attack.txt",
        "8-child-asthma.txt",
        "9-kidney-table.txt",
        "10-er-paragraphs.txt",
        "11-hip-notes.txt",
    ]);
    let expected = Score {
        right: 43,
        unclear: 16,
        unsorted: 7,
        wrong: 8,
        dangerous: 0,
    };
    assert_eq!(total, expected);
}
