//! Translates one segment of a document at a time into plain Spanish, on this computer.
//!
//! The model only sees text from `locking::lock`, and nothing it writes leaves this crate before
//! `LockedSegment::verify` accepts it.
//!
//! Types that hold text do not implement `Debug`, so that it cannot reach a log by accident.

mod model;
mod words;

pub use locking::{DateOrder, LeaveOriginal, Part, Rejection, VerifiedRewrite};
use locking::{Language, lock};
pub use model::{Model, ModelError, check_size};

pub enum Translation {
    Verified(VerifiedRewrite),
    /// The app must show the original text.
    Original(Reason),
}

/// Why there is no translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    /// The text was not safe to give to the model.
    NotSent(LeaveOriginal),
    /// The last translation did not pass the checks.
    Rejected(Rejection),
    /// The model did not finish. The text may be too long, or nobody wants it any more.
    NoAnswer,
}

/// The second try lets the model choose other words, because the first one always gives the same
/// answer for the same text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Try {
    First,
    Second,
}

/// Translates one segment. `dates` comes from `DateOrder::of_document`.
///
/// `write` gives locked text to the model and returns what it wrote. The app does that in another
/// process, and calls this in its own, so that nothing skips the checks. Nothing starts after
/// `is_wanted` returns false.
pub fn translate(
    source: &str,
    dates: Option<DateOrder>,
    is_wanted: impl Fn() -> bool,
    mut write: impl FnMut(&str, Try) -> Option<String>,
) -> Translation {
    let segment = match lock(source, dates) {
        Ok(segment) => segment,
        Err(reason) => return Translation::Original(Reason::NotSent(reason)),
    };
    let mut reason = Reason::NoAnswer;
    for attempt in [Try::First, Try::Second] {
        if !is_wanted() {
            return Translation::Original(Reason::NoAnswer);
        }
        reason = match write(segment.text_for_model(), attempt) {
            None => Reason::NoAnswer,
            Some(answer) => match segment.verify(&answer, Language::Spanish) {
                Ok(rewrite) => return Translation::Verified(rewrite),
                Err(rejection) => Reason::Rejected(rejection),
            },
        };
    }
    Translation::Original(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "Do not take ibuprofen 200 mg.";

    /// Translates with fixed answers instead of a model. Also returns the text the model saw.
    fn run(source: &str, answers: [Option<&str>; 2]) -> (Result<String, Reason>, Vec<String>) {
        let mut seen = Vec::new();
        let translation = translate(
            source,
            None,
            || true,
            |text, attempt| {
                assert_eq!(attempt == Try::Second, seen.len() == 1);
                seen.push(text.to_string());
                answers[seen.len() - 1].map(str::to_string)
            },
        );
        let result = match translation {
            Translation::Verified(rewrite) => Ok(rewrite.text()),
            Translation::Original(reason) => Err(reason),
        };
        (result, seen)
    }

    #[test]
    fn puts_the_source_values_into_the_translation() {
        let (result, seen) = run(SOURCE, [Some("No tome {1} {2}."), None]);
        assert_eq!(result, Ok("No tome ibuprofen 200 mg.".to_string()));
        assert_eq!(seen, ["Do not take {1} {2}."]);
    }

    #[test]
    fn tries_once_more_and_then_keeps_the_original() {
        let wrong = Some("Tome {1} {2}.");
        let (result, seen) = run(SOURCE, [wrong, Some("No tome {1} {2}.")]);
        assert_eq!(result, Ok("No tome ibuprofen 200 mg.".to_string()));
        assert_eq!(seen.len(), 2);

        let (result, seen) = run(SOURCE, [wrong, wrong]);
        assert_eq!(result, Err(Reason::Rejected(Rejection::Negation)));
        assert_eq!(seen.len(), 2);

        let (result, _) = run(SOURCE, [wrong, None]);
        assert_eq!(result, Err(Reason::NoAnswer));
    }

    #[test]
    fn does_not_try_again_after_a_stop() {
        let tries = std::cell::Cell::new(0);
        let write = |_: &str, _| {
            tries.set(tries.get() + 1);
            Some("Tome {1} {2}.".to_string())
        };
        translate(SOURCE, None, || tries.get() == 0, write);
        assert_eq!(tries.get(), 1);
    }

    #[test]
    fn does_not_send_unclear_text_to_the_model() {
        let (result, seen) = run("Hold for SBP < 100.", [None, None]);
        let reason = Reason::NotSent(LeaveOriginal::UnclearPhrase);
        assert_eq!(result, Err(reason));
        assert!(seen.is_empty());
    }
}
