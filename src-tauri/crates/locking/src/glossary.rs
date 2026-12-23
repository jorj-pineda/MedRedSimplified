//! Reviewed explanations and wording. Jorge must review every Spanish entry. See AGENTS.md.

/// A term that stays as written, with an explanation beside it.
pub struct Term {
    /// A regular expression that matches the whole term, and no part of a longer word.
    pub pattern: &'static str,
    /// Empty when the term is already plain English.
    pub english: &'static str,
    pub spanish: &'static str,
}

const fn term(pattern: &'static str, english: &'static str, spanish: &'static str) -> Term {
    Term {
        pattern,
        english,
        spanish,
    }
}

/// When two entries match, the first one wins. Matching ignores case.
pub const TERMS: &[Term] = &[
    term(r"P\.O\b\.?|PO\b", "by mouth", "por la boca"),
    term(r"S\.L\b\.?|SL\b", "under the tongue", "debajo de la lengua"),
    term(r"B\.I\.D\b\.?|BID\b", "twice a day", "dos veces al día"),
    term(
        r"T\.I\.D\b\.?|TID\b",
        "three times a day",
        "tres veces al día",
    ),
    term(
        r"Q\.I\.D\b\.?|QID\b",
        "four times a day",
        "cuatro veces al día",
    ),
    term(r"Q\.H\.S\b\.?|QHS\b", "at bedtime", "a la hora de dormir"),
    term(
        r"Q\.O\.D\b\.?|QOD\b",
        "every other day",
        "un día sí y un día no",
    ),
    term(r"Q\.D\b\.?|QD\b", "once a day", "una vez al día"),
    term(r"QAM\b", "every morning", "cada mañana"),
    term(r"QPM\b", "every evening", "cada noche"),
    term(r"P\.R\.N\b\.?|PRN\b", "as needed", "cuando lo necesite"),
    term(r"once[ -](?:daily|a day|per day)\b", "", "una vez al día"),
    term(
        r"twice[ -](?:daily|a day|per day)\b",
        "",
        "dos veces al día",
    ),
    term(
        r"(?:three|3) times (?:daily|a day|per day)\b",
        "",
        "tres veces al día",
    ),
    term(
        r"(?:four|4) times (?:daily|a day|per day)\b",
        "",
        "cuatro veces al día",
    ),
    term(r"every other day\b", "", "un día sí y un día no"),
    term(
        r"(?:once[ -](?:weekly|a week|per week)|weekly)\b",
        "",
        "una vez a la semana",
    ),
    term(
        r"twice[ -](?:weekly|a week|per week)\b",
        "",
        "dos veces a la semana",
    ),
    term(
        r"(?:once[ -](?:monthly|a month|per month)|monthly)\b",
        "",
        "una vez al mes",
    ),
    term(r"(?:every day|daily)\b", "", "todos los días"),
    term(r"every morning\b", "", "cada mañana"),
    term(r"(?:every night|nightly)\b", "", "cada noche"),
    term(r"at bedtime\b", "", "a la hora de dormir"),
    term(
        r"NSAIDs?\b",
        "pain medicines such as ibuprofen and naproxen",
        "medicinas para el dolor como ibuprofeno y naproxeno",
    ),
];

/// "Every 6 hours", for terms such as q6h and q4-6h.
pub const EVERY_HOURS: (&str, &str) = ("every {} hours", "cada {} horas");
pub const EVERY_HOUR: (&str, &str) = ("every hour", "cada hora");

pub const MONTH_FIRST: (&str, &str) = ("", "mes/día/año");
pub const DAY_FIRST: (&str, &str) = ("day/month/year", "día/mes/año");
pub const UNCLEAR_DATE: (&str, &str) = (
    "it is not clear which number is the month",
    "no está claro qué número es el mes",
);

/// The first three letters of each English month, and the Spanish name.
pub const MONTHS: [(&str, &str); 12] = [
    ("jan", "enero"),
    ("feb", "febrero"),
    ("mar", "marzo"),
    ("apr", "abril"),
    ("may", "mayo"),
    ("jun", "junio"),
    ("jul", "julio"),
    ("aug", "agosto"),
    ("sep", "septiembre"),
    ("oct", "octubre"),
    ("nov", "noviembre"),
    ("dec", "diciembre"),
];

pub const NUMBER_WORDS: &[(&str, &str)] = &[
    ("one", "uno"),
    ("two", "dos"),
    ("three", "tres"),
    ("four", "cuatro"),
    ("five", "cinco"),
    ("six", "seis"),
    ("seven", "siete"),
    ("eight", "ocho"),
    ("nine", "nueve"),
    ("ten", "diez"),
    ("eleven", "once"),
    ("twelve", "doce"),
    ("fifteen", "quince"),
    ("twenty", "veinte"),
    ("thirty", "treinta"),
    ("half", "la mitad"),
];
pub const AND_A_HALF: &str = "y medio";

/// Phrases that models misread. Code replaces them with plain English before the model sees them.
/// `MEDICINE` stands for a medicine name or a phrase such as "this medicine".
pub const REWORDINGS: &[(&str, &str)] = &[
    (
        // Only with an ending that fits a pause, because "hold" can also mean "keep in place".
        r"\bhold (MEDICINE)( ?[.,;]| ?$| for \d| if\b| before\b| prior to\b| until (?:after|your|the|you|\d)| the (?:morning|night|day)\b| on the (?:morning|day)\b| today\b| tomorrow\b| tonight\b)",
        "do not take $1$2",
    ),
    (r"\bdiscontinue (MEDICINE)", "stop taking $1"),
    (r"\bstop:? (MEDICINE)", "stop taking $1"),
    (r"\bNPO\b", "do not eat or drink anything"),
    (
        r"\b(?:was|were|is) unremarkable\b",
        "did not show anything unusual",
    ),
    (r"\byour echo\b", "your echocardiogram"),
    (
        r"\byour culture (came|was|is|grew|showed|shows|results?)\b",
        "your lab culture test $1",
    ),
    (r"\byour PCP\b", "your primary care doctor"),
];

/// Uses of "hold" that do not mean "do not take".
pub const SAFE_HOLDS: &str = r"\bhold (?:firm |steady )?(?:pressure (?:on|over|for|to|until)|your breath|(?:on to |onto )?(?:the|a) (?:hand)?rail(?:ing)?)\b";

/// If one of these is still in the text after the rewording, only the original is safe to show.
/// "D/C" can mean "discharge" or "discontinue". "AC" can mean "before meals" or a joint in the
/// shoulder. "OD" can mean "right eye", "once a day", or "overdose".
pub const UNCLEAR_PHRASES: &str =
    r"\b(?:hold|holds|held|holding|D/C|d/c'd|discontinu\w+|unremarkable|AC|PC|HS|OD|OS|OU)\b";

/// Frequencies that `TERMS` does not explain.
pub const UNKNOWN_FREQUENCIES: &str = r"\b(?:hourly|biweekly|bi-weekly|bimonthly|fortnightly|times (?:a|per|daily|weekly)|once (?:a|per|every)|twice|thrice|q ?\w*[dhw])\b|\bx ?daily\b";
