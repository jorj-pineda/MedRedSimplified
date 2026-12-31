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
    cap caplet capsule cc cream dose drop g gel gm gram gtt gum inhaler injection iu lotion lozenge
    mcg meq mg ml ointment oxygen packet patch patches pen pill powder puff scoop shampoo solution
    spray suppositories suppository syrup tab tablespoon tablet tbsp teaspoon tsp u ug units vial µg
    μg
";

/// With one of these, "104 mg/dL" is a lab result.
const LAB_UNITS: &[&str] = &["/dl", "/l", "/mcl", "/ul", "/µl", "/μl"];

/// A sentence that starts with one of these can be about a medicine on another line, as in "Take it
/// with food."
const DIRECTIONS: &str = "
    apply chew dissolve inhale inject mix place put rub swallow take use
";

/// In a line that starts with one of these, "every day" says nothing about a medicine.
const ACTIVITIES: &str = "check exercise measure rest sleep walk weigh";

/// The status of a medicine that the reader must not take.
const STOPS: &str = "
    canceled cancelled completed discontinue discontinued held pause paused stop stopped
";

/// "Started" and "continued" are not here, because "Started in the hospital" and "Continued from
/// page 1" do not say what happens now.
const OTHER_STATUSES: &str = "continue hold new restart start";

/// After one of these, a dose can be the old one, and the new one can be on the next line. So the
/// line must also give the new dose.
const CHANGES: &str = "
    change changed decrease decreased increase increased reduce reduced
";

/// The model translates these as "summary" or "summarize".
const MISTRANSLATED: &str = "resume resumed";

/// Before one of these, a word from `OTHER_STATUSES` or `CHANGES` is not a status, as in "Start with
/// 1 tablet", "Change the patch every 3 days", and "Hold the inhaler and take 2 puffs".
const NOT_A_STATUS_BEFORE: &str = "
    a after an and at before by date dose each every for from gradually if in inhaler it on patch
    slowly the this time to until when with your
";

/// Whether a line is about a medicine and does not say clearly what happens to it.
pub fn lacks_status(text: &str) -> bool {
    if first_words(text)
        .next()
        .is_some_and(|word| is_in(MISTRANSLATED, &word))
    {
        return true;
    }
    if !is_about_medicine(text) {
        return false;
    }
    let mut words = first_words(text);
    let first = words.next().unwrap_or_default();
    let second = words.next().unwrap_or_default();
    if is_in("never dont don't don’t", &first) || (first == "do" && second == "not") {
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
    let is_status =
        is_in(OTHER_STATUSES, &first) || (is_in(CHANGES, &first) && gives_new_dose(text));
    let says_what_happens = (is_status && !is_in(NOT_A_STATUS_BEFORE, &second))
        || (first == "keep" && second == "taking");
    // "CONTINUE: Glipizide 5 mg (stopped 03/04)" says two things.
    let mut others = std::iter::once(second).chain(words);
    !says_what_happens || others.any(|word| word == "hold" || is_in(STOPS, &word))
}

/// Finds "to 20 mg", "take 1/2 tablet" and "now 25 mg", but not "every 4 to 6 hours".
fn gives_new_dose(text: &str) -> bool {
    let words: Vec<String> = first_words(text).collect();
    let is_number = |word: &str| word.starts_with(|c: char| c.is_numeric());
    words.windows(3).any(|three| {
        let is_range = three[1] == "to" && is_number(&three[0]);
        is_in("to take now", &three[1]) && is_number(&three[2]) && !is_range
    })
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

/// A name that the app knows is enough. With another name, the line needs a form, a unit, how often
/// to take it, or a word such as "take".
fn is_about_medicine(text: &str) -> bool {
    let line = TextLine {
        text: text.to_string(),
        columns: Vec::new(),
        goes_on: false,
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
            "Zorvexa 1% gel. Use as directed.",
            "Oxygen by nasal cannula.",
            "Rub on the skin at night.",
        ] {
            assert!(lacks_status(text), "{text}");
        }
    }

    #[test]
    fn keeps_a_change_that_can_show_the_old_dose() {
        for text in [
            "CHANGED: Metoprolol tartrate 50 mg tablet twice a day.",
            "INCREASE: Lisinopril 10 mg once daily.",
            "CHANGED: Warfarin 5 mg every evening.",
            "CHANGED: Zorvexa 5 mg every 4 to 6 hours.",
            "CHANGED: Zorvexa 5 mg tablet to help your heart.",
            "Reduced: Zorvexa 5 mg.",
        ] {
            assert!(lacks_status(text), "{text}");
        }
        for text in [
            "CHANGED: Zorvexa 25 mg tablet. Take 1/2 tablet (12.5 mg) PO BID.",
            "INCREASE Zorvexa to 20 mg once daily.",
            "• DECREASE: Zorvexa from 40 mg to 20 mg every morning.",
            "CHANGED: Zorvexa, now 25 mg twice a day.",
        ] {
            assert!(!lacks_status(text), "{text}");
        }
    }

    #[test]
    fn keeps_resume_in_english() {
        for text in [
            "RESUME: Metformin 500 mg twice daily.",
            "Resume your normal diet.",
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
