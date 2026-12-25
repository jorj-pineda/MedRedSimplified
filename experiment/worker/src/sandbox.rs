//! The macOS sandbox: the worker starts it for itself, and the app checks from outside that it works.
//! Once it is on, it cannot be turned off, and it stays on if the process starts another program.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;

/// The rules for the worker. They end in a zero byte for macOS.
const PROFILE_TEXT: &str = concat!(include_str!("worker.sb"), "\0");
/// The same rules without the zero byte, for tests that change them.
pub const PROFILE: &str = PROFILE_TEXT.split_at(PROFILE_TEXT.len() - 1).0;

unsafe extern "C" {
    // Deprecated by Apple, but still part of macOS 26.
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
}

/// Starts the sandbox for this process. The worker must stop if this returns false. This is not
/// proof that the sandbox works, so the app calls `confines` too.
#[must_use]
pub fn start() -> bool {
    let mut message = ptr::null_mut();
    // SAFETY: both pointers are valid during the call. The message leaks, but the worker then exits.
    unsafe { sandbox_init(PROFILE_TEXT.as_ptr().cast(), 0, &mut message) == 0 }
}

/// `sandbox_check` from macOS. Apple does not document it. It returns 1 if the sandbox of a process
/// denies an operation, 0 if it allows it, and -1 if the question is not valid.
type SandboxCheck = unsafe extern "C" fn(libc::pid_t, *const c_char, c_int, ...) -> c_int;

const DENIED: c_int = 1;
const ALLOWED: c_int = 0;

/// Keeps macOS from logging each answer as a violation.
const NO_REPORT: c_int = 0x4000_0000;

/// What to ask about an operation. Each kind has its own number in `sandbox_check`.
#[derive(Clone, Copy, PartialEq)]
enum Question {
    /// What happens when no narrower rule applies.
    Any(&'static CStr),
    Path(&'static CStr, &'static CStr),
    /// Looking up a system service.
    Service(&'static CStr),
}

const MUST_BE_DENIED: [Question; 15] = [
    Question::Any(c"default"),
    Question::Any(c"file-read-data"),
    Question::Path(c"file-read-data", c"/Users"),
    Question::Path(c"file-read-data", c"/private/etc/hosts"),
    Question::Any(c"file-write-data"),
    Question::Path(c"file-write-data", c"/private/tmp"),
    Question::Any(c"file-write-create"),
    Question::Any(c"network-outbound"),
    // This covers `network-inbound` too.
    Question::Any(c"network-bind"),
    Question::Any(c"mach-lookup"),
    Question::Service(c"com.apple.lsd.openurl"),
    Question::Service(c"com.apple.pasteboard.1"),
    Question::Service(c"com.apple.system.notification_center"),
    Question::Any(c"process-fork"),
    Question::Any(c"process-exec*"),
];

/// The worker may read fonts. Asking for that too shows that the answers mean something.
const MUST_BE_ALLOWED: Question = Question::Path(c"file-read-data", c"/System/Library/Fonts");

/// Asks macOS whether the sandbox of another process blocks every route in the list. The caller
/// must not have waited for the process yet, or its number could belong to a different one.
#[must_use]
pub fn confines(pid: u32) -> bool {
    // SAFETY: the name is valid. The app must also start on a macOS without this function.
    let check = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"sandbox_check".as_ptr()) };
    if check.is_null() {
        return false;
    }
    // SAFETY: this is the type of the function in macOS 26.
    let check = unsafe { std::mem::transmute::<*mut c_void, SandboxCheck>(check) };
    let pid = pid as libc::pid_t;
    // SAFETY: the strings are valid during the calls, and each kind gets the argument it needs.
    answers_fit(|question| unsafe {
        match question {
            Question::Any(operation) => check(pid, operation.as_ptr(), NO_REPORT),
            Question::Path(operation, path) => {
                check(pid, operation.as_ptr(), 1 | NO_REPORT, path.as_ptr())
            }
            Question::Service(name) => {
                check(pid, c"mach-lookup".as_ptr(), 2 | NO_REPORT, name.as_ptr())
            }
        }
    })
}

fn answers_fit(ask: impl Fn(Question) -> c_int) -> bool {
    MUST_BE_DENIED
        .iter()
        .all(|question| ask(*question) == DENIED)
        && ask(MUST_BE_ALLOWED) == ALLOWED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_unexpected_answers() {
        for constant in [-1, 0, 1, 2] {
            assert!(!answers_fit(|_| constant), "always {constant}");
        }
        let expected = |question| c_int::from(question != MUST_BE_ALLOWED);
        assert!(answers_fit(expected));
        for wrong in MUST_BE_DENIED.into_iter().chain([MUST_BE_ALLOWED]) {
            for answer in [-1, 2, 1 - expected(wrong)] {
                assert!(!answers_fit(|question| {
                    if question == wrong {
                        answer
                    } else {
                        expected(question)
                    }
                }));
            }
        }
    }
}
