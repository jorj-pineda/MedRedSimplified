//! Checks that no line is in Spanish when the line that introduces it is not.

use super::*;
use crate::page_view::Part as ViewPart;
use crate::segments;
use crate::segments::tests::layout;
use locking::{Language, lock};
use std::cell::RefCell;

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
    let mut context = HashSet::new();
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
        translate_segments(*page, sources, &mut context, || true, translate, send);
    }
    shown.into_inner()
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
    // The items follow when the heading is in Spanish.
    let past = ["# Past medicines", items[0], items[1]];
    let found = in_spanish(&english(&[&past]), &[0], locks);
    assert_eq!(found, ["Past medicines", items[0], items[1]]);
}

#[test]
fn needs_the_introduction_on_an_earlier_page() {
    let first = [
        "# Past medicines",
        "• Lisinopril 10 mg once daily.",
        "• Aspirin 81 mg once daily.",
        "Page 1 of 2",
    ];
    let second = [
        "• Naproxen 220 mg once daily.",
        "",
        "# Activity",
        "Walk every day.",
    ];
    let english = english(&[&first, &second]);
    let after = ["Activity", "Walk every day."];
    // Nobody opened the first page yet, so nobody knows if its heading is in Spanish.
    assert_eq!(in_spanish(&english, &[1], locks), after);
    let found = in_spanish(&english, &[0, 1], locks);
    assert!(
        found.contains(&"• Naproxen 220 mg once daily.".to_string()),
        "{found:?}"
    );
    let rejects_heading = |text: &str| text != "Past medicines";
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
    const FIRST: &str = "Ibuprofen 200 mg twice a day";
    const SECOND: &str = "Drink one beer every day";
    type Style = dyn Fn(&str) -> Vec<String>;
    let styles: [&Style; 8] = [
        &|item| vec![format!("• {item}")],
        &|item| vec![format!("- {item}.")],
        &|item| vec![format!("  ◦ {item}.")],
        &|item| vec![format!("•{item}")],
        &|item| vec![format!("{}. {item}", if item == FIRST { 1 } else { 2 })],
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
    for intro in &intros {
        let can_lock = locks(intro.text);
        for size in ["", "# ", "## "] {
            for style in styles {
                for middle in breaks {
                    let mut rows = vec!["## My plan".to_string(), sentence.to_string()];
                    rows.push(String::new());
                    rows.push(format!("{size}{}", intro.text));
                    rows.extend(style(FIRST));
                    rows.extend(middle.iter().map(|row| row.to_string()));
                    rows.extend(style(SECOND));
                    rows.extend(["", "## Diet", "Eat fruit."].map(str::to_string));
                    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                    let pages: Vec<&[&str]> = rows.split(|row| *row == "PAGE").collect();
                    let english = english(&pages);
                    let all: Vec<usize> = (0..pages.len()).collect();

                    for rejects_intro in [false, true] {
                        let accepts = |text: &str| text != intro.text || can_lock && !rejects_intro;
                        let found = in_spanish(&english, &all, accepts);
                        let has_intro = found.iter().any(|text| text == intro.text);
                        let is_item =
                            |text: &&String| text.contains(FIRST) || text.contains(SECOND);
                        let items = found.iter().filter(is_item).count();
                        assert!(
                            items == 0 || has_intro && !intro.has_guard,
                            "{rows:#?} showed {found:#?}"
                        );
                        shown_items += items;
                        // The next section does not stay in English for no reason.
                        assert!(found.contains(&"Eat fruit.".to_string()), "{rows:#?}");
                    }
                    // The reader can open the second page first.
                    if pages.len() > 1 {
                        let found = in_spanish(&english, &[1], |_| true);
                        assert!(!found.iter().any(|text| text.contains(SECOND)), "{rows:#?}");
                    }
                }
            }
        }
    }
    // The test would mean nothing if every list stayed in English.
    assert!(shown_items > 300, "{shown_items}");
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
    ];
    for rows in cases {
        let unmarked: Vec<String> = rows.iter().map(|row| row.replace(['!', '%'], "")).collect();
        let mut all = vec!["## My plan", sentence, sentence, ""];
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
        for rejects_intro in [false, true] {
            let accepts = |text: &str| locks(text) && !(rejects_intro && is_intro(text));
            let found = in_spanish(&english, &order, accepts);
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
