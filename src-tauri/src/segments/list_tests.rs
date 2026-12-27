//! Layouts of lists that `lists` can or cannot join with their introduction.

use super::lists::says_when_to_call_911;
use super::tests::sent;

/// Checks that the model sees no part of the list.
#[track_caller]
fn stays(rows: &[&str]) {
    let found = sent(&[rows]);
    assert!(found.is_empty(), "{rows:#?} sent {found:#?}");
}

#[test]
fn joins_a_list_with_its_introduction() {
    let lists: [&[&str]; 4] = [
        &["Do not:", "• Drive", "• Drink alcohol"],
        // The introduction and the items can be wrapped.
        &["For the next two weeks, you", "must not:", "• Drive"],
        &[
            "Avoid:",
            "• Lifting a heavy box or",
            " anything else",
            "• Alcohol",
        ],
        &[
            "Call 911 right away if you have:",
            "• Chest pain",
            "• A bad headache",
        ],
    ];
    for rows in lists {
        let words: Vec<&str> = rows.iter().map(|row| row.trim()).collect();
        assert_eq!(sent(&[rows]), [words.join(" ")], "{rows:#?}");
    }
}

#[test]
fn leaves_a_list_without_clear_ends() {
    // Another level.
    stays(&["Do not:", "• Drive", "    • At night", "• Drink alcohol"]);
    // The last item could go on in the line below it.
    stays(&["Do not:", "• Drive", "Drink alcohol"]);
    // Other bullets, and a line that does not end with a colon.
    stays(&["Do not:", "- Drive", "- Drink alcohol"]);
    stays(&["Do not", "• Drive", "• Drink alcohol"]);
    // The line above can be the start of the introduction.
    let item = "• Your leg hurts";
    stays(&["Only your nurse can", "Call your doctor if:", item]);
    stays(&["Only your nurse can", "", "call your doctor if:", item]);
    // Something can be missing in the wide spaces.
    stays(&["Do not:", "", "• Drive", "• Swim"]);
    stays(&["Do not:", "• Drive", "", "• Swim"]);
    stays(&["    Do not:", "• Drive", "• Swim"]);
    // The next line goes on with the list, also after a period.
    stays(&["Do not:", "• Drive.", "- Swim."]);
    stays(&["Do not:", "• Drive.", "or swim."]);
    // Another line introduces the list too.
    for above in ["For the first 24 hours:", "# For the first 24 hours:"] {
        let found = sent(&[&[above, "Rest in bed.", "", "Do not:", "• Drive"]]);
        assert!(
            !found.iter().any(|text| text.contains("Drive")),
            "{found:?}"
        );
    }
    let found = sent(&[&[
        "For one week:",
        "Rest.",
        "",
        "# Activity",
        "Do not:",
        "• Drive",
    ]]);
    assert!(found.contains(&"Do not: • Drive".to_string()), "{found:?}");
    // Large text can be a part of the item above it.
    stays(&["Avoid:", "• Food with", "# GRAPEFRUIT", "• Alcohol"]);
}

#[test]
fn text_far_below_an_item_is_not_a_part_of_it() {
    let found = sent(&[&["Do not:", "• Drive", "", " A car"]]);
    assert_eq!(found, ["Do not: • Drive"]);
}

#[test]
fn leaves_a_list_about_medicines() {
    for introduction in [
        "Do not take:",
        "Hold:",
        "Stop:",
        "Medicines to avoid:",
        "Do not use these drugs:",
        "Do not restart:",
        "Do not use:",
    ] {
        stays(&[introduction, "• Zorvexa", "• Quintolar"]);
    }
    for item in ["• Ibuprofen", "• Zorvexa 5 mg", "• Take 1 tablet every day"] {
        stays(&["Do not:", "• Drive", item, "• Drink alcohol"]);
        stays(&["Call 911 right away if:", "• You faint", item]);
    }
}

#[test]
fn what_a_joined_list_leaves_out_stays_in_english() {
    let first = ["Do not:", "• Drive.", "• Drink alcohol."];
    let next = ["• Swim.", "• Run.", "", "# Activity", "Rest."];
    let found = sent(&[&first, &next]);
    let expected = ["Do not: • Drive. • Drink alcohol.", "Activity", "Rest."];
    assert_eq!(found, expected);
}

#[test]
fn only_a_list_about_calling_911_stands_alone() {
    let help = [
        "# Call 911 right away if:",
        "• You faint",
        "• You have chest pain",
    ];
    let joined = help.join(" ").replace("# ", "");
    let is_sent = |above: &[&str]| sent(&[&[above, &help].concat()]).contains(&joined);
    // An earlier part of the document, also one that stays in English.
    for above in [
        &["# Things to avoid", "• Drive", "• Swim", ""][..],
        &[
            "# Tests that are not finished",
            "Blood culture.",
            "Urine test.",
            "",
        ],
        &["You can leave after your lunch.", ""],
        &["# Call your nurse if:", "• You feel dizzy", ""],
    ] {
        assert!(is_sent(above), "{above:?}");
    }
    // These lines can still be about the list.
    for above in [
        &["If you cannot reach your surgeon:"][..],
        &["If you cannot reach your surgeon:", ""],
        &["# If you cannot reach your surgeon:", ""],
        &["## If you cannot reach your surgeon", ""],
        &[
            "For the first 24 hours only:",
            "Rest in bed.",
            "Eat slowly.",
            "",
        ],
        &["For the first 24 hours:", "Rest in bed.", "Eat slowly.", ""],
        &["## Only for children", "Rest in bed.", "Eat slowly.", ""],
        &[
            "# If you cannot reach your surgeon",
            "Call the office.",
            "Leave a message.",
            "",
        ],
        &[
            "If you cannot reach your surgeon",
            "",
            "• Call the office.",
            "• Leave a message.",
            "",
        ],
        &["Only after your surgery", ""],
        &["Do not do some things yet.", ""],
    ] {
        assert!(!is_sent(above), "{above:?}");
    }
    // Also from the page above.
    let first = [
        "For the first 24 hours only:",
        "- Rest in bed.",
        "- Eat slowly.",
    ];
    let second = [&["Example Valley Hospital", "Page 2 of 2", ""][..], &help].concat();
    assert!(!sent(&[&first, &second]).contains(&joined));
    let first = [
        "If you cannot reach your surgeon",
        "- Call the office.",
        "- Rest.",
    ];
    assert!(!sent(&[&first, &second]).contains(&joined));
    // Text of the normal size does not start a new part.
    let small = [
        &["# Things to avoid", "• Drive", "• Swim", ""][..],
        &["Call 911 if:"],
        &help[1..],
    ];
    assert!(
        sent(&[&small.concat()])
            .iter()
            .all(|text| !text.contains("Call 911"))
    );

    let above = [
        "Do not:",
        "• Drive",
        "",
        "You should not swim yet.",
        "",
        "Call 911 if:",
    ];
    let found = sent(&[&[&above[..], &help[1..]].concat()]);
    assert!(
        !found.iter().any(|text| text.contains("Call 911")),
        "{found:?}"
    );

    // A sentence is not a list, so the line above it still counts.
    stays(&["Things to avoid:", "Call your doctor if you have pain."]);

    for text in [
        "Call 911 right away if you have:",
        "Go to the emergency room or call 911 if you have:",
        "Call 911 when you have:",
    ] {
        assert!(says_when_to_call_911(text), "{text}");
    }
    for text in [
        "Go to the emergency room if you have:",
        "Call your doctor if you have:",
        "Do not call 911 if you have:",
        "Call 911 before you do any of these:",
        "Call 911 if you do not have:",
        "Call 911 if you have pain when you:",
        "Tell the 911 operator if you have:",
        "You can call 911 if you have:",
    ] {
        assert!(!says_when_to_call_911(text), "{text}");
    }
}
