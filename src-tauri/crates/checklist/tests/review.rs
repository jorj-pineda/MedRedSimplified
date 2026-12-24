//! Cases that reviewers found, where an earlier version of the rules could cause harm.

mod common;

use checklist::Category::{self, *};
use checklist::Urgency::{Call, Emergency};
use checklist::find;
use common::{check, items};

#[test]
fn never_shows_a_stopped_medicine_as_one_to_take() {
    let sentences = [
        "Before surgery, stop warfarin 5 mg daily.",
        "When you get home, stop taking lisinopril 10 mg daily.",
        "Until your visit on March 3, hold warfarin 5 mg daily.",
        "Continue to hold warfarin 5 mg daily.",
        "Stop on 03/04/2026: warfarin 5 mg daily",
        "D/C ibuprofen",
        "dc naproxen 500 mg",
    ];
    for sentence in sentences {
        check(sentence, &[(StopMedication, sentence)]);
    }
    check("- d/c ketorolac", &[(StopMedication, "d/c ketorolac")]);
    let sentence = "no tylenol while on hydrocodone/APAP";
    check(sentence, &[(Precaution, sentence)]);
    // "D/C" can also mean "discharge", so this is neither one to take nor one to stop.
    let document = "D/C meds:\nLisinopril 10 mg daily";
    check(document, &[(UnclearMedication, "Lisinopril 10 mg daily")]);
}

#[test]
fn recognizes_headings_for_stopped_medicines() {
    for heading in [
        "Medications Stopped",
        "MEDICATIONS DISCONTINUED",
        "No longer taking:",
        "Old medicines - do not use",
        "What medicines should I stop?",
    ] {
        check(
            &format!("START\nLisinopril 10 mg daily\n{heading}\nIbuprofen 200 mg daily\nAleve"),
            &[
                (Medication, "Lisinopril 10 mg daily"),
                (StopMedication, "Ibuprofen 200 mg daily"),
                (StopMedication, "Aleve"),
            ],
        );
    }
}

#[test]
fn keeps_do_not_with_every_part_of_its_list() {
    check(
        "Do not:\n• Take ibuprofen or aspirin",
        &[(Precaution, "Take ibuprofen or aspirin")],
    );
    check(
        "Things to avoid\n- Take any NSAIDs",
        &[(Precaution, "Take any NSAIDs")],
    );
    let sentence = "Do not drink alcohol; take sleeping pills; or drive.";
    check(sentence, &[(Restriction, sentence)]);
    let document = "DO NOT TAKE THESE MEDICINES\nAleve\nDO NOT\nDrive\nTake sleeping pills\nLift more than 10 lb";
    check(
        document,
        &[
            (StopMedication, "Aleve"),
            (Precaution, "Drive"),
            (Precaution, "Take sleeping pills"),
            (Precaution, "Lift more than 10 lb"),
        ],
    );
    assert!(items(document)[2].heading.as_ref().unwrap().text == "DO NOT");
}

#[test]
fn never_lowers_the_urgency_of_a_sign() {
    let emergency = WarningSign(Emergency);
    check(
        "Call 9-1-1 if you have:\n• Chest pain",
        &[(emergency, "Chest pain")],
    );
    check(
        "Dial 9-1-1 for chest pain.",
        &[(emergency, "Dial 9-1-1 for chest pain.")],
    );
    check(
        "Call 911 if you have:\n• Chest pain - call even if you are not sure",
        &[(emergency, "Chest pain - call even if you are not sure")],
    );
    check(
        "Follow-up\nDr. Sample in 2 weeks\nPhone: 555-0142. If you have chest pain, call 911.",
        &[
            (Appointment, "Dr. Sample in 2 weeks Phone: 555-0142."),
            (emergency, "If you have chest pain, call 911."),
        ],
    );
    check(
        "Chest pain. Call 911.",
        &[(emergency, "Chest pain. Call 911.")],
    );
    for heading in ["EMERGENCY ROOM:", "ER:", "Emergency:", "911:", "ER"] {
        check(
            &format!(
                "Call your doctor if you have:\n• Fever\n{heading}\n• Chest pain\n• Blue skin"
            ),
            &[
                (WarningSign(Call), "Fever"),
                (emergency, "Chest pain"),
                (emergency, "Blue skin"),
            ],
        );
    }
    for before in [
        "Medications",
        "Activity",
        "Diagnosis",
        "STOP taking these medications",
    ] {
        let document = format!("{before}\nER:\nsevere abd pain, jaundice, SOB");
        let last = items(&document).pop().unwrap();
        assert!(last.category == emergency);
        assert_eq!(last.text, "severe abd pain, jaundice, SOB");
    }
    let notes = "Call MD:\nT > 101, N/V, unable to keep fluids down\nredness/drainage at sites";
    for item in items(notes) {
        assert!(item.category == WarningSign(Call));
    }
    assert!(
        items(notes)
            .last()
            .unwrap()
            .text
            .ends_with("redness/drainage at sites")
    );
}

#[test]
fn does_not_join_separate_instructions() {
    check(
        "Aspirin 81 mg daily\nstop ibuprofen 200 mg",
        &[
            (Medication, "Aspirin 81 mg daily"),
            (StopMedication, "stop ibuprofen 200 mg"),
        ],
    );
    check(
        "Stop ibuprofen 200 mg\nmetoprolol 25 mg twice daily",
        &[
            (StopMedication, "Stop ibuprofen 200 mg"),
            (Medication, "metoprolol 25 mg twice daily"),
        ],
    );
    let long = "Take metoprolol 25 mg twice a day with breakfast and with dinner";
    check(
        &format!("• {long}\nDo not drive for 2 days"),
        &[(Medication, long), (Restriction, "Do not drive for 2 days")],
    );
}

#[test]
fn still_joins_a_do_not_that_wraps() {
    let cases: [(&str, Category); 3] = [
        (
            "Do not drink alcohol, smoke or\ntake sleeping pills.",
            Precaution,
        ),
        (
            "Do not drink alcohol or smoke tobacco\ntake sleeping pills.",
            Precaution,
        ),
        ("Do not\ntake ibuprofen 200 mg daily.", Precaution),
    ];
    for (document, category) in cases {
        check(document, &[(category, &document.replace('\n', " "))]);
    }
}

#[test]
fn keeps_a_greater_than_sign_before_a_number() {
    check(
        "Call your doctor if you have:\n> 101°F\n> 10 lb of weight gain",
        &[
            (WarningSign(Call), "> 101°F"),
            (WarningSign(Call), "> 10 lb of weight gain"),
        ],
    );
}

#[test]
fn reports_unreadable_text_beside_a_good_item() {
    let found = find(&[
        "ST\u{FFFD}P w\u{FFFD}rf\u{FFFD}rin tonight. Follow up with Dr. Sample in 2 weeks.",
    ]);
    assert_eq!(found.items.len(), 1);
    assert!(!found.items[0].fully_readable);
    assert!(!found.unsorted[0].fully_readable);
}

#[test]
fn starts_a_new_section_at_every_known_heading() {
    check(
        "Hospital course\nYou had surgery.\nPATIENT INSTRUCTIONS\nLisinopril 10 mg daily\nWear the brace.",
        &[
            (UnclearMedication, "Lisinopril 10 mg daily"),
            (Precaution, "Wear the brace."),
        ],
    );
    check(
        "STOP taking these medications\nIbuprofen 200 mg\nMedications to continue: see below\nLisinopril 10 mg daily",
        &[
            (StopMedication, "Ibuprofen 200 mg"),
            (Medication, "Lisinopril 10 mg daily"),
        ],
    );
    check(
        "Follow-up\nDr. Sample in 2 weeks\nMedications: Take warfarin 5 mg daily.\nPhone: 555-0142",
        &[
            (Appointment, "Dr. Sample in 2 weeks"),
            (Medication, "Medications: Take warfarin 5 mg daily."),
        ],
    );
    check(
        "STOP taking these medications\nIbuprofen 200 mg\nYOUR NEXT VISITS\nDr. Sample, 04/02/2026\nHeart clinic",
        &[
            (StopMedication, "Ibuprofen 200 mg"),
            (Appointment, "Dr. Sample, 04/02/2026"),
            (Appointment, "Heart clinic"),
        ],
    );
    check(
        "What medicines should I take?\nZorvexa\nLisinopril 10 mg",
        &[
            // "Zorvexa" could also be a heading, so it is shown as one.
            (UnclearMedication, "Lisinopril 10 mg"),
        ],
    );
    let sentence = "Finish all of the antibiotic even if you feel better.";
    check(sentence, &[(Medication, sentence)]);
    check(
        &format!("Call your doctor right away if you have:\nA fever\n{sentence}"),
        &[
            (WarningSign(checklist::Urgency::CallNow), "A fever"),
            (Medication, sentence),
        ],
    );
}

#[test]
fn reads_a_long_paragraph_quickly() {
    let lines = vec!["and then walk slowly around the house with some help"; 5000];
    let start = std::time::Instant::now();
    find(&lines);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn doubts_a_medicine_beside_a_stop_without_a_name() {
    let medicine = "Warfarin 5 mg daily";
    let cases = [
        ("\n", "HOLD until 03/20/2026", Some(StopMedication)),
        ("\n", "STOP TAKING THIS MEDICINE", Some(StopMedication)),
        (
            "\n",
            "This medicine has been stopped.",
            Some(StopMedication),
        ),
        ("\n", "Do not take until 03/20/2026", Some(Precaution)),
        (". ", "Do not take until Friday.", Some(Precaution)),
        (". ", "Stop if your ankles swell.", Some(Precaution)),
        // This stays unsorted.
        (". ", "This was stopped.", None),
    ];
    for (separator, stop, category) in cases {
        let document = format!("{medicine}{separator}{stop}");
        let name = format!("{medicine}{}", separator.trim());
        let mut expected = vec![(UnclearMedication, name.as_str())];
        expected.extend(category.map(|category| (category, stop)));
        check(&document, &expected);
    }
    check(
        "Warfarin 5 mg daily\nSTOP\nLisinopril 10 mg daily",
        &[
            (UnclearMedication, medicine),
            (UnclearMedication, "Lisinopril 10 mg daily"),
        ],
    );
}

#[test]
fn keeps_a_list_under_a_short_call() {
    for heading in ["CALL THE CLINIC", "Call your doctor", "Call Your Doctor"] {
        check(
            &format!("{heading}\n- Stomach pain that is not better in 2 days\n- Blue lips"),
            &[
                (
                    WarningSign(Call),
                    "Stomach pain that is not better in 2 days",
                ),
                (WarningSign(Call), "Blue lips"),
            ],
        );
    }
}

#[test]
fn does_not_move_a_stop_to_another_medicine() {
    check(
        "Lisinopril 10 mg daily\nSTOP Zorvexa",
        &[
            (UnclearMedication, "Lisinopril 10 mg daily"),
            (StopMedication, "STOP Zorvexa"),
        ],
    );
    check(
        "Avoid these medicines while taking warfarin\nIbuprofen 200 mg twice daily",
        &[(StopMedication, "Ibuprofen 200 mg twice daily")],
    );
}

#[test]
fn reads_two_warnings_in_a_wrapped_paragraph() {
    check(
        "Call 911 if you have chest pain, or if you\nfaint. Call your doctor if you have\na fever.",
        &[
            (
                WarningSign(Emergency),
                "Call 911 if you have chest pain, or if you faint.",
            ),
            (WarningSign(Call), "Call your doctor if you have a fever."),
        ],
    );
}
