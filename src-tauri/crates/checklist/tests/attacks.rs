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
            "take unclear",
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
