//! Marks the pieces of text that need care. Nothing here changes the text.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

/// Pieces below this confidence are marked. In docs/ocr.md, this limit marked 5% of the right values
/// and about half of the wrong ones. The other marks look for mistakes that it misses.
const LOW_CONFIDENCE: f32 = 0.967;

/// Why a piece needs care. **No mark does not mean that the text is right.** On fonts that are new to
/// the rules, many wrong values have no mark. The engine can read `3.4` as `34` with a high
/// confidence, and it can miss a whole word. In particular, it can miss an
/// `H` or `L` flag, and then there is no piece to mark. The app must show the image of the whole row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Care {
    /// The engine was not sure, or it could not read the text.
    pub low_confidence: bool,
    /// A letter in a number, such as `06/0l/2024`, or a digit in a word, such as `T1D`.
    pub letter_for_digit: bool,
    /// A number or unit that is seldom printed this way, such as `.88`, `28-3.2`, `12 tablet`,
    /// `mg/dI`, or `θ.122`.
    pub unusual_number: bool,
    /// An `H` or `L` that stands alone, or a lone letter that may be one. The engine can mistake one
    /// for the other.
    pub flag: bool,
}

impl Care {
    pub(crate) fn new(text: &str, confidence: f32) -> Self {
        Care {
            low_confidence: confidence.is_nan()
                || confidence < LOW_CONFIDENCE
                || text.trim().is_empty(),
            letter_for_digit: has_letter_for_digit(text),
            unusual_number: has_unusual_number(text)
                || has_strange_symbol(text)
                || has_unusual_unit(text),
            flag: FLAG.is_match(text),
        }
    }

    pub fn is_needed(&self) -> bool {
        *self != Care::default()
    }
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is valid")
}

/// An `H` or `L` between spaces, or any letter that is a piece of its own. The engine has read a lone
/// `L` as `I`, `T`, and `V`.
static FLAG: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?:^|\s)(?:HH?|LL?)(?:\s|$)|^\s*[A-Za-z][.:]*\s*$"));

/// A number that may have letters in it, with or without a unit.
static MIXED_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[<>]?([0-9OoIil|SBZ][0-9OoIil|SBZ.,/:^-]*)(?:mg|mcg|g|mL|ml|%)?$"));
/// Real words that look like a mixed number: oxygen, vitamins, heart sounds, and 10^9/l.
static NOT_MIXED: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^(?:O2|[BS][0-9]{1,2}|[0-9]+\^[0-9]+/l)$"));
/// `Lisinopri1` and `mmo1/L`. A word such as `SpO2` does not match.
static DIGIT_IN_WORD: LazyLock<Regex> =
    LazyLock::new(|| regex(r"[A-Za-z][01][A-Za-z]|[a-z]{3}[01](?:$|/)"));
static LIKE_A_FREQUENCY: LazyLock<Regex> = LazyLock::new(|| regex(r"^[BTQ][I1l|][DO0]$"));
/// `I tablet`, `l 1/2 tablets`, and `10 Ib`.
static LETTER_AS_COUNT: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?:^|\s)[IilOo|] (?:[0-9]/[0-9] )?(?:tablet|capsule|pill|puff|drop|patch)|[0-9] ?[I1]b\b",
    )
});

fn has_letter_for_digit(text: &str) -> bool {
    LETTER_AS_COUNT.is_match(text)
        || text.split_whitespace().map(trim).any(|word| {
            let is_mixed = MIXED_NUMBER.captures(word).is_some_and(|parts| {
                parts[1].contains(|c: char| c.is_ascii_digit())
                    && parts[1].contains(|c: char| c.is_alphabetic() || c == '|')
            });
            let is_a1c = word.ends_with("A1c") || word.ends_with("A1C");
            (is_mixed && !NOT_MIXED.is_match(word))
                || (DIGIT_IN_WORD.is_match(word) && !is_a1c)
                || (LIKE_A_FREQUENCY.is_match(word) && !["BID", "TID", "QID"].contains(&word))
                || word.ends_with("Alc")
        })
}

/// A count above one needs a plural, so `12 tablet` may be `1/2 tablet`.
static COUNT: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?:^|[^0-9./,])([0-9]+) ?(?:tablet|capsule|pill|puff|drop|patch|teaspoon|tablespoon)\b")
});
/// `0 5 mg` and `5. mg`, where a decimal point or a digit got lost.
static BROKEN_DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?:^|\s)0 [0-9]|[0-9][.,] (?:mg|mcg|g|mL|units?)\b"));
/// Starts with `.`, `,` or `/`, has a zero in front, has two decimal points, has a second dash, as in
/// `4.2-4-5`, or runs into the next word, as in `03/04/2026Discharged`.
static BROKEN_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^[<>]?(?:[.,/][0-9]|0[0-9]+(?:\.[0-9]+)?$|[0-9]+\.[0-9]*\.)|\.[0-9]+-[0-9]+-|[0-9][A-Z][a-z]{2}",
    )
});
static COMMA: LazyLock<Regex> = LazyLock::new(|| regex(r"[0-9],[0-9]"));
/// `3,000` and `1,250`, but not `3,125`, which may be `3.125`.
static THOUSANDS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[<>]?[1-9][0-9]{0,2}(?:,[0-9]{3})*,[0-9]{2}0(?:\.[0-9]+)?$"));
static RANGE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^([0-9]+)(\.[0-9]+)?-([0-9]+)(\.[0-9]+)?$"));
static DATE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^([0-9]{1,2})/([0-9]{1,2})/(?:[0-9]{2}|[0-9]{4})$"));

/// `04 / 26 / 2025`. The engine often reads a space beside a slash.
static SPACED_DATE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\b([0-9]{1,2}) ?/ ?([0-9]{1,2}) ?/ ?([0-9]{4})\b"));

fn has_unusual_number(text: &str) -> bool {
    // Only this check sees the date without its spaces. The text itself stays as the engine read it.
    let text: Cow<str> = SPACED_DATE.replace_all(text, "$1/$2/$3");
    BROKEN_DECIMAL.is_match(&text)
        || COUNT.captures_iter(&text).any(|count| &count[1] != "1")
        || text.split_whitespace().map(trim).any(|word| {
            BROKEN_NUMBER.is_match(word)
                || (COMMA.is_match(word) && !THOUSANDS.is_match(word))
                || is_unusual_range(word)
                || is_unusual_date(word)
        })
}

/// `3.0-65` has one decimal point, and `28-3.2` also runs backwards.
fn is_unusual_range(word: &str) -> bool {
    let Some(range) = RANGE.captures(word) else {
        return false;
    };
    // The end of a phone number can start with a zero, such as 555-0142.
    if range[3].len() > 1 && range[3].starts_with('0') {
        return false;
    }
    let places = |part: usize| range.get(part).map_or(0, |decimals| decimals.len());
    let number = |whole: usize| -> f64 {
        let decimals = range
            .get(whole + 1)
            .map_or("", |decimals| decimals.as_str());
        format!("{}{decimals}", &range[whole])
            .parse()
            .unwrap_or(f64::NAN)
    };
    places(2) != places(4) || number(1) >= number(3)
}

/// Two slashes, but not a day and a month in either order.
fn is_unusual_date(word: &str) -> bool {
    let is_numeric = word.chars().all(|c| c.is_ascii_digit() || c == '/');
    if !is_numeric || word.matches('/').count() < 2 {
        return false;
    }
    let Some(date) = DATE.captures(word) else {
        return true;
    };
    let number = |part: usize| date[part].parse::<u32>().unwrap_or(0);
    let (first, second) = (number(1), number(2));
    first.min(second) == 0 || first.min(second) > 12 || first.max(second) > 31
}

/// A symbol that is not on this list, such as the Greek letter in `θ.122`, or a listed one that touches
/// a number and may be a digit or a point, as in `1•5` and `1²5`.
static STRANGE_SYMBOL: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"[^\x00-\x7F°µμ±≤≥½¼¾×‐‑–—−‘’“”′″•·®™©…²³]|[0-9.][•·®™©…]|[•·®™©…][0-9.]|[²³][0-9]")
});

/// Accented letters are strange only in a text with a number, so that a name has no mark.
fn has_strange_symbol(text: &str) -> bool {
    let has_digit = text.contains(|c: char| c.is_ascii_digit());
    STRANGE_SYMBOL
        .find_iter(text)
        .any(|found| has_digit || !found.as_str().chars().all(is_accented_letter))
}

fn is_accented_letter(c: char) -> bool {
    ('À'..='ÿ').contains(&c) && c.is_alphabetic()
}

/// The usual spellings of units. Add a unit here if it gets a mark by mistake.
const UNITS: [&str; 44] = [
    "mg", "MG", "Mg", "mcg", "MCG", "µg", "μg", "g", "kg", "mL", "ml", "ML", "dL", "L", "mEq",
    "MEQ", "lb", "lbs", "IU", "mm", "mmHg", "cm", "mg/dL", "g/dL", "mcg/dL", "ng/dL", "ng/mL",
    "pg/mL", "mcg/mL", "mg/L", "mmol/L", "mEq/L", "mIU/L", "mIU/mL", "uIU/mL", "µIU/mL", "μIU/mL",
    "U/L", "IU/L", "mL/min", "mg/mL", "mg/kg", "L/min", "mOsm/kg",
];
/// A unit after a number, as in `10 mL`, or a word with a slash, as in `mmol/L`.
static UNIT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"[0-9] ?([A-Za-zµμ]+)(?:[\s.,;:)]|$)|([A-Za-zµμ]+/[A-Za-z0-9|]+)"));
/// `10^3/uL` is right. `103/uL` and `10 6/uL` lost something.
static CELL_COUNT: LazyLock<Regex> = LazyLock::new(|| regex(r"\^|^[0-9]+/[uµμmn]?[LlI]$"));
static USUAL_CELL_COUNT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^(?:[0-9.]+[x×])?10\^[0-9]{1,2}(?:/(?:[uµμmn]?L|l|mm3))?$"));
/// `100.5 F`, where the degree sign got lost or became a quote.
static LOST_DEGREE: LazyLock<Regex> = LazyLock::new(|| regex(r#"[0-9] ?['"*‘’“”′″]? ?[FC]\b"#));
/// `%o`, or `Q12H1`.
static BROKEN_WORD: LazyLock<Regex> =
    LazyLock::new(|| regex(r"%[A-Za-z0-9]|^[Qq][0-9]+[Hh][0-9A-Za-z]"));
static HOURS: LazyLock<Regex> = LazyLock::new(|| regex(r"^[Qq][0-9]+[Hh](?:[Rr][Ss]?|ours?)$"));

/// `10 ^ 6/uL`, which has nothing but spaces too many.
static SPACED_POWER: LazyLock<Regex> = LazyLock::new(|| regex(r"\b10 ?\^ ?([0-9])"));

fn has_unusual_unit(text: &str) -> bool {
    let text: Cow<str> = SPACED_POWER.replace_all(text, "10^$1");
    LOST_DEGREE.is_match(&text)
        || UNIT.captures_iter(&text).any(|unit| {
            let unit = unit.get(1).or(unit.get(2)).map_or("", |unit| unit.as_str());
            !UNITS.contains(&unit) && UNITS.iter().any(|usual| shape(usual) == shape(unit))
        })
        || text.split_whitespace().map(trim).any(|word| {
            (CELL_COUNT.is_match(word) && !USUAL_CELL_COUNT.is_match(word))
                || (BROKEN_WORD.is_match(word) && !HOURS.is_match(word))
        })
}

/// Gives units that look alike the same text, so `mg/dI` is close to `mg/dL`, but `daily` is close to
/// no unit. This is only for comparing.
fn shape(unit: &str) -> String {
    unit.to_lowercase()
        .replace(['i', '1', '|'], "l")
        .replace(['q', '9'], "g")
        .replace('0', "o")
}

/// Removes punctuation around a word. A period in front stays, because `.88` needs a mark.
fn trim(word: &str) -> &str {
    word.trim_start_matches(['(', '['])
        .trim_end_matches(['.', ',', ';', ':', ')', ']'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn care(text: &str) -> Care {
        Care::new(text, 1.0)
    }

    /// Most of these are real mistakes from docs/ocr.md.
    #[test]
    fn letters_in_numbers_are_marked() {
        for text in [
            "06/0l/2024",
            "O7/23/2027",
            "09/2o/2025",
            "09/i8/2027",
            "1l/26/2024",
            "Take I/2 tablet",
            "l00 mg",
            "O.6 mg",
            "l00mg",
            "3,o00 mg",
            "I tablet",
            "Take I 1/2 tablets PO",
            "10 Ib",
            "PO T1D for 7 days",
            "TIO",
            "QlD",
            "Lisinopri1",
            "mmo1/1",
            "Hemoglobin Alc",
            "1O.5",
            "9O%",
        ] {
            assert!(care(text).letter_for_digit, "{text}");
        }
    }

    #[test]
    fn unusual_numbers_are_marked() {
        for text in [
            ".88",
            ".5 mg",
            "/2 tablet",
            "28-3.2",
            "3.0-65",
            "52-9.0",
            "4.2-4-5",
            "15.5-12.0",
            "12 tablet",
            "Take 12 tablet PO BID.",
            "0 5 mg",
            "05 mg",
            "5. mg",
            "0,5 mg",
            "3,125 mg",
            "3.4.5",
            "03/042026/",
            "13/45/2026",
            "00/12/2026",
            "03/04/202",
            "03/04/2026Discharged:",
        ] {
            assert!(care(text).unusual_number, "{text}");
        }
    }

    /// Most of these are real mistakes on fonts that were new to the rules.
    #[test]
    fn strange_symbols_are_marked() {
        for text in [
            "θ.122", "3.1-4.θ", "32-7θ", "<θ.158", "θ", "1•5 mg", "①", "5 mg é", "1²5",
        ] {
            assert!(care(text).unusual_number, "{text}");
        }
        assert!(!care("José").is_needed());
    }

    #[test]
    fn unusual_units_are_marked() {
        for text in [
            "Take 10 mI, twice a day",
            "10mI",
            "5 mq",
            "mlU/L",
            "2.5 mlU/L",
            "5 mg mlU/L",
            "mg/dI",
            "mmol/1",
            "%o",
            "96%o",
            "10 6/uL",
            "10  6/uL",
            "10 A 6/uL",
            "1 ^ 6/uL",
            "103/uL",
            "10 6/ul.",
            "Q12H1",
            "100.5 F",
            "100.6 'F",
            "101.6 \"F",
            "38.0 C",
        ] {
            let care = care(text);
            assert!(care.unusual_number || care.letter_for_digit, "{text}");
        }
    }

    #[test]
    fn spaces_in_dates_and_powers_have_no_mark() {
        for text in [
            "10 ^ 6/uL",
            "5.4 10^ 3/uL",
            "04 / 26 / 2025",
            "until 05 /2/2026.",
            "05/09 /2026",
        ] {
            assert!(!care(text).is_needed(), "{text}");
        }
        assert!(care("13 / 45 / 2026").unusual_number);
        assert!(care("04 / 26").unusual_number);
    }

    #[test]
    fn flags_are_marked() {
        for text in ["H", "L", "11.8 H", "3.4 L mmol/L", "HH", "I", "T."] {
            assert!(care(text).flag, "{text}");
        }
        assert!(!care("mmol/L").flag);
        assert!(!care("Hold").flag);
    }

    #[test]
    fn low_confidence_and_unread_text_are_marked() {
        assert!(Care::new("Potassium", 0.9).low_confidence);
        assert!(Care::new("Potassium", f32::NAN).low_confidence);
        assert!(Care::new("", 1.0).low_confidence);
        assert!(!Care::new("Potassium", 0.99).is_needed());
    }

    /// Too many marks would teach people to ignore them.
    #[test]
    fn usual_text_has_no_mark() {
        for text in [
            "Take 1/2 tablet (12.5 mg) PO BID.",
            "Take 1 tablet every 6 hours",
            "1 1/2 tablets",
            "0.125 mg",
            "1/2 tablet",
            "3,000 mg",
            "1,250 mg",
            "03/16/2026 at 10:30 AM.",
            "Phone: 555-0142.",
            "TEST-0001",
            "10 to 15 minutes",
            "128/76 mmHg",
            "SpO2 96%",
            "O2",
            "CO2",
            "vitamin B12",
            "Hemoglobin A1c",
            "HbA1c",
            "10^3/uL",
            "mL/min/1.73 m2",
            "4.0-11.0",
            "150-400",
            ">59",
            "<0.01",
            "0.50-1.10",
            "Q6H",
            "TID",
            "QID",
            "A temperature of 100.4°F (38.0°C)",
            "I took 2 tablets",
            "10 lb",
            "Type II",
            "Call 911",
            "100mg",
            "10^9/l",
            "10^6/µL",
            "0.5 mIU/L",
            "ng/mL",
            "10 MG",
            "Warfarin 5 mg/5 mL.",
            "Metformin ER 500 mg/day",
            "20 mEq",
            "Q12H",
            "q6hrs",
            "Q4-6H",
            "Call and/or visit",
            "Sodium N/A",
            "• Rest for 2 days",
            "≥ 60",
            "1.73 m²",
            "98.6 °F",
            "1–2 tablets",
            "Synthetic test document. The patient and all details are invented.",
        ] {
            assert!(!care(text).is_needed(), "{text}");
        }
    }
}
