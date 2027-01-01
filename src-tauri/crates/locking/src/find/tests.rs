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
                // Only exempt when replacing the explained rate(s) with a plain dose makes `lock`
                // accept the rest of the sentence.
                let mut without_rates = String::new();
                let mut end = 0;
                let mut had_rate = false;
                for value in &found {
                    if matches!(
                        &value.explanation,
                        Explanation::Known { english, .. } if english.starts_with("per ")
                    ) {
                        without_rates.push_str(&line[end..value.range.start]);
                        without_rates.push_str("1 mg");
                        end = value.range.end;
                        had_rate = true;
                    }
                }
                without_rates.push_str(&line[end..]);
                let only_rates = had_rate
                    && lock(&without_rates, DateOrder::of_document(&without_rates)).is_ok();
                if !has_unclear && !only_rates {
                    wrong.push(format!("not marked: {line}"));
                }
            }
            Err(_) => {}
            Ok(locked) => {
                for value in found {
                    let source = &line[value.range];
                    if value.kind == ValueKind::Term && source.starts_with('x') {
                        // `lock` has no explanation for "x 7 days".
                        continue;
                    }
                    let Explanation::Known { english, spanish } = value.explanation else {
                        continue;
                    };
                    if english.starts_with("per ") && !spanish.is_empty() {
                        // `lock` leaves rates unexplained or plain text for the model.
                        continue;
                    }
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
                ("2 g/day", "por día"),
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
fn column_lines(rows: &[&str]) -> Vec<TextLine> {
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
    rows.iter().map(line).collect()
}

fn table(rows: &[&str]) -> Vec<Vec<(String, bool)>> {
    let lines = column_lines(rows);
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
        // These can be how fast a pump runs, or are split across cells or lines.
        &["90 | mL/min"],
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

#[test]
fn an_unknown_medicine_changes_no_value_beside_it() {
    // Many of these start or end like a short form, or have a number that is not a dose.
    let names = "Zemqarivox|Zemqarivox XR|Zemqarivox-HCTZ|Zemqarivox/Lorvane|Posertide|Bidvantra|Qdexa\
        |Slorvane|Prnaxil|Dailyvite|Oncemra|Marchella|Mayzent|Decadrol|Metforminix|ZX-4412|Zemqa 24\
        |5-Zemquin|6-Mercaptopurine|Tylenol #3|Vitamin B12|Vitamin D3|Omega-3|Coenzyme Q10\
        |Calcium 600+D|Insulin 70/30|Humalog Mix 75/25";
    let lines = [
        "NAME 25 mg by mouth twice daily",
        "Take NAME 5 mg PO BID until 03/16/2026",
        "STOP taking NAME 10 mg daily",
        "NAME 0.5 mg tablet: take 1 tablet every 6 hours as needed",
        "Inject 10 units of NAME at bedtime",
    ];
    // The values before and after the name, with both explanations.
    let around = |line: &str, name: &str| {
        let start = line.find("NAME").unwrap();
        let end = start + name.len();
        let line = line.replace("NAME", name);
        let values = find_values(&text_lines(std::slice::from_ref(&line))).remove(0);
        let outside = values
            .into_iter()
            .filter(|value| value.range.end <= start || value.range.start >= end);
        outside
            .map(|value| {
                let explanation = match value.explanation {
                    Explanation::Known { english, spanish } => Some((english, spanish)),
                    Explanation::Unclear => None,
                };
                (line[value.range].to_string(), explanation)
            })
            .collect::<Vec<_>>()
    };
    for line in lines {
        let expected = around(line, "warfarin");
        assert!(expected.len() >= 2, "{line}");
        assert!(expected.iter().all(|value| value.1.is_some()), "{line}");
        for name in names.split('|') {
            assert_eq!(around(line, name), expected, "{name} in {line}");
        }
    }
}

#[test]
fn a_name_is_not_part_of_the_dose_or_the_frequency() {
    let daily = ("once daily", "una vez al día");
    let bid = ("BID", "dos veces al día");
    check(&[
        (
            "Nitro Bid 2% apply once daily",
            &[("Nitro Bid", ""), ("2%", ""), daily],
        ),
        (
            "Nitro-Bid 2% apply once daily",
            &[("Nitro-Bid", ""), ("2%", ""), daily],
        ),
        ("Nitro Bid BID", &[("Nitro Bid", ""), bid]),
        (
            "Tylenol #3 1/2 tablet BID",
            &[("Tylenol", ""), ("3 1/2", UNCLEAR), bid],
        ),
        (
            "Tylenol No. 3 ½ tablet BID",
            &[("Tylenol", ""), ("3 ½", UNCLEAR), bid],
        ),
        (
            "Omega-3 1/2 tablet once daily",
            &[("3 1/2", UNCLEAR), daily],
        ),
        (
            "Zemqa 24 1/2 tablet once daily",
            &[("24 1/2", UNCLEAR), daily],
        ),
        ("Apply topical nitro BID", &[bid]),
        (
            "Apply nitro BID PRN",
            &[("BID PRN", "dos veces al día, solo si lo necesita")],
        ),
        ("Apply nitro B.I.D.", &[("B.I.D.", "dos veces al día")]),
        ("APPLY NITRO B.I.D.", &[("B.I.D.", "dos veces al día")]),
        ("Date-12/25/2026", &[("12/25/2026", "mes/día/año")]),
        ("BP-128/76", &[("128/76", "")]),
        ("Mix 10 1/2 tablespoons of powder", &[("10 1/2", "")]),
        ("Zemqa 24 1/2 tabs", &[("24 1/2", UNCLEAR)]),
        (
            "NITRO BID 2% apply once daily",
            &[("BID", UNCLEAR), ("2%", ""), daily],
        ),
        (
            "nitro bid 2% apply once daily",
            &[("bid", UNCLEAR), ("2%", ""), daily],
        ),
        ("NITRO-BID 2%", &[("NITRO-BID", ""), ("2%", "")]),
        // These are doses and measures.
        (
            "Drink 10 1/2 cups of water daily",
            &[("10 1/2", ""), ("daily", "todos los días")],
        ),
        (
            "Tylenol #3 1 tablet BID",
            &[("Tylenol", ""), ("3", ""), ("1", ""), bid],
        ),
        ("Take 1 1/2 tablets BID", &[("1 1/2", ""), bid]),
        (
            "Warfarin: 2 ½ tablets once daily",
            &[("Warfarin", ""), ("2 ½", ""), daily],
        ),
        ("Walk 10 1/2 minutes", &[("10 1/2", "")]),
    ]);
}

#[test]
fn keeps_the_numbers_of_two_columns_apart() {
    for (row, numbers) in [
        ("1 | ½", ["1", "½"]),
        ("Trazodone | 1 | ½", ["1", "½"]),
        ("½ | -2", ["½", "-2"]),
        ("1 | ¼ mg", ["1", "¼ mg"]),
        ("5 | – 3", ["5", "– 3"]),
    ] {
        let found = table(&[row]).concat();
        for number in numbers {
            assert!(
                found.contains(&(number.to_string(), true)),
                "{row}: {found:?}"
            );
        }
    }
    for (row, result) in [
        ("4.21 | 10^6/uL", "4.21 10^6/uL"),
        ("104 | mg/dL", "104 mg/dL"),
        ("5 | %", "5 %"),
        ("5 | /uL", "5 /uL"),
    ] {
        assert_eq!(table(&[row]).concat(), [(result.to_string(), false)]);
    }
}

#[test]
fn explains_rates_in_english_and_spanish() {
    let both = |line: &str| -> Vec<(String, String, String)> {
        find_values(&text_lines(&[line.to_string()]))
            .remove(0)
            .into_iter()
            .map(|value| {
                let source = line[value.range].to_string();
                match value.explanation {
                    Explanation::Known { english, spanish } => (source, english, spanish),
                    Explanation::Unclear => (source, UNCLEAR.to_string(), UNCLEAR.to_string()),
                }
            })
            .collect()
    };

    for (line, expected) in [
        ("Give 5 mL/hr.", vec![("5 mL/hr", "per hour", "por hora")]),
        (
            "Oxygen 2 L/min.",
            vec![("2 L/min", "per minute", "por minuto")],
        ),
        (
            "Infuse 10 units/hr.",
            vec![("10", "", ""), ("units/hr", "per hour", "por hora")],
        ),
        ("Infuse 2 U/hr.", vec![("2 U/hr", "per hour", "por hora")]),
        ("Take 2 g/day.", vec![("2 g/day", "per day", "por día")]),
        (
            "Take 1 tablet/day.",
            vec![("1", "", ""), ("tablet/day", "per day", "por día")],
        ),
        (
            "Take 1 tablet/night.",
            vec![("1", "", ""), ("tablet/night", "per night", "por noche")],
        ),
        (
            "Use 2 doses/week.",
            vec![("2", "", ""), ("doses/week", "per week", "por semana")],
        ),
        (
            "Give 1 injection/month.",
            vec![("1", "", ""), ("injection/month", "per month", "por mes")],
        ),
        ("ESR 25 mm/hr.", vec![("25 mm/hr", "per hour", "por hora")]),
        (
            "Give 5 mcg/kg/min.",
            vec![(
                "5 mcg/kg/min",
                "per kilogram per minute",
                "por kilogramo por minuto",
            )],
        ),
        (
            "Infuse 0.1 units/kg/hr.",
            vec![(
                "0.1 units/kg/hr",
                "per kilogram per hour",
                "por kilogramo por hora",
            )],
        ),
        (
            "Run 10 mg/kg / hr.",
            vec![(
                "10 mg/kg / hr",
                "per kilogram per hour",
                "por kilogramo por hora",
            )],
        ),
        (
            "Give 5 mg/kg/24 hr.",
            vec![(
                "5 mg/kg/24 hr",
                "per kilogram per 24 hours",
                "por kilogramo por 24 horas",
            )],
        ),
        (
            "Infuse 5 mL/24 hours.",
            vec![("5 mL/24 hours", "per 24 hours", "por 24 horas")],
        ),
        (
            "Give 5 mg/kg/24 hours.",
            vec![(
                "5 mg/kg/24 hours",
                "per kilogram per 24 hours",
                "por kilogramo por 24 horas",
            )],
        ),
        (
            "Give up to 5 mL/24 hours.",
            vec![(
                "up to 5 mL/24 hours",
                "per 24 hours",
                "hasta 5 mL, por 24 horas",
            )],
        ),
        (
            "Total units/24 hours.",
            vec![("units/24 hours", "per 24 hours", "por 24 horas")],
        ),
        (
            "Give 1/2 mL/hr.",
            vec![("1/2 mL/hr", "per hour", "por hora")],
        ),
        (
            "Limit to 4 g/day.",
            vec![("Limit to 4 g/day", "per day", "no más de 4 g, por día")],
        ),
        (
            "Give up to 5 mL/hr.",
            vec![("up to 5 mL/hr", "per hour", "hasta 5 mL, por hora")],
        ),
        (
            "Give 5 to 10 mL/hr.",
            vec![("5 to 10 mL/hr", "per hour", "5 a 10 mL, por hora")],
        ),
        (
            "eGFR >60 mL/min/1.73 m2 >59",
            vec![(">60 mL/min/1.73 m2", "", ""), (">59", "", "")],
        ),
        (
            "Insulin 100 units/mL.",
            vec![("Insulin", "", ""), ("100 units/mL", "", "")],
        ),
        ("Glucose 100 mg/dL.", vec![("100 mg/dL", "", "")]),
        (
            "Run 5 mL/hr for 8 hours.",
            vec![("5 mL/hr", "per hour", "por hora"), ("8", "", "")],
        ),
        (
            "ESR 22 mm/hr 0-20",
            vec![("22 mm/hr", "per hour", "por hora"), ("0-20", "", "")],
        ),
        (
            "Amoxicillin 80 mg/kg/day divided BID",
            vec![
                ("Amoxicillin", "", ""),
                (
                    "80 mg/kg/day",
                    "per kilogram per day",
                    "por kilogramo por día",
                ),
                ("BID", "twice a day", "dos veces al día"),
            ],
        ),
        (
            "Take 2 g/day with food.",
            vec![("2 g/day", "per day", "por día")],
        ),
    ] {
        let actual = both(line);
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(s, en, es)| (s.to_string(), en.to_string(), es.to_string()))
            .collect();
        assert_eq!(actual, expected, "{line}");
    }

    // Unrecognized or unsafe rates must stay unclear.
    for line in [
        "Give 5 mg/m2/min.",
        "Give 5 mg/L/hr.",
        "Give 100 mg/5 mL/hr.",
        "Infuse 100 units/5 mL/hr.",
        "Give 100 units/5 mL/day.",
        "Give 5 mL/0 hr.",
        "Give 5 mL/0 hours.",
        "Give 5 mL/08 hr.",
        "Give 5 mL/08 hours.",
        "Give 5 mL/0 days.",
        "Give 5 mL/1.5 hr.",
        "Give 5 mL/1.5 hours.",
        "Give 5 mL/4-6 hr.",
        "Give 5 mL/hr/kg.",
        "Give 5 kg/kg/hr.",
        "Give 5/24 hr.",
        "Take 2/day.",
        "Take twice/day.",
        "Give 5 mL/day/week.",
        "Take 1 tablet/day/kg.",
        "Take 1 tablet/hr/kg.",
        "Take 1 tablet/day/week.",
        "Take 500 mg/1 hour before meals.",
        "Take 500 mg/30 minutes before food.",
        "Take 1 tablet/2 hours after meals.",
        "Take 2 tablets/2 hours apart.",
        "Give 20 mg/30 days supply.",
        "Give 10 units/h s.",
        "Take 1 tablet/hour of sleep.",
        "Infuse 5 mL/8 hr.",
        "Infuse 5 mL/hours",
        "Take 1 tablet/30 min. before breakfast",
        "Take 1 tablet/1 hr. after meals",
        "Take 500 mg/1 hour (before meals)",
        "Take 1 tablet/1 hour or 2 before meals",
        "Take 1 tablet/2 hrs pc",
        "Take 1 tablet/hour before bed",
        "Take 500 mg/hour before meals",
        "Take 500 mg/hour, before meals",
        "Take 500 mg/hr. before meals",
        "Take 10 units/h. s.",
        "Azithromycin 500 mg/day 1, 250 mg/days 2-5",
        "Take 25 mg/week 1, 50 mg/week 2",
        "Take 10 mg/3 days a week",
        "Take 10 mg/5 days per week",
        "Lidocaine 1 patch/12 hours on, 12 hours off",
        "Lidocaine 1 patch/24 hours on, 12 hours off",
        "Take 10 mg/21 days on, 7 days off",
        "Prednisone 40 mg/5 days, then 20 mg/5 days, then stop",
        "Amoxicillin 500 mg/10 day course",
        "Amoxicillin 500 mg/10 days",
        "Dispense 90 tabs/90 days' supply",
        "Lisinopril 10 mg/30 days refills 3",
        "Take 20 mg/day every other day",
        "Take 20 mg/day, every other day",
        "Azithromycin 500 mg/day: 1, 250 mg/day: 2-5",
        "Prednisone 60 mg/day; 1-5",
        "Prednisone 60 mg/day. 1-5",
        "Prednisone 60 mg/days: 1-5",
        "Take (500 mg/hour) before meals",
        "Lorazepam 1 mg/hour PRN before MRI",
        "Take 1 g/24 hours by mouth before surgery",
        "Infuse 5 mL/hr IV after the test",
        "Insulin 10 units/h at bedtime",
    ] {
        let found = both(line);
        assert!(
            found
                .iter()
                .any(|(_, en, es)| en == UNCLEAR && es == UNCLEAR),
            "expected unclear for {line}, got {found:?}"
        );
        assert!(
            !found.iter().any(|(_, en, _)| en.starts_with("per ")),
            "{line}, got {found:?}"
        );
    }

    // "L/D", "u/d", "mg/w food", and a split "g/dL" are not rates.
    for line in [
        "Transferred from L/D to postpartum.",
        "Apply cream u/d.",
        "Check G/D and L/W.",
        "Take 500 mg/w food.",
        "Take 1 tablet/w food.",
        "Hemoglobin 12.1 g/d L",
        "Glucose 101 mg/d L 70-99",
        "Potassium 20 mEq/D 5 W",
    ] {
        let found = both(line);
        assert!(
            !found.iter().any(|(_, en, _)| en.starts_with("per ")),
            "did not expect a rate explanation for {line}, got {found:?}"
        );
    }
}

#[test]
fn leaves_rates_that_go_on_in_the_next_line_or_column_unclear() {
    for lines in [
        &["Azithromycin 500 mg/day", "1, then 250 mg/day", "2-5"][..],
        &[
            "Lamotrigine 25 mg/week",
            "1 and 2, then 50 mg/week",
            "3 and 4",
        ],
        &["Prednisone 60 mg/day | 1 | 40 mg/day | 2"],
        &["Infuse 5 mL/hr", "(before MRI)"],
        &["Contrast 450 mL/hour", "Prior to CT"],
        &["Take 20 mg/day", "Every other day"],
        &["Infuse 5 mL/hr | before the visit"],
        &["Take 1 g/24 hours by mouth", "before surgery"],
    ] {
        let found = find_values(&column_lines(lines)).concat();
        assert!(!found.iter().any(FoundValue::is_rate), "{lines:?}");
    }
    for lines in [
        &["ESR | 22 mm/hr | 0-20"][..],
        &["Take 2 g/day", "Call if you feel ill."],
    ] {
        let found = find_values(&column_lines(lines)).concat();
        assert!(found.iter().any(FoundValue::is_rate), "{lines:?}");
    }
    // A lab unit is not a rate, also in brackets.
    for line in [
        "eGFR (mL/min/1.73 m2) | 75 | >60",
        "Units:mL/min/1.73m2",
        "eGFR 75 (mL/minute/1.73 m2)",
        "Cardiac index 2.5 L/min/m2",
        "Cardiac index (L/min/m2) | 2.5",
        "DLCO 18 mL/min/mmHg",
        "DLCO | 18 | mL/min/mmHg",
        "TPMT activity 20 nmol/hr/mL",
        "GFR (mL/min/BSA) | 75",
    ] {
        let found = find_values(&column_lines(&[line])).concat();
        let is_unclear = |value: &FoundValue| value.explanation == Explanation::Unclear;
        assert!(!found.iter().any(is_unclear), "{line}");
    }
}
