//! Layouts where a line changes the meaning of the lines below it.

use super::tests::{layout, sent, sent_from};
use super::{Place, split};
use extraction::{Bounds, Page};

/// Checks that the model sees none of these lines.
#[track_caller]
fn stays(pages: &[&[&str]]) {
    let found = sent(pages);
    assert!(found.is_empty(), "{pages:#?} sent {found:#?}");
}

#[test]
fn medicine_names_do_not_end_a_list_of_stopped_medicines() {
    // The text is the most common size, as in a real document.
    let list = [
        "Take 1 tablet by mouth every day.",
        "Take 1 tablet by mouth twice a day with food.",
        "Take 1 tablet by mouth every evening.",
    ];
    for size in ["#", "##"] {
        let names = [
            "Ibuprofen 200 mg tablet",
            "Naproxen 500 mg tablet",
            "Warfarin",
        ]
        .map(|name| format!("{size} {name}"));
        stays(&[&[
            "## STOP taking these medicines",
            &names[0],
            list[0],
            &names[1],
            list[1],
            &names[2],
            list[2],
        ]]);
    }
}

#[test]
fn a_subheading_does_not_end_a_list() {
    for size in ["", "# ", "## "] {
        let intro = format!("{size}Stop taking these medicines");
        for subheading in ["# Pain medicine", "## Pain medicine", "## Medicines"] {
            stays(&[&[
                &intro,
                "Your doctor stopped them.",
                subheading,
                "• Ibuprofen 200 mg twice a day",
                "• Naproxen 500 mg twice a day",
            ]]);
        }
    }
    stays(&[&[
        "# Things to avoid",
        "# Activity",
        "• Driving a car",
        "# Diet",
        "• Alcohol",
    ]]);
}

#[test]
fn words_that_stop_a_medicine_keep_its_list() {
    for intro in [
        "HOLD these medicines:",
        "Medicines on hold",
        "Discontinued medicines:",
        "D/C the following:",
        "D/C’d medicines:",
        "Holding for now:",
    ] {
        stays(&[&[
            intro,
            "• Ibuprofen 200 mg twice a day",
            "• Naproxen 500 mg twice a day",
        ]]);
    }
}

#[test]
fn a_guard_word_at_the_top_of_a_page_is_not_a_header() {
    stays(&[&["DO NOT DO THIS NOW", "Drive a car.", "Drink beer."]]);
    let page = ["NO SPORTS OR", "Heavy work.", "Drink water.", "Rest."];
    stays(&[&page]);
}

#[test]
fn a_repeated_page_title_does_not_end_a_list() {
    for title in ["# Discharge instructions", "# Activity"] {
        let first = [title, "Rest at home.", "", "Do not:", "- Drive."];
        let second = [
            "Jane Doe.",
            "Date of birth 03/04/1950.",
            "Page 2 of 5",
            title,
            "- Drink alcohol.",
        ];
        let found = sent(&[&first, &second]);
        assert!(!found.contains(&"- Drink alcohol.".to_string()), "{title}");
    }
}

#[test]
fn a_whole_sentence_can_introduce_a_list() {
    for rows in [
        &[
            "• You should not do some activities yet.",
            "  ◦ Drive a car",
            "  ◦ Lift a heavy box",
        ][..],
        &[
            "You should not do some activities yet.",
            "This includes:",
            "• Driving",
        ],
        &[
            "Avoid blood thinners.",
            "Examples are:",
            "• Aspirin 81 mg daily",
            "• Naproxen",
        ],
        &[
            "Do not do everything yet.",
            "Your body needs rest.",
            "• Drive a car",
        ],
        &["Do not do everything yet.", "  Drive a car."],
        &["You should not take some medicines yet.", "Naproxen."],
        &["Do not do everything yet.", "➢ Drive a car"],
        &["Do not do everything yet.", "II. Drive a car"],
    ] {
        stays(&[rows]);
    }
    let first = ["• You should not do some activities yet.", "Page 1 of 2"];
    let second = ["Jane Doe.", "Page 2 of 2", "", "  ◦ Drive a car"];
    stays(&[&first, &second]);
}

#[test]
fn finds_a_guard_in_other_spellings() {
    for intro in [
        "Stay away from:",
        "Do-not-take list:",
        "DONT:",
        "Once your doctor agrees:",
        "In case of chest pain:",
        "Activity—avoid:",
    ] {
        stays(&[&[
            intro,
            "• Drive your car",
            "• Take 1 tablet of nitroglycerin.",
        ]]);
    }
}

#[test]
fn an_abbreviation_does_not_end_a_sentence() {
    for rows in [
        [
            "Do not drive or drink any alcohol before Sept.",
            "15 unless your doctor agrees.",
        ],
        ["Do not take Vit.", "C tablets while you take warfarin."],
        ["Do not take more than 2 caps.", "Tylenol in one day."],
        ["Do not drive before Sun.", "Rest until then."],
        ["Do not drink more than 40 oz.", "Water is included."],
    ] {
        stays(&[&rows]);
    }
    let outside = ["Stay out of the sun.", "Drink a glass of water."];
    assert_eq!(sent(&[&outside]), outside);
}

#[test]
fn keeps_lines_that_the_pdf_stores_before_the_line_above_them() {
    // The heading is above the items on the page.
    for heading in [
        "@650 # Do not do these things",
        "@650                          # Do not do these things",
        "@650 # Something else",
    ] {
        let found = sent(&[&[
            "@700 Rest at home.",
            "@630 • Drive",
            "@615 • Drink alcohol",
            heading,
        ]]);
        assert!(!found.iter().any(|text| text.starts_with('•')), "{found:?}");
    }
    // The next section comes before the end of the list.
    let found = sent(&[&[
        "@700 Do not:",
        "@685 • Drive",
        "@500 # Activity",
        "@480 Walk every day.",
        "@670 • Drink alcohol",
    ]]);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn ordinary_sections_do_not_stay_in_english() {
    let first = [
        "# Medications",
        "Take one tablet with food in the morning.",
        "",
        "# Activity",
        "• Do not drive",
        "• Rest every afternoon",
        "",
        "# Diet",
        "Avoid alcohol.",
        "Eat slowly.",
        "Drink juice.",
        "Example Valley Hospital",
    ];
    let second = [
        "Drink water.",
        "Eat fruit.",
        "Sleep well.",
        "Eat fish.",
        "Example Valley Hospital",
    ];
    let found = sent(&[&first, &second]);
    let expected = [&first[..2], &first[3..6], &first[7..9], &second[3..]].concat();
    let expected: Vec<&str> = expected
        .iter()
        .map(|row| row.trim_start_matches("# "))
        .collect();
    // The footer has no period, so the lines beside the page break stay.
    assert_eq!(found, expected);

    // The name of a document can have "after", and a letter starts with "Dear".
    let names = [
        "## Going Home After Your Surgery",
        "You were here for 2 days.",
        "",
        "Do not:",
        "• Drive",
        "",
        "# Your next visits",
        "See Dr. Sample in 2 weeks.",
    ];
    let expected = [
        "Going Home After Your Surgery",
        names[1],
        "Do not: • Drive",
        &names[6][2..],
        names[7],
    ];
    assert_eq!(sent(&[&names]), expected);
    let letter = [
        "Dear Jane Doe,",
        "",
        "# Your results",
        "Your heart is strong.",
    ];
    let english = split(&layout(&[&letter]));
    assert!(english[0][1..].iter().all(|part| part.introduction
        != Some(Place {
            page: 0,
            segment: 0
        })));

    // A page number that the PDF stores first is not above the text.
    let footer_first = [
        "@30 Page 1 of 2.",
        "@700 Rest at home.",
        "@685 Drink water.",
    ];
    assert_eq!(
        sent(&[&footer_first]),
        footer_first[1..]
            .iter()
            .map(|row| &row[5..])
            .collect::<Vec<_>>()
    );
    // A second column starts at the top again.
    let columns = [
        "@700 Rest at home.",
        "@685 Drink water.",
        "@700                         Eat fruit.",
        "@685                         Sleep well.",
    ];
    assert_eq!(
        sent(&[&columns]),
        ["Rest at home.", "Drink water.", "Eat fruit.", "Sleep well."]
    );
}

/// "~" turns a line, which then stands at the side of the page. "?" puts it where the app puts a form
/// field with an unknown place.
fn with_unmeasured_lines(pages: &[&[&str]]) -> Vec<Page> {
    let mut pages = layout(pages);
    for line in pages.iter_mut().flat_map(|page| &mut page.lines) {
        let mark = line.tokens[0].text.chars().next();
        if !matches!(mark, Some('~' | '?')) {
            continue;
        }
        line.tokens[0].text.remove(0);
        line.quarter_turns = usize::from(mark == Some('~'));
        for token in &mut line.tokens {
            let Bounds { left, right, .. } = token.bounds;
            token.bounds = match mark {
                Some('~') => Bounds {
                    left: 10.0,
                    bottom: 1000.0 + left,
                    right: 20.0,
                    top: 1000.0 + right,
                },
                _ => Bounds {
                    left: -10_000_001.0,
                    bottom: -10_000_001.0,
                    right: -10_000_000.0,
                    top: -10_000_000.0,
                },
            };
        }
    }
    pages
}

#[test]
fn a_line_that_cannot_be_measured_keeps_only_its_neighbors() {
    let wrapped = [
        "Rest at home for one week and drink a glass of",
        "water with every meal, also in the evening.",
    ];
    let text = [
        "Do not drive.",
        wrapped[0],
        wrapped[1],
        "Eat fruit.",
        "Sleep well.",
    ];
    let next_page = ["Walk every day.", "Call us with questions."];
    let joined = wrapped.join(" ");
    for note in [
        "~Example form 1234",
        "~This long note is at the side of the page and has much more text than any other line here.",
        "?Jane",
        "?Rest at home.",
    ] {
        // Alone, at the end of the page, and in the middle.
        assert!(
            sent_from(&with_unmeasured_lines(&[&[note]])).is_empty(),
            "{note}"
        );
        let end = [&text[..], &[note]].concat();
        let expected = [text[0], &joined, text[3], next_page[0], next_page[1]];
        let found = sent_from(&with_unmeasured_lines(&[&end, &next_page]));
        assert_eq!(found, expected, "{note}");
        let middle = [&text[..4], &[note], &["Drink water.", "Sleep well."]].concat();
        let found = sent_from(&with_unmeasured_lines(&[&middle]));
        assert_eq!(found, [text[0], &joined, "Sleep well."], "{note}");
    }
    // Two notes at the side.
    let notes = [&text[..], &["~One.", "~Two."]].concat();
    let found = sent_from(&with_unmeasured_lines(&[&notes]));
    assert_eq!(found, [text[0], &joined, text[3]]);
}

#[test]
fn a_line_that_cannot_be_measured_can_start_a_list_but_not_end_it() {
    for mark in ["~", "?"] {
        let intro = format!("{mark}Do not:");
        let next = ["• Drive", "• Drink alcohol", "", "# Activity", "• Swim"];
        let found = sent_from(&with_unmeasured_lines(&[&["Rest.", "Eat.", &intro], &next]));
        assert!(!found.iter().any(|text| text.starts_with('•')), "{found:?}");

        let end = format!("{mark}Activity");
        let list = ["Do not:", "• Drive.", &end, "• Swim.", "• Drink alcohol."];
        assert!(sent_from(&with_unmeasured_lines(&[&list])).is_empty());
    }
}
