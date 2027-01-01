//! Patterns that only `find_values` uses. `lock` never sees them, so they cannot change what it does.

use std::sync::LazyLock;

use crate::glossary;
use crate::patterns::{Pattern, either, pattern, unit_next};

fn number_words() -> String {
    either(glossary::NUMBER_WORDS.iter().map(|(english, _)| *english))
}

/// "AC" can mean "before meals" or a joint in the shoulder.
pub static UNCLEAR_TIME: Pattern = LazyLock::new(|| pattern(glossary::UNCLEAR_TIMES));

/// Frequencies in English words that `lock` leaves to the model, such as "every meal". A "}" is the
/// end of a masked value, so `\} times` finds "3 times" without "a day".
pub static UNEXPLAINED: Pattern = LazyLock::new(|| {
    const PERIOD: &str = r"(?:meal|feeding|season|quarter|weekday|weekend|(?:mon|tues|wednes|thurs|fri|satur|sun)day)s?";
    pattern(&either(
        [
            r"\b(?:once|every(?: \w+)?|yearly|(?:semi|bi)?-?(?:annual|ennial)ly|quarterly)\b",
            r"\b(?:alternat\w+ (?:days?|weeks?)|weekdays|weekends|nocte|(?:hr|wk|mth|mnth|d)ly)\b",
            &format!(r"\beach {PERIOD}\b|\bea\.? (?:day|night|week|month|{PERIOD})\b"),
            r"\b(?:each|per)$|\bper \{",
            r"\bevery(?:\d|day|night|morning|evening|other|hour|week|month)\w*",
            r"\bq (?:day|wk|week|month|mo|yr|year|night|evening|morning|noon|shift|bedtime|other \w+|(?:mon|tues|wednes|thurs|fri|satur|sun)day)s?\b",
            r"\} times?\b|\}(?: ?x)?['’]s\b(?: \{\d+\})?|\} x['’]?s\b(?: \{\d+\})?",
            r"\b(?:bi|semi|tri|times?|twice|thrice|x) \{",
            r"\} (?:except|excluding)\b",
            r"\b(?:tabs?|caps?|pills?|doses?|puffs?|drops?|units?|times?|x) ?/ ?d\b",
        ]
        .into_iter(),
    ))
});

/// "Time" after a date, before another value or at the end, as in "03/04/2026 Time: {2}".
pub static TIME_LABEL: Pattern = LazyLock::new(|| pattern(r"^\} time(?: ?:)?(?: ?\{(\d+)\}| ?$)"));
/// "9:00" and "9 AM".
pub static CLOCK_TIME: Pattern =
    LazyLock::new(|| pattern(r"^\d{1,2}(?::\d{2}\b| ?(?:[AP]M\b|[ap]\.m\.))"));

/// "Time {2}", which can be the heading of a column with a time below it.
pub static TIME_BEFORE_VALUE: Pattern = LazyLock::new(|| pattern(r"^time \{(\d+)\}"));

/// Short forms that the glossary does not explain, such as "EOD" and "t.i.w."
pub static UNKNOWN_SHORT_FORM: Pattern = LazyLock::new(|| {
    pattern(&either(
        [
            r"\b(?:EOD|EOW|TDS|QDS|BDS|mane|ACHS|ACBK|M-F|M-W-F|MoWeFr|TuThSa|TuTh|TTS|TThS\w?|T-Th\b(?:-S\w?)?|(?-i:BD|SID))\b",
            r"\b(?:[bt]\.i\.w|e\.o\.d|h\.s|a\.c|p\.c|o\.d|b\.d|t\.d\.s)\b\.?",
        ]
        .into_iter(),
    ))
});

/// A known short form that goes on without a space, such as "BIDx7days", "QHSprn", "dailyx5",
/// "POBID", and "3xULN".
pub static RUN_ON: Pattern = LazyLock::new(|| {
    const SHORT: &str = "(?:BID|TID|QID|QHS|QOD|QD|QAM|QPM|PRN|EOD|BIW|TIW|ACHS|daily|nightly|hourly|weekly|monthly|bedtime|once|twice|thrice)";
    pattern(&format!(
        r"\b(?:{SHORT}\w+|(?:PO|SL|IV|IM|SQ|SC|SUBQ)(?:{SHORT}|[qx]\d)\w*|every\d\w*|\d+x[a-z]+)"
    ))
});

/// "Qdaily" and "qevening". In English words, a "q" has a "u" after it.
pub static Q_WORD: Pattern = LazyLock::new(|| pattern(r"\bq[^\Wu]\w*"));

/// "QDay" and "qDay", which mean the same as "qd".
pub static Q_DAY: Pattern = LazyLock::new(|| pattern(r"\bqday\b"));

/// Words that `RUN_ON` and `Q_WORD` find but that say nothing about how often.
pub static NOT_HOW_OFTEN: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:bidd\w+|bidet\w*|bide[ds]?|bidi\w+|tidal\w*|tide\w*|tidbits?|tiding\w*|tid(?:y|ie|il)\w*|qtc?\w?|qty|qrs|qns|qa|qc|qi|qpcr|qvar|qsymia|qnasl|qbrexza)$",
    )
});

/// "Once you are home" and "Once your appetite is back" say when, not how often. "Take it once the
/// day before" can say how often, so "the" counts only at the start of a sentence.
pub static ONCE_AS_WHEN: Pattern = LazyLock::new(|| {
    pattern(r"\bonce (?:you|he|she|they|we)\b|(?:^|[.!?•] )(?-i:Once) (?:your|his|her|their|the)\b")
});

/// A rate such as "mL/hr", "units/kg/hr", "tablet/day", and "mL/8 hr". It can hold a placeholder.
pub static RATE: Pattern = LazyLock::new(|| {
    pattern(
        r"[^\s/]+(?: ?/ ?[^\s/]+)*? ?/ ?(?:(?:\{\d+\}|\d+(?:\.\d+)?) ?)?(?:minutes?|mins?|hours?|hrs?|h|days?|nights?|weeks?|wks?|months?)\b",
    )
});

/// Multi-letter units that can stand alone in a rate without an attached number (excludes single
/// letters like "L", "U", "g" so clinical abbreviations like "L/D" and "u/d" are never misread).
const STANDALONE_RATE_UNIT: &str = r"(?:mg|mcg|µg|μg|ug|ng|pg|gm|kg|mL|dL|uL|µL|μL|cc|mEq|(?:mc|[mnpuµμ])mol|mOsm|[mkuµμ]?IU|[mkuµμ]U|mm|units?|tablets?|tabs?|capsules?|caps?|pills?|puffs?|drops?|sprays?|patch(?:es)?|doses?|injections?|teaspoons?|tsp|tablespoons?|tbsp|scoops?|packets?|sachets?|lozenges?|suppositor(?:y|ies))";

/// Units that can stand before "/hr", "/day", or "/kg/min" when attached to a numeric amount.
const RATE_UNIT: &str = r"(?:mg|mcg|µg|μg|ug|ng|pg|g|gm|kg|mL|dL|uL|µL|μL|L|cc|mEq|(?:mc|[mnpuµμ])mol|mOsm|[mkuµμ]?IU|[mkuµμ]?U|mm|units?|tablets?|tabs?|capsules?|caps?|pills?|puffs?|drops?|sprays?|patch(?:es)?|doses?|injections?|teaspoons?|tsp|tablespoons?|tbsp|scoops?|packets?|sachets?|lozenges?|suppositor(?:y|ies))";

fn rate_suffix() -> String {
    let periods = either(glossary::RATE_PERIODS.iter().map(|period| period.pattern));
    format!(r"(?P<kg> ?/ ?kg)? ?/ ?(?:(?P<count>\d+) ?)?(?P<period>{periods})\b")
}

/// The unit at the end of an amount before a rate slash, such as "5 mL" in "5 mL/hr".
pub static RATE_PREFIX: Pattern = LazyLock::new(|| pattern(&format!(r"(?:^|[\s\d]){RATE_UNIT}$")));

/// A rate suffix at the end of an amount that `VALUE` already matched, such as "/hr" in "5 mL/hr".
pub static RATE_TAIL: Pattern = LazyLock::new(|| pattern(&format!(r"{}$", rate_suffix())));

/// A rate suffix right after an amount, such as "/day" after "2 g" or "/8 hr" after "5 mL".
pub static RATE_AFTER: Pattern = LazyLock::new(|| pattern(&format!(r"^{}", rate_suffix())));

/// The first half of a rate when `VALUE`'s `per()` swallowed "/<count>" before a period like
/// "hours" or "days" (e.g. "5 mL/24" before " hours", or "5 mg/kg/24" before " hours").
pub static SPLIT_RATE_HEAD: Pattern =
    LazyLock::new(|| pattern(r"(?P<kg> ?/ ?kg)? ?/ ?(?P<count>\d+)$"));

/// The period word right after `SPLIT_RATE_HEAD`, such as " hours" in "5 mL/24 hours".
pub static RATE_PERIOD_AFTER: Pattern = LazyLock::new(|| {
    let periods = either(glossary::RATE_PERIODS.iter().map(|period| period.pattern));
    pattern(&format!(r"^ ?(?P<period>{periods})\b"))
});

/// A standalone rate with a known multi-letter unit, such as "units/hr", "tablet/day", and
/// "units/24 hours".
pub static STANDALONE_RATE: Pattern =
    LazyLock::new(|| pattern(&format!(r"\b{STANDALONE_RATE_UNIT}{}", rate_suffix())));

/// "x3 daily" and "8 hourly", where the last word alone would get an explanation that is wrong.
/// "2 daily" is not here, because "2 (every day)" is right.
pub static COUNT_BEFORE_TERM: Pattern = LazyLock::new(|| {
    let words = number_words();
    pattern(&format!(
        r"\bx ?\d{{1,2}} ?(?:an?|per|each|every|/|hourly|daily|nightly|weekly|monthly)\b|\b(?:\d{{1,2}}|{words})[ -]?(?:hourly|weekly|monthly)\b"
    ))
});

/// A "3" above or beside "Weekly" is often a cell of its own, such as the number of refills.
pub static NUMBER_AND_PERIOD: Pattern = LazyLock::new(|| pattern(r"^\d+ (?:weekly|monthly)$"));

/// The "x 7" in "BID x 7", after a placeholder.
pub static X_AFTER_VALUE: Pattern = LazyLock::new(|| pattern(r"^\} (?:x|times) \{"));

/// Before "a day", shows that it is a length of time or a point in time, not how often.
pub static A_PERIOD_ONLY: Pattern =
    LazyLock::new(|| pattern(r"\b(?:for|in|within|after|before|until|of|about|than|like|half) $"));

/// After "Dec 10", shows that it is an amount, as in "Dec 10 mg".
pub static AMOUNT_NEXT: Pattern =
    LazyLock::new(|| pattern(&format!("^(?:{}|[.,]\\d)", unit_next())));

pub static YEAR_LAST: Pattern = LazyLock::new(|| pattern(r"\d{4}$"));

/// "SL" is also a saline lock and a single lumen.
pub static SL: Pattern = LazyLock::new(|| pattern(r"\bS\.?L\b"));
pub static ABOUT_A_LINE: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:saline|lock\w*|flush\w*|lines?|lumens?|catheters?|PICC|hep-?lock)\b")
});

/// The "Thousand" in the lab unit "Thousand/uL".
pub static THOUSAND_IN_UNIT: Pattern =
    LazyLock::new(|| pattern(r"^thousand ?/ ?(?:[mcuµμ]{0,2}L|cu ?mm)\b"));

/// A result with the first line of "mL/min/1.73 m2", the unit of a kidney test. Not "infuse at 5
/// mL/min/", which can go on with "kg".
pub static KIDNEY_RESULT: Pattern =
    LazyLock::new(|| pattern(r"^(?:[<>≤≥] ?)?\d+(?:\.\d+)? ?mL ?/ ?min ?/$"));

/// "11.6" and "L" are a result and its flag. After "11.6 L", another unit shows that.
pub static UNIT_AFTER_FLAG: Pattern = LazyLock::new(|| pattern(r"^ (?:%|[^ /]*/[^ /])"));

/// A number of its own in the next column, such as "2", "½", and "-2". It is not the unit of the one
/// before.
pub static STARTS_WITH_NUMBER: Pattern = LazyLock::new(|| pattern(r"^(?:[-–—/] ?)?[\d½¼¾⅓⅔]"));

/// The "10^6/uL" in a column of units.
pub static STARTS_WITH_POWER: Pattern =
    LazyLock::new(|| pattern(r"^(?:[x×] ?)?10(?:\^|\*|E|[⁰¹²³⁴⁵⁶⁷⁸⁹])"));

pub static SENTENCE_BREAK: Pattern = LazyLock::new(|| pattern(r"[.!?;] (?-i:[A-Z•])"));

/// A number that can go on after its last mark, as in "0." and "5 mg" on two lines.
pub static SPLIT_NUMBER: Pattern = LazyLock::new(|| pattern(r"\d[.,:]$"));

/// The start of a list item, which never goes on with the line before it. "- 11.0" can be the end
/// of a range.
pub static NEW_ITEM: Pattern = LazyLock::new(|| pattern(r"^(?:•|[-–—*] \D)"));

/// The start of a line that goes on with the sentence of the line before it.
pub static CONTINUES: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"^(?:(?-i:[a-z])|(?:or|and|to|of|before|after|if|except|other|than|ago)\b|{})",
        days_a_week()
    ))
});

fn days_a_week() -> String {
    let count = format!(r"(?:\d|{})(?: ?\(\w+\))?", number_words());
    format!(
        r"{count}(?:(?: ?[-–—] ?| to | or ){count})?[ -](?:day|night)s? ?(?:(?:an?|per|each|every|/) ?(?:week|wk)|weekly)\b"
    )
}

/// After "daily", shows that it is not every day, as in "daily 5 days a week".
pub static DAYS_A_WEEK_NEXT: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"^[ ,;:(]{{1,3}}(?:(?:for|on|only|x) ?)?{}",
        days_a_week()
    ))
});

/// The end of a column that needs more, such as "twice", "every 12", and "3 times".
pub static NEEDS_MORE: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:once|twice|thrice|times?|each|per|q|every(?: \w+)?(?: ?\(\w+\))?)$|\d ?x$")
});

/// The end of a column that limits what follows, such as "up to" before "3 times a day".
pub static LIMIT_NEEDS_MORE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:up to|at (?:most|least)|(?:no|not) (?:more|less|fewer) than|more than|max(?:imum)?(?: of)?)$",
    )
});

/// Shows that a term can be the rest of "twice", as "daily" and "a day" are. "PO" and "PRN" cannot.
pub static HAS_PERIOD: Pattern = LazyLock::new(|| {
    pattern(r"(?:hour|day|dai|night|week|month|morning|evening|bedtime)|^(?:[BTQ]\.?I\.?D|Q)")
});

fn loose_date() -> String {
    let with = |mark: &str| format!(r"\b\d{{1,2}} ?{mark} ?\d{{1,2}} ?{mark} ?\d{{4}}\b");
    either(
        [
            with("/").as_str(),
            &with("[-–—]"),
            &with(r"\\"),
            &with(r"\."),
            r"\b\d{1,2} ?/ ?\d{1,2} ?/ ?\d{2}\b",
            r"\b\d{1,2}\.\d{1,2}\.\d{2}\b",
        ]
        .into_iter(),
    )
}

/// "2026/03/04" and "03/2026".
const YEAR_AND_MONTH: &str =
    r"\b(?P<year_first>(?:19|20)\d{2}/\d{1,2}/\d{1,2})\b|\b(?:0[1-9]|1[0-2])/(?:19|20)\d{2}\b";

/// "03 / 04 / 2026", "3.4.26", and "03\04\2026", which `VALUE` splits into numbers.
pub static LOOSE_DATE: Pattern = LazyLock::new(|| pattern(&loose_date()));
pub static YEAR_DATE: Pattern = LazyLock::new(|| pattern(YEAR_AND_MONTH));
/// The other date of a range, as in "03.04.2026 - 07.04.2026".
pub static DATE_BEFORE: Pattern =
    LazyLock::new(|| pattern(&format!("(?:{}|{YEAR_AND_MONTH}) ?[-–—] ?$", loose_date())));
pub static DATE_NEXT: Pattern =
    LazyLock::new(|| pattern(&format!("^ ?[-–—] ?(?:{}|{YEAR_AND_MONTH})", loose_date())));
/// A longer chain of numbers is not a date.
pub static NUMBER_BEFORE: Pattern = LazyLock::new(|| pattern(r"\d ?[-–—./\\] ?$"));
pub static NUMBER_NEXT: Pattern = LazyLock::new(|| pattern(r"^ ?[-–—./\\] ?\d"));

/// "x 7 days", "x7d", and "x 2-4 weeks".
pub static DURATION: Pattern = LazyLock::new(|| {
    pattern(
        r"\bx ?(?P<count>\d{1,3}(?: ?[-–—] ?\d{1,3}| to \d{1,3})?) ?(?P<period>days?|d|weeks?|wks?|w|months?|mos?)\b",
    )
});
/// "3 x 7 days" is not a length of time.
pub static BARE_NUMBER_BEFORE: Pattern =
    LazyLock::new(|| pattern(&format!(r"(?:\d|[½¼¾⅓⅔]|\b(?:{})) ?$", number_words())));
/// "x 7 days a week" is how often.
pub static HOW_OFTEN_AFTER: Pattern =
    LazyLock::new(|| pattern(r"^ ?(?:/|(?:an?|per|each|every|out)\b)"));

/// "2 (two)" and "twelve (12)".
pub static SAID_TWICE: Pattern = LazyLock::new(|| {
    let words = format!(
        "{}|eighteen|(?:twenty|thirty|forty|sixty|seventy)[ -](?:two|four|six|eight)",
        number_words()
    );
    pattern(&format!(
        r"\b(?:(?P<digits_a>\d+)(?P<open_a> ?\()(?P<word_a>{words})(?P<close_a>\))|(?P<open_b>(?P<word_b>{words}) ?\()(?P<digits_b>\d+)(?P<close_b>\)))"
    ))
});
