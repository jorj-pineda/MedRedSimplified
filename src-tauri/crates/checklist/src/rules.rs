//! The words that show what a heading or a sentence means. The patterns ignore case.

use std::sync::LazyLock;

use regex::Regex;

use crate::Category::{
    self, Appointment, Medication, Precaution, Restriction, StopMedication, WarningSign,
};
use crate::Topic;
use crate::Urgency::{Call, CallNow, Emergency, NotStated};

type Pattern = LazyLock<Regex>;

fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).unwrap()
}

// Layout

static BULLET: Pattern = LazyLock::new(|| {
    pattern(r"^(?:[•●○◦▪■□☐·*‣–—-]|\[ ?\]|>|(?-i:o)|(?-i:[a-z])[.)]|\(?\d{1,2}[.)])(?:\s+|$)")
});
static PAGE_NUMBER: Pattern = LazyLock::new(|| pattern(r"^page \d+(?: of \d+)?$"));
static MID_SENTENCE: Pattern = LazyLock::new(|| {
    pattern(
        r"(?:\b(?:a|an|the|your|and|or|to|of|for|with|without|in|on|at|by|from|if|not|any|than|every|until|unless|before|after|take|taking|call|see|is|are|be|when|while|dr\.|mr\.|mrs\.|ms\.)|[a-z]-)$",
    )
});
static SPLIT_WORD: Pattern = LazyLock::new(|| pattern(r"[a-z]-$"));
static LIST_INTRODUCTION_END: Pattern =
    LazyLock::new(|| pattern(r"^(?:any|one|some)?(?: ?of)? ?(?:the following|these)\b[^.]*:$"));
static DATE_START: Pattern = LazyLock::new(|| pattern(r"^\d{1,2}[/-]\d{1,2}\b"));

/// Splits a bullet or a list number such as "2." from the text after it.
pub fn split_bullet(line: &str) -> (bool, &str) {
    match BULLET.find(line) {
        Some(bullet) => (true, line[bullet.end()..].trim_start()),
        None => (false, line),
    }
}

pub fn is_page_number(text: &str) -> bool {
    PAGE_NUMBER.is_match(text)
}

pub fn ends_mid_sentence(text: &str) -> bool {
    MID_SENTENCE.is_match(text)
}

pub fn ends_with_split_word(text: &str) -> bool {
    SPLIT_WORD.is_match(text)
}

/// "any of the following:" after "Call your doctor right away if you have".
pub fn ends_list_introduction(text: &str) -> bool {
    LIST_INTRODUCTION_END.is_match(text)
}

pub fn starts_with_date(text: &str) -> bool {
    DATE_START.is_match(text)
}

static SENTENCE_END: Pattern = LazyLock::new(|| pattern(r"[.!?][)”]?\s+|;\s+"));
static NOT_A_SENTENCE_END: Pattern =
    LazyLock::new(|| pattern(r"\b(?:dr|mr|mrs|ms|st|vs|no|approx|e\.g|i\.e|[ap]\.m)\.\s+$"));

/// Where each sentence starts and ends. A semicolon also ends one.
pub fn sentences(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = 0;
    for gap in SENTENCE_END.find_iter(text) {
        let next_is_lowercase = text[gap.end()..].starts_with(char::is_lowercase);
        let is_semicolon = gap.as_str().starts_with(';');
        if !is_semicolon
            && (next_is_lowercase || NOT_A_SENTENCE_END.is_match(&text[start..gap.end()]))
        {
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
static TAKE: Pattern = LazyLock::new(|| pattern(r"\b(?:take|continue|resume)\b"));

/// "Stop smoking" and "hold the railing" are not about a medicine.
static STOP_OTHER: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:stop|hold|pause|quit)(?: (?:all|any))? (?:smoking|vaping|drinking|eating|driving|exercis\w*|activit\w*|working|walking|if|and|what|when|using tobacco|(?:firm |gentle |steady )?pressure|a |an |on |onto |still|your (?:arm|breath|head|activit\w+)|the (?:rail|hand|activit|exercis)\w*)",
    )
});
static STOP_START: Pattern = LazyLock::new(|| {
    pattern(r"^(?:please |you (?:should|must|need to) )?(?:stop|hold|discontinue|pause|quit)\b")
});
static STOP_ANYWHERE: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:stop(?:ped)?|quit) taking|stop using|(?:should|must) (?:stop|hold)|no longer (?:need to )?(?:take|taking|use|need)|stopped|discontinued?|on hold|(?:-|–|—|:|\() ?(?:stop|hold|held)\b|(?:stop|hold|held)\)?\.?$)",
    )
});
/// "Do not stop", "until your doctor tells you to stop", and "before you stop".
static NOT_A_STOP: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:not|don['’\x{FFFD}]?t|never|until|unless|before|without|if|when)\b[^.]*\b(?:stop|hold|discontinu)|\bthen stop\b",
    )
});

pub fn names_medicine(text: &str) -> bool {
    MEDICINE.is_match(text)
}

/// Whether a line in a list of stopped medicines is about a medicine to take after all.
pub fn is_new_medicine(text: &str) -> bool {
    MEDICATION_LABEL.is_match(text) || text.to_lowercase().contains("instead")
}

fn stops_medicine(text: &str) -> bool {
    if NOT_A_STOP.is_match(text) || STOP_OTHER.is_match(text) {
        return false;
    }
    STOP_START.is_match(text) || (STOP_ANYWHERE.is_match(text) && names_medicine(text))
}

fn takes_medicine(text: &str) -> bool {
    if is_background(text) && !TAKE.is_match(text) {
        return false;
    }
    let names_medicine = names_medicine(text);
    MEDICATION_LABEL.is_match(text) && names_medicine
        || MEDICATION_VERB.is_match(text) && names_medicine
        || DOSE_AND_FREQUENCY.is_match(text)
        || DRUG_NAME.is_match(text) && HOW_OFTEN.is_match(text)
}

// Warning signs

const SYMPTOMS: &str = r"\b(?:pain|fever|chills|bleed\w*|blood|breath\w*|chok\w*|dizz\w*|faint\w*|pass(?:ing)? out|weak\w*|numb\w*|swell\w*|swollen|red(?:ness)?|pus|drainage|vomit\w*|nause\w*|throw\w* up|diarrhea|constipat\w*|rash|hives|itch\w*|confus\w*|seizures?|headaches?|cough\w*|palpitations|heartbeat|heart rate|stools?|urin\w*|vision|speech|speaking|stroke|infection|temperature|worse\w*|unconscious|suicid\w*|harm\w*|sweat\w*|weight|dehydrat\w*|symptoms?|jaundice|yellow)\b";
static SYMPTOM: Pattern = LazyLock::new(|| pattern(SYMPTOMS));

static EMERGENCY: Pattern = LazyLock::new(|| {
    let place = r"(?:emergency|(?-i:ER|ED)\b|hospital)";
    let go = r"(?:go|return|come|head|get|report|proceed)(?: back| directly| straight| immediately| right away)*";
    pattern(&format!(
        r"\b(?:call|dial|phone|ring)\b[^.;]*\b911\b|\b911\b.*\b(?:if|for)\b|\b{go} to (?:the |your |an |any )?(?:nearest |closest |local )?{place}|\b(?:seek|get|needs?|requires?|obtain|visit|call|calling)\b[^.]*\b(?:emergency|immediate|urgent)\b|\b(?:seek|get)\b[^.]*\b(?:care|help|attention)\b[^.]*\b(?:immediately|right away|at once|now)\b|\bcall (?:for )?an ambulance|\btake you to (?:the |an )?(?:nearest )?{place}|\b(?:is|are) an? (?:medical )?emergency"
    ))
});
static CALL: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:call|ring|contact|notify|tell|phone|alert|inform|page|reach out to|check with)\b|\blet (?:your|us|the)\b[^.]*\bknow\b|\b(?:should|must|needs? to) know\b|\breport(?:ed)?\b[^.]*\b(?:to|any)\b|\breport \w+|\b(?:see|return to|come back to) (?:your|the|our|a) (?:doctor|surgeon|clinic|office|provider)\b",
    )
});
static CONDITION: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:if|when|for|with|any|means|should you|as soon as|develop|report(?:ed)?)\b")
});
static RIGHT_AWAY: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:right away|immediately|at once|now|as soon as possible|promptly|same day|without delay)\b",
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

fn warning(text: &str) -> Option<Category> {
    if EMERGENCY.is_match(text) {
        return Some(WarningSign(Emergency));
    }
    let names_symptom = names_symptom(text);
    if CALL.is_match(text) && CONDITION.is_match(text) {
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
        r"\bfollow(?:ing)?[- ]?up\b|\bnext visit\b|\bappointments?\b|\breferr(?:al|ed)\b|^(?:please )?(?:schedule|book|arrange)\b|\bcheck-?up\b|\b(?:see|visit|call|return to|come back to) (?:your |the |our |with )?(?:primary|family|regular|dr\b|doctor|surgeon|cardiolog|specialist|clinic|office|pcp\b|provider|\w+ologist)|\b(?:return|come back) (?:in|on|for)\b|\bto (?:schedule|book|make|set up|arrange)\b|\b(?:stitches|sutures|staples|drain|catheter|cast)\b.*\b(?:removed|out|checked)\b",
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
        r"^(?:(?:phone|tel|telephone|address|location|where|time|with|fax|suite|reason|provider|specialty|department|purpose)\b|\(?\d{3}\)?[- ]\d{3})",
    )
});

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
        r"^(?:please |try to |also,? |you (?:should|may|can|must|need to|will need to) |(?:until|for|during|when|while|after|before|if)\b[^,]*, )*(?:take|drink|eat|wear|keep|use|change|wash|clean|check|weigh|walk|rest|elevate|raise|apply|measure|monitor|record|bring|increase|remove|limit|sleep|shower|bathe|return|resume|start|continue|gradually|get|stay|ask|talk|tell|consult|check with|call|follow|cover|pat|soak|rinse|leave|go|climb|put|skip|throw|avoid|place|ice|cut|quit|stop|hold|reduce|slowly|cough|breathe|gargle|sit|stand|lie|move|begin|make|report|be sure|be careful|remember|always|only|have)\b",
    )
});
static ACTIVITY_LIMIT: Pattern = LazyLock::new(|| {
    pattern(r"\b(?:as tolerated|sexual activity|weight[- ]bearing|bed rest|light duty|off work)\b")
});

fn forbids(text: &str) -> bool {
    NEGATIVE.is_match(&NEGATIVE_FACT.replace_all(text, ""))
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
        r"\b(?:showed|shows|revealed|was normal|were normal|was negative|was done|were done|was performed|were drawn|unremarkable)\b",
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
    CARE_VERB.is_match(text) || NEGATIVE_START.is_match(text) || MEDICATION_LABEL.is_match(text)
}

/// Under a heading such as "Hospital course", only a direct instruction counts.
pub fn is_clear_instruction(text: &str, category: Category) -> bool {
    starts_with_instruction(text)
        || matches!(category, WarningSign(_))
        || matches!(category, Restriction | Precaution)
        || category == StopMedication && STOP_START.is_match(text)
}

/// What a sentence means without its heading. The order matters: a sentence that names a warning
/// sign and a medicine is a warning, and one that says "stop" is never a medicine to take.
pub fn category(text: &str) -> Option<Category> {
    if let Some(warning) = warning(text) {
        return Some(warning);
    }
    if stops_medicine(text) {
        return Some(StopMedication);
    }
    let care = care(text);
    let forbids = forbids(text);
    // "Take 1 tablet daily and do not crush it" is still a medicine to take.
    if takes_medicine(text) && (!forbids || MEDICATION_VERB.is_match(text)) {
        return Some(Medication);
    }
    if forbids {
        return care;
    }
    if visit(text) {
        return Some(Appointment);
    }
    care
}

/// The urgency of "Call 911." alone, which needs the sentence before it to make sense.
pub fn bare_call(text: &str) -> Option<Category> {
    if names_symptom(text) || CONDITION.is_match(text) {
        return None;
    }
    if EMERGENCY.is_match(text) {
        return Some(WarningSign(Emergency));
    }
    let urgency = if RIGHT_AWAY.is_match(text) {
        CallNow
    } else {
        Call
    };
    CALL.is_match(text).then_some(WarningSign(urgency))
}

/// Whether a sentence adds to the item before it in the same paragraph.
pub fn belongs_to_previous(previous: Category, own: Option<Category>, text: &str) -> bool {
    static VISIT_CALL: Pattern =
        LazyLock::new(|| pattern(r"^(?:please )?(?:call|bring|arrive|phone|come)\b"));
    static ALONE: Pattern = LazyLock::new(|| pattern(r"\b(?:yourself|wait)\b"));
    match (previous, own) {
        // "Do not crush it" must stay with the medicine that it is about.
        (Medication | StopMedication, Some(Medication | Precaution)) => !DRUG_NAME.is_match(text),
        (Appointment, Some(Appointment | Precaution)) => VISIT_CALL.is_match(text),
        // "Do not drive yourself" after "Call 911 if you have chest pain".
        (WarningSign(_), Some(Restriction | Precaution)) => ALONE.is_match(text),
        _ => false,
    }
}

// Headings

const MEDICINES: &str = r"(?:medications?|medicines?|meds|prescriptions?|drugs)";
static STOP_HEADING: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"^(?:(?:please )?(?:stop|stopped|discontinued?|hold|held|do not take|don['’]?t take)(?: (?:taking|using|these|the|following|your|all|home|any|of))* {MEDICINES}|(?:stop|hold|do not) (?:taking|take)(?: the following| these)?|{MEDICINES} (?:to|you should|that (?:were|are|have been)|we)(?: have)? (?:stop|stopped|hold|avoid|not take|discontinued?|on hold))(?: [a-z ]+)?$"
    ))
});
static MEDICATION_HEADING: Pattern = LazyLock::new(|| {
    pattern(&format!(
        r"^(?:(?:your|discharge|home|current|new|changed?|continued?|active|the|list|of|start|keep|taking|take|how|you|these|following|daily|as needed|scheduled|updated) )*{MEDICINES}(?: (?:list|instructions?|changes|schedule|to (?:take|continue|start|change)|you (?:should|will|need to) take|at (?:home|discharge)|after discharge))*$|^(?:new|start|continue|changed?|as needed)$"
    ))
});
static VISIT_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|upcoming|scheduled|future|recommended|discharge|post-discharge|outpatient) )*(?:follow[- ]?ups?|appointments?|referrals?|(?:upcoming|future|scheduled) (?:tests?|labs?|visits?)|tests? (?:to have|you need|to do))(?: (?:care|appointments?|visits?|instructions?|plan|tests?|and|with|your|doctors?|providers?|information|needed))*$",
    )
});
static ACTIVITY_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|physical|home|discharge|daily) )*(?:activity|activities|exercise|mobility|lifting|driving|bathing|showering|return to work|restrictions|limitations)(?: (?:and|&|or|/|restrictions?|limitations|instructions?|levels?|guidelines|limits|precautions|exercise|rest|bathing|driving|work))*$",
    )
});
static CARE_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|home|special|other|discharge|general|safety|fall) )*(?:diet|nutrition|eating|food|fluids|precautions|safety|self[- ]care|home care|care at home|(?:wound|incision|skin|dressing|cast|drain|catheter) care|special instructions|(?:things|what) to avoid|pain (?:control|management))(?: (?:and|&|/|instructions?|precautions|nutrition|fluids|diet|restrictions|at home|care))*$",
    )
});
static WARNING_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:[a-z,]+ ){0,4}(?:(?:warning|danger|alarm|emergency) (?:signs?|symptoms?)|red flags?|signs of (?:infection|trouble)|(?:signs?|symptoms?|problems?|changes) to (?:report|watch|look))(?: [a-z ]+)?$|^when to (?:call|seek|get|contact|go|return|worry)\b[^.]*$",
    )
});
static BACKGROUND_HEADING: Pattern = LazyLock::new(|| {
    pattern(
        r"^(?:(?:your|the|principal|primary|secondary|admission|discharge|admitting|final|past|medical|surgical|family|social|known|recent|pending|brief) )*(?:reason for|why you|what happened|diagnos[ei]s|hospital course|hospital stay|history|allerg|vital|labs?\b|lab results|laboratory|results|procedures?|tests? (?:done|performed|results)|patient|condition|summary|about your|immunizations?|vaccines|care team|insurance|consult|imaging|findings|assessment|physical exam|questions|signature|attending|complete blood count|basic metabolic|comprehensive metabolic|\w+ panel|key$)[^.]*$",
    )
});
/// "Call 911 if you have" and "Call your doctor for any of the following".
static WARNING_INTRODUCTION: Pattern = LazyLock::new(|| {
    pattern(
        r"\b(?:if|if you|if you (?:have|notice|experience|develop|get|are|feel|see)(?: any)?|for|when|following\b[^.,:]*|any of these\b[^.,:]*|occurs?)$",
    )
});

pub fn heading(text: &str) -> Option<Topic> {
    let has_colon = text.ends_with(':');
    let name = text.trim_end_matches(':').trim_end();
    if name.ends_with(['.', '!', '?', ';', ',']) || !name.starts_with(char::is_uppercase) {
        return None;
    }
    if let Some(category @ WarningSign(_)) = category(name) {
        let is_command = name.split_whitespace().count() <= 5 && !names_symptom(name);
        if has_colon || is_command || WARNING_INTRODUCTION.is_match(name) {
            return Some(Topic::Items(category));
        }
    }
    if WARNING_HEADING.is_match(name) {
        let urgency = match warning(name) {
            Some(WarningSign(urgency)) => urgency,
            _ if name.to_lowercase().contains("911") => Emergency,
            _ if name.to_lowercase().contains("emergency") => Emergency,
            _ if CALL.is_match(name) => Call,
            _ => NotStated,
        };
        return Some(Topic::Items(WarningSign(urgency)));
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
        let is_instruction = topic == Topic::Background && category(name).is_some();
        if heading.is_match(name) && !is_instruction {
            return Some(topic);
        }
    }
    // "For the next 2 weeks, do not:" gives its meaning to the list below it.
    // "Amoxicillin 500 mg:" is an entry of a list, not an introduction.
    let introduces = has_colon && (!DRUG_NAME.is_match(name) || starts_with_instruction(name));
    introduces.then(|| category(name).map(Topic::Items))?
}

/// The part before the colon in "Diet: low salt", with its topic.
pub fn inline_heading(text: &str) -> Option<(&str, Topic)> {
    let colon = text.find(": ")?;
    let prefix = &text[..=colon];
    // "NEW:" and "STOP:" label one medicine in a list. They do not start a section.
    if MEDICATION_LABEL.is_match(prefix) || !prefix.contains(' ') && STOP_START.is_match(prefix) {
        return None;
    }
    Some((prefix, heading(prefix)?))
}

/// Whether the next lines also belong to a heading that shares its line with text.
/// Losing a warning or a "stop" is worse than keeping one line too many under it.
pub fn inline_heading_continues(topic: Topic) -> bool {
    matches!(topic, Topic::Items(WarningSign(_) | StopMedication))
}

/// Whether an unreadable line has the shape of a heading with a list below it.
pub fn could_introduce_list(text: &str) -> bool {
    static SHAPE: Pattern = LazyLock::new(|| {
        pattern(
            r"(?::|\b(?:if|for|when|if you (?:have|notice|experience|develop|feel)|medications?|medicines?|following))$",
        )
    });
    SHAPE.is_match(text)
}

/// A short line in capitals or with a colon at the end, whatever it says.
pub fn looks_like_heading(text: &str) -> bool {
    let is_short = text.split_whitespace().count() <= 8;
    let has_letters = text.chars().filter(|c| c.is_alphabetic()).count() >= 4;
    let in_capitals = has_letters && !text.contains(char::is_lowercase);
    let has_end = text.ends_with(['.', '!', '?', ',']);
    // "DO NOT DRIVE" is an instruction, not a heading.
    is_short && !has_end && (text.ends_with(':') || in_capitals && category(text).is_none())
}
