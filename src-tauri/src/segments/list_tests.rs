//! Layouts of lists that `lists` can or cannot join with their introduction.

use super::lists::says_when_to_get_help;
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
fn only_a_list_about_getting_help_stands_alone() {
    let help = [
        "Call 911 right away if:",
        "• You faint",
        "• You have chest pain",
    ];
    let joined = help.join(" ");
    for above in ["Do not do some things yet.", "Things to avoid:"] {
        let rows = [&[above, ""][..], &help].concat();
        assert!(sent(&[&rows]).contains(&joined), "{above}");
        let rows = [above, "", "Do not:", "• Drive", "• Swim"];
        // The first line can turn this list around, and it is in English when it has a guard word.
        if above.ends_with(':') {
            assert!(sent(&[&rows]).is_empty(), "{above}");
        }
    }

    // A sentence is not a list, so the line above it still counts.
    stays(&["Things to avoid:", "Call your doctor if you have pain."]);

    for text in [
        "Call 911 right away if you have:",
        "Go to the emergency room or call 911 if you have:",
        "Contact your doctor when you have:",
    ] {
        assert!(says_when_to_get_help(text), "{text}");
    }
    for text in [
        "Do not call 911 if you have:",
        "Call your doctor before you do any of these:",
        "Call your doctor if you do not have:",
        "Call your doctor if you have pain when you:",
        "Go home if you have:",
        "You can call 911 if you have:",
    ] {
        assert!(!says_when_to_get_help(text), "{text}");
    }
}
