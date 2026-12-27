//! Checks on what the model wrote. A check that is too strict only shows the original more often.
//!
//! These checks catch changes that code can recognize. They cannot prove that the meaning is right.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::patterns::{PLACEHOLDER, TERM_IN_RUN, UNIT_AFTER_VALUE, VISIBLE_UNIT};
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
    /// A unit, a time of day, a side, a substance, or "before" or "after" changed, "right away" is
    /// missing, or the model judged a result.
    ChangedDetail,
    /// A "not" or a "stop" appeared, disappeared, or changed.
    Negation,
    /// The rewrite is empty, much longer than the source, or has extra sentences or lines.
    Length,
    /// A list has more or fewer items than the source.
    Items,
    /// The rewrite is not in Spanish, or it repeats the English.
    WrongLanguage,
    /// The model wrote about its task, such as "Here is the translation".
    AboutTheTask,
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

    /// For patterns that say themselves where words start and end.
    fn exact(english: &str, spanish: &str) -> Self {
        let exact = |pattern: &str| Regex::new(&format!("(?i){pattern}")).unwrap();
        Idea {
            english: exact(english),
            spanish: exact(spanish),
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

/// Spanish can add how soon to act, but it must never lose it.
static URGENT: LazyLock<Idea> = LazyLock::new(|| {
    Idea::exact(
        r"\b(?:right away|right now|immediately)\b",
        // "Cuanto antes de" can be "before".
        r"\b(?:de inmediato|inmediatamente|inmediat[oa]s?|enseguida|en seguida|ahora mismo)\b|\bcuanto antes(?P<after>$|[^\w ]| (?:si|cuando|al?|en|con|para|o|y)\b)",
    )
});

/// Where a new part of the text starts: a sentence, a bullet, a "but" or a "then", or an "and" or an
/// "or" before a common way to get help. Other instructions do not start a new part.
static NEXT_HELP: LazyLock<Idea> = LazyLock::new(|| {
    Idea::exact(
        r"[.;!?•]|\b(?:but|then)\b|\b(?:and|or) (?:call|tell|go|come|get|seek|see|contact|notify)\b",
        r"[.;!?•]|\b(?:pero|luego|entonces|después,)|\b(?:y|o) (?:ll[aá]m\w*|d[ií]ga\w*|vaya|acuda|venga|regrese|busque|pida|vea|consulte|av[ií]s\w*|inform\w*|comuníquese|contacte|notifique)\b",
    )
});

/// Pairs of phrases that mean the same, but have a word that looks like something else to the checks
/// below. For example, "let it dry" is "déjela secar", and "deje" also means "stop". `set_aside`
/// hides these words. "Before" and "after" are the parts of the phrase that the checks still see.
///
/// Every entry hides a word from all the later checks. A new entry needs a test with the order of two
/// steps swapped, and a test with two instructions where only one has the word.
static LOOKALIKES: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        // "Over" is also a limit.
        (
            r"over(?P<after> (?:(?:the|your) (?:[a-z]+ )?(?:wound|incision|stitches|skin|area|site|bandage|dressing|eyes?)|part of))",
            r"sobre(?P<after> (?:el|la|los|las|su|sus|parte))",
        ),
        (r"all over", r"(?:por|en) todo (?:el|su) cuerpo"),
        // "Deje" is also "stop". "Deje de" always is, so it is not here.
        (r"let|lets|letting", r"d[eé]j[ae]\w*(?P<after> (?:que|\w+[aei]r))"),
        // "Sin" is also "without". The noun is here so that the "no" cannot move to another one.
        (r"no ketones", r"sin (?:cetonas|cuerpos cetónicos)"),
        (r"no growth", r"sin crecimiento"),
        // "Cap" is also a capsule.
        (
            r"(?:catheter|loose|loose or cracked) caps?",
            r"tapas?|tapón|tapones",
        ),
        // "Drops" are also medicine.
        (
            r"(?P<before>(?:sugar|glucose|pressure|rate|pulse|level|temperature) )drops",
            r"(?P<before>(?:azúcar|glucosa|presión|pulso|nivel|temperatura)(?: arterial| (?:en|de) (?:la )?(?:sangre|oxígeno|azúcar))? )(?:baj[ae]|cae|caiga|disminuy[ae]|desciend[ae])|(?:baj[ae]|cae|caiga)(?P<after> (?:el|la|su) (?:azúcar|glucosa|presión|pulso|nivel|temperatura))",
        ),
        // "Antes" is also "before".
        (
            r"(?P<before>or )(?:sooner|earlier)(?P<after> (?:if|when))",
            r"(?P<before>o )antes(?P<after> (?:si|cuando))",
        ),
        // The check for "than" only knows "más de".
        (
            r"(?P<before>(?:more|less) [a-z]+ )than usual",
            r"(?P<before>(?:más|menos) \w+ )(?:de lo (?:habitual|normal|usual)|que de costumbre|que lo habitual)",
        ),
        // "Doble" is also "double", and "medias" is also "half".
        (
            r"bend|kinked",
            r"se doble|doble (?:el|la|los|las|su|sus) (?:rodillas?|piernas?|brazos?|codos?|cintura|espalda|cuello|tubo|catéter)",
        ),
        (
            r"stockings",
            r"medias (?:de (?:compresión|presión)|compresivas|elásticas)",
        ),
        // "Keep" is also an instruction for a second medicine.
        (
            r"keep(?P<after> (?:[a-z]+ )?(?:fluids|liquids|food|water|anything) down)",
            r"reten\w+(?P<after> (?:los |la |el )?(?:líquidos|comida|alimentos|agua|nada))",
        ),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});
/// "No se doble" is "do not bend", but "no se doble la dosis" is about a double dose. `lock` leaves a
/// source with "double" in English, so this is always wrong.
static DOUBLE_DOSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bdoble (?:(?:el|la|los|las|su|sus|de) )*(?:dosis|cantidad|medic\w+|pastillas?|tabletas?|cápsulas?|gotas?|unidades|\{)").unwrap()
});
/// This one is apart because "leave it on, then take it off" could come back in the wrong order.
static LEAVE_ON: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"leave(?P<after> (?:[^ .,;{}]+ ){1,5}?(?:on|in place))",
        r"d[eé]j[ae]\w*(?P<after> (?:(?:el|la|los|las|su|sus) (?:[^ .,;{}]+ ){1,4}?)?(?:puest[oa]s?|en su (?:lugar|sitio)))",
    )
});
static TAKE_OFF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:tak\w+ [^.;]*\boff|remov\w+)\b").unwrap());

/// Common English words that Spanish does not have. "No", "a", "me", "he", "once", and "has" are left
/// out, because they are words in both languages.
static ENGLISH_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:the|you|your|please|with|would|this|that|these|is|are|was|were|have|will|should|if|when|until|not|it|for|of|and)\b").unwrap()
});
/// Words and short names of tests that are the same in both languages, so a copy of them is fine.
static SAME_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:hospital|total|normal|final|general|control|panel|oral|renal|viral|no|[a-z]|BUN|WBC|RBC|MCV|MCH|MCHC|RDW|MPV|HDL|LDL|VLDL|TSH|ALT|AST|ALP|GGT|INR|PTT|PSA|CRP|eGFR|CO|pH|mmHg|bpm|fL|pg)$").unwrap()
});
/// A line that starts with a title is a name.
static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:Dr|Dra|Mr|Mrs|Ms)\b").unwrap());
static SPANISH_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:el|la|los|las|un|una|unos|unas|de|del|al|y|e|o|u|ni|en|con|sin|por|para|su|sus|que|qué|se|si|lo|le|les|es|son|fue|está|están|tiene|usted|este|esta|estos|estas|como|cuando|más|muy|desde|hasta|durante|antes|después|luego|pero|mientras|aunque|cada)\b").unwrap()
});
/// An answer with this many words or fewer can be Spanish without a word from `SPANISH_WORDS`, such
/// as "Conteo sanguíneo completo".
const FEW_WORDS: usize = 6;

/// The second pattern has what a model says about its task, in either language. The first pattern
/// must be in the source to allow it.
static TASK_TALK: LazyLock<Vec<(Regex, Regex)>> = LazyLock::new(|| {
    let words = |pattern: &str| Regex::new(&format!(r"(?i)\b(?:{pattern})\b")).unwrap();
    [
        (
            r"translat\w*|interpret\w*",
            r"translat\w*|traducci[oó]n\w*|traduc\w*|traduzc\w*",
        ),
        (
            r"sorry|apolog\w*|regret\w*|unfortunately",
            r"sorry|apologi\w*|lo siento|lamento|disculp\w*|perdón",
        ),
        (
            r"here|this is|these are",
            r"here(?: is| are|['’]s)|aquí (?:está|están|tiene|va)",
        ),
        (
            r"models?|assistants?|artificial|AI",
            r"as an? (?:AI|model|language model|assistant)|(?:language|AI) model|como (?:un |una )?(?:modelo|asistente|IA|inteligencia)|modelo de lenguaje",
        ),
        (
            r"text|texts|English|Spanish|language",
            r"(?:English|Spanish|the) text|(?:el|un|este|su) texto|(?:en|al|del) (?:inglés|español)",
        ),
        (
            r"I|my|me|we|our|us",
            r"I(?: am| can| cannot| will|['’]\w+)|puedo|estoy|soy",
        ),
    ]
    .map(|(source, rewrite)| (words(source), words(rewrite)))
    .into()
});

/// The same for a remark at the start, such as "Nota:".
static REMARKS: LazyLock<Vec<(Regex, Regex)>> = LazyLock::new(|| {
    let words = |pattern: &str| Regex::new(&format!(r"(?i)\b(?:{pattern})\b")).unwrap();
    let start = |pattern: &str| Regex::new(&format!(r"(?i)^\W*(?:{pattern})\W*[:,.!]")).unwrap();
    [
        (
            "clear|sure|certainly|of course",
            "claro|por supuesto|sure|certainly|of course",
        ),
        ("notes?", "notas?|notes?"),
        (
            "Spanish|English|answers?|response",
            "Spanish|English|español|inglés|respuesta|answer",
        ),
    ]
    .map(|(source, rewrite)| (words(source), start(rewrite)))
    .into()
});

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
        // "Wear it during the day and take it off at night" must not turn around.
        (
            "(?:during|for) the day|daytime",
            "(?:durante|por) el día|de día",
        ),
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

/// If the source has one of these limits or conditions, the rewrite must have it too. A limit next
/// to a number is part of the value, so these are the other ones, such as "at least a week".
static CONDITIONS: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        ("at least", "al menos|por lo menos|como mínimo|mínimo"),
        ("up to|at most", "hasta|máximo"),
        ("until", "hasta"),
        (
            "limit\\w*",
            "l[ií]mit\\w*|reduzc?\\w*|restrin\\w*|menos|poc[oa]s?",
        ),
        ("each|every", "cada|tod[oa]s"),
        ("all over", "tod[oa]s?"),
        ("if", "si|en caso|cuando"),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// The rewrite must have this at least as often as the source.
static CONTINUE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"continu\w*",
        r"contin\w*|s[ií]g[au]\w*|persist\w*|mant[eé]n\w*",
    )
});

/// Words that judge a result. The rewrite can have one only if the source has one like it, so that
/// "above the reference range" does not become "above the normal range".
static JUDGMENTS: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        ("normal\\w*|regular\\w*|usual\\w*|typical\\w*", "normal\\w*"),
        ("abnormal\\w*|unusual\\w*", "anormal\\w*|anómal\\w*"),
        (
            "health\\w*|ideal\\w*|adequate\\w*|proper\\w*|appropriate\\w*|enough|right|target|goal",
            "saludable\\w*|ideal\\w*|adecuad\\w*",
        ),
        (
            "danger\\w*|serious\\w*|severe\\w*|bad\\w*|worse|critical\\w*",
            "peligr\\w*|grave\\w*|crític\\w*",
        ),
        ("concern\\w*|worr\\w*", "preocup\\w*"),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// Mistakes that a model made in a warning. The rewrite can have the second phrase only if the source
/// has the first one.
static MISTAKES: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        // "Llene la clínica" is "fill the clinic", and "llamé" is "I called".
        (
            "fill\\w*|full\\w*|refill\\w*|complete\\w*|pack\\w*",
            "llen[aeo]\\w*",
        ),
        ("called", "llamé"),
        // The life of another person.
        ("(?:his|her|their|someone's) life", "quitarles? la vida"),
        (
            "backwards?|the back|(?:lean|tilt|bend|fall|step|push|pull)\\w* (?:[a-z]+ ){0,2}back",
            "hacia atrás",
        ),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});

/// What an amount can measure. A limit on sodium is not a limit on salt, so if one side has one of
/// these, the other side must have it too.
static SUBSTANCES: LazyLock<Vec<Idea>> = LazyLock::new(|| {
    [
        ("sodium", "sodio"),
        ("salt|salts|salty|salted", "sal|sales|salad[oa]s?"),
        ("potassium", "potasio"),
        ("calcium", "calcio"),
        ("iron", "hierro"),
        ("sugars?|glucose", "azúcar|azúcares|glucosa|glucemia"),
        ("protein|proteins", "proteínas?"),
        ("caffeine", "cafeína"),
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
            "than|over|above|below|under|at least|at most|up to|until",
            "(?:más|menos) de|(?:mayor|menor|superior|inferior) (?:de|a|que)|al menos|por lo menos|(?:como )?(?:máximo|mínimo)|hasta|encima|debajo",
        ),
        (
            "or (?:more|less|fewer|higher|greater|lower|longer|shorter|above|below|over|under)",
            "o (?:más|menos|mayor|menor|superior|inferior)",
        ),
    ]
    .map(|(english, spanish)| Idea::new(english, spanish))
    .into()
});
static EVEN_IF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\beven if\b").unwrap());

/// Verbs and words that can end a "do not take" or a "stop" that covers two medicines.
static TAKE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"tak\w+|us[ei]\w*|continu\w*|keep\w*|resum\w*|start\w*|restart\w*|begin\w*|switch\w*|chang\w*|go(?:ing)? back|try|trying|replac\w*|add\w*|but|instead",
        r"t[oó]m[ae]\w*|[uú]s[ae]\w*|util[ií][cz]\w*|contin\w+|s[ií]g[au]\w*|rean[uú]d\w*|rein[ií]ci\w*|empi[eé]\w*|empez\w*|comi[eé]n[cz]\w*|comenz\w*|in[ií]ci\w*|vu[eé]lv\w*|c[aá]mbi\w*|pru[eé]be\w*|probar|reempl[aá][cz]\w*|sustit[uú]\w*|agreg\w*|agrég\w*|añ[aá]d\w*|pero|sino",
    )
});
static OR: LazyLock<Idea> = LazyLock::new(|| Idea::new("or|nor", "o|u|ni"));

/// The rewrite must have these in the same order as the source.
static LESS: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        "less|below|under|lower|fewer|shorter",
        "más (?:baj|cort|pequeñ)[oa]s?|menos|menor|menores|inferior|debajo|baj[oa]s?",
    )
});
static MORE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        "more|over|above|higher|greater|longer",
        "más(?: (?:alt[oa]s?|arriba|tiempo))?|mayor|mayores|superior|encima|arriba|sobre",
    )
});

/// The source and the rewrite must not say opposite things.
static INCREASE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        "increas\\w*|rais\\w*|gain\\w*|go(?:es)? up",
        "aument\\w*|sub[aei]\\w*|increment\\w*",
    )
});
static WORSE: LazyLock<Idea> = LazyLock::new(|| Idea::new("worse\\w*", "peor\\w*|empeor\\w*"));
static BETTER: LazyLock<Idea> = LazyLock::new(|| Idea::new("better|improv\\w*", "mejor\\w*"));
static DECREASE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        "decreas\\w*|reduc\\w*|lose|losing|go(?:es)? down",
        "reduc\\w*|reduzc\\w*|dismin\\w*|baj[ae]\\w*|pierd\\w*|perd\\w*",
    )
});

/// Directly before a number, these would change it. In the source they are part of the value.
static LIMIT_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:más|menos)(?: (?:alt|baj|larg|cort|pesad)[oa]s?)?|mayor(?:es)?|menor(?:es)?|superior(?:es)?|inferior(?:es)?|encima|debajo|máximo|mínimo)(?: (?:del?|a|que))? $").unwrap()
});

/// Directly before a value, these show whether it is how long or when.
static HOW_LONG: LazyLock<Idea> = LazyLock::new(|| {
    Idea::exact(
        r"\bfor(?: the (?:next|first|last))? $",
        r"\b(?:por|durante)(?: l[oa]s(?: (?:próxim|primer|últim)[oa]s)?)? $",
    )
});
static WHEN: LazyLock<Idea> = LazyLock::new(|| {
    Idea::exact(
        r"\b(?:in|within)(?: the (?:next|first|last))? $",
        r"\b(?:en|dentro de|a|cada)(?: l[oa]s(?: (?:próxim|primer|últim)[oa]s)?)? $",
    )
});

/// Directly before an amount. "Increase the dose to 20 mg" must not become "increase it by 20 mg".
static TO: LazyLock<Idea> =
    LazyLock::new(|| Idea::exact(r"\bto $", r"\b(?:al?|hasta)(?: las?)? $"));
/// "Up to 20 mg" is one value, so "to" is inside it.
static UP_TO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^up to\b").unwrap());
static IN_OR_BY: LazyLock<Idea> =
    LazyLock::new(|| Idea::exact(r"\b(?:in|by) $", r"\b(?:en|por) $"));
static BY: LazyLock<Idea> = LazyLock::new(|| Idea::exact(r"\bby $", r"\ben $"));
/// "By 8 PM" is when, not how much.
static CLOCK_TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\d:\d|\d ?[ap]\.?m\b").unwrap());

/// "5 days to 7 days" must stay a range.
static ONLY_TO: LazyLock<Idea> =
    LazyLock::new(|| Idea::exact(r"^(?: \w+)? to(?: the)? $", r"^(?: \w+)? al?(?: \w+)? $"));

/// A condition goes from its first word to the next comma or the end of the sentence.
static CONDITION: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"(?:if|unless|when|while|although|though)\b[^,.;!?]*",
        r"(?:si|a menos que|a no ser que|salvo|excepto|cuando|mientras|en caso|aunque|aun|incluso)\b[^,.;!?]*",
    )
});
static NEW_CLAUSE: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"but|however|then",
        r"pero|sino|sin embargo|y luego|luego|entonces|y después",
    )
});
static NEXT_WORDS: LazyLock<Idea> =
    LazyLock::new(|| Idea::new("and|or|until|because", "y|e|o|u|hasta|porque"));
static AND: LazyLock<Idea> = LazyLock::new(|| Idea::new("and", "y|e"));
static AND_NOT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\by (?:no|evite|tampoco|nunca)\b").unwrap());
/// "No tome ninguna" is one "not", although it has two words for it.
static NO_NONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bning[uú]n\w*").unwrap());

/// Phrases with "menos" or "longer" that do not compare amounts.
static NOT_A_COMPARISON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:a menos que|al menos|por lo menos|no longer)\b").unwrap()
});

static NOT: LazyLock<Idea> = LazyLock::new(|| {
    Idea::new(
        r"not|no|never|avoid|cannot|nor|\w+n['’]t",
        r"no|nunca|jamás|ni|tampoco|evit[ae]n?|evitar|absténgase|prohibido|ningun[oa]?|ningún",
    )
});
static NOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:ni|nor)\b").unwrap());
static WITHOUT: LazyLock<Idea> = LazyLock::new(|| Idea::new("without", "sin"));

const STOP_ENGLISH: &str = r"stop\w*|discontinu\w*|skip\w*|miss(?:es|ed)?";
const STOP_SPANISH: &str = r"d[eé]j[ae]\w*|suspend\w*|par(?:e|en|ar)|deti[ae]\w*|det[eé]n\w*|interrump\w*|ces[ae]\w*|s[aá]lt[ae]\w*|omit\w*";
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
    check_text(segment, rewrite, language)?;
    check_items(segment, rewrite, language)
}

/// Checks the items of a list one by one, and the line above them. In the whole list, a "not" could
/// move to another item, and an item without a value could be missing.
fn check_items(
    segment: &LockedSegment,
    rewrite: &str,
    language: Language,
) -> Result<(), Rejection> {
    let items = |text: &str| -> Vec<String> {
        let items = text.split('•').map(str::trim);
        items.map(str::to_string).collect()
    };
    let (source, written) = (items(segment.text_for_model()), items(rewrite));
    if source.len() != written.len() {
        return Err(Rejection::Items);
    }
    if source.len() == 1 {
        return Ok(());
    }
    // The model wrote one item twice, so another one is missing.
    let letters = |item: &String| -> String {
        let letters = item.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let is_repeated = |items: &[String], index: usize| {
        let mut earlier = items[..index].iter();
        earlier.any(|item| letters(item) == letters(&items[index]))
    };
    if (1..source.len()).any(|index| is_repeated(&written, index) && !is_repeated(&source, index)) {
        return Err(Rejection::Items);
    }
    let mut values_before = 0;
    for (index, (source, written)) in source.iter().zip(&written).enumerate() {
        // A list can start with its first bullet.
        if index == 0 && source.is_empty() && written.is_empty() {
            continue;
        }
        if source.is_empty() {
            return Err(Rejection::Items);
        }
        let item = segment.part(source, values_before);
        check_text(&item, &renumber(written, values_before), language)?;
        values_before += item.values.len();
    }
    Ok(())
}

/// Counts the placeholders from 1 again, after a number of values that belong to other items.
pub(crate) fn renumber(text: &str, values_before: usize) -> String {
    let renumbered = PLACEHOLDER.replace_all(text, |found: &Captures| {
        let number: usize = found[0].trim_matches(['{', '}']).parse().unwrap_or(0);
        // A value of an earlier item gets a number that no item has.
        format!("{{{}}}", number.saturating_sub(values_before))
    });
    renumbered.into_owned()
}

fn check_text(segment: &LockedSegment, rewrite: &str, language: Language) -> Result<(), Rejection> {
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

    if talks_about_the_task(source, rewrite) {
        return Err(Rejection::AboutTheTask);
    }
    if language == Language::Spanish && !is_spanish(source, rewrite) {
        return Err(Rejection::WrongLanguage);
    }

    if DOUBLE_DOSE.is_match(rewrite) {
        return Err(Rejection::NewNumber);
    }
    if loses_urgency(source, rewrite, language) {
        return Err(Rejection::ChangedDetail);
    }
    let model_text = rewrite;
    let (source, rewrite) = &set_aside(source, rewrite, language);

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
        || adds(&JUDGMENTS, source, &written, language)
        || adds(&MISTAKES, source, &written, language)
        || differs(&SUBSTANCES, source, &written, language)
        || changes_a_link(source, rewrite, language)
        || changes_a_comparison(source, &written, language)
        || changes_what_a_value_means(segment, model_text, language)
        || changes_a_unit(segment, model_text)
    {
        return Err(Rejection::ChangedDetail);
    }
    if changes_a_negation(source, rewrite, language) {
        return Err(Rejection::Negation);
    }
    Ok(())
}

/// "Right away" must stay. If both texts have as many parts, it must also stay in the same part. If
/// not, only the total counts, so "right away" can still move. It can also move inside one part.
fn loses_urgency(source: &str, rewrite: &str, language: Language) -> bool {
    let count = |text: &str, language: Language| -> Vec<usize> {
        let parts = NEXT_HELP.pattern(language).split(text);
        parts
            .filter(|part| part.contains(char::is_alphabetic))
            .map(|part| URGENT.count(part, language))
            .collect()
    };
    let expected = count(source, Language::English);
    let found = count(rewrite, language);
    if expected.len() == found.len() {
        expected.iter().zip(&found).any(|(old, new)| new < old)
    } else {
        found.iter().sum::<usize>() < expected.iter().sum()
    }
}

/// Hides the lookalikes in both texts, so that the other checks do not misread them. Both texts must
/// have the pair after the same number of values and the same number of words such as "but" or "then".
/// If not, the words stay. "Right away" does not need this, because `loses_urgency` checked it.
fn set_aside(source: &str, rewrite: &str, language: Language) -> (String, String) {
    let english = Language::English;
    let hide = |idea: &Idea, text: &str, language: Language| {
        let hidden = idea
            .pattern(language)
            .replace_all(text, "${before}x${after}");
        hidden.into_owned()
    };
    let places = |idea: &Idea, text: &str, language: Language| -> Vec<(usize, usize)> {
        let found = idea.pattern(language).find_iter(text);
        found
            .map(|place| {
                let before = &text[..place.start()];
                let values = PLACEHOLDER.find_iter(before).count();
                (values, NEW_CLAUSE.count(before, language))
            })
            .collect()
    };

    let (mut source, mut rewrite) = (source.to_string(), rewrite.to_string());
    // The "right" in "right away" is not a side.
    if URGENT.is_in(&source, english) {
        source = hide(&URGENT, &source, english);
        rewrite = hide(&URGENT, &rewrite, language);
    }
    let leave_on = (!TAKE_OFF.is_match(&source)).then_some(&*LEAVE_ON);
    for idea in LOOKALIKES.iter().chain(leave_on) {
        if places(idea, &source, english) == places(idea, &rewrite, language) {
            source = hide(idea, &source, english);
            rewrite = hide(idea, &rewrite, language);
        }
    }
    (source, rewrite)
}

fn sentences(text: &str) -> usize {
    let ends = text
        .split_whitespace()
        .filter(|word| word.ends_with(['.', '!', '?', ';']))
        .count();
    ends + usize::from(!text.trim_end().ends_with(['.', '!', '?', ';']))
}

fn talks_about_the_task(source: &str, rewrite: &str) -> bool {
    TASK_TALK
        .iter()
        .chain(REMARKS.iter())
        .any(|(allowed, talk)| talk.is_match(rewrite) && !allowed.is_match(source))
}

/// Short lines have few common words, so this only refuses clear cases.
fn is_spanish(source: &str, rewrite: &str) -> bool {
    if ENGLISH_WORDS.is_match(rewrite) {
        return false;
    }
    let words = |text| -> Vec<String> {
        let text = PLACEHOLDER.replace_all(text, " ");
        let words = text.split(|c: char| !c.is_alphabetic());
        words
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (source_words, rewrite_words) = (words(source), words(rewrite));
    let lower = |words: &[String]| words.join(" ").to_lowercase();
    if lower(&source_words) == lower(&rewrite_words) {
        let is_name = TITLE.is_match(source)
            && source_words
                .iter()
                .all(|word| word.starts_with(char::is_uppercase));
        return is_name || source_words.iter().all(|word| SAME_WORDS.is_match(word));
    }
    // Names of people and places stay the same, so they say nothing about the language.
    let is_name =
        |word: &String| word.starts_with(char::is_uppercase) && source_words.contains(word);
    let count = rewrite_words.iter().filter(|word| !is_name(word)).count();
    count <= FEW_WORDS || SPANISH_WORDS.is_match(rewrite)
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
        .filter(|(_, value)| value.is_bare_number)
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

fn changes_a_comparison(source: &str, written: &str, language: Language) -> bool {
    let english = Language::English;
    let written = NOT_A_COMPARISON.replace_all(written, "");
    let order = |text: &str, language: Language| {
        let places = |idea: &Idea| -> Vec<(usize, usize)> {
            let found = idea.pattern(language).find_iter(text);
            found.map(|place| (place.start(), place.end())).collect()
        };
        let less = places(&LESS);
        // "Más bajo" is only "less".
        let mut found: Vec<(usize, bool)> = places(&MORE)
            .into_iter()
            .filter(|(start, _)| !less.iter().any(|(from, to)| from <= start && start < to))
            .map(|(start, _)| (start, true))
            .collect();
        found.extend(less.iter().map(|(start, _)| (*start, false)));
        found.sort();
        found.into_iter().map(|(_, more)| more).collect::<Vec<_>>()
    };
    let expected = order(&NOT_A_COMPARISON.replace_all(source, ""), english);
    let flipped = |one: &Idea, other: &Idea| {
        one.is_in(source, english)
            && !other.is_in(source, english)
            && other.is_in(&written, language)
            && !one.is_in(&written, language)
    };
    (!expected.is_empty() && expected != order(&written, language))
        || flipped(&INCREASE, &DECREASE)
        || flipped(&DECREASE, &INCREASE)
        || flipped(&WORSE, &BETTER)
        || flipped(&BETTER, &WORSE)
}

/// "For 5 days" must not become "in 5 days", "every 6 hours" must not become "for 6 hours", and
/// nothing may add "more than" to a number.
fn changes_what_a_value_means(segment: &LockedSegment, rewrite: &str, language: Language) -> bool {
    let source = PLACEHOLDER.split(segment.text_for_model());
    let rewrite = PLACEHOLDER.split(rewrite);
    let role = |stretch: &str, language: Language| {
        let is_how_long = HOW_LONG.is_in(stretch, language);
        (is_how_long, !is_how_long && WHEN.is_in(stretch, language))
    };
    let nothing = (false, false);
    source
        .zip(rewrite)
        .zip(&segment.values)
        .any(|((source, written), value)| {
            let (expected, found) = (role(source, Language::English), role(written, language));
            let changes_role = expected != found && found != nothing;
            let adds_in = IN_OR_BY.is_in(written, language)
                && !IN_OR_BY.is_in(source, Language::English)
                && !HOW_LONG.is_in(source, Language::English);
            let loses = |idea: &Idea| {
                idea.is_in(source, Language::English) && !idea.is_in(written, language)
            };
            (value.is_term && changes_role)
                || (value.is_number && changes_role && expected != nothing)
                || (value.is_number && LIMIT_BEFORE.is_match(written))
                || (UP_TO.is_match(&value.source) && adds_in)
                || ((value.is_number || value.is_term) && loses(&TO))
                || (value.is_number && !CLOCK_TIME.is_match(&value.source) && loses(&BY))
        })
}

/// `lock` hides most units. The rewrite must copy the other ones exactly, so that "mIU/L" does not
/// become "UI/L", which is 1,000 times larger. Units with a slash must be the same in the whole
/// segment, in order. A unit without a slash must stay after its value.
fn changes_a_unit(segment: &LockedSegment, rewrite: &str) -> bool {
    let source = segment.text_for_model();
    let units = |text| VISIBLE_UNIT.find_iter(text).map(|unit| unit.as_str());
    if !units(source).eq(units(rewrite)) {
        return true;
    }
    // The text before the first value has no value before it.
    let source = PLACEHOLDER.split(source).skip(1);
    let rewrite = PLACEHOLDER.split(rewrite).skip(1);
    source.zip(rewrite).any(|(source, written)| {
        UNIT_AFTER_VALUE.captures(source).is_some_and(|found| {
            let written =
                format!("{written} ").replace(['.', ',', ';', ':', '(', ')', '[', ']'], " ");
            !written.contains(&format!(" {} ", &found["unit"]))
        })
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
    let loses_continue = CONTINUE.count(source, english) > CONTINUE.count(written, language);
    is_lost || loses_continue || differs(&SHARED_CONDITIONS, source, written, language)
}

fn adds(ideas: &[Idea], source: &str, written: &str, language: Language) -> bool {
    ideas
        .iter()
        .any(|idea| idea.is_in(written, language) && !idea.is_in(source, Language::English))
}

fn differs(ideas: &[Idea], source: &str, written: &str, language: Language) -> bool {
    ideas
        .iter()
        .any(|idea| idea.is_in(source, Language::English) != idea.is_in(written, language))
}

/// "Or" must stay "or", "1 tablet to 2 tablets" must stay a range, and "do not take A or B" must not
/// become "do not take A but take B".
fn changes_a_link(source: &str, rewrite: &str, language: Language) -> bool {
    let english = Language::English;
    let can_end = NOT.is_in(source, english) || STOP.is_in(source, english);
    let source: Vec<&str> = PLACEHOLDER.split(source).collect();
    let rewrite: Vec<&str> = PLACEHOLDER.split(rewrite).collect();
    let last = source.len() - 1;
    let mut stretches = source.iter().zip(&rewrite).enumerate();
    stretches.any(|(index, (source, written))| {
        let (had_or, has_or) = (OR.is_in(source, english), OR.is_in(written, language));
        if index > 0 && index < last {
            let loses_to = ONLY_TO.is_in(source, english) && !ONLY_TO.is_in(written, language);
            if had_or != has_or || loses_to {
                return true;
            }
        }
        // "No driving or alcohol" can become "no maneje y no beba alcohol".
        let changes_or = has_or != had_or && !(had_or && can_end);
        // "Stop A and start B" must not become "stop A and B".
        let changes_take =
            index > 0 && can_end && TAKE.is_in(written, language) != TAKE.is_in(source, english);
        changes_or || changes_take
    })
}

/// Compares each stretch of text between two values, so that "take aspirin but do not take
/// ibuprofen" cannot become "do not take aspirin but take ibuprofen".
fn changes_a_negation(source: &str, rewrite: &str, language: Language) -> bool {
    let english = Language::English;
    // "Do not take A or B" can become "No tome A ni B", so "ni" may appear after a "not".
    let without_nor = NOR.replace_all(rewrite, "");
    let same = PLACEHOLDER
        .split(source)
        .map(|stretch| negations(stretch, english))
        .eq(PLACEHOLDER
            .split(&without_nor)
            .map(|stretch| negations(stretch, language)));
    if !same || clauses(source, english) != clauses(&without_nor, language) {
        return true;
    }
    let expected = NOT.count(source, english);
    let has_or = OR.is_in(source, english);
    // "Do not eat or drink" must not become "no coma y beba", which can mean "do not eat, and drink".
    let and_do = expected > 0
        && has_or
        && !AND.is_in(source, english)
        && AND.is_in(&AND_NOT.replace_all(rewrite, ""), language);
    // Only a list with "or" can repeat the "not".
    let adds_not = !has_or && NOT.count(&NO_NONE.replace_all(rewrite, ""), language) > expected;
    and_do || adds_not || NOT.count(rewrite, language) < expected
}

/// Whether the text has a "not", a "without", a "do not stop", and a "stop".
fn negations(text: &str, language: Language) -> [bool; 4] {
    let not_stop = NOT_STOP.count(text, language);
    [
        NOT.is_in(text, language),
        WITHOUT.is_in(text, language),
        not_stop > 0,
        STOP.count(text, language) > not_stop,
    ]
}

/// The negations in the first words of a clause, and in all of it.
type Clause = [[bool; 4]; 2];

/// Where the negations are, in each condition and in each other clause. The rewrite can move a
/// condition to the front, but "if you have bleeding, do not take it" cannot become "if you do not
/// have bleeding, take it".
fn clauses(text: &str, language: Language) -> Option<[Vec<Clause>; 2]> {
    // Without a negation there is nothing to move, so the clauses do not have to match.
    if negations(text, language) == [false; 4] {
        return None;
    }
    let has_words = |part: &&str| part.contains(char::is_alphabetic);
    let read = |clause: &str| {
        let words = NEXT_WORDS.pattern(language).replace_all(clause, ",");
        let start = words.split([',', ':']).find(has_words).unwrap_or_default();
        [negations(start, language), negations(clause, language)]
    };
    let conditions = CONDITION.pattern(language).find_iter(text);
    let rest = CONDITION.pattern(language).replace_all(text, "");
    let rest = NEW_CLAUSE.pattern(language).replace_all(&rest, ".");
    let rest = rest.split(['.', ';', '!', '?']).filter(has_words);
    Some([
        conditions.map(|found| read(found.as_str())).collect(),
        rest.map(read).collect(),
    ])
}
