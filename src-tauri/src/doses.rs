//! Finds the lines about a medicine that do not say what happens to it.
//!
//! "Take 1 tablet every 6 hours" can be below "STOP taking", or above "Status: Discontinued", and
//! the layout does not always show that. So such a line can be in Spanish only if it starts with
//! its own status, as in "NEW: amoxicillin 500 mg". The reader loses little, because the English
//! line shows the dose and explains in Spanish how often to take it.

use locking::{TextLine, ValueKind, find_values};

use crate::segments::{has_word, is_in, words};

/// These show that a line is about a medicine, also when the app does not know its name. An "s" at
/// the end does not matter.
const FORMS_AND_UNITS: &str = "
    cap caplet capsule cc cream dose drop g gm gram gtt inhaler iu lozenge mcg meq mg ml ointment
    packet patch patches pill puff scoop spray suppositories suppository syrup tab tablespoon tablet
    tbsp teaspoon tsp u ug units vial µg μg
";

/// With one of these, "104 mg/dL" is a lab result.
const LAB_UNITS: &[&str] = &["/dl", "/l", "/mcl", "/ul", "/µl", "/μl"];

/// A sentence that starts with one of these can be about a medicine on another line, as in "Take it
/// with food."
const DIRECTIONS: &str = "apply inhale inject swallow take";

/// In a line that starts with one of these, "every day" says nothing about a medicine.
const ACTIVITIES: &str = "check exercise measure rest sleep walk weigh";

/// The status of a medicine that the reader must not take.
const STOPS: &str = "
    canceled cancelled completed discontinue discontinued held pause paused stop stopped
";

/// Any other status. "Started" and "continued" are not here, because "Started in the hospital" and
/// "Continued from page 1" do not say what happens now.
const CHANGES: &str = "
    change changed continue decrease decreased hold increase increased new reduce reduced restart
    resume start
";

/// Before one of these, a word from `CHANGES` is not a status, as in "Start with 1 tablet", "Change
/// the patch every 3 days", and "Hold the inhaler and take 2 puffs".
const NOT_A_STATUS_BEFORE: &str = "
    a after an and at before by date dose each every for from gradually if in inhaler it on patch
    slowly the this time to until when with your
";

/// Whether a line is about a medicine and does not say what happens to it.
pub fn lacks_status(text: &str) -> bool {
    if !is_about_medicine(text) {
        return false;
    }
    let mut words = first_words(text);
    let first = words.next().unwrap_or_default();
    let second = words.next().unwrap_or_default();
    if is_in("never dont don't don’t", &first) || first == "do" && second == "not" {
        // "Do not chew it. Take 1 tablet every day." forbids only the first part.
        let ends = [". ", "; ", "! "]
            .into_iter()
            .filter_map(|end| text.find(end));
        return ends
            .min()
            .is_some_and(|end| is_about_medicine(&text[end + 1..]));
    }
    if is_in(STOPS, &first) {
        return false;
    }
    let is_change = is_in(CHANGES, &first) && !is_in(NOT_A_STATUS_BEFORE, &second)
        || first == "keep" && second == "taking";
    // "CONTINUE: Glipizide 5 mg (stopped 03/04)" says two things.
    let mut others = std::iter::once(second).chain(words);
    !is_change || others.any(|word| word == "hold" || is_in(STOPS, &word))
}

/// The words after the bullet or the number of an item.
fn first_words(text: &str) -> impl Iterator<Item = String> {
    let is_label = |token: &&str| {
        let label = token.trim_matches(['(', ')', '.']);
        !token.contains(char::is_alphabetic) || label.len() < token.len() && label.len() == 1
    };
    let start = text
        .split(' ')
        .take_while(is_label)
        .map(|label| label.len() + 1);
    let text = text.get(start.sum()..).unwrap_or_default();
    words(text).filter(|word| !word.is_empty())
}

/// If this is not clear, the answer is yes. A name alone is enough.
fn is_about_medicine(text: &str) -> bool {
    let line = TextLine {
        text: text.to_string(),
        columns: Vec::new(),
    };
    let values = find_values(&[line]).remove(0);
    let has = |kind: ValueKind| values.iter().any(|value| value.kind == kind);
    let is_activity = first_words(text)
        .next()
        .is_some_and(|word| is_in(ACTIVITIES, &word));
    has(ValueKind::Medicine)
        || has(ValueKind::Term) && !is_activity
        || text.split(' ').any(is_dose_word)
        || gives_directions(text)
}

/// Finds "tablets", "mg", "500mg", and the "mg/5" of "250 mg/5 mL".
fn is_dose_word(token: &str) -> bool {
    let token = token.to_lowercase();
    let token = token.trim_end_matches(|c: char| !c.is_alphanumeric());
    if LAB_UNITS.iter().any(|unit| token.ends_with(unit)) {
        return false;
    }
    let is_form = |word: &str| is_in(FORMS_AND_UNITS, word);
    words(token.split('/').next().unwrap_or_default()).any(|word| {
        let word = word.trim_start_matches(|c: char| !c.is_alphabetic());
        // "Us" is not the plural of "U".
        is_form(word) || word.len() > 2 && word.strip_suffix('s').is_some_and(is_form)
    })
}

/// "Take your medicines with food" is about all of them, so it does not count.
fn gives_directions(text: &str) -> bool {
    let mut sentences = text.split(". ").filter_map(|text| first_words(text).next());
    !has_word(text, "medicines medications") && sentences.any(|word| is_in(DIRECTIONS, &word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_medicine_without_a_status() {
        for text in [
            "Ibuprofen",
            "• Naproxen",
            "Eliquis 5 mg",
            "Zorvexa 1 tablet",
            "Zorvexa 500mg",
            "Zorvexa 250 mg/5 mL",
            "Insulin glargine 100 units/mL",
            "Take 1 tablet daily. Do not crush it.",
            "Do not crush it. Take 1 tablet daily.",
            "Take it with food.",
            "It is for pain. Take with food.",
            "One in the morning PO",
            "Every 6 hours for pain",
            "Walk after you take 1 tablet of Zorvexa.",
            "AS NEEDED: Zorvexa 500 mg.",
            "This medicine can cause bleeding when taken with apixaban.",
            // The status is not at the start, or the line has two.
            "Glipizide 5 mg tablet, 1 tablet twice daily (Stopped)",
            "CONTINUE: Glipizide 5 mg (stopped 03/04)",
            "CONTINUE (stopped 03/04): Glipizide 5 mg",
            "Do not chew; take 1 tablet daily. Do not drive.",
            "NEW: Glipizide 5 mg. On hold until your next visit.",
            // These words do not say what happens now.
            "Started in the hospital: ketorolac 30 mg",
            "Continued from page 1: ibuprofen 200 mg",
            "Start with 1 tablet daily.",
            "Increase to 2 tablets after 1 week.",
            "Change the patch every 3 days.",
            "Hold the inhaler and take 2 puffs.",
            "New dose: 1 tablet twice a day",
            "Start date: 03/04/2026. Zorvexa 5 mg.",
        ] {
            assert!(lacks_status(text), "{text}");
        }
    }

    #[test]
    fn finds_the_status_at_the_start() {
        for text in [
            "NEW: Amoxicillin 500 mg capsule. Take 1 capsule PO TID for 7 days.",
            "• START spironolactone 25 mg tablet.",
            "2. Continue Zorvexa 5 mg once daily.",
            "(b) CHANGED: Zorvexa 25 mg. Take 1/2 tablet.",
            "- INCREASE furosemide from 20 mg to 40 mg.",
            "Keep taking metformin 1,000 mg twice daily.",
            "STOP: Ibuprofen 200 mg.",
            "Stop your ibuprofen 200 mg.",
            "Hold warfarin 5 mg tonight.",
            "Do not take more than 3,000 mg of acetaminophen in 24 hours.",
            "Don’t take ibuprofen.",
            "Never take two doses of insulin at the same time.",
        ] {
            assert!(!lacks_status(text), "{text}");
        }
    }

    #[test]
    fn ignores_what_is_not_a_medicine() {
        for text in [
            "Your blood sugar was 104 mg/dL.",
            "Your potassium was 5.6 mmol/L. Your ferritin was 9 ng/mL.",
            "BP 128/76 mmHg, HR 72 bpm, SpO2 96% on room air.",
            "Blood test for potassium in 2 weeks. No fasting is needed.",
            "Walk for 10 to 15 minutes, twice a day.",
            "Weigh yourself every morning.",
            "Do not lift more than 10 lb.",
            "Take your medicines with food.",
            "Your medicines",
            "Call us with questions.",
            "Rest.",
        ] {
            assert!(!lacks_status(text), "{text}");
        }
    }
}
