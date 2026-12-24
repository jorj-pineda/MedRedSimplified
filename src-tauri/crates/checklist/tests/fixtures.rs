//! The synthetic documents in `tests/fixtures`.

use std::path::Path;

mod common;

use checklist::Category::{self, *};
use checklist::Urgency::{Call, Emergency};

fn read(name: &str) -> String {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures");
    std::fs::read_to_string(fixtures.join(name)).unwrap()
}

/// The names that the fixture generator uses. It has one name for all medicines and all signs.
fn fixture_name(category: Category) -> &'static str {
    match category {
        Medication | UnclearMedication | StopMedication => "medication",
        Appointment => "appointment",
        Restriction => "restriction",
        Precaution => "precaution",
        WarningSign(_) => "warning_sign",
    }
}

#[test]
fn finds_exactly_the_items_of_the_discharge_summary() {
    common::check_safety_under_any_heading(&read("discharge-summary.txt"));
    let expected = [
        (
            Medication,
            "NEW: Amoxicillin 500 mg capsule. Take 1 capsule PO TID for 7 days.",
            "Medications",
        ),
        (
            Medication,
            "CHANGED: Metoprolol tartrate 25 mg tablet. Take 1/2 tablet (12.5 mg) PO BID.",
            "Medications",
        ),
        (
            Medication,
            "CONTINUE: Apixaban 5 mg tablet. Take 1 tablet PO BID.",
            "Medications",
        ),
        (
            Precaution,
            "Do not stop taking apixaban unless your doctor tells you to. Stopping it suddenly can raise your risk of a stroke.",
            "Medications",
        ),
        (
            Medication,
            "CONTINUE: Digoxin 0.125 mg tablet. Take 1 tablet by mouth once daily.",
            "Medications",
        ),
        (
            Medication,
            "CONTINUE: Ropinirole 0.5 mg tablet. Take 1 tablet PO QHS.",
            "Medications",
        ),
        (
            Medication,
            "AS NEEDED: Acetaminophen 500 mg tablet. Take 1 tablet every 6 hours as needed for pain.",
            "Medications",
        ),
        (
            Precaution,
            "Do not take more than 3,000 mg of acetaminophen in 24 hours.",
            "Medications",
        ),
        (
            StopMedication,
            "STOP: Ibuprofen 200 mg. It can cause bleeding when taken with apixaban.",
            "Medications",
        ),
        (
            Appointment,
            "Dr. Alex Sample, primary care: 03/16/2026 at 10:30 AM. Phone: 555-0142.",
            "Follow-up",
        ),
        (Appointment, "Repeat chest X-ray in 6 weeks.", "Follow-up"),
        (
            Appointment,
            "Blood test for potassium in 2 weeks. No fasting is needed.",
            "Follow-up",
        ),
        (
            Restriction,
            "Do not lift more than 10 lb for 1 week.",
            "Activity",
        ),
        (Restriction, "Do not drive for 48 hours.", "Activity"),
        (
            Restriction,
            "Walk for 10 to 15 minutes, twice a day, as you are able.",
            "Activity",
        ),
        (
            WarningSign(Call),
            "A temperature of 100.4°F (38.0°C) or higher.",
            "Call your doctor if you have",
        ),
        (
            WarningSign(Call),
            "A cough that is not better after 3 days.",
            "Call your doctor if you have",
        ),
        (
            WarningSign(Call),
            "Black stools, or bleeding that does not stop after 10 minutes.",
            "Call your doctor if you have",
        ),
        (
            WarningSign(Emergency),
            "Chest pain, severe trouble breathing, or sudden weakness on one side.",
            "Call 911 if you have",
        ),
    ];

    let text = read("discharge-summary.txt");
    let lines: Vec<&str> = text.lines().collect();
    let found = checklist::find(&lines);
    let items: Vec<_> = found
        .items
        .iter()
        .map(|item| {
            let heading = item.heading.as_ref().map_or("", |h| h.text.as_str());
            (item.category, item.text.as_str(), heading)
        })
        .collect();
    assert_eq!(items, expected);
    assert!(found.unsorted.iter().all(|entry| entry.fully_readable));

    // The generator marks the category and the lines of each item without using this crate.
    let answers: serde_json::Value = serde_json::from_str(&read("discharge-summary.json")).unwrap();
    let answers = answers["checklist"].as_array().unwrap();
    assert_eq!(answers.len(), found.items.len());
    for (item, answer) in found.items.iter().zip(answers) {
        assert_eq!(
            answer["category"],
            fixture_name(item.category),
            "{}",
            item.text
        );
        assert_eq!(
            answer["lines"],
            serde_json::json!(item.lines),
            "{}",
            item.text
        );
        let source: Vec<&str> = item.lines.iter().map(|number| lines[number - 1]).collect();
        assert_eq!(item.text, source.join(" "));
        assert!(item.fully_readable);
    }
}

#[test]
fn finds_no_items_in_the_lab_report() {
    let text = read("lab-report.txt");
    common::check_safety_under_any_heading(&text);
    let found = checklist::find(&text.lines().collect::<Vec<_>>());
    let items: Vec<&str> = found.items.iter().map(|item| item.text.as_str()).collect();
    assert!(items.is_empty(), "{items:?}");
    assert!(found.unsorted.iter().all(|entry| entry.fully_readable));
}
