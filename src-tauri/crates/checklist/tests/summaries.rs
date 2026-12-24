//! Six invented summaries in different styles, in `tests/summaries`. Each file lists its expected
//! items above "---". They were written after the rules and run once.
//!
//! On that run, 56 of 71 items were exactly right, and one miss was dangerous: the list under
//! "CALL THE CLINIC" was lost. No stopped medicine was shown as one to take, and no urgency was
//! lowered. The rules were then fixed for that and for wrong headings and joins, so the counts
//! below are not a measure for new text.

mod common;

use checklist::Category::{self, *};
use checklist::Urgency::*;

fn letter(category: Category) -> char {
    match category {
        Medication => 'M',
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

fn check(file: &str, exact_items: usize) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/summaries");
    let file = std::fs::read_to_string(folder.join(file)).unwrap();
    let file = file.replace("\r\n", "\n");
    let (expected, document) = file.split_once("---\n").unwrap();
    common::check_safety_under_any_heading(document);

    let found: Vec<String> = common::items(document)
        .iter()
        .map(|item| format!("{}|{}", letter(item.category), item.text))
        .collect();
    let missed: Vec<&str> = expected
        .lines()
        .filter(|line| !found.iter().any(|item| item == line))
        .collect();
    let count = expected.lines().count() - missed.len();
    assert_eq!(count, exact_items, "missed {missed:#?}\nfound {found:#?}");
}

#[test]
fn finds_items_in_six_styles() {
    check("1-clinic-letter.txt", 6);
    check("2-terse-notes.txt", 13);
    check("3-question-headings.txt", 12);
    check("4-portal-print.txt", 11);
    check("5-numbered-surgery.txt", 6);
    check("6-table-and-boxes.txt", 13);
}
