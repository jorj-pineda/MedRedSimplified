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
        (
            "puffs?|inhalations?",
            "inhalación|inhalaciones|soplos?|disparos?",
        ),
        ("drops?", "gotas?"),
        ("patch|patches", "parches?"),
        (
            "sprays?",
            "sprays?|atomizaci\\w+|pulverizaci\\w+|rociad\\w+|rocíe",
        ),
        ("suppository|suppositories", "supositorios?"),
        ("packets?|sachets?", "sobres|sobrecitos?"),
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
        ("once", "una (?:sola )?vez"),
        // "HR" is heart rate.
        ("hours?|hrs|(?-i:hr)", "horas?"),
        ("days?", "días?"),
        ("weeks?|wks?", "semanas?"),
        ("months?", "mes|meses"),
        ("years?", "años?"),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// These must also stay between the same two values, so that a time stays with its dose.
static TIED_DETAILS: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        ("before|prior to", "antes"),
        ("after", "después|luego de|tras"),
        // "Mañana" means both.
        ("mornings?|tomorrow", "mañanas?"),
        ("nights?|evenings?|tonight", "noches?|tardes?"),
        ("left", "izquierd[oa]s?"),
        ("right", "derech[oa]s?"),
        ("mondays?", "lunes"),
        ("tuesdays?", "martes"),
        ("wednesdays?", "miércoles"),
        ("thursdays?", "jueves"),
        ("fridays?", "viernes"),
        ("saturdays?", "sábados?"),
        ("sundays?", "domingos?"),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// "Hora" is not an amount of time in these phrases.
static NOT_AN_HOUR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:misma|qué|cualquier) hora|horas? de (?:dormir|acostarse))\b").unwrap()
});

/// If the source has one of these limits or conditions, the rewrite must have it too.
static CONDITIONS: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        (
            "more than|or more|over|above|higher|greater",
            "más|mayor|mayores|superior|encima|arriba|sobre",
        ),
        (
            "less than|or less|below|under|lower|fewer",
            "menos|menor|menores|inferior|debajo|baj[oa]",
        ),
        ("at least", "al menos|por lo menos|como mínimo|mínimo"),
        ("up to|at most|maximum", "hasta|máximo"),
        ("until", "hasta"),
        ("if", "si|en caso|cuando"),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// If one side has one of these, the other side must have it too.
static SHARED_CONDITIONS: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        ("unless", "a menos que|a no ser que|salvo|excepto"),
        ("only", "solo|sólo|solamente|únicamente"),
        (
            "even if|even though|although",
            "aunque|incluso si|aun si|aun cuando|incluso cuando",
        ),
        (
            "than|over|above|below|under|at least|at most|up to|until|maximum|limit|exceed",
            "(?:más|menos) de|(?:mayor|menor|superior|inferior) (?:de|a|que)|al menos|por lo menos|(?:como )?(?:máximo|mínimo)|hasta|encima|debajo",
        ),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});
static EVEN_IF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\beven if\b").unwrap());

/// Verbs and words that can end a "do not take" or a "stop" that covers two medicines.
static TAKE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"tak\w+|us[ei]\w*|continu\w*|keep\w*|resum\w*|start\w*|restart\w*|but|instead",
        r"tom[ae]\w*|us[ae]\w*|contin\w+|sig[au]\w*|reanud\w*|empie\w*|comien\w*|pero|sino",
    )
});
static OR: LazyLock<Idea> = LazyLock::new(|| Idea::new("or|nor", "o|u|ni"));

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
static NOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:ni|nor)\b").unwrap());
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
        r"two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|\w+teen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|dozen|half|double|triple|twice|quarters?",
        r"dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez|once|doce|trece|catorce|quince|dieci\w+|veint\w+|treinta|cuarenta|cincuenta|sesenta|setenta|ochenta|noventa|cien|ciento|mil|docena|medi[oa]s?|mitad|doble|triple|un cuarto|cuartos|tercios?",
    )
});

/// The first pattern must be in the source to allow the second one in the rewrite.
static FREQUENCY: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"every|each|per|an? (?:hour|day|week|month)|times?|once|again|instead",
        r"cada|vez|veces|diari\w*|semanal\w*|mensual\w*|(?:al|por|a la) (?:día|semana|mes|hora)|todos los días|todas las (?:noches|mañanas)",
    )
});
static REPEAT: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"repeat\w*|again|another|resum\w*|return\w*|come back|need\w*|necessary",
        r"repit\w*|repet\w*|otra vez|de nuevo|otra dosis|(?:cuando|si|según) (?:lo |la )?(?:sea |es )?neces\w+|según necesidad",
    )
});
static ENGLISH_REPEAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:repeat\w*|again|another|as necessary|if necessary)\b").unwrap()
});
static ENGLISH_FREQUENCY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:every|each|per|an? (?:hour|day|week|month)|times|once|daily|hourly|weekly|monthly)\b").unwrap()
});

static PO_BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bP\.?O\.? Box\b").unwrap());

/// Medicine names in a form that is the same in English and Spanish, such as "amoxicilin".
static MEDICINES: LazyLock<HashSet<String>> = LazyLock::new(|| {
    include_str!("drugs.txt")
        .split_whitespace()
        .chain(["paracetamol", "salbutamol", "litio"])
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
        .replace("ch", "c")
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
    let (has_frequency, has_repeat) = match language {
        Language::English => (
            ENGLISH_FREQUENCY.is_match(&written),
            ENGLISH_REPEAT.is_match(&written),
        ),
        Language::Spanish => (
            FREQUENCY.is_in(&written, language),
            REPEAT.is_in(&written, language),
        ),
    };
    if TERM_IN_RUN.is_match(&PO_BOX.replace_all(&written, ""))
        || (has_frequency && !FREQUENCY.is_in(source, Language::English))
        || (has_repeat && !REPEAT.is_in(source, Language::English))
    {
        return Err(Rejection::NewFrequency);
    }
    let mut words = written.split(|c: char| !c.is_alphabetic());
    if words.any(|word| word.len() > 3 && MEDICINES.contains(&shared_spelling(word))) {
        return Err(Rejection::NewMedicine);
    }
    if details(segment, source, Language::English) != details(segment, rewrite, language)
        || tied_details(source, Language::English) != tied_details(rewrite, language)
        || changes_a_condition(source, &written, language)
        || changes_a_link(source, rewrite, language)
        || says_the_opposite(source, &written, language)
    {
        return Err(Rejection::ChangedDetail);
    }
    if changes_a_negation(source, rewrite, language) {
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
        let written_between = &rewrite[here.end()..next_here.start()];
        let source_between = &source[there.end()..next_there.start()];
        let lost_word = !has_word(written_between) && has_word(source_between);
        // "2 (500 mg)" must not become "2 500 mg".
        let lost_mark = written_between.trim().is_empty() && !source_between.trim().is_empty();
        if numbers && (lost_word || lost_mark) {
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
    let text = &NOT_AN_HOUR.replace_all(text, "");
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

/// The tied details in each stretch of text between two values.
fn tied_details(text: &str, language: Language) -> Vec<Vec<usize>> {
    let details_in = |stretch: &str| {
        let mut found: Vec<(usize, usize)> = Vec::new();
        for (index, idea) in TIED_DETAILS.iter().enumerate() {
            let places = idea.pattern(language).find_iter(stretch);
            found.extend(places.map(|place| (place.start(), index)));
        }
        found.sort();
        found.into_iter().map(|(_, index)| index).collect()
    };
    PLACEHOLDER.split(text).map(details_in).collect()
}

fn changes_a_condition(source: &str, written: &str, language: Language) -> bool {
    let english = Language::English;
    let without_even_if = EVEN_IF.replace_all(source, "");
    let is_lost = CONDITIONS
        .iter()
        .any(|idea| idea.is_in(&without_even_if, english) && !idea.is_in(written, language));
    is_lost || differs(&SHARED_CONDITIONS, source, written, language)
}

fn differs(ideas: &[Idea], source: &str, written: &str, language: Language) -> bool {
    ideas
        .iter()
        .any(|idea| idea.is_in(source, Language::English) != idea.is_in(written, language))
}

/// Between two values, "or" must stay "or", and "do not take A or B" must not become "do not take A
/// but take B".
fn changes_a_link(source: &str, rewrite: &str, language: Language) -> bool {
    let english = Language::English;
    let can_end = NOT.is_in(source, english) || STOP.is_in(source, english);
    let source: Vec<&str> = PLACEHOLDER.split(source).collect();
    let rewrite: Vec<&str> = PLACEHOLDER.split(rewrite).collect();
    let last = source.len() - 1;
    source
        .iter()
        .zip(&rewrite)
        .enumerate()
        .skip(1)
        .any(|(index, (source, written))| {
            let changes_or =
                index < last && OR.is_in(source, english) != OR.is_in(written, language);
            changes_or || (can_end && TAKE.is_in(written, language) && !TAKE.is_in(source, english))
        })
}

/// Compares each stretch of text between two values, so that "take aspirin but do not take
/// ibuprofen" cannot become "do not take aspirin but take ibuprofen".
fn changes_a_negation(source: &str, rewrite: &str, language: Language) -> bool {
    // "Do not take A or B" can become "No tome A ni B", so "ni" may appear after a "not".
    let without_nor = NOR.replace_all(rewrite, "");
    let kinds = |stretch: &str, language: Language| {
        let not_stop = NOT_STOP.count(stretch, language);
        [
            NOT.is_in(stretch, language),
            WITHOUT.is_in(stretch, language),
            not_stop > 0,
            STOP.count(stretch, language) > not_stop,
        ]
    };
    let same = PLACEHOLDER
        .split(source)
        .map(|stretch| kinds(stretch, Language::English))
        .eq(PLACEHOLDER
            .split(&without_nor)
            .map(|stretch| kinds(stretch, language)));
    !same || NOT.count(rewrite, language) < NOT.count(source, Language::English)
}
