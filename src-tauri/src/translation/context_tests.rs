//! Checks that no line is in Spanish when the line that introduces it is not, and that a line about a
//! medicine is in Spanish only if it says what happens to the medicine.

use super::*;
use crate::page_view::Part as ViewPart;
use crate::segments;
use crate::segments::tests::layout;
use locking::{Language, lock};
use std::cell::{Cell, RefCell};

fn english(pages: &[&[&str]]) -> EnglishText {
    let pages = layout(pages);
    let segments = segments::split(&pages);
    let view = |(page, segments): (&extraction::Page, Vec<Segment>)| {
        let line = |line: &extraction::Line| {
            vec![ViewPart {
                text: line.text(),
                value: None,
            }]
        };
        PageView {
            lines: page.lines.iter().map(line).collect(),
            segments,
            has_hidden_text: false,
            unread: Vec::new(),
            is_unread: false,
            unread_lines: Vec::new(),
            mixed_lines: Vec::new(),
        }
    };
    let views: Vec<PageView> = pages.iter().zip(segments).map(view).collect();
    EnglishText::new(&views)
}

fn some_spanish() -> Translation {
    let locked = lock("Rest.", None).ok().unwrap();
    Translation::Verified(locked.verify("Descanse.", Language::Spanish).ok().unwrap())
}

/// Translates these pages in this order, and returns the English of each part that the reader gets
/// in Spanish. `accepts` stands for the model and its checks.
fn in_spanish(
    english: &EnglishText,
    order: &[usize],
    accepts: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut finished = Finished::new();
    let shown = RefCell::new(Vec::new());
    let translate = |text: &str| match accepts(text) {
        true => some_spanish(),
        false => Translation::Original(Reason::NoAnswer),
    };
    for page in order {
        let sources = &english.pages[*page];
        let send = |progress| {
            if let Progress::Translated { segment, .. } = progress {
                shown.borrow_mut().push(sources[segment].text.clone());
            }
        };
        translate_segments(*page, sources, &mut finished, || true, translate, send);
    }
    shown.into_inner()
}

/// What the reader gets in Spanish from a model that accepts everything, from one that rejects only
/// the introduction, and from three that reject every third part.
fn in_spanish_from_each_model(
    english: &EnglishText,
    order: &[usize],
    is_intro: impl Fn(&str) -> bool,
) -> Vec<Vec<String>> {
    let mut found = vec![
        in_spanish(english, order, |_| true),
        in_spanish(english, order, |text| !is_intro(text)),
    ];
    for rejected in 0..3 {
        let calls = Cell::new(0);
        let accepts = |_: &str| {
            calls.set(calls.get() + 1);
            calls.get() % 3 != rejected
        };
        found.push(in_spanish(english, order, accepts));
    }
    found
}

/// The real `lock` decides, and the model never makes a mistake.
fn locks(text: &str) -> bool {
    lock(text, None).is_ok()
}

#[test]
fn a_list_stays_in_english_with_its_heading() {
    let items = [
        "Lisinopril 10 mg tablet, 1 tablet by mouth once daily.",
        "Naproxen 220 mg tablet, 1 tablet every 12 hours for knee pain.",
        "Potassium chloride 20 mEq, 1 tablet by mouth twice daily.",
    ];
    for name in [
        "Discontinued medications",
        "Medications discontinued",
        "Medicines on hold",
        "Held medications",
        "Past medicines",
        "Old medicines to throw away",
        "Allergies",
        "Medicines on pause",
    ] {
        // "" is the size of the items, and then nothing else shows that this is a heading.
        for (size, colon) in [("# ", ""), ("# ", ":"), ("", ":"), ("", "")] {
            for bullet in ["• ", ""] {
                let heading = format!("{name}{colon}");
                let mut rows = vec![format!("{size}{heading}")];
                rows.extend(items.map(|item| format!("{bullet}{item}")));
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                let english = english(&[&rows]);
                let rejects_heading = |text: &str| locks(text) && text != heading;
                let found = in_spanish(&english, &[0], rejects_heading);
                assert!(found.is_empty(), "{rows:#?} showed {found:#?}");
            }
        }
    }
    // Other items follow when the heading is in Spanish.
    let past = ["# Past illnesses", "Asthma.", "A broken arm.", items[0]];
    let found = in_spanish(&english(&[&past]), &[0], locks);
    assert_eq!(found, ["Past illnesses", past[1], past[2]]);
}

#[test]
fn needs_the_introduction_on_an_earlier_page() {
    let first = [
        "# Past illnesses",
        "• Asthma.",
        "• A broken arm.",
        "Page 1 of 2",
    ];
    let second = ["• The flu.", "", "# Activity", "Walk every day."];
    let english = english(&[&first, &second]);
    let after = ["Activity", "Walk every day."];
    // Nobody opened the first page yet, so nobody knows if its heading is in Spanish.
    assert_eq!(in_spanish(&english, &[1], locks), after);
    let found = in_spanish(&english, &[0, 1], locks);
    assert!(found.contains(&"• The flu.".to_string()), "{found:?}");
    let rejects_heading = |text: &str| text != "Past illnesses";
    assert_eq!(in_spanish(&english, &[0, 1], rejects_heading), after);
}

/// A line that introduces a list.
struct Intro {
    text: &'static str,
    /// Its list always stays in English.
    has_guard: bool,
}

#[test]
fn no_layout_separates_a_list_from_its_introduction() {
    let guarded = |text| Intro {
        text,
        has_guard: true,
    };
    let unknown = |text| Intro {
        text,
        has_guard: false,
    };
    let intros = [
        guarded("Do not:"),
        guarded("Avoid for one week:"),
        guarded("Call your doctor if you have"),
        guarded("STOP taking these medicines"),
        guarded("Do not do some things yet."),
        guarded("Medicines on hold"),
        guarded("Discontinued medications"),
        unknown("Past medicines"),
        unknown("Medicines on pause:"),
        unknown("Old medicines to throw away"),
        unknown("Allergies"),
        unknown("You took these at the hospital."),
        unknown("Medicines from last year –"),
    ];
    const FIRST: &str = "Drive your car to work";
    const DOSE: &str = "Ibuprofen 200 mg twice a day";
    const LAST: &str = "Drink beer with your dinner";
    type Style = dyn Fn(&str) -> Vec<String>;
    let styles: [&Style; 8] = [
        &|item| vec![format!("• {item}")],
        &|item| vec![format!("- {item}.")],
        &|item| vec![format!("  ◦ {item}.")],
        &|item| vec![format!("•{item}")],
        &|item| {
            let number = [FIRST, DOSE, LAST].iter().position(|other| *other == item);
            vec![format!("{}. {item}", number.unwrap() + 1)]
        },
        &|item| vec![format!("{item}.")],
        &|item| vec!["# Naproxen 220 mg tablet".to_string(), format!("{item}.")],
        &|item| vec!["## Pain medicine".to_string(), format!("• {item}")],
    ];
    // What stands between the items. "PAGE" starts a new page.
    let breaks: [&[&str]; 7] = [
        &[],
        &["", "## Pain medicine"],
        &["", "Your doctor will explain them."],
        &["PAGE"],
        &["Page 1 of 2", "PAGE", "## My plan", "Page 2 of 2"],
        &[
            "PAGE",
            "Jane Doe.",
            "Born 03/04/1950.",
            "Page 2",
            "## My plan",
        ],
        &["Example Valley Hospital", "PAGE", "", "# Naproxen"],
    ];
    // Long enough to show which size the text has.
    let sentence = "Your body needs time to heal, so rest at home and eat well for one week.";
    let mut shown_items = 0;
    let mut joined_lists = 0;
    for intro in &intros {
        for size in ["", "# ", "## "] {
            for style in styles {
                for middle in breaks {
                    let mut rows = vec!["## My plan".to_string(), sentence.to_string()];
                    rows.push(String::new());
                    rows.push(format!("{size}{}", intro.text));
                    rows.extend(style(FIRST));
                    rows.extend(middle.iter().map(|row| row.to_string()));
                    rows.extend(style(DOSE));
                    rows.extend(style(LAST));
                    rows.extend(["", "## Diet", "Eat fruit."].map(str::to_string));
                    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                    let pages: Vec<&[&str]> = rows.split(|row| *row == "PAGE").collect();
                    let english = english(&pages);
                    let all: Vec<usize> = (0..pages.len()).collect();

                    // `lists` can join the introduction with its items.
                    let is_intro = |text: &str| {
                        let rest = text.strip_prefix(intro.text);
                        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(" •"))
                    };
                    let found = in_spanish_from_each_model(&english, &all, is_intro);
                    // The next section does not stay in English for no reason.
                    for found in &found[..2] {
                        assert!(found.contains(&"Eat fruit.".to_string()), "{rows:#?}");
                    }
                    for found in found {
                        let has_intro = found.iter().any(|text| is_intro(text));
                        let is_item = |text: &&String| text.contains(FIRST) || text.contains(LAST);
                        let (joined, items): (Vec<&String>, Vec<&String>) = found
                            .iter()
                            .filter(is_item)
                            .partition(|text| is_intro(text));
                        assert!(
                            items.is_empty() || has_intro && !intro.has_guard,
                            "{rows:#?} showed {found:#?}"
                        );
                        shown_items += items.len();
                        joined_lists += joined.len();
                        // Even with its introduction, this line does not say that it is current.
                        let has_dose = found
                            .iter()
                            .any(|text| text.contains(DOSE) || text.contains("Naproxen"));
                        assert!(!has_dose, "{rows:#?} showed {found:#?}");
                    }
                    // The reader can open the second page first.
                    if pages.len() > 1 {
                        let found = in_spanish(&english, &[1], |_| true);
                        assert!(!found.iter().any(|text| text.contains(LAST)), "{rows:#?}");
                    }
                }
            }
        }
    }
    // The test would mean nothing if every list stayed in English.
    assert!(shown_items > 300, "{shown_items}");
    assert!(joined_lists > 15, "{joined_lists}");
}

/// Layouts that broke an earlier rule, or that were made to break this one. "!" marks the line that
/// introduces the others. The lines with "%" mean something else without it.
#[test]
fn keeps_the_lines_that_need_a_missing_introduction() {
    let sentence = "Your body needs time to heal, so rest at home and eat well for one week.";
    let cases: &[&[&str]] = &[
        &[
            "",
            "!Medicines on pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen 500 mg twice a day.",
        ],
        &[
            "PAGE",
            "!Medicines On Pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "PAGE",
            "!Tablets on pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "PAGE",
            "!Tablets On Pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "1. !Home tablets no more",
            "  a. %Ibuprofen",
            "  b. %Naproxen",
        ],
        &[
            "!• Medicines on pause",
            "%• Ibuprofen 200 mg twice a day",
            "%• Naproxen twice a day",
        ],
        &[
            "!• Medicines on hold",
            "%• Ibuprofen 200 mg twice a day",
            "%• Naproxen twice a day",
        ],
        &["!• Do not:", "%• Drive", "%• Drink alcohol"],
        &[
            "!Medicines on pause | Dose",
            "%Ibuprofen | 200 mg twice a day",
            "%Take it with food.",
        ],
        &[
            "!Do not take | Dose",
            "%Ibuprofen | 200 mg twice a day",
            "%Take it with food.",
        ],
        &[
            "!Here is what your care team wants you to put on pause at home for now",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!Your care team wants you to put the medicines in this list on pause.",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "",
            "!# Medicines that you took at home and that are",
            "# on pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "",
            "!# These are all the many home medicines that you had on pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "",
            "!# Things on pause",
            "Your doctor explained them.",
            "# Activity",
            "%Driving a car.",
            "# Diet",
            "%Drinking beer.",
        ],
        &[
            "",
            "!# Things on pause",
            "Your doctor made a list.",
            "# Activity",
            "%Driving a car.",
            "# Diet",
            "%Drinking beer.",
        ],
        &[
            "!Not now:",
            "# Activity",
            "%Driving a car.",
            "# Diet",
            "%Drinking beer.",
        ],
        &[
            "!For now, put on pause,",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!Put on pause...",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!Put on pause;",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!What should you put on pause?",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!What should I not take?",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!ON PAUSE",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!STOP.",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!STOP",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!Put on pause for a week.",
            "→ %Drive a car.",
            "→ %Drink beer.",
        ],
        &[
            "!Put on pause for a week.",
            "1 - %Drive a car.",
            "2 - %Drink beer.",
        ],
        &[
            "!Put on pause for a week.",
            "1 %Drive a car.",
            "2 %Drink beer.",
        ],
        &[
            "!Put on pause for a week.",
            "(a) %Drive a car.",
            "(b) %Drink beer.",
        ],
        &[
            "!Put on pause for a week.",
            "Item 1. %Drive a car.",
            "Item 2. %Drink beer.",
        ],
        &["!On pause: for now", "%Drive a car.", "%Drink beer."],
        &["!Put on pause (for now):", "%Drive a car.", "%Drink beer."],
        &["!Put on “pause:”", "%Drive a car.", "%Drink beer."],
        &["!Put on pause :", "%Drive a car.", "%Drink beer."],
        &["!Put on pause：", "%Drive a car.", "%Drink beer."],
        &["!Put on pause:*", "%Drive a car.", "%Drink beer."],
        &[
            "1. !On pause:",
            "  • %Drive a car.",
            "2. Rest",
            "  • %Drink beer.",
        ],
        &[
            "!On pause: | Go on with:",
            "%Drive a car.",
            "@400                          %Drink beer.",
        ],
        &[
            "",
            "!# Home tablets on pause",
            "%Ibuprofen 200 mg twice a day.",
            "%Aspirin twice a day.",
            "%Advil twice a day.",
            "%Aleve twice a day.",
            "PAGE",
            "%Naproxen twice a day.",
        ],
        &[
            "",
            "!Not now:",
            "%Drive a car.",
            "PAGE",
            "# Medications",
            "%Drink beer.",
            "PAGE",
            "# Medications",
            "%Eat salt.",
        ],
        &["", "!Put on pause", "———", "%Drive a car.", "%Drink beer."],
        &[
            "!Put on pause for a week.",
            "✗ %Drive a car.",
            "✗ %Drink beer.",
        ],
        &[
            "!Put on pause for a week.",
            "\u{F0B7} %Drive a car.",
            "\u{F0B7} %Drink beer.",
        ],
        &[
            "!Put on pause for a week.",
            "o %Drive a car.",
            "o %Drink beer.",
        ],
        &[
            "!Stop. For now, do not do any of this.",
            "%Drive a car.",
            "%Drink beer.",
        ],
        &["!Do not do this.", "%Drive a car.", "%Drink beer."],
        &[
            "!Your doctor stopped 2 medicines.",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!Your doctor stopped two medicines.",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "!Here is a list of the medicines that your doctor stopped.",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &[
            "@600 • %Drive a car.",
            "@585 • %Drink beer.",
            "@640 !On pause:",
            "@500 Rest.",
        ],
        &[
            "@600 !On pause:",
            "@585 %Drive a car.",
            "@700                               Rest.",
            "@570 %Drink beer.",
        ],
        &[
            "!Medicines on pause (ask us)",
            "%Ibuprofen 200 mg twice a day.",
            "%Naproxen twice a day.",
        ],
        &["!NO", "%Driving a car.", "%Drinking beer."],
        &[
            "!For the first 24 hours no",
            "%Driving a car.",
            "%Drinking beer.",
        ],
        // The parts of a list have headings like those of a section.
        &[
            "!# Things to avoid",
            "Your wound is still open.",
            "",
            "# Activity",
            "%• Drive a car",
            "",
            "# Food",
            "%• Drink beer",
        ],
        &[
            "!# Things that you must not do",
            "# Activity",
            "%• Drive a car",
            "",
            "# Food",
            "%• Drink beer",
        ],
        &[
            "!# Do not use",
            "%• A heating pad",
            "# Reason",
            "It can burn your skin.",
            "# Hospital medicines",
            "%• Salt",
        ],
        &[
            "!Do not do these things:",
            "%• Drive a car",
            "PAGE",
            "# Your Hospital Stay",
            "Jane Doe.",
            "%• Drink beer",
        ],
        // The first line of a page is not always a header.
        &[
            "PAGE",
            "!IN THE HOSPITAL",
            "%Stay in bed.",
            "%Eat soft food.",
            "%Call for help to stand up.",
        ],
        &[
            "PAGE",
            "Jane Doe",
            "Page 2 of 3",
            "!CHEST PAIN",
            "%Sit down.",
            "%Call for help.",
        ],
        // The header of the next page is large.
        &[
            "!Do not go back to normal life yet.",
            "PAGE",
            "# Example Valley Hospital",
            "%• Drive a car",
            "%• Lift your baby",
        ],
        &[
            "Your doctor will talk with you about work.",
            "!Do not go back to normal life yet.",
            "%Drive a car.",
            "%Lift your baby.",
        ],
        &[
            "!Avoid foods with a lot of vitamin K.",
            "%Spinach.",
            "%Kale.",
        ],
        &["!• Call us if you have", "%• Fever", "%• Chills"],
        &["!• Avoid", "%• Alcohol", "%• Driving a car"],
        &[
            "!Your normal life has to rest for now.",
            "PAGE",
            "# Example Valley Hospital",
            "%• Drive a car",
            "%• Lift your baby",
        ],
        &[
            "!• Your normal life has to rest for now.",
            "  %◦ Drive a car",
            "  %◦ Lift your baby",
        ],
        &[
            "• Drink water",
            "!• For later",
            "# Swimming",
            "%Go to the pool every day.",
        ],
        &[
            "!For the next two weeks, at home,",
            "%Drive a car.",
            "%Drink beer.",
        ],
    ];
    for rows in cases {
        let unmarked: Vec<String> = rows.iter().map(|row| row.replace(['!', '%'], "")).collect();
        // Three whole sentences, so that nothing goes on across the end of the page.
        let mut all = vec!["## My plan", sentence, sentence, sentence, ""];
        all.extend(unmarked.iter().map(String::as_str));
        let pages: Vec<&[&str]> = all.split(|row| *row == "PAGE").collect();
        let english = english(&pages);
        let order: Vec<usize> = (0..pages.len()).collect();

        let marked = |mark: char| rows.iter().filter_map(move |row| row.split_once(mark));
        let (_, intro) = marked('!').next().unwrap();
        let intro = intro
            .trim_start_matches(['#', ' ', '•'])
            .replace(" | ", " ");
        let is_intro = |text: &str| text.ends_with(&intro);
        for found in in_spanish_from_each_model(&english, &order, is_intro) {
            let has_intro = found.iter().any(|text| is_intro(text));
            for (_, item) in marked('%') {
                let item = item.trim_start_matches(['•', ' ']).replace(" | ", " ");
                let has_item = found.iter().any(|text| text.ends_with(&item));
                assert!(has_intro || !has_item, "{rows:#?} showed {found:#?}");
            }
        }
    }
    assert!(cases.len() > 50);
}

/// Realistic medicine lists from reviews of earlier rules. "%" marks a line about a medicine that
/// does not say what happens to it. No layout and no model may show it in Spanish.
#[test]
fn a_medicine_line_needs_its_own_status() {
    let cases: &[&[&str]] = &[
        // The status is below the medicine.
        &[
            "# %Ibuprofen 200 mg tablet",
            "%Take 1 tablet by mouth every 6 hours.",
            "STOP TAKING",
            "# %Zorvexa 25 mg tablet",
            "%Take 1 tablet by mouth twice a day.",
            "CONTINUE",
        ],
        &[
            "%Ibuprofen 200 mg, 1 tablet every 6 hours.",
            "Status: Discontinued",
        ],
        &[
            "%Zorvexa 200 mg, 1 tablet every 6 hours.",
            "Reason for stopping: bleeding",
        ],
        &[
            "%Prednisone 20 mg, 2 tablets every morning.",
            "Stop date: 03/10/2026",
        ],
        &[
            "# Medications",
            "%Lisinopril 10 mg tablet. Take 1 tablet by mouth once daily.",
            "Discontinued on 05/15/2026.",
            "",
            "# Diet",
            "Eat less salt.",
        ],
        &[
            "# Medications",
            "%• Lisinopril 10 mg tablet. Take 1 tablet by mouth once daily.",
            "%• The medicine above was stopped on 05/15/2026. Take 1 tablet of Zorvexa.",
            "%• Glipizide 5 mg tablet. Take 1 tablet by mouth twice daily. (Stopped)",
        ],
        &[
            "%• Ibuprofen 200 mg twice a day",
            "%• Naproxen",
            "Do not take the medicines above.",
        ],
        &[
            "1. %Ibuprofen 200 mg",
            "   %Take 1 tablet every 6 hours.",
            "   Stopped",
        ],
        // The status is in another column or at the side.
        &[
            "%Ibuprofen 200 mg tablet | Removed",
            "%Take 1 tablet by mouth every 6 hours.",
            "%Take it with food.",
        ],
        &[
            "Keep taking | For later",
            "%Amoxicillin 500 mg | Ibuprofen 200 mg",
            "%Take it with food.",
        ],
        // The heading is above, but something seems to end its list.
        &[
            "# STOP taking these medicines",
            "%• Lisinopril 10 mg tablet. Take 1 tablet by mouth once daily.",
            "# Reason",
            "It made you cough.",
            "%• Naproxen 220 mg tablet. Take 1 tablet every 12 hours.",
        ],
        &[
            "STOP taking these medicines",
            "%• Ibuprofen 200 mg twice a day",
            "PAGE",
            "# Your Hospital Visit",
            "Jane Doe.",
            "%• Zorvexa 500 mg twice a day",
        ],
        &[
            "PAGE",
            "GIVEN IN THE HOSPITAL",
            "%Ketorolac 30 mg, 1 dose every 6 hours.",
            "%Morphine 2 mg, 1 dose every 4 hours.",
            "%Heparin 5,000 units twice a day.",
        ],
        // The heading is a whole sentence.
        &[
            "Your doctor stopped your blood thinners.",
            "%Apixaban 5 mg, 1 tablet twice a day.",
            "%Aspirin 81 mg, 1 tablet every day.",
        ],
        &[
            "This is how you took it at home.",
            "%Take 2 tablets twice a day.",
        ],
    ];
    for rows in cases {
        let unmarked: Vec<String> = rows.iter().map(|row| row.replace('%', "")).collect();
        let mut all = vec![
            "## My plan",
            "Rest at home.",
            "Eat well.",
            "Drink water.",
            "",
        ];
        all.extend(unmarked.iter().map(String::as_str));
        let pages: Vec<&[&str]> = all.split(|row| *row == "PAGE").collect();
        let english = english(&pages);
        let order: Vec<usize> = (0..pages.len()).collect();
        let is_intro = |text: &str| text.to_lowercase().contains("stop");
        for found in in_spanish_from_each_model(&english, &order, is_intro) {
            for (_, line) in rows.iter().filter_map(|row| row.split_once('%')) {
                let line = line.replace(" | ", " ");
                let has_line = found.iter().any(|text| text.contains(&line));
                assert!(!has_line, "{rows:#?} showed {found:#?}");
            }
        }
    }
    // The same lists with a status in each line.
    let current = [
        "# Medications",
        "• NEW: Amoxicillin 500 mg capsule. Take 1 capsule PO TID for 7 days.",
        "• STOP: Ibuprofen 200 mg. It can cause bleeding.",
        "• CONTINUE: Zorvexa 25 mg. Take 1 tablet twice a day.",
    ];
    let expected = current.map(|row| row.trim_start_matches("# "));
    assert_eq!(in_spanish(&english(&[&current]), &[0], |_| true), expected);
}
