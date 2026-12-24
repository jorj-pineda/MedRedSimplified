//! Tests on what the code writes beside each value, before a model translates the rest.

use crate::{LeaveOriginal, lock};

/// Every value with its English and its Spanish explanation, or why the original stays.
fn explained(source: &str) -> Result<Vec<(String, String, String)>, LeaveOriginal> {
    let values = lock(source, None)?.values.into_iter();
    Ok(values
        .map(|value| (value.source, value.english, value.spanish))
        .collect())
}

fn stays_original(sources: &[&str]) {
    let accepted: Vec<_> = sources
        .iter()
        .filter_map(|source| Some((source, explained(source).ok()?)))
        .collect();
    assert!(accepted.is_empty(), "{accepted:#?}");
}

/// Checks the Spanish of each value in order.
fn has_spanish(sources: &[(&str, &[&str])]) {
    let mut wrong = Vec::new();
    for (source, expected) in sources {
        let found = explained(source).map(|values| {
            let spanish = values.into_iter().map(|(_, _, spanish)| spanish);
            spanish.collect::<Vec<_>>()
        });
        if found.as_ref().ok().is_none_or(|found| found != expected) {
            wrong.push((source, found));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn never_joins_a_place_to_a_frequency() {
    has_spanish(&[
        ("Do the stretches below twice a day.", &["dos veces al día"]),
        (
            "Take the medicines listed below twice daily.",
            &["dos veces al día"],
        ),
        ("Do the steps above once a day.", &["una vez al día"]),
    ]);
    stays_original(&["Repeat the above 3 times daily."]);
}

#[test]
fn explains_a_limited_frequency_in_english() {
    for (source, expected) in [
        ("Take up to 3 times a day PRN.", "as needed"),
        ("Take no more than 4 times a day PO.", "by mouth"),
        ("Take up to TID PRN.", "up to three times a day, as needed"),
        (
            "Take no more than BID PO.",
            "no more than twice a day, by mouth",
        ),
        ("Take up to twice a day.", ""),
        ("Take at least once a day SL.", "under the tongue"),
    ] {
        let values = explained(source).unwrap();
        assert_eq!(values[0].1, expected, "{source}");
    }
}

#[test]
fn does_not_read_a_time_as_a_frequency() {
    stays_original(&[
        "Take 1 tablet a day or two before surgery.",
        "Take 1 tablet a day, or two, before surgery.",
        "Take 2 tablets a week in advance.",
        "Take 1 tablet a day after surgery.",
        "Take 1 tablet a day at most.",
    ]);
    // The model translates "a day" as plain text.
    has_spanish(&[
        ("You may have a fever a day or two after surgery.", &["dos"]),
        ("Request a refill a week in advance.", &[]),
        ("It may take a bruise a week to heal.", &[]),
        ("You may get a rash a week.", &[]),
        ("Take 1 tablet per day in the morning.", &["", "al día"]),
        ("Take a tablet a day.", &["al día"]),
        ("Drink 8 glasses of water a day.", &["", "al día"]),
    ]);
}

#[test]
fn does_not_read_a_place_or_a_length_of_time_as_a_limit() {
    stays_original(&[
        "Infuse over 1 1/2 hours.",
        "Infuse over one and a half hours.",
        "Infuse over 2 (two) hours.",
        "Infuse over 2 - 3 hours.",
        "Infuse over 2 and a half hours.",
        "Take the doses over 3 separate days.",
        "Split the pills over 2 doses.",
        "Wear the sling over one shoulder.",
        "Rest your leg over two pillows.",
        "Put the ointment under one eyelid.",
        "Follow the steps below 1. Wash your hands.",
        "Write your blood pressure below 1. Sit down.",
        "Write your blood pressure below 1) Sit down.",
        "Adults and children 12 years and over 2 tablets every 4 hours.",
        "Adults 12 or over 2 tablets every 4 hours.",
        "Children under 12 1 tablet every 4 hours.",
        "Mix the powder in over 2 mL of water.",
        "Swallow it with over 30 mL of water.",
        "Push the medicine over 2 mL.",
        "Check your blood sugar over 2 weeks.",
        "Check your blood sugar over 2 or 3 days.",
        "Blood sugar 70 or below 4 oz juice.",
        "Hold pressure over 2 sites.",
        "Fever over 3 days.",
    ]);
    has_spanish(&[
        ("Call if your blood sugar is over 300.", &["más de 300"]),
        (
            "Call if your blood pressure goes above 180/110.",
            &["más de 180/110"],
        ),
        (
            "Call for a temperature over 100.4°F for more than 2 days.",
            &["más de 100.4°F", "más de 2"],
        ),
        ("Fever of 100.4°F or above.", &["100.4°F o más"]),
        (
            "Do not give aspirin to children under 12 years.",
            &["", "menos de 12"],
        ),
    ]);
}

#[test]
fn does_not_turn_a_rule_into_a_choice() {
    stays_original(&[
        "Wear a mask when required.",
        "Wear a mask as required daily.",
        "Take 1 tablet as required per your doctor.",
        "Take 1 tablet as required by your doctor.",
        "Take 1 tablet before the test if required.",
        "Take 1 tablet every day as required for work.",
        "Have blood tests as required.",
        "Attend therapy twice a week as required.",
        "Have surgery if necessary.",
    ]);
    has_spanish(&[
        (
            "Take 1 tablet every 4 hours as required.",
            &["", "cada 4 horas, solo si lo necesita"],
        ),
        (
            "Take 2 puffs if necessary for wheezing.",
            &["", "solo si lo necesita"],
        ),
    ]);
}

#[test]
fn leaves_no_english_word_in_a_spanish_amount() {
    has_spanish(&[
        (
            "Keep your blood pressure between 110/70 and 130/80.",
            &["entre 110/70 y 130/80"],
        ),
        ("Take more than 1 and 1/2 tablets.", &["más de 1 y 1/2"]),
        ("Take 1 and 1/2 tablets.", &["1 y 1/2"]),
    ]);
}

#[test]
fn keeps_two_instructions_apart() {
    has_spanish(&[
        (
            "Take 10 units if more than 150 or 12 units if more than 200.",
            &["", "más de 150", "", "más de 200"],
        ),
        (
            "Drink at least 6 to 8 glasses of water.",
            &["al menos 6", ""],
        ),
        (
            "Call if your blood sugar is below 70 or above 250.",
            &["menos de 70 o más de 250"],
        ),
        ("Blood sugar 151 to 200: 2 units.", &["151 a 200", ""]),
        (
            "If blood sugar is 151 to 200, take 2 units. If it is 201 to 250, take 4 units.",
            &["151 a 200", "", "201 a 250", ""],
        ),
    ]);
    stays_original(&[
        "Take 10 units if above 150 or 12 units if above 200.",
        "Blood sugar 151-200: 2 units, 201-250: 4 units, over 250: 6 units.",
        "Blood sugar 151 to 200 - 2 units.",
        "Blood sugar over 250 6 units, over 300 8 units.",
        "Blood sugar 150 or above 2 units, 200 or above 4 units.",
    ]);
}

#[test]
fn never_loses_the_warning_of_an_unclear_date() {
    stays_original(&[
        "Appointment 3/4 to 3/5 a nurse will call.",
        "Appointment 3/4 a nurse will call.",
        "Appointment 3/4 of this year.",
        "Come 1 to 3/5/2026 tablets will be ready.",
    ]);
    has_spanish(&[
        ("Take 1/2 a tablet.", &[""]),
        ("Take 1/2 of a tablet.", &[""]),
        ("Take 1/2 to 1 tablet.", &["1/2 a 1"]),
    ]);
}

#[test]
fn never_writes_a_limit_that_the_words_before_it_change() {
    stays_original(&[
        "Do not limit to 2 glasses of water.",
        "Never limit to 2 glasses of water.",
        "Do not take no more than 2 tablets.",
        "You may wake up to 3 times a day.",
        "Get up to 2 people to help you.",
        "You weigh more than 2 weeks ago.",
        "Take 5 or more than 10 tablets.",
    ]);
    has_spanish(&[
        ("Limit to 2 glasses of water.", &["no más de 2"]),
        ("Take up to 2 tablets.", &["hasta 2"]),
    ]);
}
