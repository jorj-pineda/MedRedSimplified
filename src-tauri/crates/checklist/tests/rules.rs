//! Invented sentences and layouts that the rules were written against.
//! `untuned.rs` has the ones that were written afterwards.

use checklist::Category::{self, *};
use checklist::Urgency::{Call, CallNow, Emergency, NotStated};
use checklist::{Item, find};

fn items(text: &str) -> Vec<Item> {
    find(&text.lines().collect::<Vec<_>>()).items
}

/// Checks the category and the text of every item in a document.
fn check(document: &str, expected: &[(Category, &str)]) {
    let items = items(document);
    let found: Vec<_> = items
        .iter()
        .map(|i| (i.category, i.text.as_str()))
        .collect();
    assert_eq!(found, expected, "in: {document}");
}

#[test]
fn sorts_single_sentences_without_a_heading() {
    let sentences = [
        (
            Medication,
            "Take 2 tablets of prednisone every morning with food.",
        ),
        (
            Medication,
            "Lisinopril 10 mg tablet, one tablet by mouth daily",
        ),
        (Medication, "Apply the ointment to the rash twice a day."),
        (Medication, "Continue your home medications."),
        (
            Medication,
            "Finish all of your antibiotics, even if you feel better.",
        ),
        (StopMedication, "Stop taking naproxen."),
        (StopMedication, "HOLD warfarin until your INR is checked."),
        (StopMedication, "Discontinue metformin."),
        (StopMedication, "Your lisinopril has been stopped."),
        (StopMedication, "You no longer need to take furosemide."),
        (Precaution, "Do not take ibuprofen or other NSAIDs."),
        (Precaution, "Don’t stop your blood thinner on your own."),
        (Precaution, "Avoid alcohol while taking this medicine."),
        (Precaution, "Keep the bandage clean and dry."),
        (Precaution, "Drink 8 glasses of water a day."),
        (
            Precaution,
            "Check with your doctor before taking any new medicines.",
        ),
        (Precaution, "You do not need to take metformin anymore."),
        (Restriction, "Patient should not drive for 2 days"),
        (Restriction, "No heavy lifting for 6 weeks."),
        (Restriction, "You may return to work on Monday."),
        (
            Restriction,
            "Do not swim or take a bath until the wound heals.",
        ),
        (Restriction, "You should not drive while taking oxycodone."),
        (
            Appointment,
            "Follow up with your primary care doctor in 2 weeks.",
        ),
        (Appointment, "See Dr. Sample on March 3 at 2:00 PM."),
        (
            Appointment,
            "Call 555-0199 to schedule an appointment with cardiology.",
        ),
        (Appointment, "Your stitches need to be removed in 10 days."),
        (Appointment, "You need a repeat CT scan in 3 months."),
        (
            WarningSign(Call),
            "Call your doctor if your fever is over 101°F.",
        ),
        (
            WarningSign(CallNow),
            "Contact the clinic right away if the wound turns red.",
        ),
        (WarningSign(Emergency), "If you have chest pain, call 911."),
        (
            WarningSign(Emergency),
            "Go to the nearest emergency room if you faint.",
        ),
        (
            WarningSign(Emergency),
            "Seek immediate medical attention if you cannot breathe.",
        ),
        (
            WarningSign(NotStated),
            "Watch for signs of infection, such as redness or pus.",
        ),
    ];
    for (category, sentence) in sentences {
        check(sentence, &[(category, sentence)]);
    }
}

#[test]
fn gives_no_items_for_text_that_is_not_an_instruction() {
    let texts = [
        "You were admitted with chest pain and shortness of breath.",
        "You came to the emergency department with a fever.",
        "You were given ceftriaxone 1 g IV daily for 3 days.",
        "Chest X-ray on 03/04/2026 showed pneumonia.",
        "BP 128/76 mmHg, HR 72 bpm",
        "Glucose 104 H mg/dL 70-99",
        "Patient: Jane Doe    DOB: 02/05/1958",
        "Allergies: Penicillin (rash)",
        "Allergies\nPenicillin: hives\nSulfa: rash",
        "HOSPITAL COURSE\nYou had surgery to remove your gallbladder.\nPain was controlled with morphine 2 mg IV every 4 hours.",
        "Diagnosis: Heart failure",
        "No acute findings.",
        "Thank you for choosing Example Valley Hospital.",
        "Medications\nNone",
        "Page 2 of 3",
        "",
    ];
    for text in texts {
        check(text, &[]);
    }
}

#[test]
fn keeps_the_urgency_of_each_warning_list() {
    let document = "\
WHEN TO GET HELP
Call 911 if you have:
• Chest pain
• Trouble breathing
Call your doctor right away if you have any of
the following:
• Fever over 101°F
• Bleeding that soaks a bandage
Call your doctor if:
1. You have a new rash
2. You cannot keep
food down
Warning signs
Swelling in your legs";
    check(
        document,
        &[
            (WarningSign(Emergency), "Chest pain"),
            (WarningSign(Emergency), "Trouble breathing"),
            (WarningSign(CallNow), "Fever over 101°F"),
            (WarningSign(CallNow), "Bleeding that soaks a bandage"),
            (WarningSign(Call), "You have a new rash"),
            (WarningSign(Call), "You cannot keep food down"),
            (WarningSign(NotStated), "Swelling in your legs"),
        ],
    );
    let items = items(document);
    let heading = items[2].heading.as_ref().unwrap();
    assert_eq!(
        heading.text,
        "Call your doctor right away if you have any of the following:"
    );
    assert_eq!(heading.lines, [5, 6]);
    assert_eq!(items[5].lines, [11, 12]);
}

#[test]
fn separates_two_urgencies_in_one_line() {
    check(
        "Call your doctor if you have a fever; call 911 if you have chest pain.",
        &[
            (WarningSign(Call), "Call your doctor if you have a fever;"),
            (WarningSign(Emergency), "call 911 if you have chest pain."),
        ],
    );
    check(
        "Call your doctor if you have\nA fever.\nIf you have chest pain, call 911.",
        &[
            (WarningSign(Call), "A fever."),
            (WarningSign(Emergency), "If you have chest pain, call 911."),
        ],
    );
}

#[test]
fn takes_the_urgency_from_the_next_sentence() {
    let texts = [
        (Emergency, "Do not wait if you have chest pain. Call 911."),
        (Call, "Vomiting for more than a day? Call the office."),
    ];
    for (urgency, text) in texts {
        check(text, &[(WarningSign(urgency), text)]);
    }
}

#[test]
fn keeps_a_warning_that_shares_its_line_with_the_heading() {
    check(
        "Call 911 if: chest pain\nSudden weakness\nFollow-up\nDr. Sample in 1 week",
        &[
            (WarningSign(Emergency), "Call 911 if: chest pain"),
            (WarningSign(Emergency), "Sudden weakness"),
            (Appointment, "Dr. Sample in 1 week"),
        ],
    );
    // This line looks like a heading, but nothing follows it.
    check(
        "CALL 911 RIGHT AWAY",
        &[(WarningSign(Emergency), "CALL 911 RIGHT AWAY")],
    );
}

#[test]
fn ends_a_bulleted_warning_list_at_plain_text() {
    check(
        "Call 911 if you have:\n- Chest pain\nOur office is on the second floor.",
        &[(WarningSign(Emergency), "Chest pain")],
    );
}

#[test]
fn never_lists_a_stopped_medicine_as_one_to_take() {
    // Discharge papers often repeat the old instructions under a "stop" heading.
    check(
        "\
CONTINUE taking these medications
atorvastatin 20 mg tablet
Take 1 tablet by mouth nightly
STOP taking these medications
ibuprofen 200 mg tablet
Take 1 tablet by mouth every 6 hours
NAPROXEN 250 MG
START taking these medications
Zorvexa",
        &[
            (Medication, "atorvastatin 20 mg tablet"),
            (Medication, "Take 1 tablet by mouth nightly"),
            (StopMedication, "ibuprofen 200 mg tablet"),
            (StopMedication, "Take 1 tablet by mouth every 6 hours"),
            (StopMedication, "NAPROXEN 250 MG"),
            (Medication, "Zorvexa"),
        ],
    );
    check(
        "Medicines:\nIbuprofen 200 mg - STOP\nWarfarin 5 mg (on hold)",
        &[
            (StopMedication, "Ibuprofen 200 mg - STOP"),
            (StopMedication, "Warfarin 5 mg (on hold)"),
        ],
    );
}

#[test]
fn keeps_do_not_with_the_words_it_applies_to() {
    check(
        "Do not take aspirin,\nIbuprofen, or naproxen.",
        &[(Precaution, "Do not take aspirin, Ibuprofen, or naproxen.")],
    );
    check(
        "Take metoprolol 25 mg twice a day. Do not crush the tablets.",
        &[(
            Medication,
            "Take metoprolol 25 mg twice a day. Do not crush the tablets.",
        )],
    );
    check(
        "Call 911 if you have chest pain. Do not drive yourself.",
        &[(
            WarningSign(Emergency),
            "Call 911 if you have chest pain. Do not drive yourself.",
        )],
    );

    let document = "For the next 2 weeks, do not:\n• Lift more than 10 lb\n• Drive";
    check(
        document,
        &[(Precaution, "Lift more than 10 lb"), (Precaution, "Drive")],
    );
    for item in items(document) {
        assert_eq!(item.heading.unwrap().text, "For the next 2 weeks, do not:");
    }
}

#[test]
fn splits_a_paragraph_and_leaves_out_the_story() {
    check(
        "You were treated for pneumonia. Take amoxicillin 500 mg three times a day for 7 days. \
         Do not drive for 48 hours. Follow up with Dr. Sample in 2 weeks. Call 555-0142 to schedule.",
        &[
            (
                Medication,
                "Take amoxicillin 500 mg three times a day for 7 days.",
            ),
            (Restriction, "Do not drive for 48 hours."),
            (
                Appointment,
                "Follow up with Dr. Sample in 2 weeks. Call 555-0142 to schedule.",
            ),
        ],
    );
}

#[test]
fn joins_wrapped_lines_and_keeps_separate_items_apart() {
    check(
        "\
Medications
Take acetaminophen 500 mg every
6 hours as needed.
Aspirin 81 mg daily
Lisinopril 10 mg daily
•
Senna 1 tablet at bedtime
Follow-up
See your heart doctor for a follow-
up visit on
March 3.
Primary care: 03/16/2026
Phone: 555-0142",
        &[
            (
                Medication,
                "Take acetaminophen 500 mg every 6 hours as needed.",
            ),
            (Medication, "Aspirin 81 mg daily"),
            (Medication, "Lisinopril 10 mg daily"),
            (Medication, "Senna 1 tablet at bedtime"),
            (
                Appointment,
                "See your heart doctor for a follow-up visit on March 3.",
            ),
            (Appointment, "Primary care: 03/16/2026 Phone: 555-0142"),
        ],
    );
    check(
        "Call your doctor if you have:\nfever\nchills\nvomiting",
        &[
            (WarningSign(Call), "fever"),
            (WarningSign(Call), "chills"),
            (WarningSign(Call), "vomiting"),
        ],
    );
}

#[test]
fn flags_lines_that_are_not_fully_readable() {
    let find = |text: &str| find(&text.lines().collect::<Vec<_>>());

    let found = find("Do not lift more than \u{FFFD}0 lb.\nDo not drive.");
    assert!(!found.items[0].fully_readable);
    assert!(found.items[1].fully_readable);
    assert!(found.unreadable_lines.is_empty());

    // Too damaged to sort, so only the line number is reported.
    let found = find("T\u{FFFD}k\u{FFFD} w\u{FFFD}rf\u{FFFD}rin");
    assert!(found.items.is_empty());
    assert_eq!(found.unreadable_lines, [1]);

    // The first word could be "STOP", so this is not shown as a medicine to take.
    let found = find("Medications\nST\u{FFFD}P: ibuprofen 200 mg tablet daily");
    assert!(found.items[0].category == Precaution);
    assert!(!found.items[0].fully_readable);

    // This heading could say 911, so the list must not keep the lower urgency above it.
    let found = find(
        "Call your doctor if you have\nA fever\nC\u{FFFD}ll 9\u{FFFD}1 if you have\nChest pain",
    );
    assert!(found.items[0].category == WarningSign(Call));
    assert!(found.items[1].category == WarningSign(NotStated));
    assert!(!found.items[1].fully_readable);
}

#[test]
fn numbers_lines_from_one_and_skips_page_numbers() {
    let items = items("\nDo not lift more than\nPage 1 of 2\n10 lb.");
    assert_eq!(items[0].text, "Do not lift more than 10 lb.");
    assert_eq!(items[0].lines, [2, 4]);
}
