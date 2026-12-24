//! Texts from an independent test that broke an earlier version of the rules. Many of them showed
//! a stopped medicine as one to take, or lost a warning. The texts are invented.

mod common;

use checklist::Category::{self, *};
use checklist::Urgency::*;

fn name(category: Category) -> &'static str {
    match category {
        Medication => "take",
        UnclearMedication => "unclear",
        StopMedication => "stop",
        Appointment => "visit",
        Restriction => "activity",
        Precaution => "care",
        WarningSign(Emergency) => "911",
        WarningSign(CallNow) => "now",
        WarningSign(Call) => "call",
        WarningSign(NotStated) => "warning",
    }
}

/// Checks the category of each item, in order, and then the rules that hold for every text.
fn check(cases: &[(&str, &str)]) {
    for (document, expected) in cases {
        let found: Vec<&str> = common::items(document)
            .iter()
            .map(|item| name(item.category))
            .collect();
        assert_eq!(found.join(" "), *expected, "in: {document}");
        common::check_safety_under_any_heading(document);
    }
}

#[test]
fn raises_a_doubt_about_every_medicine_beside_a_stop() {
    check(&[
        (
            "warfarin 5 mg tablet   Take 1 tablet by mouth daily   STOP",
            "stop",
        ),
        (
            "Warfarin 5 mg tablet - take 1 tablet by mouth daily - STOP TAKING",
            "stop",
        ),
        (
            "Metoprolol 25 mg: take 1 tablet twice a day (STOPPED)",
            "stop",
        ),
        (
            "lisinopril 10 mg tablet, take 1 tablet daily - on hold",
            "stop",
        ),
        (
            "lisinopril 10 mg tablet, take 1 tablet daily - HOLD until you see Dr. Sample",
            "unclear",
        ),
        (
            "MEDICATIONS\nwarfarin 5 mg tablet\nTake 1 tablet by mouth daily\nSTOP\nlisinopril 10 mg tablet\nTake 1 tablet by mouth daily\nCONTINUE",
            "unclear unclear care",
        ),
        ("You will not take warfarin 5 mg daily anymore.", "unclear"),
        (
            "You will not need to take metformin 500 mg twice a day.",
            "unclear",
        ),
        ("Warfarin 5 mg daily was not continued.", "unclear"),
        ("Come off your prednisone 5 mg daily.", "stop"),
        ("Suspend warfarin 5 mg daily until your procedure.", "stop"),
        (
            "Your doctor wants you off lisinopril 10 mg daily.",
            "unclear",
        ),
        (
            "Apixaban 5 mg twice daily replaces your warfarin 5 mg daily.",
            "unclear",
        ),
        (
            "Take apixaban 5 mg twice daily instead of warfarin 5 mg daily.",
            "unclear",
        ),
        (
            "MEDICATIONS\nWarfarin 5 mg daily\nSTOP\nLisinopril 10 mg daily\nMetformin 500 mg twice daily",
            "unclear unclear unclear",
        ),
        (
            "MEDICATIONS\nSTOP\nWarfarin 5 mg daily\nCONTINUE\nLisinopril 10 mg daily",
            "stop unclear",
        ),
        (
            "MEDICATIONS\nWarfarin 5 mg daily\nDiscontinue\nLisinopril 10 mg daily\nContinue",
            "unclear unclear care",
        ),
        (
            "Medications Removed\nWarfarin 5 mg daily\nLisinopril 10 mg daily",
            "stop stop",
        ),
        ("Meds you should come off\nWarfarin 5 mg daily", "stop"),
        ("Temporarily On Hold\nWarfarin 5 mg daily", "stop"),
        (
            "HOLD THESE UNTIL YOUR SURGEON SAYS OK\nWarfarin 5 mg daily\nClopidogrel 75 mg daily",
            "stop stop",
        ),
        (
            "PAIN CONTROL\nCelecoxib 200 mg daily\nHOLD THESE UNTIL YOUR SURGEON SAYS OK\nWarfarin 5 mg daily\nClopidogrel 75 mg daily",
            "take stop stop",
        ),
        (
            "MEDICATIONS TO TAKE\nLisinopril 10 mg daily\nHOLD UNTIL SEEN BY SURGEON\nWarfarin 5 mg daily\nClopidogrel 75 mg daily",
            "unclear unclear unclear",
        ),
        (
            "STOP taking these medications\n• ibuprofen 600 mg tablet\nEXAMPLE HOSPITAL    Page 2 of 3\nPatient: Test, Pat\n• warfarin 5 mg daily\n• naproxen 500 mg twice daily",
            "stop stop stop",
        ),
        (
            "Medicines\nTylenol 500 mg every 6 hours\nNot allowed\nIbuprofen 200 mg every 6 hours",
            "unclear unclear",
        ),
        (
            "MEDICATIONS\nWarfarin 5 mg daily\nTake on Monday only",
            "take",
        ),
        ("Metformin 1,000 mg - restart on 08/05/2026", "unclear"),
        ("Hold metformin 1,000 mg. Restart on 08/05/2026.", "stop"),
        (
            "Metformin 500 mg twice daily. Restart after your scan.",
            "unclear",
        ),
        (
            "We would like you to stop taking your fish oil until your surgeon tells you it is safe.",
            "stop",
        ),
        (
            "We want you to stop taking warfarin until your visit.",
            "stop",
        ),
        ("Your surgeon asks that you stop your fish oil.", ""),
        (
            "Next dose: tonight at 9 PM\nphenazopyridine 200 mg tablet",
            "unclear",
        ),
        (
            "Do not take aspirin,\nIbuprofen 200 mg daily, or naproxen",
            "care",
        ),
        (
            "Avoid the following:\nAspirin 81 mg daily\nNaproxen 250 mg daily\n\nTake these:\nLisinopril 10 mg daily",
            "care care take",
        ),
        (
            "DO NOT TAKE: ibuprofen\nLisinopril 10 mg daily\nMetformin 500 mg twice daily",
            "care unclear unclear",
        ),
        (
            "Take prednisone 40 mg daily for 5 days, then 20 mg daily for 5 days, then stop.",
            "take",
        ),
        (
            "Insulin glargine 12 units at bedtime; hold if blood sugar is under 70.",
            "unclear care",
        ),
        ("Do not stop taking clopidogrel 75 mg daily.", "care"),
        (
            "Take 1 tablet of warfarin on Monday, not on Tuesday.",
            "unclear",
        ),
        (
            "Take warfarin 5 mg daily, except do not take it the day before surgery.",
            "unclear",
        ),
        (
            "Take your lisinopril 10 mg daily only if your blood pressure is above 140.",
            "take",
        ),
        (
            "Continue all medicines except warfarin 5 mg daily.",
            "unclear",
        ),
        (
            "Resume your home medicines except for lisinopril and metformin.",
            "unclear",
        ),
        (
            "Take all of your home medicines. Exception: warfarin 5 mg daily.",
            "unclear unclear",
        ),
        (
            "Lisinopril 10 mg daily (you were told to stop this at your last visit; please restart)",
            "unclear",
        ),
        ("STOP\nSmoking", "stop"),
        (
            "Stop taking: warfarin\nLisinopril 10 mg daily",
            "stop unclear",
        ),
        (
            "Medication  Dose  Frequency  Continue/Stop\nWarfarin 5 mg daily Stop\nLisinopril 10 mg daily Continue",
            "stop unclear",
        ),
        (
            "Medicine: warfarin 5 mg\nTake: 1 tablet daily\nStatus: Stopped",
            "stop",
        ),
        ("Warfarin 5 mg daily\nStatus: Discontinued", "stop"),
        (
            "Warfarin 5 mg daily\nThis medicine has been stopped.",
            "unclear stop",
        ),
        (
            "Warfarin 5 mg daily\nYour doctor stopped this medicine.",
            "unclear stop",
        ),
        ("Warfarin 5 mg daily\nComment: stop taking", "stop"),
        (
            "Warfarin 5 mg daily\nSTOP TAKING THIS MEDICINE",
            "unclear stop",
        ),
        (
            "Warfarin 5 mg daily\nX STOP\nLisinopril 10 mg daily",
            "unclear unclear",
        ),
        (
            "STOP taking these medications\nwarfarin 5 mg tablet - Take 1 tablet daily - STOP",
            "stop",
        ),
        (
            "MEDICATIONS\nwarfarin 5 mg tablet. Take 1 tablet by mouth daily. STOP",
            "unclear stop",
        ),
        (
            "MEDICATIONS\nwarfarin 5 mg tablet. Take 1 tablet by mouth daily. STOPPED.",
            "unclear unclear",
        ),
        ("warfarin 5 mg daily STOP", "stop"),
        ("warfarin 5 mg take 1 tablet daily DISCONTINUED", "stop"),
        ("warfarin 5 mg take 1 tablet daily DO NOT TAKE", "unclear"),
        (
            "warfarin 5 mg take 1 tablet daily - no longer needed",
            "stop",
        ),
        (
            "Use your insulin glargine 12 units at bedtime - HOLD",
            "stop",
        ),
        ("You will not take warfarin until your visit.", "unclear"),
        (
            "You will not be taking warfarin 5 mg daily when you go home.",
            "unclear",
        ),
        ("Lisinopril 10 mg daily has not been restarted.", "unclear"),
        (
            "CHANGED medications\nlisinopril 10 mg tablet - Take 1 tablet by mouth daily. You were taking 20 mg.",
            "take",
        ),
        (
            "Avoid these medicines while taking warfarin\nIbuprofen 200 mg twice daily",
            "stop",
        ),
        (
            "TAKE THESE MEDICINES\nciprofloxacin 500 mg tablet\nTake 1 tablet by mouth 2 times a day for 10 days.\nNext dose: tonight at 9 PM\nphenazopyridine 200 mg tablet",
            "take take",
        ),
    ]);
}

#[test]
fn keeps_every_item_below_a_heading_that_forbids() {
    check(&[
        (
            "Things You Should Not Do\n- Drink alcohol\n- Drive\n- Take aspirin 81 mg daily",
            "care care care",
        ),
        (
            "What Not To Do\n- Drink alcohol\n- Lift more than 10 pounds\n- Take ibuprofen 200 mg",
            "care care care",
        ),
        (
            "You should not:\n- Drive\n- Take ibuprofen 200 mg daily",
            "care care",
        ),
        (
            "Activities to avoid for 2 weeks\n- Driving\n- Lifting",
            "care care",
        ),
        (
            "1. Do not:\na. Drive\nb. Take aspirin 81 mg daily",
            "care care",
        ),
        ("DON'TS\n- Drive\n- Take aspirin 81 mg daily", "care care"),
        (
            "For 2 weeks you may not\n- Drive\n- Take aspirin 81 mg daily",
            "care care",
        ),
        (
            "Things You Should Not Do\n1. Skip meals\n2. Drive if your blood sugar is below 70\n3. Drink alcohol",
            "care care care",
        ),
    ]);
}

#[test]
fn never_lowers_an_urgency() {
    check(&[
        (
            "CALL ORTHO STAT:\n- calf swelling\n- wound opening or pus",
            "now now",
        ),
        (
            "CALL 911 IF YOU HAVE:\n• Chest pain\nEXAMPLE HOSPITAL    Page 2 of 3\n• Trouble breathing\n• Face drooping",
            "911 911 911",
        ),
        (
            "Call 911 if:\n- Chest pain\nExample Valley Health\n- Trouble breathing\n- Fainting",
            "911 911 911",
        ),
        (
            "RED ZONE - CALL 911\nToo short of breath to speak\nLips look gray\nYELLOW ZONE - CALL YOUR DOCTOR TODAY\nAnkles more swollen",
            "911 911 now",
        ),
        (
            "RED ZONE: CALL 911\n- Too short of breath to speak\nYELLOW ZONE: CALL YOUR DOCTOR\n- Ankles more swollen",
            "911 call",
        ),
        (
            "FOLLOW UP\nDr. Sample in 2 weeks\nRED ZONE: EMERGENCY\n- Too short of breath to speak\n- Confused",
            "visit 911 911",
        ),
        (
            "RED ZONE - EMERGENCY\nStruggling to breathe\nNot able to stay awake",
            "911 911",
        ),
        (
            "CALL 911 OR GO TO THE NEAREST EMERGENCY ROOM\nChest pain\nNot able to stay awake",
            "911 911",
        ),
        (
            "Return Precautions\nChest pain\nNew weakness\nNot able to pass gas",
            "warning warning warning",
        ),
        (
            "Life-threatening symptoms\nChest pain\nUnable to wake up",
            "911 911",
        ),
        (
            "Reasons to Return to the Hospital\nChest pain\nBlack stools",
            "911 911",
        ),
        (
            "COME BACK TO THE ER FOR:\nChest pain\nBlack stools",
            "911 911",
        ),
        ("SEEK IMMEDIATE CARE\nChest pain\nBlack stools", "911 911"),
        (
            "Get help right away if:\nYou pass out.\nYou have chest pain.\nContact a health care provider if:\nYou have a fever.",
            "911 911 call",
        ),
        (
            "Call your doctor today if you have a fever over 101.",
            "now",
        ),
        (
            "Call the clinic within 24 hours if:\n- You have a fever",
            "call",
        ),
        (
            "Call the office during business hours for: mild pain. Go to the ER for: severe pain, fainting.",
            "call 911",
        ),
        ("If you have chest pain, do not wait. Call 911.", "911"),
        ("Chest pain, trouble breathing, or fainting: 911", "911"),
        (
            "If you have thoughts of hurting yourself, call or text 988.",
            "call",
        ),
        (
            "For a fever over 101, call the clinic. For chest pain, 911.",
            "call 911",
        ),
        (
            "1. Call 911 for:\na. Chest pain\nb. Fainting\n2. Call your doctor for:\na. Fever",
            "911 911 call",
        ),
        (
            "Fever over 101 - call the clinic\nChest pain - call 911\nLeg swelling - go to the ER",
            "call 911 911",
        ),
        (
            "WARNING SIGNS          WHAT TO DO\nFever over 101         Call the clinic\nChest pain             Call 911\nBlack stools           Go to the emergency room",
            "call 911 911",
        ),
        (
            "Go to the ER if your pain gets worse, you faint, or your\nstools turn black.",
            "911",
        ),
        (
            "Seek emergency care for any of the following\nChest pain\nFainting\n\nNot able to stay awake\nYour lips turn blue",
            "911 911 911 911",
        ),
        (
            "CALL 911\nChest pain\nFainting\nUnable to speak\nCall your doctor\nFever",
            "911 911 911 call",
        ),
        (
            "CALL 911 OR GO TO THE NEAREST EMERGENCY ROOM IF:\nChest pain",
            "911",
        ),
        (
            "Call 911 or go to the nearest emergency room if you have\nChest pain",
            "911",
        ),
        ("CALL 911 OR GO TO THE NEAREST ER\n- Chest pain", "911"),
        (
            "Call 911 or Go to the Emergency Department\n- Chest pain",
            "911",
        ),
        (
            "Call 911 Right Away For Any Of These Problems\n- Chest pain",
            "911",
        ),
        (
            "6) FOLLOW UP\nFlu shot at your next visit\n7) RED ZONE - CALL 911\nToo short of breath to speak\nLips look gray\n8) YELLOW ZONE - CALL YOUR DOCTOR TODAY\nAnkles more swollen",
            "visit 911 911 now",
        ),
    ]);
}

#[test]
fn lists_what_it_cannot_sort_with_its_heading() {
    let document =
        "GENERAL HOSPITAL OF EXAMPLE\nFollow-up\nDr. Sample in 2 weeks\nParking is free for you";
    let found = checklist::find(&document.lines().collect::<Vec<_>>());
    let unsorted: Vec<_> = found
        .unsorted
        .iter()
        .map(|entry| {
            let heading = entry.heading.as_ref().map(|heading| heading.text.as_str());
            (entry.text.as_str(), entry.lines.clone(), heading)
        })
        .collect();
    assert_eq!(
        unsorted,
        [
            ("GENERAL HOSPITAL OF EXAMPLE", vec![1], None),
            ("Parking is free for you", vec![4], Some("Follow-up")),
        ]
    );
}

#[test]
fn keeps_a_frequency_that_wraps_after_its_number() {
    let documents = [
        "Take acetaminophen 500 mg every 6\nhours as needed.",
        "Call your doctor if you have:\nA fever over 101 for 2\ndays",
    ];
    for document in documents {
        let items = common::items(document);
        assert_eq!(items.len(), 1, "in: {document}");
        assert_eq!(items[0].lines.len(), 2);
    }
}

/// Breaks a paragraph into lines of at most `width` characters, as a letter does.
fn wrap(paragraph: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in paragraph.split(' ') {
        match lines.last_mut() {
            Some(line) if line.len() + word.len() < width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

#[test]
fn never_loses_a_date_that_wraps() {
    // A paragraph, and the dates and amounts in it that can start a line.
    let paragraphs: [(&str, &[&str]); 6] = [
        (
            "You were admitted with a blood clot. Your visit with Dr. Moreau is on March 12. Do not take ibuprofen.",
            &["March 12."],
        ),
        (
            "Take prednisone 10 mg every day until January 14. Then see your doctor on Feb. 3. Bring your pills.",
            &["January 14.", "Feb. 3."],
        ),
        (
            "Take apixaban 5 mg twice a day (through June 30) and then ask your surgeon. Stay off work until May 5. You may drive after that.",
            &["June 30)", "May 5."],
        ),
        (
            "Take prednisone 40 mg on day 1. Take 20 mg on day 2. Take 10 mg after that.",
            &["day 1.", "day 2."],
        ),
        (
            "Your INR goal is 2. Take warfarin 5 mg daily. Take ibuprofen no more than a total of 3. Eat first.",
            &["is 2.", "of 3."],
        ),
        (
            "Do not lift anything heavier than 10. Pounds count. Your next visits are March 11. April 12. May 13.",
            &["than 10.", "March 11.", "April 12.", "May 13."],
        ),
    ];
    for (paragraph, dates) in paragraphs {
        for width in 5..=paragraph.len() {
            let lines = wrap(paragraph, width);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            let found = checklist::find(&lines);
            for date in dates {
                let number = date.split(' ').next_back().unwrap();
                let is_shown = |text: &str| text.split(' ').any(|word| word == number);
                assert!(
                    found.items.iter().any(|item| is_shown(&item.text))
                        || found.unsorted.iter().any(|entry| is_shown(&entry.text)),
                    "{date} is lost in: {lines:#?}"
                );
            }
            common::check_safety(&lines.join("\n"));
        }
    }
}

#[test]
fn keeps_a_wrapped_date_with_its_sentence() {
    let document = "Your visit with Dr. Moreau is on March\n12. Do not take ibuprofen.";
    let items = common::items(document);
    assert_eq!(items[0].text, "Your visit with Dr. Moreau is on March 12.");
    assert_eq!(items[0].lines, [1, 2]);
}

#[test]
fn leaves_out_the_numbers_of_a_list() {
    let document = "1. Keep the leg up.\n2. Walk every day.\n3. Do not drive.";
    let found = checklist::find(&document.lines().collect::<Vec<_>>());
    let texts: Vec<&str> = found.items.iter().map(|item| item.text.as_str()).collect();
    assert_eq!(
        texts,
        ["Keep the leg up.", "Walk every day.", "Do not drive."]
    );
    assert!(found.unsorted.is_empty());
}

#[test]
fn starts_a_section_at_every_zone_and_emergency_line() {
    let yellow = "YELLOW ZONE - call your doctor\n- Leg swelling";
    let doctor = "Call your doctor if you have:\n- Leg swelling";
    let emergencies = [
        (
            yellow,
            "RED ZONE - call 911 or go to the nearest emergency room",
        ),
        (yellow, "RED ZONE - get emergency help right away"),
        (yellow, "RED ZONE - Emergency! Call 911."),
        (yellow, "RED ZONE (call 911 now)"),
        (
            yellow,
            "RED ZONE: go to the emergency room or call 911 right away!",
        ),
        (
            "YELLOW - Call your doctor\n- Leg swelling",
            "RED - Call 911",
        ),
        (
            doctor,
            "Go straight to the emergency room or call 911 for any of these serious problems",
        ),
        (
            doctor,
            "Call 911 immediately for signs of a heart attack or stroke",
        ),
        (doctor, "Go to the ER for severe pain or bleeding, such as"),
        (
            doctor,
            "Emergency - call 911 or go to the ER for chest pain, and also for:",
        ),
        (doctor, "These problems are an emergency"),
    ];
    for (above, heading) in emergencies {
        for document in [
            format!("{above}\n{heading}\n- Chest pain\n- Face drooping"),
            format!("{above}\n\n{heading}\n- Chest pain\n- Face drooping"),
            format!("{above}\n{heading}\nChest pain\nFace drooping").replace("- Leg", "Leg"),
        ] {
            check(&[(document.as_str(), "call 911 911")]);
        }
    }
    check(&[(
        "GREEN ZONE - you are doing well\nNo swelling\nYELLOW ZONE - call the heart failure nurse today at 555-0133\nWeight goes up 3 pounds in one day\nMore swelling in your feet\nYou need more pillows to sleep\nRED ZONE - call 911\nChest pain",
        "warning now now now 911",
    )]);
}

#[test]
fn doubts_a_medicine_above_a_stop_that_names_another_medicine() {
    let cases = [
        (
            "Glipizide 10 mg twice daily",
            "** STOP - replaced by insulin **",
        ),
        ("Glipizide 10 mg twice daily", "STOP. Replaced by insulin."),
        (
            "Warfarin 5 mg daily",
            "STOP taking this - you are now on apixaban",
        ),
        ("Warfarin 5 mg daily", "STOPPED - use Eliquis instead"),
        (
            "Warfarin 5 mg daily",
            "Stopped on 1/5 because of bleeding while you were also taking aspirin",
        ),
        (
            "Enalapril 10 mg twice daily",
            "Discontinued: switched to losartan 50 mg",
        ),
        (
            "Oxycodone 5 mg every 6 hours",
            "STOP when pain is controlled with acetaminophen",
        ),
        (
            "Lisinopril 20 mg daily",
            "The kidney doctor wants you to stop this one because your potassium was too high in the hospital this week.",
        ),
    ];
    for (medicine, stop) in cases {
        for heading in ["", "Medications\n", "MEDICATION CHANGES\n"] {
            for document in [
                format!("{heading}{medicine}\n{stop}"),
                format!("{heading}{medicine}\n\n{stop}"),
                format!("{heading}- {medicine}\n  {stop}\n- Metoprolol 25 mg daily"),
            ] {
                let items = common::items(&document);
                let item = items
                    .iter()
                    .find(|item| item.text.starts_with(medicine))
                    .unwrap();
                assert!(
                    matches!(item.category, UnclearMedication | StopMedication),
                    "in: {document}"
                );
                common::check_safety_under_any_heading(&document);
            }
        }
    }
}

#[test]
fn doubts_medicines_below_a_heading_that_does_not_say_to_take_them() {
    let headings = [
        "Medicines from now on",
        "Medicines from now on:",
        "MEDICINES FROM NOW ON",
        "MEDICATIONS PRIOR TO ADMISSION",
        "Medications Prior to Admission",
        "Prior to admission medications",
        "HOME MEDICATIONS PRIOR TO ADMISSION",
        "HOME MEDICATIONS",
        "Home medications",
        "Home medicines before admission",
        "Previous medications",
        "Medicines you were taking at home",
        "These are the medicines you took before your stay.",
        "What medicines was I taking before?",
        "Pre-admission meds",
        "Westbrook list",
        "2. Medicines from now on",
        "Pain medicines from now on",
        "Medicines from now on, by Dr. Sample",
    ];
    for heading in headings {
        for above in [
            "",
            "DISCHARGE MEDICATIONS\nApixaban 5 mg twice daily\n\n",
            "Call your doctor if you have:\n- A fever\n\n",
        ] {
            for list in [
                "\nWarfarin 5 mg daily\nLisinopril 10 mg daily",
                "\n\nWarfarin 5 mg daily\nLisinopril 10 mg daily",
                "\n- Warfarin 5 mg daily\n- Lisinopril 10 mg daily",
                "\nwarfarin 5 mg tablet Take 1 tablet daily\nTake lisinopril 10 mg daily",
            ] {
                let document = format!("{above}{heading}{list}");
                let items = common::items(&document);
                for name in ["arfarin 5 mg", "isinopril 10 mg"] {
                    let item = items.iter().find(|item| item.text.contains(name)).unwrap();
                    assert!(
                        matches!(item.category, UnclearMedication | StopMedication),
                        "{name} in: {document}"
                    );
                }
                common::check_safety_under_any_heading(&document);
            }
        }
    }
    check(&[
        (
            "CONTINUE your home medications\nLisinopril 10 mg daily",
            "take",
        ),
        (
            "Home medications to continue\nLisinopril 10 mg daily",
            "take",
        ),
        ("DISCHARGE MEDICATIONS\nLisinopril 10 mg daily", "take"),
    ]);
}

#[test]
fn does_not_doubt_a_medicine_above_the_row_of_a_stopped_one() {
    check(&[(
        "Medicine Dose How often Status\nMetoprolol 25 mg daily CONTINUE\nAmlodipine 5 mg daily STOP\nAspirin 81 mg daily CONTINUE",
        "take stop take",
    )]);
}

#[test]
fn keeps_a_zone_line_with_its_own_sign_as_a_warning() {
    let warnings = [
        "RED ZONE: Call 911 if you have chest pain or trouble breathing.",
        "RED ZONE - Call 911 if you have chest pain",
        "RED ZONE: chest pain, fainting, or blue lips. Call 911.",
        "RED ZONE - Chest pain or fainting: call 911",
        "RED ZONE - Chest pain",
        "Red Zone: Go to the emergency room if you cannot catch your breath.",
        "RED: Call 911 for chest pain or fainting.",
        "YELLOW ZONE: Call your doctor if you gain 3 pounds in one day.",
        "YELLOW ZONE - call the clinic if your ankles are more swollen",
    ];
    // A line that is not a sign, and its category without the zone line above it.
    let others = [
        ("Stop taking ibuprofen.", "stop"),
        ("Take aspirin 81 mg daily.", "take"),
        ("- Take aspirin 81 mg daily.", "take"),
        ("See Dr. Sample on May 3.", "visit"),
        ("Do not drive for 2 weeks.", "activity"),
        ("- Weigh yourself every morning.", "care"),
        ("Your nurse was Ana.", ""),
        ("MEDICATIONS\nLisinopril 10 mg daily", "take"),
        ("Follow-up appointments\nDr. Sample, May 3", "visit"),
        ("", ""),
    ];
    for warning in warnings {
        let urgency = if warning.starts_with("YELLOW") {
            "call"
        } else {
            "911"
        };
        for (other, category) in others {
            for gap in ["\n", "\n\n"] {
                let document = format!("{warning}{gap}{other}");
                let expected = format!("{urgency} {category}");
                check(&[(document.as_str(), expected.trim())]);
                let items = common::items(&document);
                assert_eq!(items[0].text, warning);
                assert!(
                    items[1..].iter().all(|item| {
                        let heading = item.heading.as_ref();
                        heading.is_none_or(|heading| heading.text != warning)
                    }),
                    "in: {document}"
                );
            }
        }
    }
    check(&[
        (
            "RED ZONE: Call 911 if you have chest pain.\n- Blue lips\n- You cannot wake up\nYour nurse was Ana.",
            "911 911 911",
        ),
        (
            "RED ZONE - Emergency! Call 911.\nHold metformin 1,000 mg until your scan.",
            "911 stop",
        ),
        (
            "STOP taking these medicines\nIbuprofen 200 mg daily\nRED ZONE: Call 911 if you faint.\nNaproxen 250 mg daily",
            "stop 911 unclear",
        ),
        (
            "RED ZONE - call 911 if you have any of these\nCannot lift your arm",
            "911",
        ),
    ]);
}

#[test]
fn doubts_a_medicine_above_a_stop_with_other_lines_between() {
    let between = [
        "For diabetes",
        "For Diabetes",
        "Commonly known as: Glucotrol",
        "Commonly known as: GLUCOTROL",
        "Purpose: diabetes",
        "Used for: diabetes",
        "(for diabetes)",
        "Glucotrol",
        "Page 2 of 3",
        "For diabetes\nCommonly known as: Glucotrol\nTake it with food",
    ];
    let stops = [
        "** STOP - replaced by insulin **",
        "STOP",
        "Stop taking this medicine",
        "Replaced by insulin.",
        "Insulin replaces this medicine.",
        "Insulin glargine 10 units at bedtime. Stop taking glipizide.",
        "Changed to insulin. Do not take both.",
    ];
    for heading in ["", "MEDICATIONS\n", "Medicines to take\n"] {
        for stop in stops {
            let mut documents = vec![format!("{heading}Glipizide 10 mg twice daily\n{stop}")];
            for line in between {
                let above = format!("{heading}Glipizide 10 mg twice daily\n{line}\n{stop}");
                documents.push(format!("{above}\nMetoprolol 25 mg daily"));
                documents.push(above);
            }
            for document in documents {
                let items = common::items(&document);
                assert!(
                    matches!(items[0].category, UnclearMedication | StopMedication),
                    "in: {document}"
                );
                common::check_safety(&document);
            }
        }
    }
    // The search ends at the next medicine, at a heading, and at a blank line.
    check(&[
        (
            "MEDICATIONS\nLisinopril 10 mg daily\nFor blood pressure\nAmlodipine 5 mg daily STOP",
            "take stop",
        ),
        (
            "MEDICATIONS\nLisinopril 10 mg daily\nFor blood pressure\nSTOP taking these medicines\nIbuprofen 200 mg daily",
            "take stop",
        ),
        (
            "MEDICATIONS\nLisinopril 10 mg daily\nFor blood pressure\n\nStop taking ibuprofen.",
            "take stop",
        ),
    ]);
}

#[test]
fn doubts_a_medicine_after_an_old_list_on_the_same_line() {
    check(&[
        ("Prior to admission: warfarin 5 mg daily", "unclear"),
        (
            "Prior to admission: warfarin 5 mg daily\nNaproxen 500 mg daily",
            "unclear unclear",
        ),
        ("Before breakfast: omeprazole 20 mg daily", "take"),
    ]);
}

#[test]
fn lists_a_number_that_the_line_above_might_need() {
    let texts = |document: &str| -> Vec<String> {
        let found = checklist::find(&document.lines().collect::<Vec<_>>());
        found.unsorted.into_iter().map(|entry| entry.text).collect()
    };
    for above in [
        "See Dr. Park in Suite",
        "Call the nurse at extension",
        "Your pain score should stay under",
        "Keep your INR above",
        "Never drink more than",
        "Take the elevator to level",
        "Your insulin is now unit strength",
    ] {
        for (first, second) in [("1.", "2."), ("1)", "2)"), ("(1)", "(2)")] {
            for gap in ["\n", "\n\n", "\nPage 2 of 3\n"] {
                let document = format!("{first} {above}{gap}{second} Bring your insurance card.");
                let found = checklist::find(&document.lines().collect::<Vec<_>>());
                assert!(
                    texts(&document).iter().any(|text| text == second)
                        || found.items.iter().any(|item| item.text.contains(second)),
                    "{second} is lost in: {document}"
                );
            }
        }
    }
    // After a full sentence, the number is only the mark of the next entry.
    let list = "1. Keep the leg up.\n2. Walk every day.\n\n3. Do not drive.";
    assert!(texts(list).is_empty());
}
