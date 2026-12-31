//! The regular expressions that find values and risky phrases. All of them ignore case.

use std::sync::LazyLock;

use regex::Regex;

use crate::glossary;

pub type Pattern = LazyLock<Regex>;

pub fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).unwrap()
}

pub fn either<'a>(choices: impl Iterator<Item = &'a str>) -> String {
    choices.collect::<Vec<_>>().join("|")
}

pub static PLACEHOLDER: Pattern = LazyLock::new(|| pattern(r"\{(\d+)\}"));

const DATE: &str = r"\b\d{1,2}[/-]\d{1,2}[/-](?:\d{4}|\d{2})\b";
pub static DATE_ORDER: Pattern = LazyLock::new(|| pattern(r"^(\d+)[/-](\d+)[/-](\d+)$"));

/// "5/6" without a unit could be a date, a score, or a fraction, also inside "3/4–3/5".
pub static UNCLEAR_SLASH: Pattern = LazyLock::new(|| {
    pattern(r"(?:^|[-–—:^] ?|[a-z] )\d{1,2} ?/ ?\d{1,2}(?:$| ?[-–—:^]| (?:to|or|and)\b)")
});

/// A date inside an amount, as in "between 3/1/2026 and 3/5/2026", would lose its explanation. A
/// dash after a range can start the dose, as in "151 to 200 - 2 units".
pub static NOT_ONE_AMOUNT: Pattern =
    LazyLock::new(|| pattern(&format!(r"{DATE}|\b(?:to|or|and) .* [-–—] ")));

const DOSE_FORM: &str = "(?:tab|pill|cap|teaspoon|tsp|tablespoon|tbsp|cup|patch|dose|dropper|puff|spray|drop|lozenge|glass|packet)";

/// After "1/2", shows that it is an amount.
pub static FRACTION_OF_NEXT: Pattern =
    LazyLock::new(|| pattern(&format!("^ (?:of )?(?:(?:an?|the|your|each) )?{DOSE_FORM}")));

const MONTH: &str = r"(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|June?|July?|Aug(?:ust)?|Sept?(?:ember)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)\b\.?";

fn month_date() -> String {
    format!(
        r"\b(?:(?P<month_a>{MONTH}) (?P<day_a>\d{{1,2}})(?:st|nd|rd|th)?\b(?:,? (?P<year_a>\d{{4}})\b)?|(?P<day_b>\d{{1,2}})(?:st|nd|rd|th)? (?P<month_b>{MONTH})(?:,? (?P<year_b>\d{{4}})\b)?)"
    )
}
pub static MONTH_DATE: Pattern = LazyLock::new(|| pattern(&month_date()));

const UNIT: &str = r"(?:mg|mcg|µg|μg|ug|ng|pg|g|gm|kg|mL|dL|uL|µL|μL|L|cc|mEq|(?:mc|[mnpuµμ])mol|mOsm|[mkuµμ]?IU|[mkuµμ]?U|mm ?Hg|bpm|lbs?|oz|cm|mm|fL|sec|msec|(?-i:ms))";

/// What a lab unit can divide by: the "L" in mIU/L, the "uL" in K/uL, the "hpf" in 5/hpf, the "m2" in
/// kg/m2, and the "1.73 m2" in mL/min/1.73 m2. Not a time such as "hr", because "2 tabs/hr" is how
/// often, and Spanish must never show that without an explanation.
const DIVISOR: &str = r"(?:(?:(?:mc|[dmcnpfuµμ])?L|cc|cu ?mm|cmm|(?:mc|[kmnuµμ])?g|m?mol|[hl]pf|cm|CO|(?:1\.73 ?)?m\^?2|[cm]m\^?[23])\b|(?:1\.73 ?)?m²|[cm]m[²³])";

/// What can come before the slash: the "mIU" in mIU/L, or the "million cells" in million cells/mcL.
/// The short form cannot have an "x", because "2x" is how often.
const UNIT_TOP: &str = r"(?:(?:log(?:10)?|thousand|million) )?(?:[a-wyzµμ]{1,4}|mcmol|units?|cells?|copies|copy|thousand|million)";

/// More after a slash, as in 5 mg/5 mL, mL/min/1.73, and mcg/kg/min.
fn per() -> String {
    format!(r"(?: ?/ ?(?:[\d.]+ ?)?(?:{UNIT}|min|kg|hr|h)\b| ?/ ?[\d.]+)")
}

/// Any short unit with a slash, so that a unit does not need to be in a list. It matches "mIU/L",
/// "copies/mL", "/hpf", "mL/min/1.73 m2", and "ng/mL FEU", but not "and/or", "w/food", "tablet/day",
/// or "tabs/hr".
fn slash_unit() -> String {
    let per = per();
    format!(
        r"(?:(?:{UNIT_TOP})?/ ?{DIVISOR}(?: ?/ ?{DIVISOR}|{per})*|m?L/min ?/ ?{DIVISOR})(?: (?:FEU|DDU)\b)?"
    )
}

/// The "x10^3" in "4.2 x10^3/uL". Labs also write it as "10*3", "x10E3", "x10(3)", and "10³".
const POWER_OF_TEN: &str =
    r"(?:(?:[x×] ?10|\b10)(?:(?:\^|\*|E)\d{1,2}\b|[⁰¹²³⁴⁵⁶⁷⁸⁹]+)|[x×] ?10\(\d{1,2}\))";

/// A unit with a slash that `lock` left in the text, before or after its value: the "mIU/L" in
/// "TSH (mIU/L): 6.8", the "mg/dL" in "104 Abnormal High mg/dL", and the "mg / dL" in "104 H mg / dL".
/// Not "and/or" or "1 tablet/day".
pub static VISIBLE_UNIT: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"\b(?:(?:log|million) )?(?:(?:{UNIT}|K|M|cells?|copies) ?/ ?|[^ ,;:/()\[\]{{}}]+/ ?){DIVISOR}(?:/{DIVISOR})*|/ ?{DIVISOR}"
    ))
});

/// A unit without a slash that `lock` left in the text after a value: the "kPa" in "11.2 kPa" and in
/// "11.2 H kPa", and the "mm Hg" in "88 (L) mm Hg". An unknown unit has a small letter before a
/// capital one.
pub static UNIT_AFTER_VALUE: Pattern = LazyLock::new(|| {
    pattern(
        r"^ (?:\(?(?:HH?|LL?|A|High|Low)\)? )?(?P<unit>mm ?Hg|(?-i:[a-zµμ]{1,2}[A-Z][A-Za-z]?))(?:[^\w/]|$)",
    )
});

/// A number below zero, such as "-2.5". Only a real minus sign can have a space after it, because
/// "- 5 mg" can be an item of a list.
pub static NEGATIVE_NUMBER: Pattern =
    LazyLock::new(|| pattern(r"(?:^|[ (])(?:[-‐‑–—−]|− )\.?[\d½¼¾⅓⅔]"));

/// "Units/hr" and "U/kg/hr" are how often, in English words. The glossary does not explain them.
pub static UNITS_PER_TIME: Pattern = LazyLock::new(|| {
    pattern(r"(?:\b|\d)(?:units?|U)(?: ?/ ?[a-z]+)? ?/ ?(?:\d+ ?)?(?:min(?:ute)?|hr|h|hour)s?\b")
});

/// After a number, shows that it is an amount and not a day, as in "10 mg" and "2 tablets".
pub fn unit_next() -> String {
    format!(
        r" ?(?:{UNIT}|{DOSE_FORM}[a-z]*|units?|(?:second|minute|hour|day|week|month|year|time|step)s?)\b| ?%"
    )
}

/// "May" and "march" are also verbs, as in "Take 1 May repeat" and "DAY 3 MAY SHOWER". Beside a
/// number they are a month only with a year, or after a word such as "on" and before no unit.
pub fn is_clear_month(date: &str, before: &str, next: &str) -> bool {
    static MAY_OR_MARCH: Pattern = LazyLock::new(|| pattern(r"\b(?:may|mar|march)\b"));
    static YEAR: Pattern = LazyLock::new(|| pattern(r"\d{4}$"));
    static PROOF_BEFORE: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:(?:on|by|until|before|after|since|from|(?:mon|tues|wednes|thurs|fri|satur|sun)day,?) |date:? )$",
        )
    });
    static MORE_NEXT: Pattern = LazyLock::new(|| {
        pattern(&format!(
            r"^(?:[.:/–—-]\d| ?(?:[-–—]|to|or|and) \d|{})",
            unit_next()
        ))
    });
    static END_NEXT: Pattern = LazyLock::new(|| pattern(r"^(?:$|[.,;:)])"));
    if !MAY_OR_MARCH.is_match(date) {
        return true;
    }
    // "If it hurts after 2 May repeat."
    let is_day_first = date.starts_with(|c: char| c.is_ascii_digit());
    let has_proof = YEAR.is_match(date)
        || (PROOF_BEFORE.is_match(before) && (!is_day_first || END_NEXT.is_match(next)));
    has_proof && !MORE_NEXT.is_match(next)
}

/// "May" or "march" beside a number that is not part of a date, as in "12-May" and "May 5mg".
pub static MONTH_BEFORE_VALUE: Pattern =
    LazyLock::new(|| pattern(r"\b(?:may|mar|march)\b\.?[ /-]?\{(\d+)\}"));
pub static MONTH_AFTER_VALUE: Pattern =
    LazyLock::new(|| pattern(r"\{(\d+)\}(?: of)?[ /-]?(?:may|mar|march)\b"));
pub static STARTS_WITH_DIGIT: Pattern = LazyLock::new(|| pattern(r"^\d"));

/// Whether a value is only the start of a number, as in "Take12" before ".5 mg", "12" before ",5 mg",
/// and "Take1" before " 1/2". `next` is the text after the value.
pub fn is_part_of_number(value: &str, next: &str) -> bool {
    static MORE_NEXT: Pattern = LazyLock::new(|| pattern(r"^(?:[.,·∙]?\d|[½¼¾⅓⅔])"));
    // Not the start of a date, as in "PCV13 03/16/2026".
    static FRACTION_NEXT: Pattern =
        LazyLock::new(|| pattern(r"^ (?:\d{1,2} ?/ ?\d{1,2} ?(?:[^\d/ ]|$)|[½¼¾⅓⅔])"));
    // A word with no space before its number. Not "B12" or "D3", which are names.
    static WORD_AND_NUMBER: Pattern = LazyLock::new(|| pattern(r"^[a-z]{2,}\d+$"));
    value.ends_with(|c: char| c.is_ascii_digit())
        && (MORE_NEXT.is_match(next)
            || (WORD_AND_NUMBER.is_match(value) && FRACTION_NEXT.is_match(next)))
}

/// Whether the first number of "3 1/2" can belong to a name, as in "Tylenol #3 1/2 tablet",
/// "Omega-3 1/2 tablet", and "Humalog 50 1/2 tablet". Nobody takes 50 1/2 tablets.
pub fn can_start_in_name(value: &str, before: &str, next: &str) -> bool {
    static WHOLE_AND_FRACTION: Pattern =
        LazyLock::new(|| pattern(r"^(\d+)(?: (?:and )?\d ?/ ?\d| ?[½¼¾⅓⅔])"));
    static NAME_BEFORE: Pattern = LazyLock::new(|| pattern(r"(?:#|\bno\. ?|[a-z]-)$"));
    static FORM_NEXT: Pattern =
        LazyLock::new(|| pattern(r"^ ?(?:tab(?:let)?|pill|cap(?:sule|let)?)s?\b"));
    WHOLE_AND_FRACTION.captures(value).is_some_and(|found| {
        NAME_BEFORE.is_match(before) || (found[1].len() > 1 && FORM_NEXT.is_match(next))
    })
}

/// Whether "BID" can also be the end of the name Nitro-Bid, as in "NITRO BID" and "nitro bid". The
/// capitals of "nitro BID" show that it is not.
pub fn may_be_nitro_bid(value: &str, before: &str) -> bool {
    static NITRO_BEFORE: Pattern = LazyLock::new(|| pattern(r"\b(?:nitro|slo) $"));
    static BID: Pattern = LazyLock::new(|| pattern(r"^BID\b"));
    static BID_IN_CAPITALS: Pattern = LazyLock::new(|| pattern(r"^(?-i:BID)\b"));
    let has_clear_capitals = before.ends_with("o ") && BID_IN_CAPITALS.is_match(value);
    BID.is_match(value) && NITRO_BEFORE.is_match(before) && !has_clear_capitals
}

pub static ENDS_WITH_DIGIT: Pattern = LazyLock::new(|| pattern(r"\d(?:st|nd|rd|th)?$"));

/// A number, a fraction, a range, a time, or a reading such as 128/76, with its unit.
fn number() -> String {
    let fraction = "[½¼¾⅓⅔]";
    let one = format!(
        r"(?:\d+ (?:and )?\d ?/ ?\d{{1,2}}\b|\d+ ?{fraction}|{fraction}|\.?\d+(?:,\d{{3}})*(?:\.\d+)?)"
    );
    let per = per();
    let slash_unit = slash_unit();
    // A table can have the unit "x10^3/uL" alone, after a flag such as "H".
    let power = format!("{POWER_OF_TEN}(?: ?{slash_unit})?");
    format!(
        r"(?:{power}|(?:[<>≤≥] ?)?{one}(?:(?: ?[-–—/^] ?|:| : ){one})*(?: ?(?:[AP]M\b|[ap]\.m\.))?(?: ?(?:{power}|{slash_unit}|{UNIT}\b{per}*|%|° ?[FC]\b)|/{UNIT}\b|\w+|[ -]half\b)?)"
    )
}

/// Medicine names, with the words that tell two forms of one medicine apart.
fn drug() -> String {
    let names = either(include_str!("drugs.txt").split_whitespace());
    let forms = "tartrate|succinate|sodium|potassium|calcium|hydrochloride|HCl|mononitrate\
                 |dinitrate|glargine|lispro|aspart|ER|XR|XL|SR|CR|DR|EC|LA";
    // Nitro-Bid and Slo-Bid are medicines, and their "Bid" does not say "twice a day". In "nitro BID"
    // it does.
    format!(r"\b(?:(?:nitro|slo)-?bid|(?-i:Nitro|Slo) (?-i:Bid)|{names})(?:[ -](?:{forms}))*\b")
}

/// Also matches "twenty four" and "two and one half", which have no explanation, so that they are
/// never explained as two numbers.
fn number_word() -> String {
    let words = either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english));
    format!(r"\b(?:{words})(?:[ -](?:{words}))*\b(?: and (?:a|one)[ -]half\b)?")
}

fn english(list: &'static [(&str, &str)]) -> String {
    either(list.iter().map(|(english, _)| *english))
}

/// One number, a range such as "1 to 2" and "between 70 and 100", "2 or more", or a limit such as
/// "more than 2" and "below 70 or above 250". "Or" does not join two
/// numbers, because it can start another instruction, as in "if more than 150 or 12 units".
fn amount() -> String {
    let one = format!("(?:{}|{})", number(), number_word());
    let limit = format!(
        r"\b(?:{}|{})",
        english(glossary::LIMITS),
        english(glossary::POSITIONS)
    );
    let or_more = english(glossary::OR_MORE);
    format!(
        r"(?:{limit} {one}(?: or {limit} {one})?|\bbetween {one} and {one}|{one}(?: (?:to {one}|(?:{or_more})\b))?)"
    )
}

/// The parts of an amount that have an explanation. A limit has a space after it, so that the
/// "or above" in "100 or above" is not one.
pub static AMOUNT_PART: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"(?P<number>{})|(?P<word>{})|\b(?P<or>or )?(?P<limit>{}|{}) |\b(?P<or_more>{})\b|\b(?P<join>{})\b",
        number(),
        number_word(),
        english(glossary::LIMITS),
        english(glossary::POSITIONS),
        english(glossary::OR_MORE),
        english(glossary::JOINS),
    ))
});

/// "6", "4-6", "two", or "4 to 6". Not "twenty-four", which looks like a range.
fn count() -> String {
    let words = either(
        glossary::NUMBER_WORDS
            .iter()
            .map(|(english, _)| *english)
            .filter(|word| !word.contains("half")),
    );
    let one = format!(r"(?:\d+|(?:{words})\b)");
    format!(r"(?:\d+ ?[-–—] ?\d+|{one}(?: (?:to|or) {one})?)")
}

/// "Every 6 hours", "q6h", "3 times a day", and "3x weekly".
fn counted_terms() -> String {
    let count = count();
    let periods = either(glossary::PERIODS.iter().map(|period| period.pattern));
    let per = either(glossary::TIMES_PER.iter().map(|(english, _)| *english));
    format!(
        r"(?:q ?|every )(?P<every>{count}) ?(?P<period>{periods})\b|(?P<times>{count}) ?(?:x|times?) ?(?:(?:a|per|each|every)\b ?|/ ?)?(?P<per>{per})\b"
    )
}

/// Finds which entry of a glossary list a word belongs to.
pub fn is_word(word: &str, choices: &str) -> bool {
    pattern(&format!("^(?:{choices})$")).is_match(word)
}

fn terms() -> String {
    either(glossary::TERMS.iter().map(|term| term.pattern))
}

pub static VALUE: Pattern = LazyLock::new(|| {
    let counted = ["every", "period", "times", "per"]
        .iter()
        .fold(counted_terms(), |text, name| {
            text.replace(&format!("?P<{name}>"), "?:")
        });
    let term = format!("(?:{counted}|{})", terms());
    let limits = english(glossary::LIMITS);
    // The first alternative that matches wins, so the longer forms come first.
    // The last one is a word with a digit in it, such as SpO2 or x3, or a diagnosis code such as
    // E11.9. "x12.5" is not a code.
    pattern(&either(
        [
            r"(?P<po_box>\bP\.?O\.? Box\b)",
            &format!(r"(?:\b(?P<limit>{limits}) )?(?P<terms>\b{term}(?: {term})*)"),
            &format!("(?P<drug>{})", drug()),
            &format!(r"(?P<triple_dose>\b\d+/\d+/\d+ ?{UNIT}\b)"),
            &format!("(?P<date>{DATE})"),
            &format!("(?P<month_date>{})", month_date()),
            r"(?P<short_date>\b(?:0\d/\d{2}|\d{1,2}/0\d)\b)",
            &format!("(?P<amount>{})", amount()),
            r"(?P<per>\b(?:an?|per) (?:hour|day|week|month)\b)",
            r"(?P<word>\b[A-PR-WYZ]\d[0-9A-Z]\.\d[0-9A-Z]{0,3}\b|\b[A-Z]+\d\w*)",
        ]
        .into_iter(),
    ))
});

pub static TERMS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let whole = |term: &glossary::Term| pattern(&format!("^(?:{})$", term.pattern));
    glossary::TERMS.iter().map(whole).collect()
});

pub static TERM_IN_RUN: Pattern =
    LazyLock::new(|| pattern(&format!(r"\b(?:{}|{})", counted_terms(), terms())));

/// After "one", shows that it is not an amount, as in "on one side" and "one of these".
pub static NOT_AN_AMOUNT_NEXT: Pattern = LazyLock::new(|| {
    pattern(r"^ (?:side|arm|leg|eye|ear|hand|foot|knee|hip|breast|lung|kidney|of|or more of)\b")
});

pub static POSITION: Pattern =
    LazyLock::new(|| pattern(&format!(r"\b(?:{})\b", english(glossary::POSITIONS))));

/// Before "over 100", shows that it is a reading or an age, and not a place or a length of time.
static READING_BEFORE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:sugar|glucose|(?:blood|systolic|diastolic) pressure|temperature|temp|fever|heart rate|pulse|(?:oxygen|pain|sugar|potassium|sodium) (?:level|saturation|score)|SpO2|O2 sat|INR|A1C|BP|HR|sodium|potassium|hemoglobin|(?:top|bottom|first|second) number)(?: (?:levels?|readings?|is|are|was|were|be|been|should|must|stays?|goes|go|gets?|drops?|falls?|rises?|remains?|reads?|of|ever|still)){0,3}|it (?:is|goes|drops|falls|rises|reads|stays)) $",
    )
});
static AGED_BEFORE: Pattern = LazyLock::new(|| pattern(r"\b(?:aged?|ages) $"));
static CLINICAL_UNIT: Pattern =
    LazyLock::new(|| pattern(r"(?:mg/dL|mmol/L|mEq/L|mmHg|bpm|° ?[FC])(?: or \w+)?$"));

/// A number that a reading can have. "Over 30 mL" and "over 2h" are not readings.
static READING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:[a-z]+ )*[\d.,/]+ ?(?:mg/dL|mmol/L|mEq/L|g/dL|mmHg|bpm|%|° ?[FC]|[FC])?(?: or \w+(?: than)?(?: [\d.,/]+ ?(?:mg/dL|mmol/L|mEq/L|g/dL|mmHg|bpm|%|° ?[FC]|[FC])?)?)?$",
    )
});

/// After a reading. A noun or a number would show that it was not one, as in "over 2 weeks".
static READING_NEXT: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:$|[.,;:)]| (?:degrees?|percent|on|at|with|after|before|when|while|if|unless|call|tell|go)\b| for (?:more|\d)| (?:or|and) (?:if|you|your|have|has|feel|are|is|the|it|do|call|tell|go)\b)",
    )
});
/// After a reading with its unit, as in "blood sugar below 54 mg/dL that does not rise".
static MORE_ABOUT_READING: Pattern = LazyLock::new(|| pattern(r"^ (?:that|which)\b"));
static AGED_NEXT: Pattern = LazyLock::new(|| {
    pattern(r"^(?: (?:years?|months?))?(?:$|[.,;:)]| (?:with|who|if|unless|should)\b)")
});
/// "Over 6 months" alone can also mean "during 6 months", as in "people improve over 6 months".
static AGE_NEXT: Pattern =
    LazyLock::new(|| pattern(r"^ (?:years?|months?|weeks?|days?) (?:old|of age)\b"));
/// "Follow the steps below 1. Wash your hands."
static LIST_NEXT: Pattern = LazyLock::new(|| pattern(r"^[.:)] ?\S"));
static ONE_DIGIT: Pattern = LazyLock::new(|| pattern(r"(?:^|\D )\d$"));

/// Whether "over", "above", "under", or "below" in an amount can only be a limit.
pub fn is_reading(amount: &str, before: &str, next: &str) -> bool {
    let is_list = ONE_DIGIT.is_match(amount) && LIST_NEXT.is_match(next);
    let is_age =
        AGE_NEXT.is_match(next) || (AGED_BEFORE.is_match(before) && AGED_NEXT.is_match(next));
    let (has_name, has_unit) = (
        READING_BEFORE.is_match(before),
        CLINICAL_UNIT.is_match(amount),
    );
    let is_measured = (has_name || has_unit) && READING_NEXT.is_match(next)
        || has_name && has_unit && MORE_ABOUT_READING.is_match(next);
    READING.is_match(amount) && !is_list && (is_age || is_measured)
}

/// Words before a limit that change what it means, as in "wake up to 3 times" and "do not take no
/// more than 2". "Limit to" must start an instruction, unlike in "do not limit to 2".
pub fn is_limit_changed_by(before: &str, limit: &str) -> bool {
    static PHRASAL_UP: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:get|gets|getting|wake|wakes|waking|stand|standing|sit|sitting|add|adds|adding|follow|sign|stay|staying|step|catch|keep|close|set|go|goes|come|comes|pick|call|look|back|line) $",
        )
    });
    static NOT_BEFORE: Pattern =
        LazyLock::new(|| pattern(r"\b(?:not|no|never|without|cannot|\w+n['’]t)\b[^.;,]*$"));
    static NEW_INSTRUCTION: Pattern = LazyLock::new(|| pattern(r"(?:^|[.,;:(] ?)$"));
    static NEGATIVE: Pattern = LazyLock::new(|| pattern(r"\b(?:no|not|never|\w+n['’]t)\b"));
    match limit.to_lowercase().as_str() {
        "up to" => PHRASAL_UP.is_match(before),
        "limit to" => !NEW_INSTRUCTION.is_match(before),
        limit => NEGATIVE.is_match(limit) && NOT_BEFORE.is_match(before),
    }
}

/// "Lower than 3 months before" and "lower than 2024 levels" compare with the past, so the number
/// is not a limit. Before a length of time, "than" is a limit only after a word such as "for".
/// After it, a word such as "before" can always make it a comparison with the past.
pub fn compares_with_the_past(amount: &str, limit: &str, before: &str, next: &str) -> bool {
    static THAN: Pattern = LazyLock::new(|| pattern(r"\bthan$|^exceed"));
    static YEAR: Pattern = LazyLock::new(|| pattern(r"\b(?:19|20)\d\d$"));
    // "2.5 weeks" and "vs. before" do not end a sentence.
    static SENTENCE_END: Pattern = LazyLock::new(|| pattern(r"[.!?] (?-i:[^a-z])"));
    static PAST: Pattern =
        LazyLock::new(|| pattern(r"\b(?:before|earlier|prior|previous(?:ly)?|ago|last|since)\b"));
    const TIME: &str =
        "(?:h|hrs?|hours?|mins?|minutes?|seconds?|days?|nights?|weeks?|wks?|months?|years?|yrs?)";
    static TIME_IN: Pattern = LazyLock::new(|| pattern(&format!(r"\d{TIME}$")));
    static TIME_NEXT: Pattern = LazyLock::new(|| {
        pattern(&format!(
            r"^(?: (?:to|or) \S+)?(?: \(\w+\))?(?P<word> [a-z]+)? {TIME}\b"
        ))
    });
    static LASTS_BEFORE: Pattern = LazyLock::new(|| {
        pattern(r"\b(?:for|by|in|after|within|every|lasts?|lasted|lasting|takes?|wait|waiting) $")
    });
    static AGE: Pattern = LazyLock::new(|| pattern("^(?:older|younger) than$"));

    if YEAR.is_match(amount) {
        return true;
    }
    if !THAN.is_match(limit) {
        return false;
    }
    // "3 full months" is a length of time, but "2,000 mg a day" is how often.
    let is_time = TIME_IN.is_match(amount)
        || TIME_NEXT.captures(next).is_some_and(|time| {
            !time.name("word").is_some_and(|word| {
                [" a", " per", " each", " every"].contains(&word.as_str().to_lowercase().as_str())
            })
        });
    let end = SENTENCE_END
        .find(next)
        .map_or(next.len(), |end| end.start());
    PAST.is_match(&next[..end])
        || (is_time && !AGE.is_match(limit) && !LASTS_BEFORE.is_match(before))
}

/// "Up to 2nd" has no amount.
pub static ORDINAL: Pattern = LazyLock::new(|| pattern(r"\d(?:st|nd|rd|th)\b"));

/// Before "a day", shows that it is how often, as in "1 tablet a day" and "8 glasses of water a
/// day". The words between cannot be ones that start another idea, as in "1 tablet for a day".
pub fn is_amount_before(text: &str) -> bool {
    static AMOUNT: Pattern = LazyLock::new(|| {
        let words = either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english));
        pattern(&format!(
            r"(?:\d\S*|[½¼¾⅓⅔]|\b(?:{words})|\ban? {DOSE_FORM}[a-z]*)(?P<between>(?: [a-z]+){{0,5}}) $"
        ))
    });
    static OTHER_IDEA: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:and|or|then|for|in|within|after|before|about|with|without|if|when|until|at|on|by|to|from|than|take|rest|wait)\b",
        )
    });
    AMOUNT
        .captures(text)
        .is_some_and(|found| !OTHER_IDEA.is_match(&found["between"]))
}

/// After "a day", shows that it is how often. "A day or two before surgery" is a point in time.
pub static HOW_OFTEN_NEXT: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:$|[.;:)]|, (?:and|then|but|unless|if|with|for|even|as|\d+ days)\b| (?:for|with|if|by|as|unless|until|while|when|on|PO|PRN|in the (?:morning|afternoon|evening)|at (?:bedtime|night|noon))\b)",
    )
});

/// "As required" can be a rule, as in "wear a mask as required".
pub static AS_REQUIRED: Pattern = LazyLock::new(|| pattern(r"\b(?:required|necessary)\b"));

/// Before "as required", shows that it is about a dose. A frequency can come between them.
pub static DOSE_BEFORE: Pattern = LazyLock::new(|| {
    let words = either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english));
    pattern(&format!(
        r"(?:\d ?{UNIT}|(?:[\d½¼¾⅓⅔]|\b(?:{words}|an?)) {DOSE_FORM}[a-z]*)(?: by mouth)? $"
    ))
});
pub static AS_REQUIRED_NEXT: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:$|[.,;)]| for (?:pain|cough|fever|nausea|vomiting|itching|wheezing|anxiety|sleep|headaches?|spasms|diarrhea|constipation|allergies|swelling)\b)",
    )
});

/// A limit that is not next to its number, as in "the maximum dose is 4 tablets".
pub static LIMIT_ELSEWHERE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:max(?:imum)?|minimum|exceed\w*)\b|\blimit\w*\b(?:[^.;{]* (?:to|of|is|at))?:? \{(\d+)\}",
    )
});

/// Amounts that `VALUE` does not cover, and numbers that it covered only in part.
pub static UNKNOWN_AMOUNT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:thirteen|fourteen|sixteen|seventeen|eighteen|nineteen|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand|dozen|double|triple|quarters?|thirds|fourths)\b|\}/[a-z]|\}[*^]|[*^]\{|\}\.[a-z]\b|\}(?: ?[-–—/] ?|[:.]| [:.] ?)\{|\}-[a-z]|\} and an? \{|\} and \{\d+\} (?:tab|pill|cap)",
    )
});

pub static UNKNOWN_FREQUENCY: Pattern = LazyLock::new(|| pattern(glossary::UNKNOWN_FREQUENCIES));

pub static UNCLEAR: Pattern = LazyLock::new(|| {
    pattern(&format!(
        "(?:{}|{})",
        glossary::UNCLEAR_PHRASES,
        glossary::UNCLEAR_TIMES
    ))
});

pub static HOLD: Pattern = LazyLock::new(|| pattern(r"\bhold\b"));

pub static IN_PLACE: Pattern = LazyLock::new(|| pattern(glossary::IN_PLACE));

pub static SAFE_HOLD: Pattern = LazyLock::new(|| pattern(glossary::SAFE_HOLDS));

pub static SOAKED_PAD: Pattern = LazyLock::new(|| pattern(glossary::SOAKED_PAD));

pub static BLEEDING: Pattern = LazyLock::new(|| pattern(glossary::BLEEDING));

pub static NOT_BLEEDING: Pattern = LazyLock::new(|| pattern(glossary::NOT_BLEEDING));

pub static OTHER_FLUIDS: Pattern = LazyLock::new(|| pattern(glossary::OTHER_FLUIDS));

/// "Do not hold" and "no longer hold" would turn into a double negative.
pub static HOLD_AFTER_NOT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:not|no|never|stop|without|unless|cannot|\w+n['’]t)\b(?:[^.;]|\.\d)*\b(?:hold\w*|discontinu\w*|NPO)\b",
    )
});

pub static REWORDINGS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    let medicine = format!(
        r"(?:(?:your|the|this|these|all|any) )*(?:{}|(?:(?:next|morning|evening) )?(?:medicines?|medications?|doses?)(?: of {0})?\b)",
        drug()
    );
    glossary::REWORDINGS
        .iter()
        .map(|(phrase, plain)| {
            let phrase = phrase.replace("LOCKABLE", glossary::LOCKABLE);
            (pattern(&phrase.replace("MEDICINE", &medicine)), *plain)
        })
        .collect()
});
