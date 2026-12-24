//! The words that show what a heading or a sentence means. The patterns ignore case.

use std::sync::LazyLock;

use regex::Regex;

use crate::Category::{
    self, Appointment, Medication, Precaution, Restriction, StopMedication, UnclearMedication,
    WarningSign,
};
use crate::Topic;
use crate::Urgency::{self, Call, CallNow, Emergency, NotStated};

type Pattern = LazyLock<Regex>;

fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).unwrap()
}

// Layout

static BULLET: Pattern = LazyLock::new(|| {
    pattern(r"^(?:[•●○◦▪■□☐☒☑·*‣–—-]|\[ ?x? ?\]|>|(?-i:o)|(?-i:[a-z])[.)]|\(?\d{1,2}[.)])(?:\s+|$)")
});
/// A page number, or the patient's name and record number. They are at the top of every page.
static PAGE_HEADER: Pattern = LazyLock::new(|| {
    pattern(
        r"^page \d+\b|\bpage \d+(?: of \d+)?$|\bmrn\b|\bprinted(?: on)?:? \d|^(?:patient|patient name|name|mrn|dob|date of birth|acct|account)(?: ?#)? ?:",
    )
});
static FACILITY: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:[\w.&'’-]+ ){0,6}(?:hospital|medical center|health|health system|clinic|center|institute|orthopedics)$",
    )
});
static MID_SENTENCE: Pattern = LazyLock::new(|| {
    pattern(
        r"(?:\b(?:a|an|the|your|and|or|to|of|for|with|without|in|on|at|by|from|if|not|any|than|other|even|such as|like|including|you|should|must|can|may|will|do|never|please|every|until|unless|before|after|take|taking|call|see|is|are|be|when|while|dr\.|mr\.|mrs\.|ms\.)|[a-z]-)$",
    )
});
static SPLIT_WORD: Pattern = LazyLock::new(|| pattern(r"[a-z]-$"));
static LIST_INTRODUCTION_END: Pattern =
    LazyLock::new(|| pattern(r"^(?:any|one|some)?(?: ?of)? ?(?:the following|these)\b[^.]*:$"));
static ONLY_FORBIDS: Pattern = LazyLock::new(|| pattern(r"^(?:do not|don['’]?t|never|avoid):?$"));
static NEW_COMMAND: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:take|start|continue|resume|use|stop|hold|discontinue|d/?c|do not|don['’]?t|never|avoid|no)\b",
    )
});
static DATE_START: Pattern = LazyLock::new(|| pattern(r"^\d{1,2}[/-]\d{1,2}\b"));

/// Splits a bullet or a list number such as "2." from the text after it.
pub fn split_bullet(line: &str) -> (bool, &str) {
    let Some(bullet) = BULLET.find(line) else {
        return (false, line);
    };
    let text = line[bullet.end()..].trim_start();
    // "> 101°F" is a limit, not a list entry.
    if line.starts_with('>') && text.starts_with(|c: char| c.is_ascii_digit()) {
        return (false, line);
    }
    (true, text)
}

/// A line that a page repeats at its top or bottom. It can split a list or a sentence.
pub fn is_page_header(text: &str) -> bool {
    PAGE_HEADER.is_match(text) && category(text).is_none()
}

/// The name of a hospital or clinic alone on its line.
pub fn is_facility(text: &str) -> bool {
    FACILITY.is_match(text) && style(text) != Style::Plain && category(text).is_none()
}

/// "[ ] Tramadol 50 mg" on a form where other boxes have a mark.
pub fn is_empty_box(line: &str) -> bool {
    ["[ ]", "[]", "☐", "□"]
        .iter()
        .any(|empty| line.starts_with(empty))
}

pub fn is_marked_box(line: &str) -> bool {
    ["[x]", "[X]", "☒", "☑"]
        .iter()
        .any(|marked| line.starts_with(marked))
}

pub fn ends_mid_sentence(text: &str) -> bool {
    MID_SENTENCE.is_match(text)
}

/// "until March" needs the number at the start of the next line.
pub fn needs_a_number(text: &str) -> bool {
    static NEEDS_NUMBER: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:(?:jan|feb|mar|apr|jun|jul|aug|sept?|oct|nov|dec)\.?|january|february|march|april|may|june|july|august|september|october|november|december|(?:on|of|until|through|after|by) (?:day|week|step)|number|no\.|approx\.|dr\.|st\.|about|is|are|was|be|to|of|for|with|in|on|at|by|from|until|than|through|take|every|the|a|and|or)$|^(?:day|week|step)$|,$",
        )
    });
    NEEDS_NUMBER.is_match(text)
}

pub fn ends_with_split_word(text: &str) -> bool {
    SPLIT_WORD.is_match(text)
}

/// "any of the following:" after "Call your doctor right away if you have".
pub fn ends_list_introduction(text: &str) -> bool {
    LIST_INTRODUCTION_END.is_match(text)
}

/// "hours" after "every 6".
pub fn starts_with_unit(text: &str) -> bool {
    static UNIT: Pattern = LazyLock::new(|| {
        pattern(
            r"^(?:minutes?|hours?|days?|weeks?|months?|times|mg|mcg|ml|units?|tablets?|capsules?|pounds?|lbs?)\b",
        )
    });
    UNIT.is_match(text)
}

pub fn starts_with_date(text: &str) -> bool {
    DATE_START.is_match(text)
}

/// "DO NOT" alone on its line. The lines below it say what not to do.
pub fn only_forbids(text: &str) -> bool {
    ONLY_FORBIDS.is_match(text)
}

/// Whether a line starts an instruction of its own, so that it must not join the one above.
pub fn starts_new_entry(previous: &str, next: &str) -> bool {
    if HOW_MUCH.is_match(next) && STARTS_WITH_DRUG.is_match(next)
        || STARTS_WITH_STRENGTH.is_match(next)
    {
        return true;
    }
    if !NEW_COMMAND.is_match(next) {
        return false;
    }
    // "Do not drink, smoke, or even" and "take sleeping pills" are one sentence.
    guard(next) != Guard::None || guard(previous) != Guard::Forbids
}

static SENTENCE_END: Pattern = LazyLock::new(|| pattern(r"[.!?][)”]?\s+|;\s+"));
static NOT_A_SENTENCE_END: Pattern =
    LazyLock::new(|| pattern(r"\b(?:dr|mr|mrs|ms|st|vs|no|approx|e\.g|i\.e|[ap]\.m)\.\s+$"));

static AFTER_SEMICOLON: Pattern =
    LazyLock::new(|| pattern(r"^(?:and |then )?(?:call|dial|go|seek|stop|do not|don['’]?t)\b"));
static AFTER_STOP: Pattern =
    LazyLock::new(|| pattern(r"^(?:and |then )?(?:take|start|continue|resume)\b"));

/// Whether the text after a semicolon stands alone. In "Do not drink alcohol; take sleeping pills;
/// or drive", it needs the "do not" before it.
fn splits_at_semicolon(before: &str, after: &str) -> bool {
    match guard(before) {
        Guard::None => true,
        Guard::Stops => AFTER_SEMICOLON.is_match(after) || AFTER_STOP.is_match(after),
        Guard::Forbids => AFTER_SEMICOLON.is_match(after),
    }
}

/// Where each sentence starts and ends. A semicolon can also end one.
pub fn sentences(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = 0;
    for gap in SENTENCE_END.find_iter(text) {
        let next_is_lowercase = text[gap.end()..].starts_with(char::is_lowercase);
        let is_semicolon = gap.as_str().starts_with(';');
        let ends = if is_semicolon {
            splits_at_semicolon(&text[start..gap.start()], &text[gap.end()..])
        } else {
            !next_is_lowercase && !NOT_A_SENTENCE_END.is_match(&text[start..gap.end()])
        };
        if !ends {
            continue;
        }
        found.push((start, start + text[start..gap.end()].trim_end().len()));
        start = gap.end();
    }
    if start < text.len() {
        found.push((start, text.len()));
    }
    found
}

// Medicines

const FREQUENCY: &str = r"(?:once|twice|two times|three times|four times|\d+ ?(?:x|times)) (?:a |per |each )?(?:day|daily|week|weekly)|\b(?:daily|nightly|bid|tid|qid|qhs|qd|prn|q ?\d+ ?h)\b|\bevery (?:\d+|other|four|six|eight|twelve)\b|\b(?:at (?:bedtime|night)|in the (?:morning|evening)|with (?:meals|breakfast|dinner)|before (?:meals|bed|breakfast)|(?:each|every) (?:morning|evening|night|day))\b|\bas needed\b";
const DOSE: &str = r"\d ?(?:mg|mcg|µg|units?|meq|ml|puffs?|drops?)\b|\b(?:tab(?:let)?s?|cap(?:sule)?s?|pills?|puffs?|inhalers?|ointment|cream|drops?|suppositor(?:y|ies)|injections?)\b";
const MEDICINE_WORD: &str = r"\b(?:medicines?|medications?|meds|prescriptions?|antibiotics?|blood thinners?|pain ?killers?|pain relievers?|nsaids?|steroids?|opioids?|laxatives?|stool softeners?|water pills?|vitamins?|supplements?|antacids?|doses?)\b";

/// The `locking` crate keeps the list of names. One list is safer than two copies.
fn drug_names() -> String {
    let names = include_str!("../../locking/src/drugs.txt").split_whitespace();
    format!(r"\b(?:{})\b", names.collect::<Vec<_>>().join("|"))
}
static DRUG_NAME: Pattern = LazyLock::new(|| pattern(&drug_names()));
static MEDICINE: Pattern =
    LazyLock::new(|| pattern(&format!("{}|{DOSE}|{MEDICINE_WORD}", drug_names())));
static STARTS_WITH_DRUG: Pattern = LazyLock::new(|| pattern(&format!("^{}", drug_names())));
/// "1,000 mg", but not a lab value such as "9.2 mg/dL".
const STRENGTH: &str = r"\d[\d,.]* ?(?:mg|mcg|µg|units?|meq|g)(?:/\d* ?ml\b|[^/\w]|$)";
/// "phenazopyridine 200 mg", for names that no list has.
static STARTS_WITH_STRENGTH: Pattern =
    LazyLock::new(|| pattern(&format!(r"^(?:[a-z][\w-]+ ){{1,3}}{STRENGTH}")));
const KIND: &str = r"\b(?:antibiotics?|blood thinners?|nsaids?|steroids?|opioids?|laxatives?|vitamins?|supplements?|antacids?)\b";
/// A text about one medicine, not about "this medicine".
static ONE_MEDICINE: Pattern =
    LazyLock::new(|| pattern(&format!("{}|{STRENGTH}|{KIND}", drug_names())));
static HOW_MUCH: Pattern = LazyLock::new(|| pattern(&format!("{DOSE}|{FREQUENCY}")));
static HOW_OFTEN: Pattern = LazyLock::new(|| pattern(FREQUENCY));
static DOSE_AND_FREQUENCY: Pattern =
    LazyLock::new(|| pattern(&format!("(?:{DOSE}).*(?:{FREQUENCY})")));
static MEDICATION_LABEL: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:new|changed?|continued?|start(?:ed)?|as needed|increased?|decreased?|resumed?)\b ?(?::|-|–|—)",
    )
});
static MEDICATION_VERB: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:please |then |you (?:should|can|may|will need to|need to|must) |(?:next|starting)\b[^,]*, )?(?:take|use|apply|inject|inhale|start|begin|continue|keep taking|resume|restart|finish|complete|increase|decrease|reduce|change|switch|give|swallow|chew|place|put|instill|spray|insert)\b",
    )
});
static TAKE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:take|taking|use|using|apply|inject|inhale|start|restart|resume|continue|keep|give|finish)\b",
    )
});

/// Whether a word turns an instruction around.
#[derive(Clone, Copy, PartialEq)]
pub enum Guard {
    None,
    /// "Do not", "avoid", "instead of", or a stop that depends on something or is mixed with "take".
    Forbids,
    /// "Stop", "hold", "discontinued", or "no longer".
    Stops,
}

/// Uses of the guard words that say nothing about whether to take a medicine.
static HARMLESS: Pattern = LazyLock::new(|| {
    let not =
        r"(?:do not|don['’]?t|does not|doesn['’]?t|is not|isn['’]?t|are not|cannot|can['’]?t)";
    pattern(&[
        r"\b(?:no|not) (?:more|less|later) than\b",
        r"\bno (?:refills?|changes?|known|fasting)\b",
        &format!(r"\b(?:if|when) (?:you|it|they|symptoms|(?:the|your) \w+) (?:still )?{not}(?: stop)?\b"),
        r"\b(?:does not|doesn['’]?t|did not|will not|won['’]?t) (?:go away|get better|help|improve|work|stop|heal|come up)\b",
        r"\b(?:do not|don['’]?t|never) (?:stop|skip|miss|hold|pause|discontinue|run out)\b",
        r"\b(?:do not|don['’]?t) (?:take|use) (?:it |this |this medicine )?(?:with|more than|on an empty|longer than)\b",
        // The end of a course, not a stop now.
        r"\btells? you to stop\s*(?:[.,;]|$)",
        r"\bthen (?:stop|discontinue)(?: it)?\s*(?:[.,;]|$)",
        r"\b(?:stop|pause|quit)(?: (?:all|any))? (?:smoking|vaping|drinking|eating|driving|exercis\w*|activit\w*|working|walking|using tobacco|by|in|at)\b",
        r"\bhold (?:(?:firm |gentle |steady )?pressure|on ?to|still|your (?:arm|breath|head|urine)|the (?:rail|hand)\w*|(?:it |the \w+ |your \w+ )?(?:under|upright|against))\b",
        r"\b(?:stitches|staples|sutures|drain|bandage|dressing|cast)\b[^.]*\bremoved\b",
        r"\bd/?c (?:home|to|date|summary|instructions|diagnos\w*)\b",
        r"\bwears? off\b",
    ]
    .join("|"))
});
static STOP_WORD: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:stop(?:ped|ping)?|hold(?:ing)?|held|discontinu\w*|d/?c['’]?d?|paused?|quit|no longer|cease|suspend\w*|removed|come off|taken off|withh[eo]ld|cancel\w*|inactive)\b",
    )
});
/// "Do not stop", "before you stop", "hold if your pulse is low", and "D/C meds", which can also
/// mean "discharge medicines".
static UNCLEAR_STOP: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"\b(?:not|don['’\x{{FFFD}}]?t|never|without|before|if|when)(?: you)?(?: to| ever| suddenly| just)? (?:stop|hold|discontinu)|\b(?:stop|hold|discontinue)(?: \w+){{0,3}} if\b|\bhold for (?:hr|sbp|bp|heart|pulse|blood|low|sedation|loose)\b|\bd/?c (?:{MEDICINE_WORD})|\w/ ?stop\b|\bstop ?/ ?\w"
    ))
});
/// Words that raise a doubt about a medicine. The list is wide, because the only effect is that
/// the medicine is shown as unclear.
static DOUBT_WORD: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:not|(?:don|won|can|isn|wasn|aren|shouldn|mustn)['’\x{FFFD}]?ts?|cannot|never|no|none|avoid\w*|refrain|skip|omit|off|except\w*|exception|instead|replac\w*|restart\w*|under no circumstances|at no time|nothing by mouth|ask)\b",
    )
});
/// "STOP" at the end of a table row.
static STATUS_AT_END: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:stop(?:ped)?(?: taking)?|on hold|hold|held|discontinued?|no longer needed|suspended|removed)\W*$",
    )
});
/// The "stop" governs these verbs, so they do not mean that the medicine is one to take.
static STOP_TAKING: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:stop(?:ped|ping)?|quit|no longer(?: need to| needs? to)?) (?:taking|take|using|use)\b|\bcontinue to (?:hold|stop)\b",
    )
});

/// Finds a word that turns the instruction in this sentence or heading around.
/// The position of the word does not matter. A mix of "take" and "stop" is a doubt.
pub fn guard(text: &str) -> Guard {
    let text = HARMLESS.replace_all(text, " ");
    let stop = STOP_WORD.is_match(&text);
    if stop && !UNCLEAR_STOP.is_match(&text) {
        let also_takes = TAKE.is_match(&STOP_TAKING.replace_all(&text, " stop "));
        if !also_takes || STATUS_AT_END.is_match(&text) || STOP_START.is_match(&text) {
            return Guard::Stops;
        }
    }
    if stop || DOUBT_WORD.is_match(&text) {
        Guard::Forbids
    } else {
        Guard::None
    }
}

/// Whether a line could be about the medicine on the next line or the one before it, as "STOP", "Status: held", and "Do not take until Friday" are.
pub fn casts_doubt(text: &str) -> bool {
    static NOT_TAKING: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:not|never|don['’\x{FFFD}]?t) (?:be |to |yet |need to )?(?:take|taking|use|using|start|continue|resume|restart|allowed)\b|\b(?:except\w*|exception|instead|replac(?:ed|es|ing)|restart\w*|come off|skip)\b",
        )
    });
    let words = text.split_whitespace().count();

    let could_hide_a_word = words <= 3 && text.contains(crate::UNKNOWN_CHARACTER);
    let text = HARMLESS.replace_all(text, " ");
    could_hide_a_word || STOP_WORD.is_match(&text) || NOT_TAKING.is_match(&text)
}

/// "amlodipine 5 mg", and not only a name, as in "Commonly known as: Glucotrol".
pub fn names_strength(text: &str) -> bool {
    HAS_STRENGTH.is_match(text)
}

/// "Do not stop taking apixaban". The next sentence often says why, as in "Stopping it can cause a
/// stroke".
pub fn says_not_to_stop(text: &str) -> bool {
    STOP_WORD.is_match(text) && !casts_doubt(text)
}

pub fn starts_with_medicine(text: &str) -> bool {
    STARTS_WITH_STRENGTH.is_match(text) || STARTS_WITH_DRUG.is_match(text)
}

/// "amlodipine 5 mg daily STOP" is about its own medicine. "Insulin replaces this" is not.
pub fn is_medicine_row(text: &str) -> bool {
    static ABOUT_ABOVE: Pattern =
        LazyLock::new(|| pattern(r"\b(?:this|it|above|replac\w*|instead|switch\w*)\b"));
    let names_first = STARTS_WITH_STRENGTH.is_match(text)
        || STARTS_WITH_DRUG.is_match(text) && HAS_STRENGTH.is_match(text);
    names_first && !ABOUT_ABOVE.is_match(text)
}

/// "STOP" or "Stop taking this medicine" alone, without "these medicines" or a colon. In some tables it
/// belongs to the medicine above it, and in others to the one below.
pub fn is_lone_status(text: &str) -> bool {
    static LIST_NAME: Pattern = LazyLock::new(|| {
        pattern(r"\b(?:medications|medicines|meds|prescriptions|drugs|these|following|pills)\b|:$")
    });
    static ABOVE: Pattern = LazyLock::new(|| pattern(r"\babove\b"));
    static GO_AHEAD: Pattern = LazyLock::new(|| {
        pattern(r"^(?:x )?(?:continued?|start(?:ed)?|new|resumed?|changed?|same|take)$")
    });
    static DO_NOT: Pattern = LazyLock::new(|| pattern(r"^(?:do not|don['’]?t)$"));
    (!LIST_NAME.is_match(text) || ABOVE.is_match(text))
        && !DO_NOT.is_match(text)
        && (guard(text) != Guard::None || GO_AHEAD.is_match(text))
}

static STOP_START: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:please |you (?:should|must|need to) )?(?:stop|hold|discontinue|d/?c|pause|quit)\b",
    )
});

/// "these medicines", "home meds", and "the following".
pub fn names_medicine_list(text: &str) -> bool {
    names_medicine(text) || THESE.is_match(text)
}

pub fn names_medicine(text: &str) -> bool {
    MEDICINE.is_match(text)
}

/// Whether a line in a list of stopped medicines is about a medicine to take after all.
pub fn is_new_medicine(text: &str) -> bool {
    MEDICATION_LABEL.is_match(text) && guard(text) == Guard::None
}

/// "It can raise your blood pressure" is about the medicine in the sentence before it.
pub fn starts_with_pronoun(text: &str) -> bool {
    static PRONOUN: Pattern = LazyLock::new(|| pattern(r"^(?:it|this|these|they)\b"));
    PRONOUN.is_match(text)
}

pub fn names_one_medicine(text: &str) -> bool {
    ONE_MEDICINE.is_match(text)
}

/// A line about the medicine above it, such as "Take 1 tablet daily" or "Status: Stopped".
pub fn is_medicine_detail(text: &str) -> bool {
    static DETAIL: Pattern = LazyLock::new(|| {
        pattern(
            r"^(?:(?:take|chew|swallow|inject|use|apply|inhale|place|put|give|dissolve):? (?:(?:[\d./½¼]+|one|two|three|half|an?)(?: (?:to|or) \w+)? (?:\w+ )?(?:tab|cap|pill|unit|puff|drop|spray|patch|ml|teaspoon|tablespoon|packet)\w*|it\b|this\b|on\b|with\b|before\b|after\b)|(?:next dose|last dose|reason|status|comment|note|what changed|directions|how to take(?: it)?) ?:)",
        )
    });
    // "Take 1 tablet of Zorvexa" is about another medicine.
    static OF: Pattern = LazyLock::new(|| pattern(r"\bof\b"));
    // In "Take 2 tablets (12.5 mg)" and "Inject 14 units", the amount is about the medicine above.
    static AMOUNT: Pattern = LazyLock::new(|| pattern(r"\([^)]*\)|^\w+ \d[\d.,]* units?\b"));
    DETAIL.is_match(text)
        && !ONE_MEDICINE.is_match(&AMOUNT.replace_all(text, " "))
        && !DRUG_NAME.is_match(text)
        && !OF.is_match(text)
}

fn stops_medicine(text: &str) -> bool {
    guard(text) == Guard::Stops
        && (STOP_START.is_match(text) || STOP_TAKING.is_match(text) || names_medicine(text))
}

fn takes_medicine(text: &str) -> bool {
    if is_background(text) {
        return false;
    }
    let names_medicine = names_medicine(text);
    MEDICATION_LABEL.is_match(text) && names_medicine
        || MEDICATION_VERB.is_match(text) && names_medicine
        || DOSE_AND_FREQUENCY.is_match(text)
        || DRUG_NAME.is_match(text) && HOW_OFTEN.is_match(text)
}

// Warning signs

const SYMPTOMS: &str = r"\b(?:pain|fever|chills|bleed\w*|blood|breath\w*|chok\w*|dizz\w*|faint\w*|pass(?:ing)? out|weak\w*|numb\w*|swell\w*|swollen|red(?:ness)?|pus|drainage|vomit\w*|nause\w*|throw\w* up|diarrhea|constipat\w*|rash|hives|itch\w*|confus\w*|seizures?|headaches?|cough\w*|palpitations|heartbeat|heart rate|stools?|urin\w*|vision|speech|speaking|stroke|infection|temperature|worse\w*|unconscious|suicid\w*|harm\w*|sweat\w*|weight|dehydrat\w*|symptoms?|jaundice|yellow|sob|n/v|lips|tongue|collapse\w*)\b";
static SYMPTOM: Pattern = LazyLock::new(|| pattern(SYMPTOMS));

/// "Your wife called 911" is a fact.
static PAST_CALL: Pattern = LazyLock::new(|| pattern(r"\bcalled 9-?1-?1\b"));
/// "The office will call you" is not a reason to call.
static CALLS_YOU: Pattern =
    LazyLock::new(|| pattern(r"\b(?:call|contact|phone|ring|notify) you\b"));
static EMERGENCY: Pattern = LazyLock::new(|| {
    let place = r"(?:emergency|(?-i:ER|ED)\b|hospital)";
    let go = r"(?:go|return|come|head|get|report|proceed)(?: back| directly| straight| immediately| right away)*";
    pattern(&format!(
        r"\b9-?1-?1\b|\b{go} to (?:the |your |an |any )?(?:nearest |closest |local )?{place}|\b(?:seek|get|needs?|requires?|obtain|visit|call|calling)\b[^.]*\b(?:emergency|immediate|urgent)\b|\b(?:seek|get)\b[^.]*\b(?:care|help|attention)\b[^.]*\b(?:immediately|right away|at once|now)\b|\bcall (?:for )?an ambulance|\btake you to (?:the |an )?(?:nearest )?{place}|\b(?:is|are) an? (?:medical )?emergency"
    ))
});
static CALL: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:call|ring|contact|notify|tell|phone|alert|inform|page (?:your|the|us|dr)|reach out to|check with)\b|\blet (?:your|us|the)\b[^.]*\bknow\b|\b(?:should|must|needs? to) know\b|\breport(?:ed)?\b[^.]*\b(?:to|any)\b|\breport \w+|\b(?:see|return to|come back to) (?:your|the|our|a) (?:doctor|surgeon|clinic|office|provider)\b",
    )
});
static CONDITION: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:if|when|for|with|any|means|should you|as soon as|develop|report(?:ed)?)\b")
});
static RIGHT_AWAY: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:right away|immediately|at once|now|as soon as possible|promptly|same day|today|without delay|stat|asap|urgent(?:ly)?)\b",
    )
});
static WATCH: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:watch|look|monitor|check)\b[^.]*\bfor\b[^.]*\b(?:signs?|symptoms?|infection|bleeding|redness|fever|swelling)\b|\b(?:seek|get) (?:medical|care|help)|\b(?:do not|don['’]?t|never) (?:wait|delay|ignore)\b",
    )
});
/// Reasons to call that are not a warning sign.
static CALL_FOR_VISIT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:to (?:schedule|make|set up|book|arrange|confirm|reschedule|cancel)|reschedule|cancel|appointment)\b",
    )
});
static CALL_WITH_QUESTIONS: Pattern =
    LazyLock::new(|| pattern(r"\b(?:questions?|concerns?|refills?|test results|billing)\b"));
static ASK_FIRST: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:please )?(?:ask|check with|talk to|call|tell|consult|speak with)\b[^.]*\b(?:before|about)\b",
    )
});

pub fn names_symptom(text: &str) -> bool {
    SYMPTOM.is_match(text)
}

pub fn more_urgent(a: Urgency, b: Urgency) -> Urgency {
    let rank = |urgency| match urgency {
        Emergency => 3,
        CallNow => 2,
        Call => 1,
        NotStated => 0,
    };
    if rank(a) > rank(b) { a } else { b }
}

fn warning(text: &str) -> Option<Category> {
    if EMERGENCY.is_match(text) && !PAST_CALL.is_match(text) {
        return Some(WarningSign(Emergency));
    }
    let names_symptom = names_symptom(text);
    let calls = CALL.is_match(&CALLS_YOU.replace_all(text, " "));
    if calls && (names_symptom || CONDITION.is_match(text)) {
        let other_reason = CALL_FOR_VISIT.is_match(text)
            || CALL_WITH_QUESTIONS.is_match(text)
            || ASK_FIRST.is_match(text);
        if names_symptom || !other_reason {
            let is_now = RIGHT_AWAY.is_match(text);
            return Some(WarningSign(if is_now { CallNow } else { Call }));
        }
    }
    // "Vomiting for more than a day?" is a sign, and the next sentence says what to do.
    let is_question = names_symptom && text.ends_with('?');
    (is_question || WATCH.is_match(text)).then_some(WarningSign(NotStated))
}

// Visits and tests

static VISIT: Pattern = LazyLock::new(|| {
    pattern(
        r"\bfollow(?:ing)?[- ]?up\b|\bf/u\b|\bnext visit\b|\bappointments?\b|\breferr(?:al|ed)\b|^(?:please )?(?:schedule|book|arrange)\b|\bcheck-?up\b|\b(?:see|visit|call|return to|come back to) (?:your |the |our |with )?(?:primary|family|regular|dr\b|doctor|surgeon|cardiolog|specialist|clinic|office|pcp\b|provider|\w+ologist)|\b(?:return|come back) (?:in|on|for)\b|\bto (?:schedule|book|make|set up|arrange)\b|\b(?:stitches|sutures|staples|drain|catheter|cast)\b.*\b(?:removed|out|checked)\b",
    )
});
const TEST: &str = r"(?:blood (?:test|work|draw|count)s?|labs?|lab (?:work|tests?)|x-?rays?|ct|mri|ultrasound|echocardiogram|ekg|ecg|inr|colonoscopy|endoscopy|mammogram|stress test|scan|biopsy|bone density|urine test|potassium|creatinine|hemoglobin|a1c|cbc|bmp)";
const TIME: &str = r"(?:\b(?:in|within|on|by|after) (?:about |the next )?(?:\d|one|two|three|four|six|a |an |jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec|mon|tue|wed|thu|fri|sat|sun|next)|\d{1,2}/\d{1,2}/\d{2,4}|\bnext (?:week|month)|\btomorrow|\d ?[ap]\.?m\b)";
static TEST_TO_DO: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"\b(?:repeat|recheck|get|have|need|schedule|due for)\b.*\b{TEST}\b|\b{TEST}\b.*{TIME}|{TIME}.*\b{TEST}\b"
    ))
});
static DOCTOR_AND_TIME: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"\b(?:dr\.?|clinic|cardiology|neurology|primary care|physical therapy|oncology|urology|orthopedics|\w+ologist)\b.*{TIME}"
    ))
});
static VISIT_DETAIL: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:phone|tel|telephone|fax|contact|address|location|where|time|with|suite|reason|provider|specialty|department|purpose) ?:|(?:phone|tel|fax|suite|room) \(?\d|\(?\d{3}\)?[- ]\d{3})",
    )
});

/// Whether an entry in a list of visits looks like one. Other entries stay unsorted.
pub fn looks_like_visit(text: &str) -> bool {
    static PLACE: Pattern = LazyLock::new(|| {
        pattern(&format!(
            r"\b(?:dr\b|doctor|nurse|clinic|center|hospital|office|pcp|surgeon|surgery|therap\w+|rehab|\w+ology|\w+ologist|exam|{TEST}|tests?|panel|shot|vaccine|monitor|removal|visit|primary care|dentist)\b"
        ))
    });
    static WHEN: Pattern = LazyLock::new(|| {
        pattern(&format!(
            r"{TIME}|\b\d+ ?(?:wks?|weeks?|months?|days?)\b|\d:\d\d"
        ))
    });
    PLACE.is_match(text) || WHEN.is_match(text) && !names_symptom(text)
}

pub fn is_visit_detail(text: &str) -> bool {
    VISIT_DETAIL.is_match(text)
}

fn visit(text: &str) -> bool {
    VISIT.is_match(text) && !RESULT.is_match(text)
        || !is_background(text)
            && !RESULT.is_match(text)
            && (TEST_TO_DO.is_match(text) || DOCTOR_AND_TIME.is_match(text))
}

// Activity and other care

const ACTIVITY: &str = r"\b(?:lift\w*|driv(?:e|ing)|exercis\w*|walk\w*|swim\w*|bath(?:s|e|ing|tubs?)?|tub|shower\w*|sex\w*|work|school|sports?|run(?:ning)?|jog\w*|climb\w*|stairs|bend\w*|twist\w*|push\w*|pull\w*|strain\w*|heavy|machinery|heavier|fly(?:ing)?|travel\w*|weight[- ]bearing|bear weight|put weight|activit(?:y|ies)|gym|yard ?work|housework|crutches|bed rest|rest)\b";
static ABOUT_ACTIVITY: Pattern = LazyLock::new(|| pattern(ACTIVITY));
static NEGATIVE: Pattern = LazyLock::new(|| {
    // The unknown character can stand in for the apostrophe of "don't".
    let starts_with_no = format!(
        r"^(?:no|nothing) (?:\w+ ){{0,3}}?(?:{ACTIVITY}|alcohol|smoking|tobacco|food|solid|salt|nsaids|aspirin|ibuprofen|caffeine)"
    );
    pattern(&format!(
        r"\b(?:do not|don['’\x{{FFFD}}]?t|never|(?:should|must|may|can|are) not|cannot|can['’]?t|shouldn['’]?t|mustn['’]?t|avoid(?:ing)?|refrain|not to|under no circumstances|at no time|not allowed|nothing by mouth|stay away from)\b|\b(?:but|and) no\b|{starts_with_no}"
    ))
});
/// "If you do not feel better" and "you do not have pneumonia" forbid nothing.
static NEGATIVE_FACT: Pattern = LazyLock::new(|| {
    let not = r"(?:do not|don['’]?t|cannot|can['’]?t|are not|can not|may not)";
    pattern(&format!(
        r"\b(?:if|when) (?:you|it|they|symptoms) (?:still )?{not}\b|\b(?:we|they|it|tests?|results?|doctors?) {not}\b|\byou {not} (?:have|know|remember|feel|seem|appear)\b"
    ))
});
static CARE_VERB: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:please |try to |also,? |ok(?:ay)? to |you (?:should|may|can|must|need to|will need to) |(?:until|for|during|when|while|after|before|if)\b[^,]*, )*(?:take|drink|eat|wear|keep|use|change|wash|clean|check|weigh|walk|rest|elevate|raise|apply|measure|monitor|record|bring|increase|remove|limit|sleep|shower|bathe|return|resume|start|continue|gradually|get|stay|ask|write|empty|press|bend|talk|tell|consult|check with|call|follow|cover|pat|soak|rinse|leave|go|climb|put|skip|throw|avoid|place|ice|cut|quit|stop|hold|reduce|slowly|cough|breathe|gargle|sit|stand|lie|move|begin|make|report|be sure|be careful|remember|always|only|have)\b",
    )
});
static ACTIVITY_LIMIT: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:as tolerated|sexual activity|weight[- ]bearing|bed rest|light duty|off work)\b")
});

static NO_START: Pattern = LazyLock::new(|| pattern(r"^no (?:more )?\w+"));

fn forbids(text: &str) -> bool {
    let text = NEGATIVE_FACT.replace_all(text, "");
    NEGATIVE.is_match(&text) || NO_START.is_match(&text) && names_medicine(&text)
}

fn care(text: &str) -> Option<Category> {
    let negative = forbids(text);
    if !negative && !CARE_VERB.is_match(text) && !ACTIVITY_LIMIT.is_match(text) {
        return None;
    }
    if ABOUT_ACTIVITY.is_match(text) || ACTIVITY_LIMIT.is_match(text) {
        return Some(Restriction);
    }
    // "Call us with questions" is not worth an item, but every "do not" is.
    if !negative && CALL_WITH_QUESTIONS.is_match(text) {
        return None;
    }
    Some(Precaution)
}

// Sentences

/// What happened during the stay, table headers, and facts about the patient.
static BACKGROUND: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:you|he|she|they|patient|the patient|we|your \w+) (?:were|was|had|have been|has been|came|received|presented|got|did|gave|underwent|tolerated)\b|(?:none|n/a|not applicable)\b|thank you|(?:medication|medicine|drug|name)s?(?: name)? (?:dose|dosage|how|instructions|strength)|(?:patient|name|dob|date of birth|mrn|admitted|discharged|admission date|discharge date|attending|age|sex|room|account|printed|allergies)(?: \w+)?:)|\b(?:was|were) (?:given|treated|started|admitted)\b",
    )
});
static RESULT: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:showed|shows|revealed|was normal|were normal|was negative|was done|were done|was performed|were drawn|received|unremarkable)\b",
    )
});

pub fn is_background(text: &str) -> bool {
    BACKGROUND.is_match(text)
}

pub fn starts_with_instruction(text: &str) -> bool {
    static NEGATIVE_START: Pattern = LazyLock::new(|| {
        pattern(
            r"^(?:please )?(?:do not|don['’\x{FFFD}]?t|never|avoid|see|schedule|new:|continue:|changed:|as needed:)",
        )
    });
    CARE_VERB.is_match(text)
        || MEDICATION_VERB.is_match(text)
        || NEGATIVE_START.is_match(text)
        || MEDICATION_LABEL.is_match(text)
}

/// Under a heading such as "Hospital course", only a direct instruction counts.
pub fn is_clear_instruction(text: &str, category: Category) -> bool {
    starts_with_instruction(text)
        || matches!(category, WarningSign(_))
        || matches!(category, Restriction | Precaution)
        || category == StopMedication && STOP_START.is_match(text)
}

static FORBID_START: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:please |important: |you (?:should|must) )?(?:do not|don['’\x{FFFD}]?t|not|never|avoid|no)\b",
    )
});

/// What a sentence means without its heading. The order matters: a sentence that names a warning
/// sign and a medicine is a warning, and a medicine is one to take only without any doubt.
pub fn category(text: &str) -> Option<Category> {
    if let Some(warning) = warning(text) {
        return Some(warning);
    }
    if stops_medicine(text) {
        return Some(StopMedication);
    }
    let care = care(text);
    let guarded = guard(text) != Guard::None;
    if FORBID_START.is_match(text) && forbids(text) {
        return care;
    }
    if takes_medicine(text) {
        if !guarded {
            return Some(Medication);
        }
        // "You should not drive while taking oxycodone every day."
        let about_activity = care == Some(Restriction) && forbids(text);
        return Some(if about_activity {
            Restriction
        } else {
            UnclearMedication
        });
    }
    if forbids(text) {
        return care;
    }
    if visit(text) {
        return Some(Appointment);
    }
    // "Metformin 1,000 mg" or "You will not take warfarin", without a clear instruction.
    let names_medicine_only = HAS_STRENGTH.is_match(text) || guarded && DRUG_NAME.is_match(text);
    let is_fact = is_background(text) || RESULT.is_match(text);
    care.or((names_medicine_only && !is_fact).then_some(UnclearMedication))
}

static HAS_STRENGTH: Pattern = LazyLock::new(|| pattern(STRENGTH));

/// Whether a line under a warning is an instruction of its own, which ends the list of signs.
pub fn ends_warning_list(text: &str, bulleted: bool) -> bool {
    static OWN_CALL: Pattern = LazyLock::new(|| {
        pattern(r"^(?:please )?(?:call|dial|ring|contact|notify|tell|go to|seek|get|if)\b")
    });
    match category(text) {
        Some(Medication | UnclearMedication | StopMedication | Appointment) => {
            starts_with_instruction(text) && (names_medicine(text) || !names_symptom(text))
        }
        Some(WarningSign(urgency)) => !bulleted && urgency != NotStated && OWN_CALL.is_match(text),
        Some(Restriction | Precaution) => {
            FORBID_START.is_match(text) && !names_symptom(text) && !ALONE.is_match(text)
        }
        None => false,
    }
}

static ALONE: Pattern = LazyLock::new(|| pattern(r"\b(?:yourself|wait)\b"));

/// The urgency of "Call 911." alone, which needs the sentence before it to make sense.
pub fn bare_call(text: &str) -> Option<Urgency> {
    if names_symptom(text) || CONDITION.is_match(text) || is_visit_detail(text) {
        return None;
    }
    if EMERGENCY.is_match(text) {
        return Some(Emergency);
    }
    let urgency = if RIGHT_AWAY.is_match(text) {
        CallNow
    } else {
        Call
    };
    CALL.is_match(text).then_some(urgency)
}

/// Whether a sentence adds to the item before it in the same paragraph.
pub fn belongs_to_previous(previous: Category, own: Option<Category>, text: &str) -> bool {
    match (previous, own) {
        (Medication | UnclearMedication | StopMedication, Some(Medication)) => {
            is_medicine_detail(text)
        }
        (Appointment, Some(Appointment)) => {
            CALL_START.is_match(text) && text.split_whitespace().count() <= 6
        }
        // "Do not drive yourself" after "Call 911 if you have chest pain".
        (WarningSign(_), Some(Restriction | Precaution)) => ALONE.is_match(text),
        _ => false,
    }
}

// Headings

const MEDICINES: &str = r"(?:medications?|medicines?|meds|prescriptions?|drugs)";
static STOP_HEADING: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"^(?:stop(?:ped)?|hold|on hold|discontinued?|d/c['’]?d|no longer(?: tak(?:e|ing)| needed)?)$|^(?:(?:please )?(?:stop|stopped|discontinued?|hold|held|do not take|don['’]?t take)(?: (?:taking|using|these|the|following|your|all|home|any|of))* {MEDICINES}(?: [a-z ]+)?|(?:stop|hold|do not) (?:taking|take)(?: the following| these)?|{MEDICINES} (?:to|you should|that (?:were|are|have been)|we)(?: have)? (?:stop|stopped|hold|avoid|not take|discontinued?|on hold))(?: [a-z ]+)?$"
    ))
});
static MEDICATION_HEADING: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"^(?:(?:your|discharge|home|current|new|changed?|continued?|active|the|list|of|start|keep|taking|take|how|you|these|following|daily|as needed|scheduled|updated) )*{MEDICINES}(?: (?:list|table|chart|instructions?|changes|schedule|to (?:take|continue|start|change)|you (?:should|will|need to) take|at (?:home|discharge)|after discharge))*$|^{MEDICINES} (?:we|that (?:we|were)|you)(?: have)? (?:changed|started|added|should take|need to take)$|^(?:new|start|continue|changed?|as needed)$"
    ))
});
/// Lists of what the patient took before the stay. Some of it can be stopped now.
static OLD_LIST: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:prior|before|previous|past|old|former|earlier|admission|pre-?(?:admission|admit|hospital)|home|were|was|had been|used to|took)\b",
    )
});
static SAYS_TO_CONTINUE: Pattern =
    LazyLock::new(|| pattern(r"\b(?:continue|resume|restart|keep (?:taking|using|on))\b"));
static TAKE_AT_HOME: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:to|should|need to|will|must) take (?:at|when you (?:go|get)) home\b")
});

/// Whether a heading names a list of medicines from before the stay, without saying to continue.
fn names_old_list(name: &str) -> bool {
    OLD_LIST.is_match(&TAKE_AT_HOME.replace_all(name, " "))
        && !SAYS_TO_CONTINUE.is_match(name)
        && names_medicine(name)
}

/// Whether the rules know what a line between two medicines means, such as "Medicine Dose Status"
/// and "You had surgery." They say nothing about the medicines below.
pub fn is_known_note(text: &str) -> bool {
    static COLUMNS: Pattern = LazyLock::new(|| {
        pattern(
            r"^(?:(?:medications?|medicines?|drugs?|names?|dose|dosage|how|when|why|what|often|much|to|take|taken|given|last|next|frequency|route|directions|instructions|strength|status|action|reason|for|continue|stop|/|time|times|notes?|comments?) *)+\??$",
        )
    });
    COLUMNS.is_match(text)
        || is_facility(text)
        || is_page_header(text)
        || is_medicine_detail(text)
        || heading(text).is_some()
        || inline_heading(text).is_some()
        || is_background(text) && !names_medicine_list(text)
}

/// Whether a line names a symptom, and not only the use of a medicine, as "Pain medicines" does.
pub fn names_own_symptom(text: &str) -> bool {
    static KIND_OF_MEDICINE: Pattern =
        LazyLock::new(|| pattern(&format!(r"\b\w+ (?:{MEDICINE_WORD})")));
    names_symptom(&KIND_OF_MEDICINE.replace_all(text, " "))
}

/// Whether a line above a medicine could be the heading of a list, in words that no rule knows.
/// It could say that the list is an old one, so the medicines below it are unclear.
pub fn could_be_about_medicines_below(text: &str, bulleted: bool) -> bool {
    // A sentence without these words is a note. It raises a doubt only about the next medicine.
    let is_sentence = text.ends_with(['.', '!']);
    let names_list = names_medicine_list(text);
    let is_item = names_one_medicine(text) || category(text).is_some();
    let is_other_entry = bulleted || names_symptom(text) || is_sentence;
    !is_known_note(text) && !is_item && (names_list || !is_other_entry)
}

static VISIT_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|next|upcoming|scheduled|future|recommended|discharge|post-discharge|outpatient) )*(?:follow[- ]?ups?|f/u|appts?|appointments?|visits?|referrals?|(?:upcoming|future|scheduled) (?:tests?|labs?|visits?)|tests? (?:to have|you need|to do))(?: (?:care|appointments?|visits?|instructions?|plan|tests?|and|with|your|doctors?|providers?|information|needed))*$",
    )
});
static ACTIVITY_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|physical|home|discharge|daily) )*(?:activity|activities|exercise|mobility|lifting|driving|bathing|showering|return to work|restrictions|limitations)(?: (?:and|&|or|/|restrictions?|limitations|instructions?|levels?|guidelines|limits|precautions|exercise|rest|bathing|driving|work))*$",
    )
});
static CARE_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|home|special|other|discharge|general|safety|fall) )*(?:diet|nutrition|eating|food|fluids|precautions|safety|self[- ]care|home care|care at home|(?:wound|incision|skin|dressing|cast|drain|catheter) care|special instructions|(?:things|what) to avoid|do not|don['’]?t|avoid|never|pain (?:control|management))(?: (?:and|&|/|instructions?|precautions|nutrition|fluids|diet|restrictions|at home|care))*$",
    )
});
static BACKGROUND_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|the|principal|primary|secondary|admission|discharge|admitting|final|past|medical|surgical|family|social|known|recent|pending|brief) )*(?:reason for|why you|what happened|diagnos[ei]s|hospital course|hospital stay|history|allerg|vital|labs?\b|lab results|laboratory|results|procedures?|tests? (?:done|performed|results)|patient (?:information|details|data|name|education|profile)|condition|summary|about your|immunizations?|vaccines|care team|insurance|consult|imaging|findings|assessment|physical exam|questions|signature|attending|complete blood count|basic metabolic|comprehensive metabolic|\w+ panel|key$)[^.]*$",
    )
});
/// "Call 911 if you have" and "Call your doctor for any of the following".
static WARNING_INTRODUCTION: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:if|if you|if you (?:have|notice|experience|develop|get|are|feel|see)(?: any)?|for|when|following\b[^.,:]*|any of these\b[^.,:]*|occurs?)$",
    )
});

/// "ER:", "911:", and "EMERGENCY ROOM".
static EMERGENCY_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:call|dial|go|to|the|nearest|or|and|if|for|now|immediately|right|away) )*(?:9-?1-?1|er|ed|emergency(?: room| department| care| help)?)(?: (?:or|and|if|for|now|immediately|right|away|call|go|to|the|9-?1-?1|er|ed|emergency|room))*$",
    )
});
static QUESTION: Pattern =
    LazyLock::new(|| pattern(r"^(?:what|which|when|how|who|where|why|do|should|can)\b[^.?]*\?$"));

/// How a line is written. A line in another style than the list above it can be a heading.
#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Plain,
    TitleCase,
    Capitals,
}

pub fn style(text: &str) -> Style {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters >= 2 && !text.contains(char::is_lowercase) {
        return Style::Capitals;
    }
    let mut long_words = text.split_whitespace().filter(|word| word.len() > 3);
    let is_title = text.starts_with(char::is_uppercase)
        && text.split_whitespace().count() >= 2
        && !text.contains(|c: char| c.is_ascii_digit())
        && long_words.all(|word| !word.starts_with(char::is_lowercase));
    if is_title {
        Style::TitleCase
    } else {
        Style::Plain
    }
}

pub fn introduces_signs(text: &str) -> bool {
    WARNING_INTRODUCTION.is_match(text)
}

/// Whether a line has the length and the ending of a heading, and does not name one medicine.
fn could_be_heading(name: &str, most_words: usize) -> bool {
    name.split_whitespace().count() <= most_words
        && !name.ends_with(['.', '!', ';', ','])
        && !ONE_MEDICINE.is_match(name)
}

/// The topic of a line that is a heading because of its words.
pub fn heading(text: &str) -> Option<Topic> {
    let has_colon = text.ends_with(':');
    let name = text.trim_end_matches(':').trim_end();
    // A longer text is a paragraph.
    if name.len() > 200 || sentences(name).len() > 1 || name.ends_with(['.', '!', ';', ',']) {
        return None;
    }
    if EMERGENCY_HEADING.is_match(name) && (has_colon || style(name) == Style::Capitals) {
        return Some(Topic::Items(WarningSign(Emergency)));
    }
    if !name.starts_with(char::is_uppercase) && !name.starts_with("911") {
        return None;
    }
    if QUESTION.is_match(name) {
        return question_topic(name);
    }
    let own = category(name);
    if let Some(WarningSign(_)) = own {
        let gives_no_reason = !names_symptom(name) && could_be_heading(name, 12);
        if has_colon || gives_no_reason || WARNING_INTRODUCTION.is_match(name) {
            return own.map(Topic::Items);
        }
    }
    let is_short = style(name) != Style::Plain || name.split_whitespace().count() <= 4;
    let is_short_call = is_short && !names_symptom(name);
    // "Call MD:" gives no reason, because the reasons are below it.
    if (has_colon || is_short_call)
        && CALL_START.is_match(name)
        && !is_visit_detail(text)
        && !CALL_FOR_VISIT.is_match(name)
        && !CALL_WITH_QUESTIONS.is_match(name)
    {
        return Some(Topic::Items(WarningSign(heading_urgency(name))));
    }
    let is_about_other = matches!(own, Some(WarningSign(_) | Appointment | Restriction));
    if names_old_list(name) && !is_about_other && could_be_heading(name, 12) {
        return Some(Topic::Items(match guard(name) {
            Guard::None => UnclearMedication,
            Guard::Forbids | Guard::Stops => StopMedication,
        }));
    }
    let known = [
        (&STOP_HEADING, Topic::Items(StopMedication)),
        (&MEDICATION_HEADING, Topic::Items(Medication)),
        (&VISIT_HEADING, Topic::Items(Appointment)),
        (&ACTIVITY_HEADING, Topic::Items(Restriction)),
        (&CARE_HEADING, Topic::Items(Precaution)),
        (&BACKGROUND_HEADING, Topic::Background),
    ];
    for (heading, topic) in known {
        // "Labs in 2 weeks" starts like a heading for results, but it is an instruction.
        let is_instruction = topic == Topic::Background && own.is_some();
        if heading.is_match(name) && !is_instruction {
            return Some(topic);
        }
    }
    if let Some(topic) = careful_heading(name, own) {
        return Some(topic);
    }
    // "For the next 2 weeks, do not:" gives its meaning to the list below it.
    // "Amoxicillin 500 mg:" is an entry of a list, not an introduction.
    let introduces = has_colon && (!ONE_MEDICINE.is_match(name) || starts_with_instruction(name));
    introduces.then(|| own.map(Topic::Items))?
}

/// Words that `SYMPTOMS` has, but that name no sign of their own.
static GENERAL_SIGN: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:signs?|symptoms?|infection|(?:red|yellow|orange|green) zone)\b")
});

/// "RED ZONE: EMERGENCY" and "YELLOW ZONE: CALL YOUR DOCTOR" say what to do, but not when.
fn ends_with_call(name: &str) -> bool {
    name.split_once(": ")
        .is_some_and(|(_, rest)| bare_call(rest).is_some() || EMERGENCY_HEADING.is_match(rest))
}

/// Headings in words that no pattern above knows, where missing the heading could cause harm.
fn careful_heading(name: &str, own: Option<Category>) -> Option<Topic> {
    static DANGER: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:zone|warnings?|danger|emergency|urgent|life-threatening|red flags?|alarm|precautions?|return if|signs of (?:infection|trouble)|(?:signs?|symptoms?|problems?|changes) to (?:report|watch|look)|when to (?:call|seek|get|contact|go|return|worry))\b",
        )
    });
    static NOT_DANGER: Pattern =
        LazyLock::new(|| pattern(r"\b(?:contacts?|course|visit|physician|summary|record)\b"));
    // "Things You Should Not Do", "DON'TS", "Activities to avoid", and "For 2 weeks you may not".
    static FORBIDS: Pattern = LazyLock::new(|| {
        pattern(
            r"^(?:things|what|activities|foods?|items)\b.*\b(?:not|avoid|never|don['’]?t)\b|^don['’]?ts$|^not allowed$|\b(?:may|should|must|can|do) not(?: do)?$|\bto avoid\b",
        )
    });
    // "Avoid these medicines while taking warfarin" names a medicine, but the list is below it.
    if guard(name) != Guard::None && THESE.is_match(name) && names_medicine(name) {
        return Some(Topic::Items(StopMedication));
    }
    if !could_be_heading(name, 10) {
        return None;
    }
    // "Black stools   Go to the emergency room" is a row of a table, with its own sign.
    let names_sign_and_call = names_symptom(&GENERAL_SIGN.replace_all(name, " "))
        && matches!(own, Some(WarningSign(Emergency | CallNow | Call)));
    if DANGER.is_match(name)
        && !NOT_DANGER.is_match(name)
        && !(name.contains(": ") && !ends_with_call(name))
        && !names_sign_and_call
        && matches!(own, None | Some(Precaution | WarningSign(_)))
    {
        return Some(Topic::Items(WarningSign(heading_urgency(name))));
    }
    if FORBIDS.is_match(name) {
        return Some(Topic::Items(Precaution));
    }
    let names_list = names_medicine(name) || THESE.is_match(name);
    match guard(name) {
        Guard::Stops if names_list || STOP_START.is_match(name) || STATUS_AT_END.is_match(name) => {
            (!names_symptom(name)).then_some(Topic::Items(StopMedication))
        }
        Guard::Forbids if THESE.is_match(name) => {
            let is_about_medicines = names_medicine(name) || TAKE.is_match(name);
            Some(Topic::Items(if is_about_medicines {
                StopMedication
            } else {
                Precaution
            }))
        }
        // "Ask your doctor about these medicines".
        Guard::Forbids if names_list && style(name) != Style::Plain => {
            Some(Topic::Items(UnclearMedication))
        }
        _ => None,
    }
}

static THESE: Pattern =
    LazyLock::new(|| pattern(r"\b(?:these|the following)\b(?: \w+)?(?: medic\w+| meds| pills)?"));

/// The topic of a line that is a heading because of its place: a list with bullets starts below
/// it, or it ends with a colon, or it is written like a heading.
pub fn heading_by_place(text: &str, before_bullets: bool) -> Option<Topic> {
    static PILLS: Pattern = LazyLock::new(|| pattern(r"\bpills\b"));
    static VISITS: Pattern =
        LazyLock::new(|| pattern(r"\b(?:visits?|appointments?|appts?|follow[- ]?ups?)\b"));
    let name = text.trim_end_matches(':').trim_end();
    if !could_be_heading(name, 12) || names_symptom(name) && !before_bullets {
        return None;
    }
    let own = category(name);
    if !before_bullets && (style(name) == Style::Plain || own.is_some()) {
        return None;
    }
    // The other words of the heading are unknown, so they prove nothing about these medicines.
    if names_medicine(name) || PILLS.is_match(name) {
        return Some(Topic::Items(UnclearMedication));
    }
    if VISITS.is_match(name) {
        return Some(Topic::Items(Appointment));
    }
    if ABOUT_ACTIVITY.is_match(name) {
        return Some(Topic::Items(Restriction));
    }
    if !before_bullets {
        return None;
    }
    match own {
        Some(Restriction | Precaution | Appointment | WarningSign(_)) => own.map(Topic::Items),
        _ if guard(name) != Guard::None => Some(Topic::Items(Precaution)),
        _ => Some(Topic::Unknown),
    }
}

/// "RED ZONE", "Yellow light:", and "RED - Call 911".
static ZONE_START: Pattern = LazyLock::new(|| {
    pattern(r"^(?:the )?(?:red|yellow|orange|green)(?: (?:zone|light|flags?)\b| ?[:(–—-])")
});

pub fn starts_with_zone(text: &str) -> bool {
    ZONE_START.is_match(text)
}

/// How urgent a list is below a line that names a zone, 911, or the emergency room.
pub fn urgent_heading(text: &str) -> Option<Urgency> {
    static IS_EMERGENCY: Pattern = LazyLock::new(|| pattern(r"^emergency\b|\ban emergency\b"));
    static OTHER_EMERGENCY: Pattern = LazyLock::new(|| {
        pattern(r"\bemergency (?:contacts?|course|visit|physician|summary|record)\b")
    });
    let names_emergency = EMERGENCY.is_match(text) || IS_EMERGENCY.is_match(text);
    if is_background(text) || PAST_CALL.is_match(text) || OTHER_EMERGENCY.is_match(text) {
        return None;
    }
    if names_emergency {
        Some(Emergency)
    } else {
        starts_with_zone(text).then(|| heading_urgency(text))
    }
}

/// Whether the text is a full sentence with a sign of its own, or looks back at the signs above it.
/// "Call 911 for chest pain." needs no list below it.
pub fn is_whole_warning(text: &str) -> bool {
    static LOOKS_BACK: Pattern = LazyLock::new(|| pattern(r"\b(?:these|this|above)\b"));
    text.ends_with(['.', '!']) && (names_symptom(text) || LOOKS_BACK.is_match(text))
}

static LIST_INTRODUCTION: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:signs? of|these|any of|(?:the )?following|such as|also|problems?|reasons?)\b|:$")
});

/// Whether the text needs the list below it, and is not a row such as "Chest pain - call 911".
pub fn introduces_list(text: &str) -> bool {
    !is_whole_warning(text) && (LIST_INTRODUCTION.is_match(text) || !names_symptom(text))
}

/// Whether a line such as "RED ZONE: Call 911 if you have chest pain" already names its sign.
/// "RED ZONE - call 911 if you have" does not.
pub fn is_zone_with_sign(text: &str) -> bool {
    static CONDITION_AND_SIGN: Pattern = LazyLock::new(|| pattern(r"\b(?:if|when) \w"));
    if !starts_with_zone(text) || introduces_signs(text.trim_end_matches(':')) {
        return false;
    }
    let introduces = LIST_INTRODUCTION.is_match(text);
    if names_symptom(&GENERAL_SIGN.replace_all(&ZONE_START.replace(text, " "), " ")) {
        return is_whole_warning(text) || !introduces;
    }
    // "if you gain 3 pounds" is a sign in words that no list has.
    !introduces && CONDITION_AND_SIGN.is_match(text)
}

/// Whether a line below a warning with its own sign is one more sign.
pub fn is_another_sign(text: &str, bulleted: bool) -> bool {
    let could_be_sign = match category(text) {
        None | Some(WarningSign(_)) => bulleted || names_own_symptom(text),
        // "- You cannot wake up", but not "- Weigh yourself every morning".
        Some(Restriction | Precaution) => bulleted && !starts_with_instruction(text),
        _ => false,
    };
    could_be_sign && heading(text).is_none() && !ends_warning_list(text, bulleted)
}

static CALL_START: Pattern =
    LazyLock::new(|| pattern(r"^(?:please )?(?:call|contact|notify|tell|phone|ring)\b"));

fn heading_urgency(name: &str) -> Urgency {
    static NAMES_EMERGENCY: Pattern = LazyLock::new(|| {
        pattern(r"\b(?:9-?1-?1|emergency|life-threatening|red zone|(?-i:ER|ED))\b")
    });
    if NAMES_EMERGENCY.is_match(name) {
        Emergency
    } else if CALL.is_match(name) {
        if RIGHT_AWAY.is_match(name) {
            CallNow
        } else {
            Call
        }
    } else {
        NotStated
    }
}

/// "What medicines should I take?"
fn question_topic(name: &str) -> Option<Topic> {
    static HELP: Pattern = LazyLock::new(|| {
        pattern(
            r"\b(?:call|contact|worry|get help|emergency|9-?1-?1|(?-i:ER|ED)|doctor right away)\b",
        )
    });
    static VISITS: Pattern = LazyLock::new(|| {
        pattern(r"\b(?:appointments?|visits?|follow[- ]?up|see my|see the|need to see)\b")
    });
    if names_medicine(name) {
        return Some(match guard(name) {
            Guard::None if names_old_list(name) => Topic::Items(UnclearMedication),
            Guard::None => Topic::Items(Medication),
            Guard::Forbids | Guard::Stops => Topic::Items(StopMedication),
        });
    }
    if HELP.is_match(name) {
        return Some(Topic::Items(WarningSign(heading_urgency(name))));
    }
    if VISITS.is_match(name) {
        return Some(Topic::Items(Appointment));
    }
    if guard(name) != Guard::None {
        return Some(Topic::Items(Precaution));
    }
    if ABOUT_ACTIVITY.is_match(name) {
        return Some(Topic::Items(Restriction));
    }
    // "Vomiting for more than a day?" is not a heading.
    (!names_symptom(name)).then_some(Topic::Unknown)
}

/// The part before the colon in "Diet: low salt", with its topic.
pub fn inline_heading(text: &str) -> Option<(&str, Topic)> {
    let colon = text.find(": ")?;
    let prefix = &text[..=colon];
    // The medicines of an old list can start on the line of its heading.
    static BEFORE_THE_STAY: Pattern = LazyLock::new(|| {
        pattern(r"^(?:prior to|before|on|pre-?) ?(?:admission|admit|arrival|hospital)\b")
    });
    if BEFORE_THE_STAY.is_match(prefix) && !SAYS_TO_CONTINUE.is_match(prefix) {
        return Some((prefix, Topic::Items(UnclearMedication)));
    }
    // "NEW:" and "STOP:" label one medicine in a list. They do not start a section.
    if MEDICATION_LABEL.is_match(prefix) || !prefix.contains(' ') && STOP_START.is_match(prefix) {
        return None;
    }
    // "Do not take: aspirin" is a sentence with a colon, and `guard` understands it.
    let topic = heading(prefix)?;
    // "Lab: A1c in 3 months" is a visit.
    let is_instruction = topic == Topic::Background && category(text).is_some();
    (topic != Topic::Unknown && !is_instruction).then_some((prefix, topic))
}

/// Whether the next lines also belong to a heading that shares its line with text.
pub fn inline_heading_continues(topic: Topic) -> bool {
    matches!(
        topic,
        Topic::Items(WarningSign(_) | StopMedication | UnclearMedication | Medication)
    )
}

/// Whether an unreadable line has the shape of a heading with a list below it.
pub fn could_introduce_list(text: &str) -> bool {
    static SHAPE: Pattern =
        LazyLock::new(|| pattern(r"(?::|\b(?:medications?|medicines?|following|taking|stop))$"));
    SHAPE.is_match(text) || could_introduce_signs(text)
}

pub fn could_introduce_signs(text: &str) -> bool {
    static SHAPE: Pattern = LazyLock::new(|| {
        pattern(r"\b(?:if|for|when|if you (?:have|notice|experience|develop|feel)):?$")
    });
    SHAPE.is_match(text)
}

/// Whether a line is written like a heading, although its words are not known.
/// `list` is the style of the entries above it, if there are any under the same heading.
pub fn looks_like_heading(text: &str, list: Option<Style>) -> bool {
    let name = text.trim_end_matches(':');
    let is_entry = ONE_MEDICINE.is_match(name)
        || HOW_MUCH.is_match(name)
        || names_symptom(name)
        || is_visit_detail(text)
        || category(name).is_some();
    if is_entry || text.split_whitespace().count() > 8 || text.ends_with(['.', '!', ',', ';']) {
        return false;
    }
    if text.ends_with(':') {
        return true;
    }
    // The first line of a list is an entry, and the next entries look like it.
    let Some(list) = list else {
        return false;
    };
    let style = style(text);
    style != Style::Plain && style != list
}
