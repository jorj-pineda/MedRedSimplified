//! Measures this process, so it holds only one test: another one would change the numbers.
#![cfg(target_os = "macos")]

use worker::protocol::{
    MAX_CHANGED_ROWS, MAX_LINES, MAX_TEXT_BYTES, MAX_TOKENS, MAX_UNREAD, Response,
};

/// The highest "physical footprint" of this process so far, in bytes.
fn peak_memory() -> u64 {
    // SAFETY: the structure holds only numbers, and the pointer is valid during the call.
    unsafe {
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        let pointer = (&raw mut usage).cast();
        let result = libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, pointer);
        assert_eq!(result, 0);
        usage.ri_lifetime_max_phys_footprint
    }
}

/// The largest answer that the app accepts: every limit is reached at once.
#[test]
fn the_largest_answer_needs_little_memory() {
    let mut payload = 1u32.to_le_bytes().to_vec();
    payload.extend([612f32.to_le_bytes(), 792f32.to_le_bytes()].concat());
    payload.extend((MAX_LINES as u32).to_le_bytes());
    let per_line = MAX_TOKENS / MAX_LINES;
    let mut text_left = MAX_TEXT_BYTES;
    for _ in 0..MAX_LINES {
        payload.push(0);
        payload.extend((per_line as u32).to_le_bytes());
        for _ in 0..per_line {
            let length = text_left.min(MAX_TEXT_BYTES.div_ceil(MAX_TOKENS));
            text_left -= length;
            payload.extend([0; 17]);
            payload.extend((length as u32).to_le_bytes());
            payload.extend(std::iter::repeat_n(b'a', length));
        }
    }
    for count in [MAX_UNREAD, MAX_CHANGED_ROWS] {
        payload.extend((count as u32).to_le_bytes());
        payload.resize(payload.len() + count * 16, 0);
    }
    let mut message = vec![3];
    message.extend((payload.len() as u32).to_le_bytes());
    message.extend(&payload);
    drop(payload);

    let before = peak_memory();
    let answer = Response::read(&mut message.as_slice());
    let used = (peak_memory() - before) / 1_000_000;
    assert!(matches!(answer, Ok(Some(Response::Pages(_)))));
    eprintln!(
        "a message of {} MB used {used} MB",
        message.len() / 1_000_000
    );
    assert!(used < 200, "{used} MB");
}
