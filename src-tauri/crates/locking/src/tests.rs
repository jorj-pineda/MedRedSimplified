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
        "Check your blood pressure over 2 that day.",
        "Keep the label below 54 mg/dL that you wrote.",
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
            "Blood sugar below 54 mg/dL that does not rise after 15 minutes.",
            &["menos de 54 mg/dL", ""],
        ),
        (
            "Do not give aspirin to children under 12 years old.",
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

#[test]
fn reads_an_age_only_from_clear_words() {
    stays_original(&[
        "Symptoms improve in most people over 6 months.",
        "Hearing returns in many children over 3 months.",
        "Bone density improved in adults over 2 years.",
        "The rash fades in patients under 2 months.",
        "Keep this away from children under 12 years.",
        "People over 65 should ask first.",
    ]);
    has_spanish(&[
        (
            "Do not give this to children under 12 years old.",
            &["menos de 12"],
        ),
        (
            "Babies under 6 months of age need a doctor.",
            &["menos de 6"],
        ),
        ("Ask first if you are aged over 65.", &["más de 65"]),
    ]);
}

#[test]
fn does_not_read_a_comparison_with_the_past_as_a_limit() {
    stays_original(&[
        "Your hemoglobin is lower than 3 months before.",
        "Your weight is higher than 6 months earlier.",
        "Your sodium is lower than 2 weeks prior.",
        "Your sodium is lower than 2 or 3 days ago.",
        "Your sodium is lower than two full weeks ago.",
        "Your A1C is lower than 2024 levels.",
        "Your A1C is lower than 2024.",
        "Your blood sugar is above 2024.",
        "You weigh more than 2 weeks before.",
        "The scar is longer than 2 months earlier.",
        "Your blood pressure is lower than 130 last year.",
        "Your blood pressure is lower than 130 at your last visit.",
        "You have coughed more than 5 times since Monday.",
        "Your weight has been lower than 3 months before.",
        "Your score is lower than 3 vs. before.",
        "Your blood pressure is lower than 2 visits before.",
        "Your blood pressure is lower than 3 readings earlier.",
        "Your pain is lower than 2 sessions before.",
        "Your pain is less than 4 on the previous scale.",
        "Your weight for more than 2.5 weeks, as measured prior.",
    ]);
    has_spanish(&[
        (
            "Limit salt to less than 2,000 mg a day.",
            &["menos de 2,000 mg", "al día"],
        ),
        ("Take no more than 4 per day.", &["no más de 4", "al día"]),
        (
            "Call if you have a fever for more than 2 days.",
            &["más de 2"],
        ),
        ("Call if the pain lasts longer than 3 days.", &["más de 3"]),
        ("Do not take more than 2 tablets.", &["más de 2"]),
        ("Eat less than 2,000 calories.", &["menos de 2,000"]),
        ("Children older than 2 years can take it.", &["más de 2"]),
    ]);
}

#[test]
fn reads_may_and_march_as_a_month_only_with_proof() {
    stays_original(&[
        "May 5 mg be taken with food?",
        "May 5mg be taken with food?",
        "May 5.5 mg be taken with food?",
        "DAY 3 MAY SHOWER.",
        "WEEK 3 MAY RETURN TO WORK.",
        "Take 1 May crush or chew.",
        "Refills: 3 May substitute generic.",
        "Take 1 May repeat in 5 minutes.",
        "Take 1 may repeat in 5 minutes.",
        "If it hurts after 2 May repeat.",
        "On May 5 mg is too much.",
        "On May 5-10 mg is too much.",
        "March 10 minutes in place.",
        "Lift 1 march in place.",
        "Walk and march 10 steps.",
        "You may 1 day feel dizzy.",
        "Your visit is march 12.",
        "Your visit is the 12th of march.",
        "Your visit is 4 to 12 May.",
        "Your visit is 12-May-2026.",
    ]);
    has_spanish(&[
        ("Your visit is on 12 may.", &["12 de mayo"]),
        ("Come back by March 3.", &["3 de marzo"]),
        ("Come on March 10 for a blood test.", &["10 de marzo"]),
        ("Come on Monday, May 4 at noon.", &["4 de mayo"]),
        ("Visit date: Mar 10", &["10 de marzo"]),
        ("Seen 4 May 2026.", &["4 de mayo de 2026"]),
        ("MARCH 4, 2026 visit.", &["4 de marzo de 2026"]),
        ("Come April 10.", &["10 de abril"]),
        ("Take 1 tablet. May cause drowsiness.", &[""]),
        ("Take 5 mg. You may take 10 mg.", &["", ""]),
    ]);
}

#[test]
fn nitro_bid_is_a_name_and_nitro_twice_a_day_is_not() {
    has_spanish(&[
        ("Apply topical nitro BID", &["dos veces al día"]),
        ("Apply Nitro-Bid once daily", &["", "una vez al día"]),
        ("Apply Nitro Bid once daily", &["", "una vez al día"]),
    ]);
}
