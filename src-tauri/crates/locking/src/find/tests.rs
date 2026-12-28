//! Tests on the values that the reader shows beside the original text.

use super::*;
use crate::{LeaveOriginal, glossary, lock};
use regex::Regex;
use std::path::Path;

const UNCLEAR: &str = "unclear";

/// Lines with one column.
fn text_lines(lines: &[String]) -> Vec<TextLine> {
    let line = |text: &String| TextLine {
        text: text.clone(),
        columns: Vec::new(),
    };
    lines.iter().map(line).collect()
}

/// Each value of each line with its Spanish explanation, or `UNCLEAR`.
fn spanish(lines: &[&str]) -> Vec<Vec<(String, String)>> {
    let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
    let found = find_values(&text_lines(&lines)).into_iter().zip(&lines);
    let of_line = |(values, line): (Vec<FoundValue>, &String)| {
        let text = |value: FoundValue| match value.explanation {
            Explanation::Known { spanish, .. } => (line[value.range].to_string(), spanish),
            Explanation::Unclear => (line[value.range].to_string(), UNCLEAR.to_string()),
        };
        values.into_iter().map(text).collect()
    };
    found.map(of_line).collect()
}

fn check(cases: &[(&str, &[(&str, &str)])]) {
    let mut wrong = Vec::new();
    for (line, expected) in cases {
        let found = spanish(&[line]).remove(0);
        let is_same = found.len() == expected.len()
            && found
                .iter()
                .zip(*expected)
                .all(|(a, b)| a.0 == b.0 && a.1 == b.1);
        if !is_same {
            wrong.push((line, found));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Invented sentences from the tests of this workspace.
fn sentences() -> Vec<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| std::fs::read_to_string(folder.join(path)).unwrap();
    let mut lines: Vec<String> = Vec::new();
    for name in ["discharge-summary", "lab-report"] {
        let text = read(&format!("../../../tests/fixtures/{name}.txt"));
        lines.extend(text.lines().map(str::to_string));
    }
    for name in ["right-translations", "wrong-translations"] {
        let text = read(&format!("tests/{name}.txt"));
        let english = text.lines().filter_map(|line| line.split_once(" | "));
        lines.extend(english.map(|(english, _)| english.to_string()));
    }
    let text = read("tests/false-alarms.txt");
    let english = text.lines().filter_map(|line| line.strip_prefix("= "));
    lines.extend(english.map(str::to_string));
    // Every quoted text in the other tests, which hold most of the hard cases.
    static QUOTED: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r#""([A-Z0-9][^"\\\n]* [^"\\\n]*)""#).unwrap());
    for path in ["tests/locking.rs", "src/tests.rs"] {
        let text = read(path);
        let quoted = QUOTED
            .captures_iter(&text)
            .map(|found| found[1].to_string());
        lines.extend(quoted.filter(|text| !text.contains(['{', '}'])));
    }
    let single_spaces = |line: &String| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lines: Vec<String> = lines.iter().map(single_spaces).collect();
    lines.sort();
    lines.dedup();
    assert!(lines.len() > 500, "{}", lines.len());
    lines
}

#[test]
fn agrees_with_lock_on_every_test_sentence() {
    let mut wrong = Vec::new();
    for line in sentences() {
        let found = find_values(&text_lines(std::slice::from_ref(&line))).remove(0);
        let has_unclear = found.iter().any(|v| v.explanation == Explanation::Unclear);
        match lock(&line, DateOrder::of_document(&line)) {
            Err(LeaveOriginal::UnknownNumber | LeaveOriginal::UnknownFrequency) => {
                if !has_unclear {
                    wrong.push(format!("not marked: {line}"));
                }
            }
            Err(_) => {}
            Ok(locked) => {
                for value in found {
                    let source = &line[value.range];
                    if value.kind == ValueKind::Instruction {
                        // The model translates "call 911" itself.
                        continue;
                    }
                    if value.kind == ValueKind::Term && source.starts_with('x') {
                        // `lock` has no explanation for "x 7 days".
                        continue;
                    }
                    let Explanation::Known { english, spanish } = value.explanation else {
                        continue;
                    };
                    let is_same = locked.values.iter().any(|locked| {
                        locked.source.trim_end_matches(" L") == source
                            && locked.english == english
                            && locked.spanish == spanish
                    });
                    if !is_same {
                        wrong.push(format!("{source} in {line}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Once" is Spanish for eleven, so no English frequency can stay without a word about it.
#[test]
fn leaves_no_frequency_without_an_explanation_or_a_mark() {
    let mut lines = sentences();
    // At least one text for each entry in the glossary, alone and in a sentence.
    let terms = "P.O.|PO|S.L.|SL|B.I.D.|BID|T.I.D.|TID|Q.I.D.|QID|Q.H.S.|QHS|Q.O.D.|QOD|Q.D.|QD|QAM|QPM\
        |P.R.N.|PRN|as needed|if necessary|when required|once daily|once a day|once-daily|once per day\
        |twice daily|twice a day|twice-daily|every other day|once weekly|once a week|twice weekly\
        |twice per week|once monthly|once a month|every hour|each hour|hourly|every day|each day|daily\
        |every week|weekly|every month|monthly|every morning|each morning|every night|each evening\
        |nightly|at bedtime|NSAIDs|NSAID|every 6 hours|every 4 to 6 hours|every one hour|q6h|q 8 hrs\
        |q4-6h|every 30 minutes|q15min|every 2 days|q2d|every 3 weeks|q3wks|q2w|every 6 months\
        |3 times a day|3x daily|three times per week|1 time a month|2 x weekly|3 times each day|4x/day\
        |biweekly|bi-weekly|semi-weekly|bimonthly|fortnightly|3 times per hour|once every 6 hours|once\
        |once or twice|twice|thrice|thrice weekly|q12|q|BIW|TIW|MWF|M/W/F|T/Th|every few hours\
        |every couple of days|every second day|every third day|every year|every minute\
        |every afternoon|each time|every 6|x3 daily|5 x daily|per hour|per day|per week|a day|a week\
        |every|every meal|each meal|every Monday|yearly|qwk|qAC|BIDAC|h.s.|HS|OD|AC|3 times\
        |5 mL/hr|10 units/hr|1 tablet/day|2 g/day|5 mcg/kg/min|units/24 hours";
    for term in terms.split('|') {
        lines.push(term.to_string());
        lines.push(format!("Take 1 tablet {term} for pain."));
        lines.push(format!("TAKE 1 TABLET {}", term.to_uppercase()));
    }
    let all = lines.join("\n");
    let mut patterns: Vec<&str> = glossary::TERMS.iter().map(|term| term.pattern).collect();
    patterns.extend(glossary::PERIODS.iter().map(|period| period.pattern));
    patterns.extend(glossary::TIMES_PER.iter().map(|(pattern, _)| *pattern));
    for pattern in patterns {
        let pattern = Regex::new(&format!(r"(?i)\b(?:{pattern})")).unwrap();
        assert!(pattern.is_match(&all), "add a text for {pattern}");
    }

    let left_over = Regex::new(
        r"(?i)\b(?:once|twice|thrice|every|hourly|daily|nightly|(?:\w+-?)?weekly|(?:bi)?monthly|yearly|fortnightly|q ?\d*[dhw]?|[BTQ]ID|QOD|QHS|QAM|QPM|PRN|PO|SL|BIW|TIW|\d+x)\b|/ ?(?:hr|h|day|min)\b(?:[^/]|$)",
    )
    .unwrap();
    // "PO" is also a part of an address.
    let address = Regex::new(r"(?i)\bP\.?O\.? Box\b").unwrap();
    let mut wrong = Vec::new();
    for line in lines {
        let mut rest = String::new();
        let mut end = 0;
        for value in find_values(&text_lines(std::slice::from_ref(&line))).remove(0) {
            rest.push_str(&line[end..value.range.start]);
            rest.push('#');
            end = value.range.end;
            let is_bare = value.kind == ValueKind::Term
                && matches!(&value.explanation, Explanation::Known { spanish, .. } if spanish.is_empty());
            if is_bare {
                wrong.push(format!("no Spanish: {line}"));
            }
        }
        rest.push_str(&line[end..]);
        if left_over.is_match(&address.replace_all(&rest, "")) {
            wrong.push(format!("left over: {line} -> {rest}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn keeps_the_clear_parts_beside_an_unclear_one() {
    check(&[
        (
            "Take 1 tablet TID AC.",
            &[("1", ""), ("TID", "tres veces al día"), ("AC", UNCLEAR)],
        ),
        (
            "Give 5 mL/hr, then 10 units/hr and 5 mg BID.",
            &[
                ("5 mL/hr", UNCLEAR),
                ("10", ""),
                ("units/hr", UNCLEAR),
                ("5 mg", ""),
                ("BID", "dos veces al día"),
            ],
        ),
        (
            "Take 1/2 tablet daily. The maximum dose is 4 tablets. Use it for 7 days.",
            &[
                ("1/2", ""),
                ("daily", "todos los días"),
                ("maximum", UNCLEAR),
                ("4", UNCLEAR),
                ("7", ""),
            ],
        ),
        (
            "Take 1 tablet once every 6 hours or 2 g/day.",
            &[
                ("1", ""),
                ("once every 6 hours", UNCLEAR),
                ("2 g/day", UNCLEAR),
            ],
        ),
        (
            "Take 1 capsule PO QID x 7d.",
            &[
                ("1", ""),
                ("PO QID", "por la boca, cuatro veces al día"),
                ("x 7d", "por 7 días"),
            ],
        ),
        ("Take x3 daily.", &[("x3 daily", UNCLEAR)]),
        ("Take bi-weekly.", &[("weekly", UNCLEAR)]),
        ("Every day except Sunday.", &[("Every day except", UNCLEAR)]),
    ]);
}

#[test]
fn keeps_lab_results_as_written() {
    check(&[
        (
            "Hemoglobin 11.6 L g/dL 12.0-15.5",
            &[("11.6", ""), ("12.0-15.5", "")],
        ),
        (
            "eGFR >60 mL/min/1.73 m2 >59",
            &[(">60 mL/min/1.73 m2", ""), (">59", "")],
        ),
        ("WBC 11.8 x10³/uL", &[("11.8 x10³/uL", "")]),
        ("Drink 2 L a day.", &[("2 L", ""), ("a day", "al día")]),
    ]);
}

#[test]
fn labels_the_order_of_a_date_or_says_that_it_is_unclear() {
    let clear = spanish(&["Seen 03/04/2026", "Return 03/16/2026"]);
    assert_eq!(clear[0][0].1, "mes/día/año");
    assert_eq!(clear[1][0].1, "mes/día/año");
    let day_first = spanish(&["Seen 03/04/2026", "Return 16/03/2026"]);
    assert_eq!(day_first[0][0].1, "día/mes/año");
    for lines in [
        &["Seen 03/04/2026"][..],
        &["Seen 03/04/2026", "Return 03/16/2026", "Born 16/03/1950"],
    ] {
        assert_eq!(spanish(lines)[0][0].1, glossary::UNCLEAR_DATE.1);
    }
}

#[test]
fn withholds_every_explanation_on_a_line_it_could_not_read() {
    for line in [
        "Take 5\u{FFFD} mg BID",
        "\u{FFFD}",
        "Take {1} BID 03/16/2026",
    ] {
        let found = spanish(&["Take 1 tablet BID.", line, "Take 1 tablet TID."]);
        assert!(found[1].iter().all(|(_, text)| text == UNCLEAR), "{line}");
        assert_eq!(found[0][1].1, "dos veces al día", "{line}");
        assert_eq!(found[2][1].1, "tres veces al día", "{line}");
    }
}

#[test]
fn never_explains_a_value_across_two_lines() {
    for (first, second) in [
        ("Take twice", "a day"),
        ("Take 1 tablet every", "6 hours"),
        ("Take 1 tablet once", "daily"),
        ("Take 1 tablet twice-", "daily"),
        ("Take up to", "3 times a day"),
        ("Take 3 times", "a day"),
        ("Do not take more than", "4 tablets"),
        ("The normal range is 4.0-", "11.0"),
        ("Return March 7,", "2026"),
        ("Return 03/04/", "2026"),
        ("Take 0.", "5 mg"),
        ("Take 500", "mg with food"),
        ("Give 10 units/", "hr"),
        ("TAKE TWICE", "A DAY"),
    ] {
        let found = spanish(&[first, second]);
        let last = found[0].last();
        assert!(
            last.is_some_and(|(_, text)| text == UNCLEAR),
            "{first} / {second}: {found:?}"
        );
        let next = found[1].first();
        assert!(
            next.is_some_and(|(_, text)| text == UNCLEAR),
            "{first} / {second}: {found:?}"
        );
    }
    // The next line can change what the words mean.
    let found = spanish(&["Take 1 tablet a day", "or two before surgery."]);
    assert_eq!(found[0][1].1, UNCLEAR);
    let found = spanish(&["Take 1 tablet", "a day."]);
    assert_eq!(found[1][0].1, UNCLEAR);
}

#[test]
fn keeps_separate_lines_apart() {
    let cells = [
        "Sodium",
        "139",
        "mmol/L",
        "135-145",
        "\u{2611}",
        "BID",
        "Potassium",
    ];
    let found = spanish(&cells);
    assert_eq!(found[1], [("139".to_string(), String::new())]);
    assert_eq!(found[3], [("135-145".to_string(), String::new())]);
    assert_eq!(found[5][0].1, "dos veces al día");
    let found = spanish(&["Take 1 tablet a day", "Metoprolol 25 mg BID"]);
    assert_eq!(found[0][1].1, "al día");
    assert_eq!(found[1][2].1, "dos veces al día");
    let found = spanish(&["- Aspirin 81 mg daily", "- Ticagrelor 90 mg BID"]);
    assert_eq!(found[0][2].1, "todos los días");
    assert_eq!(found[1][0].1, "");
}

/// The one value that each text has, and its Spanish explanation.
fn has_one(cases: &[(&str, &str, &str)]) {
    for (line, value, expected) in cases {
        let found = spanish(&[line]).remove(0);
        let found = found.iter().find(|(source, _)| source == value);
        assert_eq!(
            found.map(|(_, text)| text.as_str()),
            Some(*expected),
            "{value} in {line}"
        );
    }
}

/// Every word with a letter is in an unclear value.
fn is_all_unclear(text: &str) -> bool {
    let line = [text.to_string()];
    let mut end = 0;
    let mut rest = String::new();
    for value in find_values(&text_lines(&line)).remove(0) {
        if value.explanation != Explanation::Unclear {
            return false;
        }
        rest.push_str(&text[end..value.range.start]);
        end = value.range.end;
    }
    rest.push_str(&text[end..]);
    !rest.contains(char::is_alphanumeric)
}

#[test]
fn marks_short_forms_that_run_on_or_have_no_explanation() {
    let words = "QDAILY qDaily qdaily BIDprn BIDPRN TIDprn QHSprn QIDprn QDPRN DAILYPRN PRNPAIN t.i.w. b.i.w. QACHS \
        EOD eod EOW qweekly qmonthly qevening qmorning qnight qbedtime qhourly qMon qSunday qyr QOWK \
        BIDx7days BIDx7 TIDx10 TIDx10d QIDx7d dailyx5 Dailyx5d weeklyx4 PRNq8h q8hPRN 1xD 2xD BID1 BID\u{b2} \
        TIDAC BIDWM PObid POQD POBIDx7 SLPRN IVq8h POx1 every8hours everyday everynight \
        TDS QDS BD nocte ACHS semiannually biannually quarterly yearly M-F MWF MoWeFr TuThSa tab/d";
    for word in words.split_whitespace() {
        assert!(is_all_unclear(word), "{word}");
    }
    for text in [
        "8 hourly",
        "6-hourly",
        "eight hourly",
        "3 x's per day",
        "2x's daily",
        "per 24 hours",
        "q day",
        "q week",
        "q evening",
    ] {
        let found = spanish(&[text]).remove(0);
        assert!(!found.is_empty(), "{text}");
        assert!(
            found.iter().all(|(_, spanish)| spanish == UNCLEAR),
            "{text}"
        );
    }
    // Words that only look like short forms.
    for text in [
        "The bidder has a tidy tide pool and tidal volume.",
        "QT and QTc on the ECG, Qty and QRS.",
        "Ask everyone about everything everywhere.",
        "A quick quiz about quinoa.",
    ] {
        assert!(spanish(&[text])[0].is_empty(), "{text}");
    }
    has_one(&[
        ("Take it 3xday", "3xday", "3 veces al día"),
        ("Take it q6h", "q6h", "cada 6 horas"),
        ("Take it 2 daily", "daily", "todos los días"),
    ]);
}

#[test]
fn reads_dates_with_spaces_and_dots() {
    for date in [
        "03 / 04 / 2026",
        "03.04.2026",
        "03. 04. 2026",
        "03.04.26",
        "03 - 04 - 2026",
        "03\\04\\2026",
    ] {
        let alone = spanish(&[&format!("Seen {date}.")]);
        assert_eq!(
            alone[0],
            [(date.to_string(), glossary::UNCLEAR_DATE.1.to_string())]
        );
        for (other, order) in [
            ("Return 03/16/2026", "mes/día/año"),
            ("Return 16/03/2026", "día/mes/año"),
            // The other date can have dots or spaces too.
            ("Return 03.16.2026", "mes/día/año"),
            ("Return 16 / 03 / 2026", "día/mes/año"),
        ] {
            let found = spanish(&[&format!("Seen {date}"), other]);
            assert_eq!(found[0], [(date.to_string(), order.to_string())]);
        }
        let disagree = spanish(&[date, "03/16/2026", "16.03.2026"]);
        assert_eq!(disagree[0][0].1, glossary::UNCLEAR_DATE.1);
    }
    let not_real = spanish(&["Seen 13.14.2026"]);
    assert_eq!(
        not_real[0],
        [("13.14.2026".to_string(), UNCLEAR.to_string())]
    );
    // A dose with three parts and a longer number are not dates.
    for text in [
        "Take 5 / 10 / 2000 mg",
        "Call 1.03.04.2026",
        "Range 3.5-5.1",
    ] {
        let found = spanish(&[text]).remove(0);
        assert!(
            !found
                .iter()
                .any(|(_, text)| text == glossary::UNCLEAR_DATE.1),
            "{text}"
        );
    }
}

#[test]
fn explains_a_count_that_is_written_twice() {
    has_one(&[
        (
            "Take it 2 (two) times daily.",
            "2 (two) times daily",
            "2 veces al día",
        ),
        (
            "Take it two (2) times a day.",
            "two (2) times a day",
            "2 veces al día",
        ),
        (
            "Take it 1 (one) time each day.",
            "1 (one) time each day",
            "una vez al día",
        ),
        (
            "Take it every 12 (twelve) hours.",
            "every 12 (twelve) hours",
            "cada 12 horas",
        ),
        (
            "Take it every twelve (12) hours.",
            "every twelve (12) hours",
            "cada 12 horas",
        ),
        (
            "Take it every 24 (twenty-four) hours.",
            "every 24 (twenty-four) hours",
            "cada 24 horas",
        ),
        (
            "Take it every 4 (four) to 6 (six) hours as needed.",
            "every 4 (four) to 6 (six) hours as needed",
            "cada 4 a 6 horas, solo si lo necesita",
        ),
        (
            "Take it up to 3 (three) times daily.",
            "up to 3 (three) times daily",
            "hasta 3 veces al día",
        ),
        // The two counts do not agree.
        (
            "Take it 2 (three) times daily.",
            "2 (three) times daily",
            UNCLEAR,
        ),
        (
            "Take it every 12 (two) hours.",
            "every 12 (two) hours",
            UNCLEAR,
        ),
        (
            "Take it every 4 (four) to 6 (five) hours.",
            "every 4 (four) to 6 (five) hours",
            UNCLEAR,
        ),
    ]);
    let line = ["2 (two) times daily".to_string()];
    let found = find_values(&text_lines(&line)).remove(0);
    assert!(
        matches!(&found[0].explanation, Explanation::Known { english, .. } if english.is_empty())
    );
}

#[test]
fn explains_how_long() {
    for (value, english, spanish) in [
        ("x 7 days", "for 7 days", "por 7 días"),
        ("x7days", "for 7 days", "por 7 días"),
        ("x 1 day", "for 1 day", "por 1 día"),
        ("X7D", "for 7 days", "por 7 días"),
        ("x 1 week", "for 1 week", "por 1 semana"),
        ("x 2 wks", "for 2 weeks", "por 2 semanas"),
        ("x 1 month", "for 1 month", "por 1 mes"),
        ("x12mo", "for 12 months", "por 12 meses"),
        ("x 5-7 days", "for 5-7 days", "por 5-7 días"),
        ("x 5 to 7 days", "for 5 to 7 days", "por 5 a 7 días"),
    ] {
        let line = [format!("Take 5 mg BID {value}.")];
        let found = find_values(&text_lines(&line)).remove(0);
        let last = found.last().unwrap();
        assert_eq!(&line[0][last.range.clone()], value);
        let expected = Explanation::Known {
            english: english.to_string(),
            spanish: spanish.to_string(),
        };
        assert!(last.explanation == expected, "{value}");
        assert!(found[1].explanation != Explanation::Unclear, "{value}");
    }
    for text in [
        "x 7",
        "x 7 doses",
        "x 2 days a week",
        "x 3 days/week",
        "x 3",
    ] {
        let found = spanish(&[&format!("Take 5 mg BID {text}")]).remove(0);
        assert_eq!(found[2].1, UNCLEAR, "{text}");
        assert_eq!(found[1].1, "dos veces al día", "{text}");
    }
    let found = spanish(&["Take 3 x 7 days"]).remove(0);
    assert!(found.iter().all(|(_, text)| text == UNCLEAR));
}

#[test]
fn marks_only_the_frequency_meaning_of_once() {
    for text in [
        "He can go back once he has been well.",
        "Rest once you are home.",
        "Once your appetite is back, eat more.",
        "Shake the bottle before each dose.",
    ] {
        assert!(spanish(&[text])[0].is_empty(), "{text}");
    }
    // "At once" stays marked, because a Spanish reader can take it for "at eleven".
    for text in [
        "Call at once.",
        "Take it once.",
        "Take it once the pain starts.",
        "Take once",
    ] {
        assert_eq!(
            spanish(&[text])[0],
            [("once".to_string(), UNCLEAR.to_string())]
        );
    }
}

#[test]
fn does_not_read_a_dose_as_a_date_or_a_line_as_a_tongue() {
    has_one(&[
        ("Dec 10 mg", "Dec 10", UNCLEAR),
        ("Dec 5 units", "Dec 5", UNCLEAR),
        ("Sep 3 tabs", "Sep 3", UNCLEAR),
        ("Dec 10 at noon", "Dec 10", "10 de diciembre"),
        (
            "Dec 10, 2026 5 mg",
            "Dec 10, 2026",
            "10 de diciembre de 2026",
        ),
        ("saline lock SL", "SL", UNCLEAR),
        ("SL line flushed QD", "SL", UNCLEAR),
        ("Nitroglycerin 0.4 mg SL", "SL", "debajo de la lengua"),
    ]);
}

#[test]
fn reads_short_years_ranges_and_years_first() {
    for date in [
        "03 / 04 / 26",
        "3 / 4 / 26",
        "3.4.26",
        "2026/03/04",
        "2026/3/4",
    ] {
        let found = spanish(&[&format!("Admitted {date}")]).remove(0);
        let warning = glossary::UNCLEAR_DATE.1.to_string();
        assert_eq!(found, [(date.to_string(), warning)]);
    }
    let found = spanish(&["Seen 03 / 04 / 26 and 3.4.26", "Return 03/16/2026"]);
    assert!(found[0].iter().all(|(_, order)| order == "mes/día/año"));
    assert_eq!(found[0].len(), 2);
    // A range is one unclear date, as it is for "03/04/2026 - 03/07/2026".
    for range in [
        "03/04/2026 - 03/07/2026",
        "03 / 04 / 2026 - 03 / 07 / 2026",
        "03 / 04 / 26 - 03 / 07 / 26",
        "03.04.2026 - 07.04.2026",
        "3.4.26–3.7.26",
        "2026/03/04 - 2026/03/07",
    ] {
        let found = spanish(&[&format!("Stay: {range}")]).remove(0);
        assert_eq!(found, [(range.to_string(), UNCLEAR.to_string())]);
    }

    let line = |text: &str| TextLine {
        text: text.to_string(),
        columns: Vec::new(),
    };
    let found = find_values(&[line("Due 03/2026")]).remove(0);
    assert_eq!(found[0].range, 4..11);
    assert!(found[0].kind == ValueKind::Date);
    for text in [
        "Take 50 / 325 / 40 mg",
        "Take 5 / 10 / 20 mg",
        "Take 3.5.2 mg",
        "Version 1.2.3",
        "Call 555.123.4567",
        "Call 555-123-4567",
        "Call 1.800.555.1212",
        "Call 12.34.56.78",
        "Dilute 1/2000",
        "Take 05/2000 mg",
    ] {
        let found = find_values(&[line(text)]).remove(0);
        assert!(
            found.iter().all(|value| value.kind != ValueKind::Date),
            "{text}"
        );
    }
}

#[test]
fn does_not_say_every_day_for_some_days_of_the_week() {
    for (text, term) in [
        ("Daily 5 days a week", "Daily"),
        ("Take 1 tab daily 5 days a week", "daily"),
        ("Take 1 tab daily, 5 days per week", "daily"),
        ("Take 1 tab daily (five days a week)", "daily"),
        ("Take 1 tab daily for 5 days a week", "daily"),
        ("Take 1 tab every day 3 days per week", "every day"),
        ("Take 1 tab every day 5-6 days/week", "every day"),
        ("Take 1 tab PO daily 5 days a week", "PO daily"),
        ("Nightly 5 days a week", "Nightly"),
        ("Every morning 5 days a week", "Every morning"),
        ("Take 1 tab QAM 5 days a week", "QAM"),
        ("Take 1 tab QPM 5 days a week", "QPM"),
        ("Take 1 tab every evening 5 days a week", "every evening"),
        ("Take 1 tab nightly, 5 nights a week", "nightly"),
        ("Take 1 tab every night 3 days per week", "every night"),
    ] {
        has_one(&[(text, term, UNCLEAR)]);
    }
    has_one(&[
        ("Take daily for 5 days", "daily", "todos los días"),
        ("Take nightly for 5 days", "nightly", "cada noche"),
        ("Take daily. Walk 5 days a week", "daily", "todos los días"),
        (
            "Take twice daily 3 days a week",
            "twice daily",
            "dos veces al día",
        ),
    ]);
    for (first, second) in [
        ("Take daily", "5 days a week"),
        ("Take daily 5", "days a week"),
        ("Take daily 5 days", "a week"),
        ("Take nightly", "5 nights a week"),
    ] {
        let found = spanish(&[first, second]);
        assert_eq!(found[0][0].1, UNCLEAR, "{first} / {second}");
    }
}

#[test]
fn a_time_label_leaves_the_date_before_it_clear() {
    let month_first = "mes/día/año";
    let unsure = glossary::UNCLEAR_DATE.1;
    check(&[
        (
            "Date: 03/14/2026 Time: 9:00",
            &[("03/14/2026", month_first), ("9:00", "")],
        ),
        (
            "Date: 03/04/2026 Time: 9:00",
            &[("03/04/2026", unsure), ("9:00", "")],
        ),
        (
            "03/04/2026 Time 9:00 AM",
            &[("03/04/2026", unsure), ("9:00 AM", "")],
        ),
        ("Date: 03/04/2026 Time:", &[("03/04/2026", unsure)]),
        // A count, or a date that is not clear.
        (
            "Seen 03/14/2026 time 3 per day",
            &[("03/14/2026 time 3", UNCLEAR), ("per day", "al día")],
        ),
        ("Take 3 time", &[("3 time", UNCLEAR)]),
        ("Take 3 Time: 9:00", &[("3 Time", UNCLEAR), ("9:00", "")]),
        ("03/04/2026 times 3", &[("03/04/2026 times 3", UNCLEAR)]),
    ]);
    let found = spanish(&["Date: 03/04/2026", "Time: 9:00"]);
    assert_eq!(found[0], [("03/04/2026".to_string(), unsure.to_string())]);
}

#[test]
fn explains_q_day_as_qd() {
    let once = "una vez al día";
    check(&[
        ("Take 5 mg qDay", &[("5 mg", ""), ("qDay", once)]),
        (
            "Take 5 mg PO QDay PRN",
            &[
                ("5 mg", ""),
                ("PO", "por la boca"),
                ("QDay", once),
                ("PRN", "solo si lo necesita"),
            ],
        ),
        ("QDAY", &[("QDAY", once)]),
        ("Take 5 mg qDay/PRN", &[("5 mg", ""), ("qDay/PRN", UNCLEAR)]),
        ("x-qday", &[("qday", UNCLEAR)]),
        ("qDays", &[("qDays", UNCLEAR)]),
        ("q day", &[("q day", UNCLEAR)]),
    ]);
    let english =
        |text: &str| match &find_values(&text_lines(&[text.to_string()]))[0][0].explanation {
            Explanation::Known { english, .. } => english.clone(),
            Explanation::Unclear => UNCLEAR.to_string(),
        };
    assert_eq!(english("qDay"), "once a day");
    assert_eq!(english("qDay"), english("qd"));
}

/// Each "|" starts a column.
fn table(rows: &[&str]) -> Vec<Vec<(String, bool)>> {
    let line = |row: &&str| {
        let mut text = String::new();
        let mut columns = Vec::new();
        for (index, cell) in row.split(" | ").enumerate() {
            if index > 0 {
                text.push(' ');
                columns.push(text.len());
            }
            text.push_str(cell);
        }
        TextLine { text, columns }
    };
    let lines: Vec<TextLine> = rows.iter().map(line).collect();
    let of_line = |(line, values): (&TextLine, Vec<FoundValue>)| {
        let is_unclear = |value: &FoundValue| value.explanation == Explanation::Unclear;
        let values = values.iter();
        values
            .map(|value| {
                (
                    line.text[value.range.clone()].to_string(),
                    is_unclear(value),
                )
            })
            .collect()
    };
    lines.iter().zip(find_values(&lines)).map(of_line).collect()
}

#[test]
fn doubts_a_frequency_below_any_column_that_needs_more() {
    for (first, second, term) in [
        ("Metoprolol | take 1 tablet twice | 30", "daily", "daily"),
        (
            "Metoprolol | take 1 tablet once | 30",
            "daily with food",
            "daily",
        ),
        (
            "Metoprolol | take 1 tablet once | 30",
            "tartrate | 2 | weekly",
            "weekly",
        ),
        ("Metoprolol | take 1 tablet 2 times | 30", "daily", "daily"),
        (
            "Metoprolol | take 1 tablet three times | 30",
            "weekly",
            "weekly",
        ),
        ("Metoprolol | take 1 tablet every | 30", "daily", "daily"),
        (
            "take 1 tablet twice | Metoprolol | 30",
            "25 mg | x | daily",
            "daily",
        ),
    ] {
        let found = table(&[first, second]);
        let term = (term.to_string(), true);
        assert!(found[1].contains(&term), "{first} / {second}: {found:?}");
    }
    let daily = ("daily".to_string(), false);
    for rows in [
        &["Metoprolol | take 1 tablet | 30", "daily"][..],
        &["Metoprolol | take 1 tablet twice daily | 30", "daily"],
        &[
            "Metoprolol | take 1 tablet twice | 30",
            "Take it with food",
            "daily",
        ],
        &[
            "Metoprolol | take 1 tablet twice | 30",
            "2",
            "3",
            "4",
            "daily",
        ],
        &[
            "Metoprolol | take 1 tablet twice | 30",
            "daily",
            "Lisinopril",
            "daily",
        ],
        &[
            "Metoprolol | take 1 tablet every | 30",
            "BID",
            "Lisinopril",
            "daily",
        ],
    ] {
        let found = table(rows);
        assert!(found.last().unwrap().contains(&daily), "{found:?}");
    }
}

#[test]
fn an_unclear_limit_does_not_change_the_sentence_before_it() {
    let line = "Limit salt to less than 2,000 mg a day. Limit fluids to 2 liters a day.";
    let found = &spanish(&[line])[0];
    assert_eq!(found[0].1, "menos de 2,000 mg");
    assert_eq!(found[2].1, UNCLEAR);
    // In the same sentence, the limit can belong to the first number.
    let found = &spanish(&["Take 2 tablets, but limit fluids to 2 liters."])[0];
    assert!(found.iter().all(|value| value.1 == UNCLEAR), "{found:?}");
}

/// "Time" can be the heading above a time, or the rest of "3 times".
#[test]
fn a_heading_leaves_the_time_below_it_clear() {
    for time in ["10:20 AM", "8 AM", "9:00", "10:20-11:00 AM"] {
        for rows in [
            &["Date | Time | Who", "07/30/2026 | TIME | Clinic"][..],
            &["Time TIME"],
        ] {
            let rows: Vec<String> = rows.iter().map(|row| row.replace("TIME", time)).collect();
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            let found = table(&rows).concat();
            assert!(found.contains(&(time.to_string(), false)), "{found:?}");
            assert!(found.iter().all(|(_, is_unclear)| !is_unclear), "{found:?}");
        }
    }
    for rows in [
        &["Time", "3 per day"][..],
        &["Time 3 tablets"],
        &["Take 1 time 9:00 AM"],
        &["Take 2 times 9:00 AM"],
    ] {
        let found = table(rows).concat();
        assert!(found.iter().any(|(_, is_unclear)| *is_unclear), "{found:?}");
    }
}

#[test]
fn reads_common_lab_units_in_a_column_of_their_own() {
    let clear = |rows: &[&str]| {
        table(rows)
            .concat()
            .iter()
            .all(|(_, is_unclear)| !is_unclear)
    };
    for rows in [
        &["White cells | 7.2 | Thousand/uL | 3.8-10.8"][..],
        &[
            "White cells | 7.2 | H | Thousand/uL",
            "Platelets | 231 | | Thousand/mcL",
        ],
        &["White cells (Thousand/uL) | 7.2"],
        &["Estimated GFR | >90 | mL/min/ | >59", "1.73 m2"],
        &["Estimated GFR | 52 | mL/min/", "1.73 m2"],
    ] {
        assert!(clear(rows), "{rows:?}: {:?}", table(rows));
    }
    for rows in [
        &["two thousand/uL"][..],
        &["forty thousand/uL"],
        &["Take two thousand units"],
        &["a thousand/day"],
        // These can be how fast a pump runs.
        &["90 | mL/min"],
        &["90 mL/min"],
        &["Run it at 5 mL/min/ and stop"],
        &["5 | mL/hr/"],
        &["Infuse at 5 mL/min/", "kg"],
        &["Infuse at 5 | mL/min/", "kg"],
        &["5 mL/hr and 10 mL/min/"],
    ] {
        assert!(!clear(rows), "{rows:?}");
    }
}

/// The check box of a form is a line of its own, and can stand beside any line of an instruction.
#[test]
fn doubts_a_value_that_a_check_box_parts() {
    for mark in ["☐", "☑", "○", "\u{FFFD}"] {
        for (first, second) in [
            ("Take one tablet of aspirin 81", "mg with breakfast"),
            ("Take 1 tablet twice", "a day"),
            ("Take 1 tablet every", "6 hours"),
            ("Return 03/04/", "2026"),
        ] {
            let found = spanish(&[first, mark, second]);
            let is_unclear =
                |value: Option<&(String, String)>| value.is_some_and(|v| v.1 == UNCLEAR);
            assert!(is_unclear(found[0].last()), "{first} / {second}: {found:?}");
            assert!(
                is_unclear(found[2].first()),
                "{first} / {second}: {found:?}"
            );
        }
        let found = spanish(&["Take 1 tablet BID.", mark, "Take 1 tablet TID."]);
        assert_eq!(found[0][1].1, "dos veces al día");
        assert_eq!(found[2][1].1, "tres veces al día");
        let found = table(&["Aspirin | take 81", mark, "mg with food"]);
        assert!(found[0].contains(&("81".to_string(), true)), "{found:?}");
        // Two columns. The value goes on in its own column.
        for (first, second) in [
            ("take it 2", "to 3 times daily"),
            ("aspirin 81", "mg with breakfast"),
        ] {
            let above = format!("{first} | For questions about");
            let below = format!("{second} | your medicines, call");
            let found = table(&[&above, mark, &below]);
            assert!(found[0].last().is_some_and(|value| value.1), "{found:?}");
            assert!(found[2][0].1, "{found:?}");
        }
    }
}

/// PDFium stores a cell with one character, such as the number of refills, as a line of its own.
#[test]
fn doubts_a_frequency_a_few_lines_below_an_open_column() {
    for rows in [
        &["Metformin | take 1 tablet twice", "2", "daily"][..],
        &["Metformin | take 1 tablet twice", "with food", "daily"],
        &["Metformin | take 1 tablet twice", "2", "Diabetes", "daily"],
        &["Metformin | take 1 tablet twice", "PO", "daily"],
        &["Metformin | take 1 tablet twice", "PO", "2", "a day"],
        &["Oxycodone | take 1 tablet up to", "PRN", "3 times a day"],
        &["Oxycodone | take 1 tablet, max | Pain", "3 times a day"],
        &["Oxycodone | take 1 as needed (max | 30", "3 times a day"],
        &["Oxycodone | Maximum | 30", "3 times a day"],
        &["Oxycodone | take 1 tablet up to | Pain", "3 times a day"],
        &["Oxycodone | take no more than | Pain", "0", "3 times a day"],
        &["Oxycodone | take a maximum of | Pain", "3 times a day"],
        &["Oxycodone | take at most | Pain", "3 times a day"],
    ] {
        let found = table(rows);
        let last = found.last().unwrap();
        assert!(last.iter().all(|(_, is_unclear)| *is_unclear), "{found:?}");
        assert!(!last.is_empty(), "{rows:?}");
    }
}

/// A PDF can place two words so close together that there is no space between them.
#[test]
fn never_starts_a_value_in_the_middle_of_a_number() {
    let daily = ("once daily", "una vez al día");
    check(&[
        (
            "Take125.5 mg once daily",
            &[("Take125.5 mg", UNCLEAR), daily],
        ),
        ("Take12.5 mg", &[("Take12.5 mg", UNCLEAR)]),
        ("x100.25 mg", &[("x100.25 mg", UNCLEAR)]),
        ("Take1,000 mg", &[("Take1,000 mg", UNCLEAR)]),
        ("Take1,250.5 mg", &[("Take1,250.5 mg", UNCLEAR)]),
        ("Take1 1/2 tablets", &[("Take1 1/2", UNCLEAR)]),
        ("Take1 ½ tablets", &[("Take1 ½", UNCLEAR)]),
        ("Take1½ tablets", &[("Take1½", UNCLEAR)]),
        ("Take12½ mg", &[("Take12½ mg", UNCLEAR)]),
        ("Take 12,5 mg", &[("12,5 mg", UNCLEAR)]),
        ("Take 12·5 mg", &[("12·5 mg", UNCLEAR)]),
        ("Take 1.2.3 mg", &[("1.2.3 mg", UNCLEAR)]),
        // These have the whole number.
        ("Dose:125.5 mg", &[("125.5 mg", "")]),
        ("Take 125.5 mg once daily", &[("125.5 mg", ""), daily]),
        ("Take 1,250.5 mg", &[("1,250.5 mg", "")]),
        ("Keep SpO2 >92%.", &[("SpO2", ""), (">92%", "")]),
        ("Keep SpO2>92%.", &[("SpO2", ""), (">92%", "")]),
        ("Take vitamin B12 1/2 tablet.", &[("B12", ""), ("1/2", "")]),
        ("Take vitamin B12, 5 mg.", &[("B12", ""), ("5 mg", "")]),
        ("Type 2 diabetes (E11.9)", &[("2", ""), ("E11.9", "")]),
        ("Fracture S72.001A", &[("S72.001A", "")]),
        ("Keep SpO2 98/100.", &[("SpO2", ""), ("98/100", "")]),
        (
            "PCV13 03/16/2026",
            &[("PCV13", ""), ("03/16/2026", "mes/día/año")],
        ),
        (
            "PCV13 03 / 16 / 2026",
            &[("PCV13", ""), ("03 / 16 / 2026", "mes/día/año")],
        ),
    ]);
    // A comma at the end of a line is not in a number, unless the two parts look like "1,000".
    for (first, second, is_clear) in [
        ("Your visit is on 03/16/2026,", "10:00 AM", true),
        ("Your visit is on December 28,", "9:00 AM", true),
        ("Take vitamin B12,", "1000 mcg", true),
        ("On day 1,", "2 tablets by mouth", true),
        ("Take 1,", "000 mg", false),
    ] {
        let found = spanish(&[first, second]).concat();
        let has_unclear = found.iter().any(|value| value.1 == UNCLEAR);
        assert_eq!(has_unclear, !is_clear, "{first} {second}: {found:?}");
    }
}

/// The lines with "(…)" after each phrase that tells the reader to get help.
fn with_instructions(lines: &[TextLine]) -> Vec<String> {
    let of_line = |(line, values): (&TextLine, Vec<FoundValue>)| {
        let mut text = line.text.clone();
        for value in values.into_iter().rev() {
            if let (ValueKind::Instruction, Explanation::Known { spanish, .. }) =
                (value.kind, value.explanation)
            {
                text.insert_str(value.range.end, &format!(" ({spanish})"));
            }
        }
        text
    };
    lines.iter().zip(find_values(lines)).map(of_line).collect()
}

/// In each text, "(…)" is what the app must add. "/" starts a new line.
fn check_instructions(texts: &[&str]) {
    let spanish = Regex::new(r" \([^)]*\)").unwrap();
    let mut wrong = Vec::new();
    for text in texts {
        let lines: Vec<String> = text.split(" / ").map(str::to_string).collect();
        let source: Vec<String> = lines
            .iter()
            .map(|line| spanish.replace_all(line, "").into_owned())
            .collect();
        let found = with_instructions(&text_lines(&source));
        if found != lines {
            wrong.push((text, found));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn explains_instructions_to_get_help() {
    check_instructions(&[
        "Call 911 right away (llame al 911 de inmediato si…) if you have any of these:",
        "CALL 911 RIGHT AWAY (llame al 911 de inmediato…)",
        "• Call 911 (llame al 911). Do not drive yourself.",
        "Call 911 (llame al 911 si…) / if you have chest pain",
        "Call 911 (llame al 911 solo si…) only if you cannot wake the patient.",
        "Dial 9-1-1 (llame al 911…) for slurred speech.",
        "Chest pain. Call 911 (llame al 911).",
        "Go to the emergency room (vaya a la sala de emergencias…) or call 911 (llame al 911 si…) if you have:",
        "When to call 911 (cuándo llamar al 911)",
        "When to get help right away (cuándo buscar ayuda de inmediato)",
        "When should I call 911 (cuándo llamar al 911)?",
        "Call the clinic the same day (llame a la clínica el mismo día si…) if:",
        "Please call the office (llame al consultorio…) at 555-0142.",
        "Call your doctor's office (llame al consultorio).",
        "Return to the ED (regrese a la sala de emergencias si…) if the vomiting does not stop.",
        "Contact your surgeon immediately (comuníquese con su cirujano de inmediato si…) if it bleeds.",
        "Tell your nurse right away (avise a su enfermera o enfermero de inmediato…) about numbness.",
        "Ask your pharmacist (pregunte a su farmacéutico…) before you take it.",
        "Seek immediate medical attention (busque atención médica de inmediato si…) if you cannot breathe.",
        "• Pain that / does not go away / Call us (llámenos…) at 555-0142.",
        "STOP taking these medications / Ibuprofen / Do not skip meals. / Call 911 (llame al 911 si…) If",
        "[ ] No alcohol / GO TO THE EMERGENCY ROOM (vaya a la sala de emergencias…)",
        "When to call your doctor (cuándo llamar a su médico…) or go to the ER (cuándo ir a la sala de emergencias)",
        "When to call your doctor (cuándo llamar a su médico…), go to the ER (cuándo ir a la sala de emergencias…), or call 911 (cuándo llamar al 911)",
        "CALL 911 (llame al 911 si…) / IF YOU HAVE CHEST PAIN.",
        "Call the doctor on call (llame al médico de guardia…) after hours.",
        "Call the doctor (llame al médico…) at 555-0142.",
        "Do not go to the ER for refills. Call the office (llame al consultorio).",
        "Call your doctor (llame a su médico solo si…) / ONLY IF you have a fever.",
        "Do not: / • Drive / Call 911 (llame al 911 si…) if you have:",
        "Call 911 (llame al 911 si…) / If you have any of the following:",
        "Call 911 (llame al 911…) / If you have a fever, call us.",
        "What to do for chest pain: / • Call 911 (llame al 911…)",
        "Call 911 (llame al 911 si…) if you cannot breathe: / • Call us (llámenos…) first",
        "Call your primary care provider (llame a su proveedor de atención primaria).",
        "Call 911 (llame al 911 si…) if you faint, and call the clinic if you have a rash.",
        "If you have a fever, rest. Call us (llámenos).",
        "Call 911 (llame al 911…) / FOR ANY OF THE FOLLOWING:",
        "Call 911 (llame al 911…) / • Chest pain",
    ]);
}

/// "Llame al 911" beside these would say the opposite, or something that the text does not say.
#[test]
fn does_not_explain_what_may_not_be_an_instruction() {
    check_instructions(&[
        "Do not call 911 for refills.",
        "You do not need to call 911.",
        "You do not need to / call 911.",
        "Do not go to the emergency room or call 911 for refills.",
        "If you feel well, do not go to the ER, call 911, or worry.",
        "If you feel well, you do not need to go to the ER or call 911.",
        "Unless you have a fever, call your doctor.",
        "Never wait for a ride, call 911.",
        "Do not: / • Go to the ER for refills / • Call the office at night",
        "Do not: / Go to the ER for refills. / Call the office at night.",
        "Do NOT / Go to the ER for refills",
        "Things you should not do / Go to the ER for refills",
        "Don'ts / • Call the office at night",
        "If you feel well, do not do these: / • Go to the ER",
        "For a mild rash you should not: / • Call 911",
        "Your wife called 911 when you fainted.",
        "Should I call 911?",
        "Call 911?",
        "If your children call 911, stay calm.",
        "☐ Call your doctor",
        "[ ] Call your doctor",
        "Call the clinic nurse.",
        "Call your doctor\u{FFFD} today.",
        "Call {911} now.",
        "Do not use this for refills - call 911",
        "If you feel well you do not need to go to the ER, call 911, or worry.",
        "If the pain is n\u{FFFD}w, / call 911.",
        "DO NOT GO TO THE EMERGENCY ROOM OR / CALL 911 FOR ROUTINE REFILLS.",
        "YOU DO NOT NEED TO / CALL 911",
        "If you feel well, there is no need to go to the ER, call 911, or seek medical care.",
        "• Do not: / • Call the office after hours / • Go to the ER for refills",
        "Your caregiver should stay with you and call 911 if you stop breathing.",
        "Your wife will drive you, call 911 if needed, and stay.",
        "Stop the cream if your nurse does not come and call us.",
        "Call the Coumadin clinic today.",
        "If symptoms are mild, it is not necessary to go to the ER, call 911, or seek medical care.",
        "If you feel well do not go to the ER, call 911, or seek medical care.",
        "If you feel well do not drive, call 911 for a ride.",
        "If you feel well, skip the visit but do not worry, call us with questions.",
        "Do not: / • Call 911 for: / • Medication refills",
        "Do not do the following / • Call 911 for a ride",
        "Do not do any of these. / • Call 911 for a ride",
        "Your caregiver should stay with you, check your breathing and call 911 if needed.",
        "If you are sleepy, your wife should stay, check your breathing and call 911 if needed.",
        "For one day your wife should stay with you, call 911 if needed, and help you.",
        "There is no need to go to the ER or to / call 911.",
        "Going to the ER is not needed: call us at 555-0142.",
        "Ask your doctor for a refill.",
        "If you are sleepy, your wife drives, call 911 if needed, and stays.",
        "If you have chest pain, call 911.",
        "If you cannot breathe, call 911.",
        "If the pain does not stop, or you have a fever, call your doctor.",
        "If you have chest pain or trouble / breathing, call 911.",
        "If you have a fever: / • Call the clinic today.",
        "Leg swelling - call the clinic",
        "Stop the cream and call us.",
        "Red light: phone 911 if the",
        "If you have a fever, a rash, or cannot eat, call us.",
        "If you faint, call 911, he can go to the ER, call us if needed.",
        "If you have a fever, stop the cream and call us.",
        "Use your inhaler, then call 911.",
        "For chest pain, call 911.",
        "If symptoms are mild, there is no need to: / • Go to the ER / • Call 911",
        "If symptoms are mild, it is not necessary to: / • Call 911",
        "If you pass out, have someone: / • Call 911",
        "Your caregiver should: / • Call 911 if you faint",
        "If you pass out, have someone check your breathing, call 911 and start CPR.",
        "Ask your doctor / for a refill.",
        "☐ / Call the clinic today.",
        "Call the clinic today. / [ ]",
        "\u{F0A8} / Call the clinic today.",
        "Do not: / Call 911 for / routine medication refills.",
        "Do not: / Call 911 if / you only need refills.",
        "DO NOT: / CALL THE OFFICE FOR / PRESCRIPTION REFILLS.",
        "Do not do / any of these: / • Call 911 for a ride",
        "Do not: / [ ] Leave home for: / Go to the ER for refills",
        "Call 911 if you faint?",
        "Call 911 if you c\u{FFFD}n.",
        "Do not make an appt. call 911 for refills.",
        "You must n\u{FFFD}t wait, / call 911.",
        "If you feel well, you do not need to see Dr. Smith, go to the ER, or call 911.",
        "Stop the cream, do not wait and call 911.",
    ]);
}

#[test]
fn reads_instructions_one_column_at_a_time() {
    let row = |text: &str, columns: &[&str]| TextLine {
        text: text.to_string(),
        columns: columns.iter().map(|c| text.find(c).unwrap()).collect(),
    };
    let found = with_instructions(&[
        row("Chest pain Call 911", &["Call"]),
        row("Do not worry call 911", &["call"]),
        row("☐ Call us today.", &["Call"]),
        row("Never drive For pain,", &["For"]),
        row("call 911", &[]),
    ]);
    assert_eq!(
        found,
        [
            "Chest pain Call 911 (… llame al 911…)",
            "Do not worry call 911",
            "☐ Call us today.",
            "Never drive For pain,",
            "call 911"
        ]
    );
    let beside_box = [row("☐ Yes Call us now.", &["Call"])];
    assert_eq!(with_instructions(&beside_box), ["☐ Yes Call us now."]);
    let two_conditions = [
        row("Call your doctor Call 911", &["Call 911"]),
        row("Only if it lasts If you faint", &["If"]),
    ];
    assert_eq!(
        with_instructions(&two_conditions)[0],
        "Call your doctor (llame a su médico…) Call 911 (… llame al 911…)"
    );
}

#[test]
fn keeps_the_values_that_an_instruction_must_not_hide() {
    let kinds = |text: &str| -> Vec<ValueKind> {
        let found = find_values(&text_lines(&[text.to_string()])).remove(0);
        found.iter().map(|value| value.kind).collect()
    };
    assert_eq!(kinds("Call 911."), [ValueKind::Instruction]);
    assert_eq!(kinds("Call the Coumadin clinic."), [ValueKind::Medicine]);
    assert_eq!(
        kinds("Call 911 if you faint {see below}."),
        [ValueKind::Amount]
    );
    assert_eq!(kinds("Call 911 if you c\u{FFFD}n."), [ValueKind::Amount]);
}

/// Every way to join these parts, with a line break at each space.
#[test]
fn never_explains_an_instruction_after_other_words() {
    let openers = [
        "",
        "• ",
        "1. ",
        "If you feel well, ",
        "If you feel well ",
        "If you feel well, rested, or hungry, ",
        "For a mild rash, ",
        "After 2 days, ",
        "Use the cream, ",
        "Rest at home and ",
        "Refills: ",
        "Take it as told. ",
        "If you pass out, have someone check your breathing, ",
        "Chest pain - ",
        "Home care; ",
    ];
    let others = [
        "do not",
        "don't",
        "never",
        "you do not need to",
        "you don't have to",
        "you should not",
        "you must not",
        "you cannot",
        "there is no need to",
        "it is not necessary to",
        "it isn't helpful to",
        "it is rarely useful to",
        "try not to",
        "avoid the urge to",
        "your wife should",
        "your nurse will",
        "we told your son to",
        "have someone",
        "ask your family to",
        "there is no reason to",
        "you were asked to",
    ];
    let phrases = [
        "go to the ER or call 911",
        "go to the ER, call 911",
        "go to the ER, call 911, or call us",
        "go to the ER and call your doctor",
        "stay home and call 911",
    ];
    let mut wrong = Vec::new();
    for opener in openers {
        for other in others {
            let heading = format!("{opener}{other}:");
            let items = ["• Go to the ER", "• Call 911 for refills"].map(str::to_string);
            let lines = [vec![heading], items.to_vec()].concat();
            let found = with_instructions(&text_lines(&lines));
            if found != lines {
                wrong.push(found.join(" / "));
            }
            for phrase in phrases {
                let mut text = format!("{opener}{other} {phrase} for refills.");
                if opener.is_empty() {
                    text = text[..1].to_uppercase() + &text[1..];
                }
                for text in [text.to_uppercase(), text] {
                    let mut layouts = vec![vec![text.clone()]];
                    layouts.extend(text.match_indices(' ').map(|(space, _)| {
                        vec![text[..space].to_string(), text[space + 1..].to_string()]
                    }));
                    for lines in layouts {
                        let found = with_instructions(&text_lines(&lines));
                        if found != lines {
                            wrong.push(found.join(" / "));
                        }
                    }
                }
            }
        }
    }
    let count = wrong.len();
    wrong.truncate(40);
    assert!(wrong.is_empty(), "{count} {wrong:#?}");
}
