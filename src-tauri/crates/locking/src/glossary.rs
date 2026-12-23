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
    term(r"P\.O\.|PO\b", "by mouth", "por la boca"),
    term(r"S\.L\.|SL\b", "under the tongue", "debajo de la lengua"),
    term(r"B\.I\.D\.|BID\b", "twice a day", "dos veces al día"),
    term(r"T\.I\.D\.|TID\b", "three times a day", "tres veces al día"),
    term(
        r"Q\.I\.D\.|QID\b",
        "four times a day",
        "cuatro veces al día",
    ),
    term(r"Q\.H\.S\.|QHS\b", "at bedtime", "a la hora de dormir"),
    term(
        r"Q\.O\.D\.|QOD\b",
        "every other day",
        "un día sí y un día no",
    ),
    term(r"Q\.D\.|QD\b", "once a day", "una vez al día"),
    term(r"QAM\b", "every morning", "cada mañana"),
    term(r"QPM\b", "every evening", "cada noche"),
    term(r"P\.R\.N\.|PRN\b", "as needed", "cuando lo necesite"),
    term(r"once (?:daily|a day|per day)\b", "", "una vez al día"),
    term(r"twice (?:daily|a day|per day)\b", "", "dos veces al día"),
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
        r"once (?:weekly|a week|per week)\b",
        "",
        "una vez a la semana",
    ),
    term(
        r"twice (?:weekly|a week|per week)\b",
        "",
        "dos veces a la semana",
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

pub const MONTH_FIRST: (&str, &str) = ("", "mes/día/año");
pub const DAY_FIRST: (&str, &str) = ("day/month/year", "día/mes/año");
pub const UNCLEAR_DATE: (&str, &str) = (
    "it is not clear which number is the month",
    "no está claro qué número es el mes",
);

/// Phrases that models misread. Code replaces them with plain English before the model sees them.
/// `MEDICINE` stands for a medicine name or a phrase such as "this medicine".
pub const REWORDINGS: &[(&str, &str)] = &[
    (r"\bhold (MEDICINE)", "do not take $1"),
    (r"\bdiscontinue (MEDICINE)", "stop taking $1"),
    (r"\bstop:? (MEDICINE)", "stop taking $1"),
    (r"\bNPO\b", "do not eat or drink anything"),
    (r"\bunremarkable\b", "without unusual findings"),
    (r"\byour echo\b", "your echocardiogram"),
    (r"\byour culture\b", "your lab culture test"),
    (r"\byour PCP\b", "your primary care doctor"),
];

/// Uses of "hold" that do not mean "do not take".
pub const SAFE_HOLDS: &str = r"\bhold (?:firm |steady )?(?:pressure|your breath|(?:on to |onto )?(?:the|a) (?:hand)?rail(?:ing)?)\b";

/// If one of these is still in the text after the rewording, only the original is safe to show.
/// "D/C" can mean "discharge" or "discontinue".
pub const UNCLEAR_PHRASES: &str = r"\b(?:hold|holds|held|holding|D/C|d/c'd|discontinue[ds]?)\b";

/// Abbreviations with more than one meaning. "AC" can mean "before meals" or a joint in the
/// shoulder, and "OD" can mean "right eye", "once a day", or "overdose".
pub const UNCLEAR_ABBREVIATIONS: &str = r"\b(?:AC|PC|HS|OD|OS|OU)\b";
