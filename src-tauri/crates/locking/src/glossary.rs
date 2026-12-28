//! Reviewed explanations and wording. Jorge must review every Spanish entry. See AGENTS.md.

/// A term that stays as written, with an explanation beside it.
pub struct Term {
    /// A regular expression that matches the whole term, and no part of a longer word.
    pub pattern: &'static str,
    /// Empty when the term is already plain English.
    pub english: &'static str,
    pub spanish: &'static str,
    /// Says how many times, so that "up to" can come before it.
    pub is_count: bool,
}

const fn term(pattern: &'static str, english: &'static str, spanish: &'static str) -> Term {
    Term {
        pattern,
        english,
        spanish,
        is_count: false,
    }
}

const fn count(pattern: &'static str, english: &'static str, spanish: &'static str) -> Term {
    Term {
        is_count: true,
        ..term(pattern, english, spanish)
    }
}

/// When two entries match, the first one wins. Matching ignores case.
pub const TERMS: &[Term] = &[
    term(r"P\.O\b\.?|PO\b", "by mouth", "por la boca"),
    term(r"S\.L\b\.?|SL\b", "under the tongue", "debajo de la lengua"),
    count(r"B\.I\.D\b\.?|BID\b", "twice a day", "dos veces al día"),
    count(
        r"T\.I\.D\b\.?|TID\b",
        "three times a day",
        "tres veces al día",
    ),
    count(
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
    count(r"Q\.D\b\.?|QD\b", "once a day", "una vez al día"),
    term(r"QAM\b", "every morning", "cada mañana"),
    term(r"QPM\b", "every afternoon or evening", "cada tarde o noche"),
    term(r"P\.R\.N\b\.?|PRN\b", "as needed", "solo si lo necesita"),
    term(
        r"(?:as|if|when) (?:needed|necessary|required)\b",
        "",
        "solo si lo necesita",
    ),
    count(r"once[ -](?:daily|a day|per day)\b", "", "una vez al día"),
    count(
        r"twice[ -](?:daily|a day|per day)\b",
        "",
        "dos veces al día",
    ),
    term(r"every other day\b", "", "un día sí y un día no"),
    count(
        r"once[ -](?:weekly|a week|per week)\b",
        "",
        "una vez a la semana",
    ),
    count(
        r"twice[ -](?:weekly|a week|per week)\b",
        "",
        "dos veces a la semana",
    ),
    count(
        r"once[ -](?:monthly|a month|per month)\b",
        "",
        "una vez al mes",
    ),
    // Not "una vez a la semana", because "3 doses weekly" is also common.
    term(r"(?:(?:every|each) hour|hourly)\b", "", "cada hora"),
    term(r"(?:(?:every|each) day|daily)\b", "", "todos los días"),
    term(r"(?:(?:every|each) week|weekly)\b", "", "cada semana"),
    term(r"(?:(?:every|each) month|monthly)\b", "", "cada mes"),
    term(r"(?:every|each) morning\b", "", "cada mañana"),
    term(
        r"(?:(?:every|each) (?:night|evening)|nightly)\b",
        "",
        "cada noche",
    ),
    term(r"at bedtime\b", "", "a la hora de dormir"),
    term(
        r"NSAIDs?\b",
        "pain medicines such as ibuprofen and naproxen",
        "medicinas para el dolor como ibuprofeno y naproxeno",
    ),
];

/// A unit of time for "every 6 hours" and "q6h", which become "cada 6 horas".
pub struct Period {
    pub pattern: &'static str,
    pub english: &'static str,
    pub spanish_one: &'static str,
    pub spanish_many: &'static str,
}

const fn period(
    pattern: &'static str,
    english: &'static str,
    spanish_one: &'static str,
    spanish_many: &'static str,
) -> Period {
    Period {
        pattern,
        english,
        spanish_one,
        spanish_many,
    }
}

pub const PERIODS: &[Period] = &[
    period("h|hrs?|hours?", "hour", "hora", "horas"),
    period("min|mins|minutes?", "minute", "minuto", "minutos"),
    period("d|days?", "day", "día", "días"),
    period("w|wks?|weeks?", "week", "semana", "semanas"),
    period("months?", "month", "mes", "meses"),
];

/// "X 7 days" becomes "for 7 days".
pub const FOR_A_TIME: (&str, &str) = ("for", "por");

/// "3 times a day" and "3x weekly" become "3 veces al día" and "3 veces a la semana".
pub const TIMES: (&str, &str) = ("vez", "veces");
pub const TIMES_PER: &[(&str, &str)] = &[
    ("day|daily", "al día"),
    ("week|weekly", "a la semana"),
    ("month|monthly", "al mes"),
];

/// Limits with one meaning, which stay with the number after them, so that the model cannot turn
/// them around. The first one that matches wins.
pub const LIMITS: &[(&str, &str)] = &[
    (
        r"(?:do not|don['’]t|never|not to|not) exceed(?:ing)?|limit to|(?:no|not) (?:more|greater|higher|longer|heavier) than",
        "no más de",
    ),
    ("(?:no|not) (?:less|fewer|lower) than", "no menos de"),
    (
        "(?:more|greater|higher|longer|heavier|older) than|exceed(?:s|ing)",
        "más de",
    ),
    (
        "(?:less|fewer|lower|shorter|lighter|younger) than",
        "menos de",
    ),
    ("up to", "hasta"),
    ("at most|(?:an? )?max(?:imum)?(?: of)?", "como máximo"),
    ("at least|(?:a )?minimum(?: of)?", "al menos"),
];

/// Words that can also mean a place or a length of time, as in "the steps below" and "infuse over
/// 2 hours". They are limits only in a reading, such as "blood sugar below 70".
pub const POSITIONS: &[(&str, &str)] = &[("over|above", "más de"), ("under|below", "menos de")];

/// After a number, as in "2 or more".
pub const OR_MORE: &[(&str, &str)] = &[
    ("or (?:more|greater|higher|above|over|longer)", "o más"),
    ("or (?:less|fewer|lower|below|under|shorter)", "o menos"),
];

/// Words that join two numbers, such as "1 to 2" and "between 70 and 100".
pub const JOINS: &[(&str, &str)] = &[("between", "entre"), ("to", "a"), ("and", "y")];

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
    ("one half", "la mitad"),
    ("half", "la mitad"),
];
pub const AND_A_HALF: &str = "y medio";

/// Phrases that models misread. Code replaces them with plain English before the model sees them.
/// `MEDICINE` stands for a medicine name or a phrase such as "this medicine", and `LOCKABLE` for
/// what is dangerous for a child.
pub const REWORDINGS: &[(&str, &str)] = &[
    (
        // Only with an ending that fits a pause, because "hold" can also mean "keep in place".
        r"\bhold (MEDICINE)( ?[.,;]| ?$| for \d+ (?:hours?|days?|weeks?|months?|doses?)\b| if\b| before\b| prior to\b| until (?:after|your|the|you|\d)| the (?:morning|night|day)\b| on the (?:morning|day)\b| today\b| tomorrow\b| tonight\b)",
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
        r"\byour culture (came back|was (?:positive|negative)|is (?:positive|negative)|grew|showed|shows|results?)\b",
        "your lab culture test $1",
    ),
    (r"\byour PCP\b", "your primary care doctor"),
    (
        // Only with a list of things to lock up, because a knee can also "lock up", and only if
        // the whole list is known, so that it stays together.
        r"\block up (LOCKABLE(?:(?:,? and|,? or|,) LOCKABLE)*)( ?[.;•]| ?$| (?:in|at|so|if|where|when|to|away|out)\b)",
        "keep $1 locked up$2",
    ),
    (
        // Only with a time. `reword` first checks that the text is about bleeding.
        r"\byou soak through (a|one) (?:sanitary |menstrual |maxi )?pad ((?:(?:with)?in |every )?(?:(?:less|under) than |under )?(?:an|one|1|each|every)? ?hour)\b",
        "you fill $1 sanitary pad with blood $2",
    ),
    (
        // Only with gauze, because "pack the wound in ice" means to cool it. "Cloth" is there
        // because Gemma wrote "gas" for "gauze".
        r"\bpack ((?:the|your) (?:open )?wound(?: (?:loosely|lightly|gently))?) with ((?:(?:a|the|moist|damp|wet|dry|clean|sterile|saline|moistened|soaked)[ -])*gauze)\b",
        "fill $1 with $2 cloth",
    ),
];

pub const LOCKABLE: &str = r"(?:(?:all|any|your|the|these|those|of|household) )*(?:(?:guns?|firearms?|weapons?|medicines?|medications?|pills?|opioids?|cleaning (?:products?|supplies)|cleaners?|poisons?)\b|MEDICINE)";

pub const SOAKED_PAD: &str = r"\bsoak\w* through\b[^.;•]*\bpads?\b";

/// A text with a soaked pad must have one of these, so that the rewording does not invent blood.
pub const BLEEDING: &str = r"\b(?:bleed\w*|blood|bloody|(?:your|heavy|menstrual|monthly) periods?|vaginal\w*|birth|childbirth|midwife|midwives)\b";

/// Phrases with a word from `BLEEDING` that are not about bleeding.
pub const NOT_BLEEDING: &str = r"\bblood[ -](?:pressures?|sugars?|glucose|thinn\w+|tests?|work|counts?|clots?|cultures?|draws?|samples?|types?|cells?|cholesterol|flow|vessels?|transfusions?|donat\w+|oxygen|levels?)\b|\bbirth[ -]?(?:control|date|day|weight|mark)\b|\bdate of birth\b|\bperiods? of\b";

/// If the text has one of these, the pad may catch something other than blood.
pub const OTHER_FLUIDS: &str = r"\b(?:urin\w*|pee\w*|bladder|incontinen\w*|leak\w*|sweat\w*|drain\w*|ooz\w+|wounds?|incisions?|dressings?|gauze|milk|breast\w*|nursing|pus|saline|stools?|diarrhea|fluids?|vaginal discharge|discharge from)\b";

/// Uses of "hold" that do not mean "do not take".
pub const SAFE_HOLDS: &str = r"\bhold (?:firm |steady )?(?:pressure (?:on|over|for|to|until)|your breath|(?:on to |onto )?(?:the|a) (?:hand)?rail(?:ing)?)\b";

/// Words that show that "hold" keeps something in place, such as a medicine in the mouth.
pub const IN_PLACE: &str = r"\b(?:mouth|tongue|cheeks?|gums?|lips?|nose|skin|lungs?|breath|swallow\w*|spit\w*|swish\w*|rins\w*|chew\w*|dissolv\w*|secs?|seconds?|mins?|minutes?|still|upright|in place|against)\b|\d ?(?:s|secs?|mins?)\b";

/// If one of these is still in the text after the rewording, only the original is safe to show.
/// "D/C" can mean "discharge" or "discontinue". "AC" can mean "before meals" or a joint in the
/// shoulder. "OD" can mean "right eye", "once a day", or "overdose".
/// "With food, not on an empty stomach" has a "not" without a verb, so the checks cannot tell which
/// of the two it belongs to.
/// A pad that someone can soak becomes a diaper in Gemma's Spanish.
pub const UNCLEAR_PHRASES: &str = r"\bsoak\w* through [^.;•]*\bpads?\b|(?:,| and| but) not (?:on|in|with|at|before|after|by|the|an?)\b|\b(?:hold|holds|held|holding|D/C|d/c'd|discontinu\w+|unremarkable)\b";

/// Short forms for when or where, with more than one meaning. `UNCLEAR_PHRASES` explains them.
pub const UNCLEAR_TIMES: &str = r"\b(?:AC|PC|HS|OD|OS|OU)\b";

/// Frequencies that `TERMS` does not explain.
pub const UNKNOWN_FREQUENCIES: &str = r"\b(?:biweekly|bi-weekly|bimonthly|fortnightly|times (?:a|per|daily|weekly)|once (?:a|per|every|or|to|\{\d+\})|twice|thrice|q ?\w*[dhw]|q|BIW|TIW|M/?W/?F|T/?Th|(?:every|each) (?:other|few|couple|second|third|year|minute|afternoon|time))\b|\bonce \{|\} (?:times?|x) \{|\bper (?:hour|day|week|month)\b|\b(?:every|each) \{|\bx ?daily\b";

/// A phrase that tells the reader to get help, such as "call 911". The reader shows the Spanish
/// beside it. `lock` never uses these.
pub struct Instruction {
    /// Matches the whole phrase without the word after it.
    pub pattern: &'static str,
    /// Has `WHO` where one of `CONTACTS` goes.
    pub spanish: &'static str,
    /// After "cuándo", for a heading such as "When to call 911".
    pub spanish_when_to: &'static str,
}

const fn instruction(
    pattern: &'static str,
    spanish: &'static str,
    spanish_when_to: &'static str,
) -> Instruction {
    Instruction {
        pattern,
        spanish,
        spanish_when_to,
    }
}

/// When two entries match, the first one wins. In a pattern, `WHO` stands for one of `CONTACTS`.
pub const INSTRUCTIONS: &[Instruction] = &[
    instruction(
        "(?:call|dial|phone) (?:911|9-1-1)",
        "llame al 911",
        "llamar al 911",
    ),
    instruction(
        "call or text 988",
        "llame o envíe un mensaje de texto al 988",
        "llamar o enviar un mensaje de texto al 988",
    ),
    instruction("call 988", "llame al 988", "llamar al 988"),
    instruction(
        "call (?:the )?poison control(?: center)?",
        "llame al centro de control de envenenamientos",
        "llamar al centro de control de envenenamientos",
    ),
    instruction(
        "go to (?:the|your) (?:nearest|closest) (?:emergency (?:room|department)|ER|ED)",
        "vaya a la sala de emergencias más cercana",
        "ir a la sala de emergencias más cercana",
    ),
    instruction(
        "go to (?:the|an) (?:emergency (?:room|department)|ER|ED)",
        "vaya a la sala de emergencias",
        "ir a la sala de emergencias",
    ),
    instruction(
        "(?:return|come back|go back) to the (?:emergency (?:room|department)|ER|ED)",
        "regrese a la sala de emergencias",
        "regresar a la sala de emergencias",
    ),
    instruction(
        "(?:get|seek) immediate medical (?:help|care|attention)",
        "busque atención médica de inmediato",
        "buscar atención médica de inmediato",
    ),
    instruction(
        "(?:get|seek) emergency (?:medical )?(?:help|care|attention)",
        "busque atención médica de emergencia",
        "buscar atención médica de emergencia",
    ),
    instruction(
        "(?:get|seek) medical (?:help|care|attention)",
        "busque atención médica",
        "buscar atención médica",
    ),
    instruction("get help", "busque ayuda", "buscar ayuda"),
    instruction("call us", "llámenos", "llamarnos"),
    instruction("(?:call|phone) WHO", "llame a WHO", "llamar a WHO"),
    instruction("contact WHO", "comuníquese con WHO", "comunicarse con WHO"),
    instruction("tell WHO", "avise a WHO", "avisar a WHO"),
    instruction("ask WHO", "pregunte a WHO", "preguntar a WHO"),
];

/// Who to call. "A el" becomes "al".
pub const CONTACTS: &[(&str, &str)] = &[
    (
        "(?:(?:your|the) doctor['’]s|the|our) office",
        "el consultorio",
    ),
    (
        "the (?:doctor on call|on[- ]call doctor)",
        "el médico de guardia",
    ),
    ("your (?:doctor|physician)", "su médico"),
    ("the (?:doctor|physician)", "el médico"),
    (
        "your primary care (?:doctor|physician|provider)",
        "su médico de cabecera",
    ),
    (
        "your (?:(?:health ?care|medical) )?provider",
        "su proveedor de atención médica",
    ),
    ("your surgeon", "su cirujano"),
    ("your pharmacist", "su farmacéutico"),
    (
        "your (?:(?:health ?)?care|medical) team",
        "su equipo de atención médica",
    ),
    ("(?:your|the) nurse", "el personal de enfermería"),
    ("(?:your|the|our) clinic", "la clínica"),
];

/// How soon, after one of `INSTRUCTIONS`.
pub const HOW_SOON: &[(&str, &str)] = &[
    ("right away|immediately|at once", "de inmediato"),
    ("right now|now", "ahora mismo"),
    ("as soon as possible", "lo antes posible"),
    ("(?:on )?the same day", "el mismo día"),
    ("today", "hoy"),
];

/// "Call 911 if" becomes "llame al 911 si…". The dots say that the rest is only in English.
pub const CONDITIONS: &[(&str, &str)] = &[
    ("only if", "solo si"),
    ("if", "si"),
    ("when", "cuando"),
    ("unless", "a menos que"),
];
/// "If you have chest pain, call 911" has its condition before the phrase.
pub const IN_THAT_CASE: &str = "en ese caso,";
pub const WHEN_TO: &str = "cuándo";
