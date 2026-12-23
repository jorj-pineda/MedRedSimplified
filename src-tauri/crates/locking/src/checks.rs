//! Checks on what the model wrote. A check that is too strict only shows the original more often.
//!
//! These checks catch changes that code can recognize. They cannot prove that the meaning is right.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::patterns::{PLACEHOLDER, TERM_IN_RUN};
use crate::{Language, LockedSegment, is_unsafe_character};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rejection {
    /// A placeholder is missing, repeated, new, out of order, or joined to something else.
    Placeholders,
    /// The model wrote a number.
    NewNumber,
    /// The model wrote a frequency.
    NewFrequency,
    /// The model wrote the name of a medicine.
    NewMedicine,
    /// A unit, a time of day, a side, or "before" or "after" changed.
    ChangedDetail,
    /// A "not" or a "stop" appeared, disappeared, or changed.
    Negation,
    /// The rewrite is empty, much longer than the source, or has extra sentences or lines.
    Length,
}

/// The same idea in both languages. Each pattern matches whole words.
struct Idea {
    english: Regex,
    spanish: Regex,
}

impl Idea {
    fn new(english: &str, spanish: &str) -> Self {
        let words = |pattern: &str| Regex::new(&format!(r"(?i)\b(?:{pattern})\b")).unwrap();
        Idea {
            english: words(english),
            spanish: words(spanish),
        }
    }

    fn pattern(&self, language: Language) -> &Regex {
        match language {
            Language::English => &self.english,
            Language::Spanish => &self.spanish,
        }
    }

    fn count(&self, text: &str, language: Language) -> usize {
        self.pattern(language).find_iter(text).count()
    }

    fn is_in(&self, text: &str, language: Language) -> bool {
        self.pattern(language).is_match(text)
    }
}

/// These must appear in the rewrite as often as in the source, and in the same order.
static DETAILS: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        (
            "tabs?|tablets?|pills?",
            "pastillas?|tabletas?|comprimidos?|píldoras?",
        ),
        ("caps?|capsules?", "cápsulas?"),
        ("puffs?", "inhalación|inhalaciones|soplos?|disparos?"),
        ("drops?", "gotas?"),
        ("teaspoons?|tsp", "cucharaditas?"),
        ("tablespoons?|tbsp", "cucharadas?"),
        ("units?", "unidad|unidades"),
        ("milligrams?|mg", "miligramos?|mg"),
        ("micrograms?|mcg", "microgramos?|mcg"),
        ("grams?|g", "gramos?|g"),
        ("kilograms?|kg", "kilogramos?|kilos?|kg"),
        ("milliliters?|ml|cc", "mililitros?|ml|cc"),
        ("pounds?|lbs?", "libras?|lbs?"),
        ("minutes?|mins?", "minutos?"),
        // "HR" is heart rate.
        ("hours?|hrs|(?-i:hr)", "horas?"),
        ("days?", "días?"),
        ("weeks?|wks?", "semanas?"),
        ("months?", "mes|meses"),
        ("years?", "años?"),
        ("before|prior to", "antes"),
        ("after", "después|luego de|tras"),
        ("mornings?", "mañanas?"),
        ("nights?|evenings?|tonight", "noches?|tardes?"),
        ("left", "izquierd[oa]s?"),
        ("right", "derech[oa]s?"),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// The source and the rewrite must not say opposite things.
static OPPOSITES: LazyLock<[(Idea, Idea); 2]> = LazyLock::new(|| {
    [
        (
            Idea::new(
                "more|over|above|higher|greater",
                "más|mayor|mayores|superior|encima|arriba",
            ),
            Idea::new(
                "less|below|under|lower|fewer",
                "menos|menor|menores|inferior|debajo|bajo",
            ),
        ),
        (
            Idea::new(
                "increas\\w*|rais\\w*|gain\\w*",
                "aument\\w*|sub[aei]\\w*|increment\\w*",
            ),
            Idea::new(
                "decreas\\w*|reduc\\w*|lose|losing",
                "reduc\\w*|reduzc\\w*|dismin\\w*|baj[ae]\\w*",
            ),
        ),
    ]
});

/// Phrases with "less" or "least" that do not compare amounts.
static NOT_A_COMPARISON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:a menos que|al menos|por lo menos)\b").unwrap());

static NOT: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"not|no|never|avoid|cannot|nor|\w+n['’]t",
        r"no|nunca|jamás|ni|tampoco|evit[ae]n?|evitar|absténgase|prohibido|ningun[oa]?|ningún",
    )
});
static WITHOUT: LazyLock<Idea> = LazyLock::new(|| Idea::new("without", "sin"));

const STOP_ENGLISH: &str = r"stop\w*|discontinu\w*|skip\w*|miss(?:es|ed)?";
const STOP_SPANISH: &str = r"dej[ae]\w*|suspend\w*|par(?:e|en|ar)|deti[ae]\w*|deten\w*|interrump\w*|ces[ae]\w*|salt[ae]\w*|omit\w*";
static STOP: LazyLock<Idea> = LazyLock::new(|| Idea::new(STOP_ENGLISH, STOP_SPANISH));
static NOT_STOP: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        &format!(r"(?:not|never|no|cannot|\w+n['’]t) (?:\w+ )?(?:{STOP_ENGLISH})"),
        &format!(r"(?:no|nunca|ni) (?:(?:se|lo|la|los|las|debe|puede) )*(?:{STOP_SPANISH})"),
    )
});

static NUMBER_WORD: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|\w+teen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|dozen|half|double|triple|twice",
        r"dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez|once|doce|trece|catorce|quince|dieci\w+|veint\w+|treinta|cuarenta|cincuenta|sesenta|setenta|ochenta|noventa|cien|ciento|mil|docena|medi[oa]s?|mitad|doble|triple",
    )
});

/// The first pattern must be in the source to allow the second one in the rewrite.
static FREQUENCY: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"every|each|per|an? (?:hour|day|week|month)|times?|again|instead",
        r"cada|vez|veces|diari\w*|semanal\w*|mensual\w*|(?:al|por|a la) (?:día|semana|mes|hora)|todos los días|todas las (?:noches|mañanas)",
    )
});
static ENGLISH_FREQUENCY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:every|each|per|an? (?:hour|day|week|month)|times|once|daily|hourly|weekly|monthly)\b").unwrap()
});

/// Medicine names in a form that is the same in English and Spanish, such as "amoxicilin".
static MEDICINES: LazyLock<HashSet<String>> = LazyLock::new(|| {
    include_str!("drugs.txt")
        .split_whitespace()
        .chain(["paracetamol"])
        .map(shared_spelling)
        .collect()
});

fn shared_spelling(name: &str) -> String {
    let plain: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' | 'y' => 'i',
            'ó' => 'o',
            'ú' => 'u',
            other => other,
        })
        .collect();
    let mut letters: Vec<char> = plain
        .replace("ph", "f")
        .replace("th", "t")
        .chars()
        .collect();
    letters.dedup();
    let shared: String = letters.into_iter().collect();
    shared.trim_end_matches(['a', 'e', 'o']).to_string()
}

pub(crate) fn check(
    segment: &LockedSegment,
    rewrite: &str,
    language: Language,
) -> Result<(), Rejection> {
    let source = segment.text_for_model();
    let length = rewrite.chars().count();
    if length == 0
        || length > segment.source_length * 2 + 40
        || rewrite.contains(is_unsafe_character)
        || sentences(rewrite) > sentences(source)
    {
        return Err(Rejection::Length);
    }
    check_placeholders(segment, rewrite)?;

    // Keep a mark where each value was, so that the words around it do not join.
    let written = PLACEHOLDER.replace_all(rewrite, "#");
    if written.contains(char::is_numeric) || NUMBER_WORD.is_in(&written, language) {
        return Err(Rejection::NewNumber);
    }
    let has_frequency = match language {
        Language::English => ENGLISH_FREQUENCY.is_match(&written),
        Language::Spanish => FREQUENCY.is_in(&written, language),
    };
    if TERM_IN_RUN.is_match(&written)
        || (has_frequency && !FREQUENCY.is_in(source, Language::English))
    {
        return Err(Rejection::NewFrequency);
    }
    let mut words = written.split(|c: char| !c.is_alphabetic());
    if words.any(|word| word.len() > 3 && MEDICINES.contains(&shared_spelling(word))) {
        return Err(Rejection::NewMedicine);
    }
    if details(segment, source, Language::English) != details(segment, rewrite, language)
        || says_the_opposite(source, &written, language)
    {
        return Err(Rejection::ChangedDetail);
    }
    if changes_a_negation(source, &written, language) {
        return Err(Rejection::Negation);
    }
    Ok(())
}

fn sentences(text: &str) -> usize {
    let ends = text
        .split_whitespace()
        .filter(|word| word.ends_with(['.', '!', '?', ';']))
        .count();
    ends + usize::from(!text.trim_end().ends_with(['.', '!', '?', ';']))
}

/// The values must be there, in order, with nothing attached that could change how they read.
fn check_placeholders(segment: &LockedSegment, rewrite: &str) -> Result<(), Rejection> {
    let source = segment.text_for_model();
    let found: Vec<_> = PLACEHOLDER.find_iter(rewrite).collect();
    let expected: Vec<_> = PLACEHOLDER.find_iter(source).collect();
    let same = found
        .iter()
        .map(|p| p.as_str())
        .eq(expected.iter().map(|p| p.as_str()));
    let braces = rewrite.matches(['{', '}']).count();
    if !same || braces != found.len() * 2 {
        return Err(Rejection::Placeholders);
    }

    for (index, (here, there)) in found.iter().zip(&expected).enumerate() {
        let before = rewrite[..here.start()].chars().next_back();
        let after = rewrite[here.end()..].chars().next();
        let safe_before = before.is_none_or(|c| " (¿¡«\"".contains(c));
        let safe_after = after.is_none_or(|c| " ,.;:)!?»\"".contains(c));
        if !(safe_before || before == source[..there.start()].chars().next_back())
            || !(safe_after || after == source[there.end()..].chars().next())
        {
            return Err(Rejection::Placeholders);
        }

        // "1 tablet of 5 mg" must not become "1 5 mg".
        let Some((next_here, next_there)) = found.get(index + 1).zip(expected.get(index + 1))
        else {
            continue;
        };
        let has_word = |text: &str| text.contains(char::is_alphabetic);
        let numbers = segment.values[index].is_number && segment.values[index + 1].is_number;
        if numbers
            && !has_word(&rewrite[here.end()..next_here.start()])
            && has_word(&source[there.end()..next_there.start()])
        {
            return Err(Rejection::Placeholders);
        }
    }

    let symbols = |text: &str| {
        text.matches(['<', '>', '≤', '≥', '+', '=', '~', '±', '*', '/', '×'])
            .count()
    };
    let dashes = |text: &str| {
        text.split(' ')
            .filter(|word| ["-", "–", "—"].contains(word))
            .count()
    };
    if symbols(rewrite) > symbols(source) || dashes(rewrite) > dashes(source) {
        return Err(Rejection::Placeholders);
    }
    Ok(())
}

/// Every detail and placeholder in order, such as "{1}, tablet, {2}, day".
fn details(segment: &LockedSegment, text: &str, language: Language) -> Vec<String> {
    let mut found: Vec<(usize, String)> = PLACEHOLDER
        .find_iter(text)
        .map(|placeholder| (placeholder.start(), placeholder.as_str().to_string()))
        .collect();
    for (index, idea) in DETAILS.iter().enumerate() {
        let places = idea.pattern(language).find_iter(text);
        found.extend(places.map(|place| (place.start(), index.to_string())));
    }
    found.sort();
    // A unit must stay with the bare number before it, as in "2 weeks". Spanish can move a value
    // that has its own unit, so that "500 mg capsule" becomes "cápsula de 500 mg".
    let bare_numbers: Vec<String> = (1..)
        .zip(&segment.values)
        .filter(|(_, value)| value.is_number && !has_own_unit(&value.source))
        .map(|(index, _)| format!("{{{index}}}"))
        .collect();
    let mut result = Vec::new();
    for (index, (place, name)) in found.iter().enumerate() {
        if name.starts_with('{') {
            continue;
        }
        let number = index
            .checked_sub(1)
            .map(|before| &found[before])
            .filter(|(start, before)| {
                bare_numbers.contains(before)
                    && text[start + before.len()..*place].trim().is_empty()
            });
        result.push(name.clone());
        result.extend(number.map(|(_, placeholder)| placeholder.clone()));
    }
    result
}

fn has_own_unit(number: &str) -> bool {
    number.contains(|c: char| c.is_ascii_digit())
        && number.contains(|c: char| c.is_alphabetic() || c == '%')
}

fn says_the_opposite(source: &str, written: &str, language: Language) -> bool {
    let written = NOT_A_COMPARISON.replace_all(written, "");
    OPPOSITES.iter().any(|(one, other)| {
        let flipped = |a: &Idea, b: &Idea| {
            a.is_in(source, Language::English)
                && !b.is_in(source, Language::English)
                && b.is_in(&written, language)
                && !a.is_in(&written, language)
        };
        flipped(one, other) || flipped(other, one)
    })
}

fn changes_a_negation(source: &str, written: &str, language: Language) -> bool {
    let english = Language::English;
    let source_nots = NOT.count(source, english);
    let nots = NOT.count(written, language);
    let lost = nots < source_nots;
    let invented = source_nots == 0 && nots > 0;

    let without = WITHOUT.is_in(source, english) != WITHOUT.is_in(written, language);

    let source_not_stop = NOT_STOP.count(source, english);
    let not_stop = NOT_STOP.count(written, language);
    let source_stop = STOP.count(source, english) > source_not_stop;
    let stop = STOP.count(written, language) > not_stop;
    lost || invented || without || (source_not_stop > 0) != (not_stop > 0) || source_stop != stop
}
