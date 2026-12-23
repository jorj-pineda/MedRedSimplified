use std::path::Path;

use locking::Language::{English, Spanish};
use locking::{DateOrder, Language, LeaveOriginal, LockedSegment, Part, Rejection, lock};

fn locked(source: &str) -> LockedSegment {
    lock(source, Some(DateOrder::MonthFirst)).unwrap_or_else(|error| panic!("{source}: {error:?}"))
}

/// The finished text for a rewrite, which must pass.
fn finish(source: &str, rewrite: &str, language: Language) -> String {
    let result = locked(source).verify(rewrite, language);
    result
        .unwrap_or_else(|error| panic!("{rewrite}: {error:?}"))
        .text()
}

fn rejection(source: &str, rewrite: &str) -> Option<Rejection> {
    locked(source).verify(rewrite, Spanish).err()
}

fn left_original(source: &str) -> Option<LeaveOriginal> {
    lock(source, None).err()
}

#[test]
fn keeps_every_value_and_explains_it_in_each_language() {
    let source = "Take 1/2 tablet (12.5 mg) PO BID until 03/16/2026.";
    assert_eq!(
        locked(source).text_for_model(),
        "Take {1} tablet ({2}) {3} until {4}."
    );
    assert_eq!(
        finish(source, "Tome {1} pastilla ({2}) {3} hasta el {4}.", Spanish),
        "Tome 1/2 pastilla (12.5 mg) PO BID (por la boca, dos veces al día) \
         hasta el 03/16/2026 (mes/día/año)."
    );
    assert_eq!(
        finish(source, "Take {1} pill ({2}) {3} until {4}.", English),
        "Take 1/2 pill (12.5 mg) PO BID (by mouth, twice a day) until 03/16/2026."
    );
}

#[test]
fn explains_once_daily_in_spanish_because_once_means_eleven() {
    let source = "Take 1 tablet once daily.";
    let spanish = finish(source, "Tome {1} pastilla {2}.", Spanish);
    assert_eq!(spanish, "Tome 1 pastilla once daily (una vez al día).");
    let english = finish(source, "Take {1} pill {2}.", English);
    assert_eq!(english, "Take 1 pill once daily.");
}

#[test]
fn hides_every_digit_in_the_test_documents_and_can_put_them_all_back() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures");
    for name in ["discharge-summary", "lab-report"] {
        let read =
            |kind: &str| std::fs::read_to_string(fixtures.join(format!("{name}.{kind}"))).unwrap();
        let text = read("txt");
        let lines: Vec<&str> = text.lines().collect();
        for line in &lines {
            let segment = locked(line);
            let rewrite = segment.verify(segment.text_for_model(), English);
            let rewrite = rewrite.unwrap_or_else(|error| panic!("{line}: {error:?}"));
            let sources = rewrite.parts().iter().map(|part| match part {
                Part::Text(text) => {
                    assert!(!text.contains(char::is_numeric), "{line}");
                    text.as_str()
                }
                Part::Value { source, .. } => source.as_str(),
            });
            // The only line in these documents with a phrase that gets reworded.
            let expected = line.replace("STOP: Ibuprofen", "Stop taking Ibuprofen");
            assert_eq!(sources.collect::<String>(), expected);
        }

        let answers: serde_json::Value = serde_json::from_str(&read("json")).unwrap();
        for value in answers["values"].as_array().unwrap() {
            let line = lines[value["line"].as_u64().unwrap() as usize - 1];
            let text = value["text"].as_str().unwrap();
            let digits = text.split(|c: char| !c.is_ascii_digit() && !".,/".contains(c));
            for number in digits.filter(|part| part.contains(|c: char| c.is_ascii_digit())) {
                let masked = locked(line);
                assert!(!masked.text_for_model().contains(number) || number.len() == 1);
            }
        }
    }
}

#[test]
fn locks_doses_in_the_ways_that_people_write_them() {
    for (source, masked) in [
        (
            "Take 1 1/2 tabs p.o. q6h prn pain",
            "Take {1} tabs {2} pain",
        ),
        ("Give .5 mg q4-6h x3 days", "Give {1} {2} {3} days"),
        ("Take ½ tablet or 500mg/5mL", "Take {1} tablet or {2}"),
        ("Take 3,000 mg by 10:30 AM", "Take {1} by {2}"),
        ("eGFR >60 mL/min/1.73 m2", "eGFR {1} {2}"),
        ("INR 2.0-3.0, SpO2 96%", "INR {1}, {2} {3}"),
        ("Potassium and iron", "Potassium and iron"),
        ("Metoprolol succinate ER 25 mg", "{1} {2}"),
        ("PO Box 12", "PO Box {1}"),
    ] {
        assert_eq!(locked(source).text_for_model(), masked, "{source}");
    }
}

#[test]
fn explains_hours_between_doses() {
    let text = finish("Take 5 mg q4-6h.", "Tome {1} {2}.", Spanish);
    assert_eq!(text, "Tome 5 mg q4-6h (cada 4-6 horas).");
}

#[test]
fn rewords_phrases_that_models_misread() {
    for (source, masked) in [
        ("STOP: Ibuprofen 200 mg.", "Stop taking {1} {2}."),
        (
            "Hold warfarin for 2 days before the procedure, then resume.",
            "Do not take {1} for {2} days before the procedure, then resume.",
        ),
        (
            "Hold this medicine if you are vomiting.",
            "Do not take this medicine if you are vomiting.",
        ),
        (
            "Hold your morning dose of insulin glargine.",
            "Do not take your morning dose of {1}.",
        ),
        (
            "NPO after midnight.",
            "Do not eat or drink anything after midnight.",
        ),
        (
            "Hold pressure on the site for 10 minutes.",
            "Hold pressure on the site for {1} minutes.",
        ),
    ] {
        assert_eq!(locked(source).text_for_model(), masked);
    }
}

#[test]
fn leaves_the_original_when_a_phrase_is_unclear() {
    for source in [
        "Hold for SBP < 100.",
        "Hold tube feeds.",
        "Hold pressure on the site and hold for SBP < 100.",
        "Do not hold your metoprolol.",
        "Aspirin was held.",
        "D/C lisinopril.",
        "Take 1 tablet TID AC.",
        "1 drop OD.",
    ] {
        assert_eq!(
            left_original(source),
            Some(LeaveOriginal::UnclearPhrase),
            "{source}"
        );
    }
}

#[test]
fn leaves_the_original_when_the_text_is_not_fully_readable() {
    let unreadable = left_original("Take 1\u{FFFD} mg.");
    assert_eq!(unreadable, Some(LeaveOriginal::UnknownCharacter));
    assert_eq!(left_original("Take {1} mg."), Some(LeaveOriginal::Braces));
    assert_eq!(
        left_original("Take ③ pills."),
        Some(LeaveOriginal::UnknownNumber)
    );
}

#[test]
fn labels_the_order_of_a_date_only_when_the_document_shows_it() {
    use DateOrder::{DayFirst, MonthFirst};
    for (document, order) in [
        ("Seen 03/04/2026. Return 03/16/2026.", Some(MonthFirst)),
        ("Seen 03/04/2026. Return 16/03/2026.", Some(DayFirst)),
        ("Seen 03/04/2026.", None),
        ("Seen 03/16/2026. Return 16/03/2026.", None),
        ("BP 128/76, take 1/2 tablet", None),
    ] {
        assert_eq!(DateOrder::of_document(document), order, "{document}");
    }
    let segment = lock("Return 03/04/2026.", None).ok().unwrap();
    let spanish = segment.verify("Regrese el {1}.", Spanish).ok().unwrap();
    assert_eq!(
        spanish.text(),
        "Regrese el 03/04/2026 (no está claro qué número es el mes)."
    );
}

#[test]
fn rejects_changed_values() {
    use Rejection::{NewNumber, NumberWords, Placeholders};
    let source = "Take 1 capsule of amoxicillin 500 mg PO TID for 7 days.";
    let good = "Tome {1} cápsula de {2} {3} {4} por {5} días.";
    assert_eq!(rejection(source, good), None);
    for (rewrite, expected) in [
        ("Tome {1} cápsula de {2} {3} por {5} días.", Placeholders),
        (
            "Tome {1} cápsula de {2} {3} {4} {4} por {5} días.",
            Placeholders,
        ),
        (
            "Tome {5} cápsula de {2} {3} {4} por {1} días.",
            Placeholders,
        ),
        (
            "Tome {1} cápsula de {2} {3} {4} por {5} días {6}.",
            Placeholders,
        ),
        (
            "Tome {1} cápsula de {2} {3} {4} por {5} días, 2 veces.",
            NewNumber,
        ),
        (
            "Tome {1} cápsula de {2} {3} {4} por {5} días, dos veces.",
            NumberWords,
        ),
    ] {
        assert_eq!(rejection(source, rewrite), Some(expected), "{rewrite}");
    }
}

#[test]
fn rejects_changed_number_words() {
    let source = "Take two tablets.";
    assert_eq!(rejection(source, "Tome dos pastillas."), None);
    for rewrite in [
        "Tome tres pastillas.",
        "Tome pastillas.",
        "Tome once pastillas.",
    ] {
        assert_eq!(rejection(source, rewrite), Some(Rejection::NumberWords));
    }
}

#[test]
fn rejects_a_lost_or_invented_not() {
    let negation = Some(Rejection::Negation);
    assert_eq!(rejection("Do not drive.", "No maneje."), None);
    assert_eq!(rejection("Do not drive.", "Maneje."), negation);
    assert_eq!(rejection("Avoid alcohol.", "Evite el alcohol."), None);
    assert_eq!(rejection("You may drive.", "No maneje."), negation);
    // The mistake that three of the tested models made with "Hold warfarin".
    let hold = "Hold warfarin for 2 days.";
    assert_eq!(rejection(hold, "Mantenga {1} por {2} días."), negation);
    assert_eq!(rejection(hold, "No tome {1} por {2} días."), None);
}

#[test]
fn rejects_added_text() {
    let source = "Your culture came back positive.";
    let long = "Su cultivo dio positivo. ".repeat(6);
    for rewrite in ["", "Su cultivo dio positivo.\nTome antibióticos.", &long] {
        assert_eq!(rejection(source, rewrite), Some(Rejection::Length));
    }
}
