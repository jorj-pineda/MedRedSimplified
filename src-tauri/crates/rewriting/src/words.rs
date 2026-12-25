//! Adds the Spanish for difficult words to the text for the model. The list is in words.tsv.

/// The text for the model, with the words from the list that are in it. Without any, this is only
/// the text.
pub fn with_words(text: &str) -> String {
    let found: Vec<String> = entries()
        .filter(|entry| entry.phrases.split('|').any(|phrase| has(text, phrase)))
        .map(|entry| format!("- {} = {}\n", entry.english, entry.spanish))
        .collect();
    if found.is_empty() {
        return text.to_string();
    }
    format!(
        "Glossary for this text:\n{}\nText to translate:\n{text}",
        found.concat()
    )
}

struct Entry {
    english: &'static str,
    spanish: &'static str,
    /// One of these must be in the text.
    phrases: &'static str,
}

fn entries() -> impl Iterator<Item = Entry> {
    let lines = include_str!("words.tsv").lines();
    lines.filter(|line| !line.starts_with('#')).map(|line| {
        let mut columns = line.split('\t');
        let choices = columns.next().unwrap_or_default();
        Entry {
            english: choices.split('|').next().unwrap_or_default(),
            spanish: columns.next().unwrap_or_default(),
            phrases: columns.next().unwrap_or(choices),
        }
    })
}

/// Whether the text has the phrase as whole words, and not as a name such as "Walker".
fn has(text: &str, phrase: &str) -> bool {
    // A list has one line for each item, and the end of the text counts as the end of a sentence.
    let text = format!("\n{text}.").replace("\n- ", " • ");
    let (lower, lower_phrase) = (text.to_ascii_lowercase(), phrase.to_ascii_lowercase());
    let places = lower.match_indices(&lower_phrase);
    places.map(|(start, _)| start).any(|start| {
        let (before, rest) = text.split_at(start);
        let (found, after) = rest.split_at(phrase.len());
        let is_whole = !before.ends_with(char::is_alphanumeric)
            && !(phrase.ends_with(char::is_alphanumeric)
                && after.starts_with(char::is_alphanumeric));
        is_whole && !is_name(before, found, after, phrase)
    })
}

/// Whether a capital letter shows a name. A capital at the start of a sentence does not, unless the
/// next word has one too, as in "Walker Clinic".
fn is_name(before: &str, found: &str, after: &str, phrase: &str) -> bool {
    let is_capital = |word: &str| word.starts_with(char::is_uppercase);
    if !before.contains(char::is_lowercase)
        && !found.contains(char::is_lowercase)
        && !after.contains(char::is_lowercase)
    {
        return false;
    }
    let mut words = found.split(' ').zip(phrase.split(' '));
    let is_added = |(word, listed): (&str, &str)| is_capital(word) && !is_capital(listed);
    let first = words.next().is_some_and(is_added);
    if words.any(is_added) {
        return true;
    }
    let before = before.trim_end();
    let has_title = ["Dr.", "Mr.", "Mrs.", "Ms.", "St."]
        .iter()
        .any(|title| before.ends_with(title));
    let is_start = before.is_empty() || (before.ends_with(['.', '!', '?', ':', '•']) && !has_title);
    first && (!is_start || is_capital(after.trim_start()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use locking::lock;

    /// The English words that the list adds to a text.
    fn found(text: &str) -> Vec<String> {
        let all = with_words(text);
        let lines = all.lines().take_while(|line| !line.is_empty());
        lines
            .filter_map(|line| line.strip_prefix("- ")?.split_once(" = "))
            .map(|(english, _)| english.to_string())
            .collect()
    }

    #[test]
    fn every_word_in_the_list_can_be_found() {
        assert_eq!(entries().count(), 28);
        for entry in entries() {
            assert!(!entry.english.is_empty() && !entry.spanish.is_empty());
            for phrase in entry.phrases.split('|') {
                let text = format!("Before {phrase} after");
                assert!(
                    found(&text).contains(&entry.english.to_string()),
                    "{phrase}"
                );
            }
        }
    }

    #[test]
    fn adds_only_the_words_in_the_text() {
        assert_eq!(with_words("Rest at home."), "Rest at home.");
        assert_eq!(
            with_words("Do not swim or use a hot tub."),
            "Glossary for this text:\n- swim = nadar\n- hot tub = jacuzzi\n\n\
             Text to translate:\nDo not swim or use a hot tub."
        );
    }

    #[test]
    fn finds_ordinary_words_that_have_another_meaning() {
        for (text, word) in [
            ("Hug a pillow when you cough.", "hug"),
            ("Swim only with another person.", "swim"),
            ("Do not:\n- Swim alone\n- Drive", "swim"),
            ("Your cast feels too tight.", "cast"),
            ("KEEP YOUR CAST DRY.", "cast"),
            ("Sodium {1}, range {2}, flag L.", "flag"),
            ("Call if:\n- You pass out\n- You have a fever", "pass out"),
            ("Call if you pass out", "pass out"),
            ("Place the walker in front of you.", "walker"),
        ] {
            assert_eq!(found(text), [word], "{text}");
        }
    }

    #[test]
    fn leaves_names_and_other_meanings_alone() {
        for text in [
            "See Dr. Walker on Monday.",
            "Walker Clinic called.",
            "Call the Walker family.",
            "Ask Dr. Swim about the pool.",
            "Swim Valley Hospital",
            "Call the Valley Swim Club.",
            "Ask Dr. Hug about your knee.",
            "Croup Smith, primary care",
            "You may cast your vote.",
            "Cast iron pans are heavy.",
            "Please pass out these forms.",
            "Flag this page for your doctor.",
            "Give your child a hug.",
            "Swimming is fine.",
        ] {
            assert_eq!(found(text), [""; 0], "{text}");
        }
    }

    #[test]
    fn works_with_the_phrases_that_locking_rewords() {
        for (source, masked, words) in [
            (
                "Some bleeding is common. Call if you soak through a pad in an hour.",
                "Some bleeding is common. Call if you fill a sanitary pad with blood in an hour.",
                vec!["sanitary pad"],
            ),
            (
                "Pack the wound with moist gauze.",
                "Fill the wound with moist gauze cloth.",
                vec!["gauze"],
            ),
            (
                "Lock up all guns and medicines.",
                "Keep all guns and medicines locked up.",
                vec![],
            ),
        ] {
            let Ok(segment) = lock(source, None) else {
                panic!("{source}");
            };
            assert_eq!(segment.text_for_model(), masked);
            assert_eq!(found(masked), words);
            assert!(with_words(masked).ends_with(masked));
        }
    }
}
