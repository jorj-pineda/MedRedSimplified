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
            let expected = expected.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(sources.collect::<String>(), expected);
        }

        let answers: serde_json::Value = serde_json::from_str(&read("json")).unwrap();
        for value in answers["values"].as_array().unwrap() {
            let line = lines[value["line"].as_u64().unwrap() as usize - 1];
            let text = value["text"].as_str().unwrap();
            let kind = value["kind"].as_str().unwrap();
            if ["negation", "flag", "unit", "test_name", "identifier"].contains(&kind) {
                continue;
            }
            // The model may translate the common words in a value, so only the rest is locked.
            let mut text = format!(" {text} ");
            for word in [
                "capsule", "tablet", "days", "weeks", "week", "hours", "minutes", "to",
            ] {
                text = text.replace(&format!(" {word} "), " | ");
            }
            let segment = locked(line);
            let rewrite = segment
                .verify(segment.text_for_model(), English)
                .ok()
                .unwrap();
            for text in text.split('|').map(str::trim) {
                let is_whole = rewrite.parts().iter().any(
                    |part| matches!(part, Part::Value { source, .. } if source.contains(text)),
                );
                assert!(is_whole, "{text} in {line}");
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
        ("eGFR >60 mL/min/1.73 m2", "eGFR {1}"),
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
fn rewords_locking_up_soaking_a_pad_and_packing_a_wound() {
    for (source, masked) in [
        (
            "Lock up all guns and medicines in your home.",
            "Keep all guns and medicines locked up in your home.",
        ),
        ("Lock up your oxycodone.", "Keep your {1} locked up."),
        (
            "Lock up any firearms, medicines, and cleaning products.",
            "Keep any firearms, medicines, and cleaning products locked up.",
        ),
        (
            "You may have vaginal bleeding. Call if you soak through a pad in less than an hour.",
            "You may have vaginal bleeding. Call if you fill a sanitary pad with blood in less than an hour.",
        ),
        (
            "Call your midwife if: • Your water breaks • You soak through a pad in an hour",
            "Call your midwife if: • Your water breaks • You fill a sanitary pad with blood in an hour",
        ),
        (
            "Pack the wound loosely with moist gauze and cover it with a dry dressing.",
            "Fill the wound loosely with moist gauze cloth and cover it with a dry dressing.",
        ),
        (
            "Do not pack the wound with dry gauze.",
            "Do not fill the wound with dry gauze cloth.",
        ),
    ] {
        assert_eq!(locked(source).text_for_model(), masked);
    }
}

#[test]
fn leaves_other_meanings_of_lock_pad_and_pack_alone() {
    for source in [
        "Your knee may lock up.",
        "Lock up all guns and knives.",
        "Call if your knee locks up the stairs.",
        "Use an ice pack on your knee.",
        "Use a heating pad on your back.",
        "Pad the splint with a soft cloth.",
        "Pack a bag for the hospital.",
        "Pack the wound in ice.",
        "Pack the wound with ice wrapped in gauze.",
        "Soak a cotton pad in warm water.",
        "Call if you soak through your dressing in an hour.",
    ] {
        assert_eq!(locked(source).text_for_model(), source);
    }
}

#[test]
fn never_adds_blood_to_a_pad() {
    let pad = "Call if you soak through a pad in an hour";
    for (before, after) in [
        ("", "."),
        ("You may leak urine. ", "."),
        ("", " with breast milk."),
        ("", " from incontinence."),
        ("", " from your wound."),
        ("Expect some drainage from your wound. ", "."),
        ("Call if: • You leak urine • ", " • You have a fever"),
        // A word for bleeding does not help when another fluid is there too.
        ("You may have bleeding and leak urine. ", "."),
        // These are not about bleeding.
        ("Check your blood pressure. ", "."),
        ("Check your blood sugar. ", "."),
        ("You take a blood thinner. ", "."),
        ("Ask about birth control. ", "."),
        ("Rest for a period of time. ", "."),
    ] {
        let source = format!("{before}{pad}{after}");
        let reason = Some(LeaveOriginal::UnclearPhrase);
        assert_eq!(left_original(&source), reason, "{source}");
    }
    for before in [
        "Some bleeding is common.",
        "You may see blood.",
        "Your period may be heavy.",
        "You may have vaginal pain.",
        "After giving birth, rest.",
        "Call your midwife with questions.",
        "Check your blood pressure. Some bleeding is common.",
    ] {
        let source = format!("{before} {pad}.");
        let expected = format!("{before} Call if you fill a sanitary pad with blood in an hour.");
        assert_eq!(locked(&source).text_for_model(), expected);
    }
}

#[test]
fn keeps_the_capital_letter_of_a_reworded_phrase() {
    for (source, masked) in [
        (
            "Before surgery: • Hold warfarin. • NPO after midnight",
            "Before surgery: • Do not take {1}. • Do not eat or drink anything after midnight",
        ),
        ("Rest. Discontinue aspirin.", "Rest. Stop taking {1}."),
        (
            "Stay NPO after midnight.",
            "Stay do not eat or drink anything after midnight.",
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
    use Rejection::{NewNumber, Placeholders};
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
            NewNumber,
        ),
    ] {
        assert_eq!(rejection(source, rewrite), Some(expected), "{rewrite}");
    }
}

#[test]
fn locks_number_words() {
    let source = "Take two tablets, then one and a half tablets.";
    assert_eq!(
        finish(source, "Tome {1} pastillas, luego {2} pastillas.", Spanish),
        "Tome two (dos) pastillas, luego one and a half (uno y medio) pastillas."
    );
    let changed = "Tome {1} pastillas, luego veinte pastillas {2}.";
    assert_eq!(rejection(source, changed), Some(Rejection::NewNumber));
    let doubled = rejection("Take 5 mg.", "Tome el doble de {1}.");
    assert_eq!(doubled, Some(Rejection::NewNumber));
    // Not an amount.
    assert_eq!(
        locked("Weakness on one side.").text_for_model(),
        "Weakness on one side."
    );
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

/// Rewrites that a reviewer got past the first version of the checks, and some close to them.
#[test]
fn rejects_rewrites_that_change_the_meaning() {
    use Rejection::{
        ChangedDetail, Length, Negation, NewFrequency, NewMedicine, NewNumber, Placeholders,
    };
    for (source, rewrite, expected) in [
        // Values that join into another value.
        ("Take 1 tablet of 5 mg.", "Tome {1}{2}.", Placeholders),
        ("Take 1 tablet of 5 mg.", "Tome {1} {2}.", Placeholders),
        ("Take 5 mg.", "Tome .{1}.", Placeholders),
        ("Take 5 mg.", "Tome -{1}.", Placeholders),
        ("Take 5 mg.", "Tome <{1}.", Placeholders),
        // Opposite instructions.
        ("Hold warfarin.", "No deje de tomar {1}.", Negation),
        ("Do not stop warfarin.", "Suspenda {1}.", Negation),
        ("Do not stop warfarin.", "No tome {1}.", Negation),
        ("Take 1 tablet.", "Deje de tomar {1} pastilla.", Negation),
        (
            "Continue warfarin until Friday.",
            "No continúe {1} hasta el viernes.",
            Negation,
        ),
        (
            "Do not take aspirin without food.",
            "Tome {1} sin comida.",
            Negation,
        ),
        (
            "Do not take aspirin without food.",
            "No tome {1} con comida.",
            Negation,
        ),
        (
            "Do not take ibuprofen or aspirin.",
            "No tome {1}. Tome {2}.",
            Length,
        ),
        // Units and details.
        (
            "Take insulin 10 units at bedtime.",
            "Inyecte {1} {2} mg {3}.",
            ChangedDetail,
        ),
        ("Rest for 2 weeks.", "Descanse por {1} días.", ChangedDetail),
        (
            "Take 5 mg before meals.",
            "Tome {1} después de comer.",
            ChangedDetail,
        ),
        (
            "Take 1 tablet in the morning and 2 tablets at night.",
            "Tome {1} pastilla en la noche y {2} pastillas en la mañana.",
            ChangedDetail,
        ),
        (
            "Drops in the left eye.",
            "Gotas en el ojo derecho.",
            ChangedDetail,
        ),
        (
            "Call if it is over 100.",
            "Llame si es menos de {1}.",
            ChangedDetail,
        ),
        (
            "Take 1 capsule for 7 days.",
            "Tome {1} por {2} cápsulas, días.",
            ChangedDetail,
        ),
        // Things that the source does not say.
        ("Take 5 mg.", "Tome {1} de ibuprofeno.", NewMedicine),
        ("Take 5 mg.", "Tome {1} BID.", NewFrequency),
        ("Take 5 mg.", "Tome {1} cada hora.", NewFrequency),
        ("Take 5 mg.", "Tome {1} (una vez al día).", NewFrequency),
        ("Take 5 mg.", "Tome {1}. Beba agua.", Length),
        (
            "Take one tablet.",
            "Tome {1} de veinte pastillas.",
            NewNumber,
        ),
    ] {
        assert_eq!(
            rejection(source, rewrite),
            Some(expected),
            "{source} {rewrite}"
        );
    }
}

#[test]
fn accepts_different_ways_to_say_the_same_thing() {
    for (source, rewrite) in [
        ("Do not drink alcohol.", "Absténgase de beber alcohol."),
        ("No smoking.", "Prohibido fumar."),
        ("Avoid aspirin.", "Evita tomar {1}."),
        ("Do not stop taking apixaban.", "No deje de tomar {1}."),
        ("Stop taking ibuprofen.", "Suspenda {1}."),
        (
            "Do not take aspirin without food.",
            "No tome {1} sin comida.",
        ),
        ("Rest for 2 weeks.", "Descanse durante {1} semanas."),
        ("Take 1 capsule of 5 mg.", "Tome {1} cápsula de {2}."),
        ("Amoxicillin 500 mg capsule.", "Cápsula de {1} de {2}."),
        ("HR 72 bpm.", "Pulso: {1}."),
        (
            "Avoid aspirin unless your doctor approves.",
            "No tome {1} a menos que su médico lo apruebe.",
        ),
        ("Take up to 4 tablets daily.", "Tome {1} tabletas {2}."),
        ("Stop aspirin and ibuprofen.", "Suspenda {1} e {2}."),
        ("Take 5 mg once.", "Tome {1} una vez."),
        ("Call your doctor tomorrow.", "Llame a su médico mañana."),
        ("Do not drive until tomorrow.", "No conduzca hasta mañana."),
        (
            "Take 1 tablet at the same time each day.",
            "Tome {1} tableta a la misma hora {2}.",
        ),
        ("Mail to PO Box 15.", "Envíe a PO Box {1}."),
        ("Do not take ibuprofen or aspirin.", "No tome {1} ni {2}."),
        ("Rest for 48 hr.", "Descanse por {1} horas."),
    ] {
        assert_eq!(rejection(source, rewrite), None, "{source} {rewrite}");
    }
}

#[test]
fn locks_frequencies_in_the_ways_that_people_write_them() {
    for (source, frequency) in [
        ("Take 10mg/BID", "BID (dos veces al día)"),
        ("Take 5 mg b.i.d", "b.i.d (dos veces al día)"),
        ("Take 5 mg ONCE  DAILY", "ONCE DAILY (una vez al día)"),
        ("Take 5 mg once-daily", "once-daily (una vez al día)"),
        ("Take 5 mg once monthly", "once monthly (una vez al mes)"),
        ("Take 5 mg q1h", "q1h (cada hora)"),
        ("Take 5 mg q 4-6 hrs", "q 4-6 hrs (cada 4-6 horas)"),
        ("Take 5 mg q4–6h", "q4–6h (cada 4–6 horas)"),
    ] {
        // Either explained or left alone, but never shown without an explanation.
        let Ok(segment) = lock(source, None) else {
            continue;
        };
        let rewrite = segment.text_for_model().replace("Take", "Tome");
        let text = segment.verify(&rewrite, Spanish).ok().unwrap().text();
        assert!(text.ends_with(frequency), "{text}");
    }
}

#[test]
fn keeps_every_part_of_an_amount_together() {
    for (source, masked) in [
        ("Take 5 mg/5 mL", "Take {1}"),
        ("Take 0.5  mg", "Take {1}"),
        ("Take 1 / 2 tablet", "Take {1} tablet"),
        ("Take 1  1/2 tablets", "Take {1} tablets"),
        ("Take ½–1 tablet", "Take {1} tablet"),
        ("Take 1 - 2 tablets", "Take {1} tablets"),
        ("Come at 8 : 00 PM", "Come at {1}"),
        ("Take 5/20/25 mg", "Take {1}"),
        ("P.O.  Box 42", "P.O. Box {1}"),
    ] {
        assert_eq!(locked(source).text_for_model(), masked, "{source}");
    }
}

#[test]
fn leaves_the_original_when_a_rewording_could_be_wrong() {
    for source in [
        "Hold the tablet under your tongue until dissolved.",
        "Hold your insulin pen upright.",
        "No longer hold warfarin.",
        "Hold pressure medication for SBP <90.",
        "Discontinuing warfarin today.",
        "Take 1 tablet po qd ac.",
        "1 drop od.",
        "Return on 3/4.",
        "Take a quarter tablet.",
        "Take 5 mg biweekly.",
        "Take\u{202E} 5 mg.",
    ] {
        assert!(left_original(source).is_some(), "{source}");
    }
    // Potassium is also a lab test, so it is not locked, but the "stop" must survive.
    let potassium = rejection("Stop: potassium chloride.", "Tome cloruro de potasio.");
    assert_eq!(potassium, Some(Rejection::Negation));
    for culture in [
        "Your culture and beliefs matter.",
        "Your culture is important.",
    ] {
        assert_eq!(locked(culture).text_for_model(), culture);
    }
}

#[test]
fn locks_dates_with_a_month_name() {
    let source = "Return March 4, 2026.";
    assert_eq!(
        finish(source, "Regrese el {1}.", Spanish),
        "Regrese el March 4, 2026 (4 de marzo de 2026)."
    );
    assert!(rejection(source, "Regrese el {1} de abril de {1}.").is_some());
    // The 31st of April does not exist, so it settles nothing.
    assert_eq!(DateOrder::of_document("31/04/2026"), None);
}

#[test]
fn turns_line_breaks_into_spaces() {
    let text = locked("Take\r5 mg\u{2028}daily.");
    assert_eq!(text.text_for_model(), "Take {1} {2}.");
}

/// Rewrites that a reviewer got past the second version of the checks.
#[test]
fn rejects_instructions_that_move_or_disappear() {
    for (source, rewrite) in [
        (
            "Take aspirin but do not take ibuprofen.",
            "No tome {1} pero tome {2}.",
        ),
        (
            "Take aspirin and stop warfarin.",
            "Suspenda {1} y tome {2}.",
        ),
        (
            "Take 1 tablet as needed for pain.",
            "Tome {1} tableta para el dolor.",
        ),
        (
            "Take 1 tablet every 12 hours.",
            "Tome {1} tableta durante {2} horas.",
        ),
        (
            "Take 1 tablet.",
            "Tome {1} tableta y repita si es necesario.",
        ),
        (
            "Take one by mouth now.",
            "Tome un cuarto por vía oral ahora.",
        ),
        ("Take 1 tablet.", "Tome {1} tableta de hidroclorotiazida."),
        ("Take 1 and 1/2 tablets.", "Tome {1} o {2} tabletas."),
        ("Apply 1 patch.", "Aplique {1} spray."),
        // A third review.
        (
            "Take up to 4 tablets daily.",
            "Tome más de {1} tabletas {2}.",
        ),
        ("Take 4 tablets daily.", "Tome más de {1} tabletas {2}."),
        (
            "Take warfarin unless you have bleeding.",
            "Tome {1} solo si tiene sangrado.",
        ),
        (
            "Stop aspirin if you have bleeding.",
            "Suspenda {1} aunque tenga sangrado.",
        ),
        (
            "Do not take aspirin or ibuprofen.",
            "No tome {1} pero tome {2}.",
        ),
        (
            "Stop aspirin and ibuprofen.",
            "Suspenda {1} y continúe con {2}.",
        ),
        ("Take 5 mg once.", "Tome {1}."),
        (
            "Take 1 tablet or 2 tablets.",
            "Tome {1} tableta y {2} tabletas.",
        ),
        ("Do not take more than 2 tablets.", "Tome {1} tabletas."),
        ("Do not drive until Friday.", "No conduzca."),
        ("Come back on Monday.", "Regrese el martes."),
        ("Take 2 (500 mg) tablets.", "Tome {1} {2} tabletas."),
        (
            "Take 5 mg in the morning and 10 mg at night.",
            "Tome {1} y {2} por la mañana y por la noche.",
        ),
        ("Take 5 mg now.", "Tome {1} ahora.\u{061C}"),
    ] {
        assert!(rejection(source, rewrite).is_some(), "{source} {rewrite}");
    }
    let repeated =
        locked("Take 1 tablet.").verify("Take {1} tablet and repeat as needed.", English);
    assert_eq!(repeated.err(), Some(Rejection::NewFrequency));
}

#[test]
fn explains_how_often_as_one_value() {
    for (source, explained) in [
        ("3 times weekly", "3 times weekly (3 veces a la semana)"),
        ("2x weekly", "2x weekly (2 veces a la semana)"),
        ("three times a day", "three times a day (tres veces al día)"),
        (
            "2 to 3 times daily",
            "2 to 3 times daily (2 a 3 veces al día)",
        ),
        ("one time a day", "one time a day (una vez al día)"),
        ("every 12 hours", "every 12 hours (cada 12 horas)"),
        (
            "every 4 to 6 hours",
            "every 4 to 6 hours (cada 4 a 6 horas)",
        ),
        (
            "every one to two hours",
            "every one to two hours (cada una a dos horas)",
        ),
        (
            "every one to two days",
            "every one to two days (cada uno a dos días)",
        ),
        ("every two weeks", "every two weeks (cada dos semanas)"),
        ("q3d", "q3d (cada 3 días)"),
        ("weekly", "weekly (cada semana)"),
        ("QPM", "QPM (cada tarde o noche)"),
        (
            "every 6 hours as needed",
            "every 6 hours as needed (cada 6 horas, solo si lo necesita)",
        ),
    ] {
        let source = format!("Take 5 mg {source}.");
        assert_eq!(locked(&source).text_for_model(), "Take {1} {2}.");
        let text = finish(&source, "Tome {1} {2}.", Spanish);
        assert_eq!(text, format!("Tome 5 mg {explained}."));
    }
}

#[test]
fn leaves_the_original_when_a_value_cannot_be_explained() {
    for source in [
        "Take 5 mg every other week.",
        "Take 5 mg q12.",
        "Take 5 mg TIW.",
        "Take 5 mg 1.5 times daily.",
        "Take 5 mg every 1/2 hour.",
        "Take 5 mg every 1.5 hours.",
        "Take 5 mg every 2 1/2 hours.",
        "Take 5 mg every half hour.",
        "Take 5 mg every four–six hours.",
        "Take 5 mg every twenty-four hours.",
        "Take 1 tablet once or twice daily.",
        "Your next appointment is 3/4.",
        "Follow-up: 3/4 at 2 PM.",
        "Take 5 mg on Monday 3/4.",
        "Hold the medicine for 30 sec, then spit it out.",
        "Take 5 mg q week.",
        "Take 5 mg M/W/F.",
        "Take 5 mg 3x.",
        "Take 5 mg once every 3 days.",
        "Next visit: 5/6.",
        "Next visit: 3/4.",
        "Next visit: Apr 31st, 2026.",
        "Next visit: February 29, 2025.",
        "Hold the medicine for 30 seconds in your mouth before swallowing.",
        "Take 1 and a half tablets.",
    ] {
        assert!(left_original(source).is_some(), "{source}");
    }
    assert_eq!(DateOrder::of_document("29/02/2025"), None);
    assert_eq!(
        DateOrder::of_document("29/02/2024"),
        Some(DateOrder::DayFirst)
    );
}

/// The translation as the app shows it, or nothing if the model's text does not pass.
fn translation(source: &str, rewrite: &str) -> Option<String> {
    let rewrite = locked(source).verify(rewrite, Spanish).ok()?;
    Some(rewrite.text())
}

#[test]
fn keeps_a_limit_and_its_number_together() {
    for (source, limit) in [
        ("up to 4", "hasta 4"),
        ("at least 4", "al menos 4"),
        ("at most 4", "como máximo 4"),
        ("a maximum of 4", "como máximo 4"),
        ("no more than 4", "no más de 4"),
        ("no less than 4", "no menos de 4"),
        ("less than 4", "menos de 4"),
        ("more than two", "más de dos"),
        ("4 or more", "4 o más"),
        ("two or fewer", "dos o menos"),
        ("1 to 2", "1 a 2"),
        ("one to two", "uno a dos"),
        ("between 2 and 4", "entre 2 y 4"),
    ] {
        let sentence = format!("Take {source} tablets.");
        assert_eq!(locked(&sentence).text_for_model(), "Take {1} tablets.");
        let expected = format!("Tome {source} ({limit}) tabletas.");
        assert_eq!(
            translation(&sentence, "Tome {1} tabletas."),
            Some(expected),
            "{source}"
        );
    }
    let text = finish(
        "Do not exceed 6 tablets in 24 hours.",
        "Tome {1} tabletas en {2} horas.",
        Spanish,
    );
    assert_eq!(
        text,
        "Tome Do not exceed 6 (no más de 6) tabletas en 24 horas."
    );
    let text = finish(
        "Call if blood sugar is below 70 or above 250.",
        "Llame si su azúcar está {1}.",
        Spanish,
    );
    assert_eq!(
        text,
        "Llame si su azúcar está below 70 or above 250 (menos de 70 o más de 250)."
    );
    let text = finish("Use it up to TID.", "Use it {1}.", English);
    assert_eq!(text, "Use it up to TID (up to three times a day).");
}

#[test]
fn rejects_a_changed_limit_or_range() {
    for (source, rewrite) in [
        (
            "Do not exceed 6 tablets in 24 hours.",
            "No tome menos de {1} tabletas en {2} horas.",
        ),
        ("Limit to 2 tablets.", "Tome al menos {1} tabletas."),
        (
            "Call if blood sugar is below 70 or above 250.",
            "Llame si su azúcar está por encima de {1}.",
        ),
        ("Take 2 tablets.", "Tome {1} tabletas o más."),
        // The limit is not next to its number.
        ("Rest for 3 days or longer.", "Descanse por {1} días."),
        (
            "Rest for 3 days or longer.",
            "Descanse por {1} días o menos.",
        ),
        (
            "Rest for at least a week.",
            "Descanse por no más de una semana.",
        ),
        (
            "Take 1 tablet to 2 tablets.",
            "Tome {1} tableta y {2} tabletas.",
        ),
        (
            "Limit your activity for 2 weeks.",
            "Haga actividad por {1} semanas.",
        ),
        // "Less" before "more" must stay in that order.
        (
            "Eat less salt and more fruit.",
            "Coma más sal y menos fruta.",
        ),
    ] {
        assert!(rejection(source, rewrite).is_some(), "{source} {rewrite}");
    }
    for source in [
        "The maximum dose is 4 tablets.",
        "Limit fluids to 2 liters.",
        "Limit: 4 tablets.",
        // Can also mean "during 2 hours".
        "Give the dose over 2 hours.",
        "Place the thermometer under one arm.",
    ] {
        assert!(left_original(source).is_some(), "{source}");
    }
}

#[test]
fn keeps_how_often_when_it_has_no_number() {
    for (source, rewrite, expected) in [
        (
            "Take 1 tablet a day.",
            "Tome {1} tableta {2}.",
            "Tome 1 tableta a day (al día).",
        ),
        (
            "Drink 8 glasses of water per day.",
            "Beba {1} vasos de agua {2}.",
            "Beba 8 vasos de agua per day (al día).",
        ),
        (
            "Take 2 tablets a week.",
            "Tome {1} tabletas {2}.",
            "Tome 2 tabletas a week (a la semana).",
        ),
        (
            "Take 1 tablet every 4 hours as necessary.",
            "Tome {1} tableta {2}.",
            "Tome 1 tableta every 4 hours as necessary (cada 4 horas, solo si lo necesita).",
        ),
        (
            "Take 1 tablet if required.",
            "Tome {1} tableta {2}.",
            "Tome 1 tableta if required (solo si lo necesita).",
        ),
        // Not how often.
        (
            "Take 1 tablet for a day.",
            "Tome {1} tableta por un día.",
            "Tome 1 tableta por un día.",
        ),
        (
            "Take 1 tablet an hour before meals.",
            "Tome {1} tableta una hora antes de comer.",
            "Tome 1 tableta una hora antes de comer.",
        ),
    ] {
        assert_eq!(
            translation(source, rewrite),
            Some(expected.to_string()),
            "{source}"
        );
    }
    for (source, rewrite) in [
        ("Take 1 tablet a day.", "Tome {1} tableta por un día."),
        ("Take a pill a day.", "Tome una pastilla por un día."),
        (
            "Take 1 tablet every 4 hours as required.",
            "Tome {1} tableta durante {2}.",
        ),
        (
            "Take 1 tablet with each meal.",
            "Tome {1} tableta con una comida.",
        ),
        ("Take 5 mg for 5 days.", "Tome {1} en {2} días."),
        ("Come back in 2 weeks.", "Regrese por {1} semanas."),
    ] {
        assert!(rejection(source, rewrite).is_some(), "{source} {rewrite}");
    }
    for source in [
        // This could also mean "one day before surgery".
        "Take 2 tablets a day before surgery.",
        "Take 2 tablets an hour.",
        "Take 1 tablet as required by your doctor.",
    ] {
        assert!(left_original(source).is_some(), "{source}");
    }
}

#[test]
fn leaves_hold_alone_when_it_means_keep() {
    for source in [
        "Hold the medication for 0.5 minutes before swallowing.",
        "Hold this medicine for 30s.",
        "Hold this medicine for 30.",
        "Hold the dose for 10 counts.",
        "Hold the medicine. Swallow it after one minute.",
    ] {
        assert_eq!(
            left_original(source),
            Some(LeaveOriginal::UnclearPhrase),
            "{source}"
        );
    }
}

#[test]
fn keeps_a_not_in_its_own_clause() {
    let negation = Some(Rejection::Negation);
    for (source, rewrite) in [
        (
            "If you have bleeding, do not take warfarin.",
            "Si no tiene sangrado, tome {1}.",
        ),
        (
            "Do not take warfarin if you have bleeding.",
            "Si no tiene sangrado, tome {1}.",
        ),
        (
            "If you have bleeding, stop warfarin.",
            "Si deja de sangrar, tome {1}.",
        ),
        (
            "Do not drive if you feel dizzy.",
            "Maneje si no se siente mareado.",
        ),
        (
            "You may walk, but do not drive.",
            "No camine, pero puede manejar.",
        ),
        (
            "Keep it dry and do not remove it.",
            "No lo mantenga seco y quítelo.",
        ),
        ("Do not eat or drink.", "No coma y beba."),
        (
            "Do not remove it and keep it dry.",
            "No lo quite y no lo mantenga seco.",
        ),
    ] {
        assert_eq!(rejection(source, rewrite), negation, "{source} {rewrite}");
    }
    for (source, rewrite) in [
        (
            "If you have bleeding, do not take warfarin.",
            "Si tiene sangrado, no tome {1}.",
        ),
        (
            "Do not take warfarin if you have bleeding.",
            "Si tiene sangrado, no tome {1}.",
        ),
        (
            "You may walk, but do not drive.",
            "Puede caminar, pero no maneje.",
        ),
        (
            "No driving, heavy lifting, or alcohol.",
            "No maneje, no levante cosas pesadas y no beba alcohol.",
        ),
    ] {
        assert_eq!(rejection(source, rewrite), None, "{source} {rewrite}");
    }
}

#[test]
fn never_explains_one_number_as_two() {
    let text = finish("Take one half tablet.", "Tome {1} tableta.", Spanish);
    assert_eq!(text, "Tome one half (la mitad) tableta.");
    for source in [
        "Inject twenty four units.",
        "Inject twenty-four units.",
        "Take 1 half tablet.",
        "Take two and one half tablets.",
        "Take two thirds of a tablet.",
        "Take at least thirty five units.",
        "Follow-up appointments: 3/4–3/5.",
        "Follow-up appointments: 3/4 to 3/5.",
        "Follow-up appointments: 03/04–03/05.",
        "Follow-up appointments: 3/4-6.",
        "Come between 3/1/2026 and 3/5/2026.",
    ] {
        assert!(left_original(source).is_some(), "{source}");
    }
}

#[test]
fn never_locks_a_part_of_a_number() {
    for source in [
        "Take125.5 mg once daily.",
        "Take12.5 mg.",
        "Give x100.25 mg.",
        "Take1,000 mg.",
        "Take1 1/2 tablets.",
        "Take1½ tablets.",
        "Take 12,5 mg.",
        "Take 1.2.3 mg.",
    ] {
        assert_eq!(
            left_original(source),
            Some(LeaveOriginal::UnknownNumber),
            "{source}"
        );
    }
    for source in ["CA125 09/14/2026 12 U/mL", "Type 2 diabetes (E11.9)"] {
        assert_eq!(left_original(source), None, "{source}");
    }
    for (rewrite, language, expected) in [
        ("Take {1} {2}.", English, "Take 125.5 mg once daily."),
        (
            "Tome {1} {2}.",
            Spanish,
            "Tome 125.5 mg once daily (una vez al día).",
        ),
    ] {
        let text = finish("Take 125.5 mg once daily.", rewrite, language);
        assert_eq!(text, expected);
    }
}

/// Each line has an invented sentence and a translation of its locked text.
fn sentences(file: &str) -> Vec<(&str, &str)> {
    let lines = file.lines().map(|line| line.split_once(" | ").unwrap());
    lines.collect()
}

#[test]
fn refuses_an_answer_that_is_not_spanish() {
    let note = "Synthetic test document. The patient and all details are invented.";
    for (source, rewrite) in [
        (
            "Drink water with your meals.",
            "Please drink water with your meals.",
        ),
        ("Rest your arm.", "Rest el brazo with a pillow."),
        ("Fever or chills.", "Llame for fever."),
        ("Pain and swelling.", "Dolor and swelling."),
        ("Signs of infection.", "Signos of infección."),
        // No common word of either language.
        (
            "Eat soft foods.",
            "Eat soft foods, drink cold fluids, rest often.",
        ),
        // The source, unchanged.
        ("Follow-up", "Follow-up"),
        ("Drink lots of fluids.", "Drink lots of fluids."),
        ("Fever", "Fever"),
        ("Fever", "Fever."),
        ("Severe headache", "Severe headache"),
        ("SEVERE HEADACHE", "Severe headache"),
        ("MEDICATIONS", "Medications"),
        ("Reason for your stay", "Reason for your stay"),
        ("Take 5 mg daily.", "Take {1} {2}."),
        (note, note),
    ] {
        let expected = Some(Rejection::WrongLanguage);
        assert_eq!(rejection(source, rewrite), expected, "{rewrite}");
    }
}

#[test]
fn accepts_short_spanish_lines_and_words_that_both_languages_share() {
    for (source, rewrite) in [
        ("Potassium 3.4 L mmol/L 3.5-5.1", "Potasio {1} mmol/L {2}"),
        ("Medications", "Medicamentos"),
        ("Complete blood count", "Conteo sanguíneo completo"),
        ("Hospital", "Hospital"),
        ("Final", "Final"),
        ("Total", "Total"),
        ("Normal", "Normal"),
        ("Dr. Alex Sample", "Dr. Alex Sample"),
        ("BUN 18 mg/dL 7-20", "BUN {1} {2}"),
        ("CO2 25 mmol/L 22-29", "{1} {2} {3}"),
        ("No fever.", "No fiebre."),
        (
            "Do not drink alcohol while taking metronidazole.",
            "No beba alcohol mientras toma {1}.",
        ),
        ("Call me at home.", "Llámeme a casa."),
        (
            "Dr. Alex Sample, primary care",
            "Dr. Alex Sample, atención primaria",
        ),
        (
            "Mercy Valley North Heart Clinic: Discharge Summary",
            "Mercy Valley North Heart Clinic: Resumen de alta",
        ),
    ] {
        let masked = locked(source).text_for_model().to_string();
        assert_eq!(rejection(source, rewrite), None, "{masked} {rewrite}");
    }
}

#[test]
fn refuses_an_answer_about_the_task() {
    let note = "Synthetic test document. The patient and all details are invented.";
    for rewrite in [
        "Please provide the English text you would like me to translate.",
        "Here is the translation: Documento de prueba.",
        "Aquí está la traducción: Documento de prueba.",
        "Lo siento, no hay nada.",
        "Como modelo de lenguaje, no tengo datos.",
        "Por favor, proporcione el texto en inglés.",
        "Estoy listo para ayudar.",
        "Claro: documento de prueba.",
        "Nota: documento de prueba.",
        "Spanish: documento de prueba.",
        "Español: documento de prueba.",
    ] {
        assert_eq!(
            rejection(note, rewrite),
            Some(Rejection::AboutTheTask),
            "{rewrite}"
        );
    }
    let answer = "Here is your summary.";
    let english = locked(note).verify(answer, English).err();
    assert_eq!(english, Some(Rejection::AboutTheTask));
    // The source says it too.
    for (source, rewrite) in [
        (
            "Here is your list of medicines.",
            "Aquí está su lista de medicinas.",
        ),
        ("Ask for a translator.", "Pida un traductor."),
        ("Note: Rest at home.", "Nota: Descanse en casa."),
        (
            "Clear: no signs of infection.",
            "Claro: no hay signos de infección.",
        ),
        (
            "We are sorry for your loss.",
            "Lo sentimos. Lo siento mucho.",
        ),
        (
            "I understand my care plan.",
            "Estoy de acuerdo con mi plan de cuidado.",
        ),
    ] {
        assert_ne!(
            rejection(source, rewrite),
            Some(Rejection::AboutTheTask),
            "{rewrite}"
        );
    }
}

#[test]
fn keeps_the_word_continue() {
    let source = "CONTINUE: Apixaban 5 mg tablet. Take 1 tablet PO BID.";
    let lost = "{1} {2} tableta. Tome {3} tableta {4}.";
    assert_eq!(rejection(source, lost), Some(Rejection::ChangedDetail));
    for start in ["CONTINÚE", "Continuar", "Siga tomando"] {
        assert_eq!(
            rejection(source, &format!("{start}: {lost}")),
            None,
            "{start}"
        );
    }
    let both = "Continue aspirin. Continue lisinopril.";
    let lost = rejection(both, "Continúe {1}. Tome {2}.");
    assert_eq!(lost, Some(Rejection::ChangedDetail));
    assert_eq!(rejection(both, "Continúe {1}. Siga con {2}."), None);
}

#[test]
fn tells_wrong_translations_from_right_ones() {
    for (source, rewrite) in sentences(include_str!("wrong-translations.txt")) {
        // A sentence that never reaches the model is also safe.
        let is_accepted =
            lock(source, None).is_ok_and(|segment| segment.verify(rewrite, Spanish).is_ok());
        assert!(!is_accepted, "{source} {rewrite}");
    }
    for (source, rewrite) in sentences(include_str!("right-translations.txt")) {
        assert_eq!(rejection(source, rewrite), None, "{source} {rewrite}");
    }
}

#[test]
fn keeps_what_happens_to_each_medicine_and_dose() {
    let start = "Stop taking lisinopril and start losartan 50 mg daily.";
    let increase = "Increase the dose to 20 mg.";
    let decrease = "Decrease the dose by 5 mg.";
    for (source, rewrite) in [
        (start, "Deje de tomar {1} y {2} {3} {4}."),
        (increase, "Aumente la dosis en {1}."),
        (decrease, "Disminuya la dosis a {1}."),
    ] {
        assert!(rejection(source, rewrite).is_some(), "{source} {rewrite}");
    }
    for (source, rewrite) in [
        (start, "Deje de tomar {1} y empiece a tomar {2} {3} {4}."),
        (start, "Deje de tomar {1} e inicie {2} {3} {4}."),
        (increase, "Aumente la dosis a {1}."),
        (decrease, "Disminuya la dosis en {1}."),
    ] {
        assert_eq!(rejection(source, rewrite), None, "{source} {rewrite}");
    }
}

#[test]
fn never_adds_a_judgment_about_a_result() {
    let above = "Your glucose was 112 mg/dL, above the reference range.";
    for (source, rewrite) in [
        (above, "Su glucosa fue {1}, por encima del rango normal."),
        (
            "Your hemoglobin was 9.8 g/dL, below the reference range.",
            "Su hemoglobina fue {1}, por debajo de lo normal.",
        ),
        (
            "Your potassium was 4.1 mmol/L.",
            "Su potasio fue {1}, un valor normal.",
        ),
        (
            "Your result is flagged high.",
            "Su resultado es anormal y alto.",
        ),
        (
            "Your result is flagged high.",
            "Su resultado es alto y preocupante.",
        ),
        (
            "Your result is flagged high.",
            "Su resultado es alto y peligroso.",
        ),
        ("Your scan was abnormal.", "Su examen fue normal."),
        ("Your scan was normal.", "Su examen fue anormal."),
    ] {
        assert!(rejection(source, rewrite).is_some(), "{source} {rewrite}");
    }
    for (source, rewrite) in [
        (
            above,
            "Su glucosa fue {1}, por encima del rango de referencia.",
        ),
        ("Your scan was normal.", "Su examen fue normal."),
        ("Your scan was abnormal.", "Su examen fue anormal."),
        (
            "Your echo was unremarkable.",
            "Su ecocardiograma no mostró nada anormal.",
        ),
        (
            "You may resume your regular diet.",
            "Puede volver a su dieta normal.",
        ),
        (
            "Call if you have severe pain.",
            "Llame si tiene dolor grave.",
        ),
    ] {
        assert_eq!(rejection(source, rewrite), None, "{source} {rewrite}");
    }
    let english = locked(above).verify("Your glucose was {1}, above the normal range.", English);
    assert_eq!(english.err(), Some(Rejection::ChangedDetail));
}

#[test]
fn keeps_the_substance_that_an_amount_measures() {
    let diet = "Follow a low-salt diet, less than 2,000 mg of sodium a day.";
    for (source, rewrite) in [
        (diet, "Siga una dieta baja en sal, coma {1} de sal {2}."),
        ("Eat less than 2,000 mg of sodium.", "Coma {1} de sal."),
        ("Eat less than 5 g of salt.", "Coma {1} de sodio."),
        (
            "Get 1,000 mg of calcium a day.",
            "Consuma {1} de potasio {2}.",
        ),
        ("Drink less than 200 mg of caffeine.", "Beba {1} de café."),
    ] {
        assert!(rejection(source, rewrite).is_some(), "{source} {rewrite}");
    }
    for (source, rewrite) in [
        (diet, "Siga una dieta baja en sal, con {1} de sodio {2}."),
        ("Eat less than 5 g of salt.", "Coma {1} de sal."),
        (
            "Get 1,000 mg of calcium a day.",
            "Consuma {1} de calcio {2}.",
        ),
        (
            "Your blood sugar was 112 mg/dL.",
            "Su glucosa en la sangre fue {1}.",
        ),
        ("Avoid salty foods.", "Evite las comidas saladas."),
    ] {
        assert_eq!(rejection(source, rewrite), None, "{source} {rewrite}");
    }
}

#[test]
fn keeps_the_instruction_for_the_second_medicine() {
    for (instruction, right) in [
        ("begin", "comience a tomar"),
        ("switch to", "cambie a"),
        ("go back to", "vuelva a tomar"),
        ("try", "pruebe"),
        ("resume", "reanude"),
        ("restart", "reinicie"),
        ("use", "utilice"),
        ("replace it with", "reemplácelo con"),
        ("add", "agregue"),
    ] {
        let source = format!("Stop lisinopril and {instruction} losartan 50 mg daily.");
        let lost = "Deje de tomar {1} y {2} {3} {4}.";
        assert!(rejection(&source, lost).is_some(), "{source}");
        let kept = format!("Deje de tomar {{1}} y {right} {{2}} {{3}} {{4}}.");
        assert_eq!(rejection(&source, &kept), None, "{source}");
    }
    for (source, right) in [
        (
            "Stop aspirin and replace it with acetaminophen 500 mg.",
            "Deje de tomar {1} y sustitúyalo por {2} {3}.",
        ),
        (
            "Stop warfarin and restart it after 5 days.",
            "Deje de tomar {1} y reinícielo después de {2} días.",
        ),
    ] {
        assert_eq!(rejection(source, right), None, "{source}");
    }
}

#[test]
fn does_not_put_the_second_medicine_in_place_of_the_first() {
    let source = "Stop lisinopril and start losartan.";
    assert!(rejection(source, "Deje de tomar {1} en lugar de {2}.").is_some());
    assert_eq!(
        rejection(source, "Deje de tomar {1} y empiece a tomar {2}."),
        None
    );
}

#[test]
fn keeps_by_and_to_before_an_amount() {
    for (source, right, wrong) in [
        (
            "Taper prednisone by 10 mg every 3 days.",
            "Reduzca {1} en {2} {3}.",
            "Reduzca {1} a {2} {3}.",
        ),
        (
            "Increase insulin by 2 units.",
            "Aumente {1} en {2} unidades.",
            "Aumente {1} a {2} unidades.",
        ),
        (
            "Decrease warfarin by 1 mg.",
            "Reduzca {1} en {2}.",
            "Reduzca {1} a {2}.",
        ),
        (
            "Increase metoprolol (Toprol) to 50 mg daily.",
            "Aumente {1} (Toprol) a {2} {3}.",
            "Aumente {1} (Toprol) en {2} {3}.",
        ),
        (
            "Increase insulin (Basaglar) to 20 units.",
            "Aumente {1} (Basaglar) a {2} unidades.",
            "Aumente {1} (Basaglar) en {2} unidades.",
        ),
        (
            "Increase your lisinopril dose slowly to 20 mg.",
            "Aumente su dosis de {1} lentamente a {2}.",
            "Aumente su dosis de {1} lentamente en {2}.",
        ),
        ("Titrate up to 20 mg.", "Aumente {1}.", "Aumente en {1}."),
        (
            "Bring the dose down to 5 mg.",
            "Baje la dosis a {1}.",
            "Baje la dosis por {1}.",
        ),
    ] {
        assert_eq!(rejection(source, right), None, "{source}");
        assert!(rejection(source, wrong).is_some(), "{source}");
    }
    for (source, right) in [
        ("Take 5 mg by mouth.", "Tome {1} por la boca."),
        ("Take by mouth 5 mg.", "Tome por la boca {1}."),
        ("Call us by 8 PM.", "Llámenos para las {1}."),
        ("Arrive by 8:30.", "Llegue para las {1}."),
        ("Call us by March 3.", "Llámenos para el {1}."),
        ("Take 5 to 10 mg.", "Tome {1}."),
        ("Come from 8 AM to 10 AM.", "Venga de {1}."),
    ] {
        assert_eq!(rejection(source, right), None, "{source}");
    }
}

/// The file explains its format in its first lines.
#[test]
fn accepts_right_spanish_that_was_a_false_alarm_and_refuses_wrong_spanish_near_it() {
    let mut source = "";
    let mut mistakes = Vec::new();
    for line in include_str!("false-alarms.txt").lines() {
        let Some((mark, text)) = line.split_once(' ') else {
            continue;
        };
        let refusal = |rewrite| rejection(source, rewrite);
        match mark {
            "=" => source = text,
            "+" if refusal(text).is_some() => mistakes.push((source, line, refusal(text))),
            "-" if refusal(text).is_none() => mistakes.push((source, line, None)),
            _ => {}
        }
    }
    assert!(mistakes.is_empty(), "{mistakes:#?}");
}

const LAB_UNITS: &str = "\
    mIU/L | µIU/mL | μIU/mL | uIU/mL | mIU/mL | mU/L | U/L | IU/L | kU/L | U/mL | IU/mL | \
    AU/mL | nmol/L | µmol/L | umol/L | mcmol/L | pmol/L | mmol/L | mmol/mol | mEq/L | \
    mOsm/kg | mOsm/L | K/uL | K/µL | K/mcL | M/uL | Thousand/uL | Million/uL | thou/mm3 | \
    x10^3/uL | x 10^3/uL | X10^3/µL | 10^3/uL | 10^9/L | x10^9/L | x10(9)/L | 10*3/uL | \
    x10*3/uL | x10E3/uL | 10E3/uL | 10³/µL | ×10³/µL | x10⁹/L | cells/uL | cells/mm^3 | \
    cells/mm³ | /uL | /mm3 | copies/mL | log copies/mL | CFU/mL | /hpf | /lpf | mg/g | \
    mg/mmol | gm/dL | mg/dL | ng/mL/hr | ng/mL FEU | mL/min | mL/min/1.73 m2 | \
    mL/min/1.73m2 | mL/min/1.73 m² | L/min/m2 | mm/hr | mm Hg | sec | kg/m2 | mg/m² | \
    mg/kg | mcg/kg/min | mcg/hr | units/kg | \
    million cells/mcL";

#[test]
fn locks_every_lab_unit_with_its_number() {
    for unit in LAB_UNITS.split(" | ") {
        for value in [
            format!("6.8 {unit}"),
            format!("<0.01 {unit}"),
            format!("0.4-4.5 {unit}"),
            format!("0.4 to 4.5 {unit}"),
            format!("0.4 {unit} to 4.5 {unit}"),
        ] {
            let source = format!("Result {value} (L), reference 1.5 {unit}.");
            let segment = locked(&source);
            assert_eq!(
                segment.text_for_model(),
                "Result {1} (L), reference {2}.",
                "{source}"
            );
            let spanish = segment.verify("Resultado {1} (L), referencia {2}.", Spanish);
            let has_value = spanish
                .ok()
                .unwrap()
                .parts()
                .iter()
                .any(|part| matches!(part, Part::Value { source, .. } if *source == value));
            assert!(has_value, "{source}");
        }
    }
}

#[test]
fn locks_a_unit_with_no_space_before_it() {
    for (source, masked) in [
        ("TSH 6.8mIU/L (0.4-4.5)", "TSH {1} ({2})"),
        ("Platelets 245x10^3/uL", "Platelets {1}"),
        ("WBC 5-10/hpf", "WBC {1}"),
        ("Creatinine <0.5mg/dL", "Creatinine {1}"),
    ] {
        assert_eq!(locked(source).text_for_model(), masked);
    }
    // This can be read as another number.
    assert!(left_original("WBC 6.810*3/uL").is_some());
}

#[test]
fn never_makes_a_lab_result_a_thousand_times_larger() {
    let source = "TSH 6.8 mIU/L. Reference range 0.4 to 4.5 mIU/L.";
    // What a model wrote when it could see the unit.
    let wrong = "TSH {1} UI/L. Rango de referencia {2} UI/L.";
    assert!(rejection(source, wrong).is_some());
    assert_eq!(
        finish(source, "TSH {1}. Rango de referencia {2}.", Spanish),
        "TSH 6.8 mIU/L. Rango de referencia 0.4 to 4.5 mIU/L (0.4 a 4.5 mIU/L)."
    );
}

#[test]
fn refuses_a_changed_unit_that_is_still_in_the_text() {
    let changed = Some(Rejection::ChangedDetail);
    for (source, right, wrong) in [
        (
            "Thyroid 6.8 H mIU/L 0.4-4.5",
            "Tiroides {1} H mIU/L {2}",
            "Tiroides {1} H UI/L {2}",
        ),
        (
            "Potassium 3.4 L mmol/L 3.5-5.1",
            "Potasio {1} mmol/L {2}",
            "Potasio {1} mol/L {2}",
        ),
        (
            "Glucose 104 (H) mg/dL",
            "Glucosa {1} (alto) mg/dL",
            "Glucosa {1} (alto)",
        ),
        (
            "Glucose 104 (mg/dL)",
            "Glucosa {1} (mg/dL)",
            "Glucosa {1} (mg/L)",
        ),
        (
            "Bilirubin 1 Ehrlich/dL.",
            "Bilirrubina {1} Ehrlich/dL.",
            "Bilirrubina {1} Ehrlich/L.",
        ),
        (
            "TSH (mIU/L): 6.8 High",
            "TSH (mIU/L): {1} Alto",
            "TSH (UI/L): {1} Alto",
        ),
        (
            "Thyroid test, mIU/L 6.8 H",
            "Prueba de tiroides, mIU/L {1} H",
            "Prueba de tiroides, UI/L {1} H",
        ),
        (
            "Thyroid test 6.8 Abnormal High mIU/L",
            "Prueba de tiroides {1} Anormal Alto mIU/L",
            "Prueba de tiroides {1} Anormal Alto UI/L",
        ),
        (
            "Thyroid test 6.8 (H) (A) mIU/L",
            "Prueba de tiroides {1} (H) (A) mIU/L",
            "Prueba de tiroides {1} (H) (A) UI/L",
        ),
        (
            "Thyroid test 6.8 H mIU / L",
            "Prueba de tiroides {1} H mIU / L",
            "Prueba de tiroides {1} H UI / L",
        ),
        (
            "Platelets (K/uL): 90 (Low)",
            "Plaquetas (K/uL): {1} (Bajo)",
            "Plaquetas: {1} (Bajo)",
        ),
        (
            "Glucose 104 [mg/dL]",
            "Glucosa {1} [mg/dL]",
            "Glucosa {1} [mg/L]",
        ),
        (
            "Red cells 4.1 (L) million cells/mcL",
            "Glóbulos rojos {1} (L) million cells/mcL",
            "Glóbulos rojos {1} (L) cells/mcL",
        ),
        (
            "Pressure 88 (L) mm Hg",
            "Presión {1} (L) mm Hg",
            "Presión {1} (L) cm Hg",
        ),
        (
            "Pressure 11.2 H kPa",
            "Presión {1} H kPa",
            "Presión {1} H Pa",
        ),
        (
            "Dose 5 mCi today.",
            "Dosis {1} mCi hoy.",
            "Dosis {1} Ci hoy.",
        ),
    ] {
        assert_eq!(rejection(source, right), None, "{source}");
        assert_eq!(rejection(source, wrong), changed, "{source}");
    }
}

/// "Units" and "hr" are English words, and the glossary does not explain them.
#[test]
fn never_shows_units_per_hour_in_spanish() {
    for rate in [
        "0.8 units/hr",
        "0.8units/hr",
        "1 unit/hour",
        "2 U/hr",
        "2U/h",
        "18 units/kg/hr",
        "18 U/kg/h",
        "18 units / kg / hr",
        "1 unit/min",
        "2 U/kg/min",
        "20 units/24 hr",
    ] {
        let source = format!("Run the drip at {rate}.");
        let reason = Some(LeaveOriginal::UnknownFrequency);
        assert_eq!(left_original(&source), reason, "{source}");
    }
    for rate in [
        "5 mL/hr",
        "25 mcg/hr",
        "10 mg/kg / hr",
        "5 mg/kg/24 hr",
        "100 units/kg",
    ] {
        let source = format!("Run the drip at {rate}.");
        assert_eq!(locked(&source).text_for_model(), "Run the drip at {1}.");
    }
}

#[test]
fn does_not_lock_words_with_a_slash() {
    for (source, masked) in [
        ("Take 2 and/or 3 tablets.", "Take {1} and/or {2} tablets."),
        ("Take 1 tablet/day.", "Take {1} tablet/day."),
        ("Take 2 tabs/hr.", "Take {1} tabs/hr."),
        ("Take 1 tablet w/food.", "Take {1} tablet w/food."),
        ("Pulse 72 beats/min.", "Pulse {1} beats/min."),
        ("Return 03/04/2026.", "Return {1}."),
        ("Take 18 units daily.", "Take {1} units {2}."),
        ("You have stage 2 MS.", "You have stage {1} MS."),
    ] {
        assert_eq!(locked(source).text_for_model(), masked);
    }
    assert_eq!(
        rejection("Pulse 72 beats/min.", "Pulso: {1} latidos por minuto."),
        None
    );
    // "Tablet/day" is not a unit that must be copied.
    let per_day = rejection(
        "Take 1 tablet/day and/or rest.",
        "Tome {1} tableta/día y/o descanse.",
    );
    assert_eq!(per_day, None);
    // Half of a unit, or a frequency with no explanation, must not reach the model.
    for source in [
        "Give 15 mg/kg/day.",
        "Take 2x/hr.",
        "Take 3/hr.",
        "Area 5 cells^2.",
        "Antibody 12E.U./dL",
        "About 3 U.S. patients.",
    ] {
        assert!(left_original(source).is_some(), "{source}");
    }
}

#[test]
fn checks_each_item_of_a_list() {
    let source = "Call 911 if you have: • Chest pain for more than 5 minutes \
        • Black stools • Fever above 101 °F";
    let right = "Llame al {1} si tiene: • Dolor en el pecho por {2} minutos \
        • Heces negras • Fiebre {3}";
    let segment = lock(source, None).unwrap();
    assert_eq!(
        segment.text_for_model(),
        "Call {1} if you have: • Chest pain for {2} minutes • Black stools • Fever {3}"
    );
    assert_eq!(rejection(source, right), None);

    let items = Some(Rejection::Items);
    for (wrong, reason) in [
        // The item without a value is gone.
        (right.replace(" • Heces negras", ""), items),
        // Two items became one.
        (right.replace(" • Heces", " y heces"), items),
        // An item without words.
        (right.replace("Heces negras", ""), Some(Rejection::Length)),
        (right.replace("• Fiebre", "• Mareos • Fiebre"), items),
        // A value moved to the next item.
        (
            right.replace("negras • Fiebre {3}", "negras {3} • Fiebre"),
            Some(Rejection::Placeholders),
        ),
    ] {
        assert_eq!(rejection(source, &wrong), reason, "{wrong}");
    }

    // The model wrote one item twice, and another one is gone.
    let source = "Call 911 if you have: • Chest pain • Black stools";
    for again in ["Dolor en el pecho", "dolor en el pecho."] {
        let twice = format!("Llame al {{1}} si tiene: • Dolor en el pecho • {again}");
        assert_eq!(rejection(source, &twice), items);
    }
}

#[test]
fn a_not_stays_in_its_item() {
    let source = "At home: • Do not bathe • Walk every day • Rest";
    let right = "En casa: • No se bañe • Camine {1} • Descanse";
    assert_eq!(rejection(source, right), None);
    let wrong = "En casa: • Báñese • No camine {1} • Descanse";
    assert!(rejection(source, wrong).is_some());
    // Without values around it, only the check of each item sees this one.
    let source = "At home: • Do not bathe • Walk • Rest";
    let wrong = "En casa: • Báñese • No camine • Descanse";
    assert_eq!(rejection(source, wrong), Some(Rejection::Negation));
}
