//! Asks the reader before the window closes on an open document, because the app saves nothing.
//!
//! Rust stops the close and tells the interface, which shows the question. The interface has no
//! permission to close the window, only the `close_window` command.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::ipc::Channel;
use tauri::{State, WebviewWindow};

/// A working interface answers much sooner. Without this limit, holding Cmd+Q could close the
/// window before the reader sees the question.
const TIME_TO_ANSWER: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Question {
    channel: Option<Channel<()>>,
    /// When the app asked, until the interface says that it shows the question.
    unanswered_since: Option<Instant>,
}

#[derive(Default)]
pub struct Closing {
    question: Mutex<Question>,
}

impl Closing {
    /// Asks the interface to show the question. Returns false if the interface does not work, so
    /// that the reader can always close the window: it is gone, or it ignored an earlier try.
    pub fn ask(&self, now: Instant) -> bool {
        let mut question = self.question.lock().unwrap();
        if let Some(since) = question.unanswered_since {
            return now.duration_since(since) < TIME_TO_ANSWER;
        }
        let Some(channel) = &question.channel else {
            return false;
        };
        if channel.send(()).is_err() {
            return false;
        }
        question.unanswered_since = Some(now);
        true
    }

    fn watch(&self, channel: Channel<()>) {
        *self.question.lock().unwrap() = Question {
            channel: Some(channel),
            unanswered_since: None,
        };
    }

    fn question_is_shown(&self) {
        self.question.lock().unwrap().unanswered_since = None;
    }
}

/// Starts telling the interface when the reader tries to close the window. A second call replaces
/// the first.
#[tauri::command]
pub fn watch_window_close(closing: State<Closing>, channel: Channel<()>) {
    closing.watch(channel);
}

#[tauri::command]
pub fn close_question_shown(closing: State<Closing>) {
    closing.question_is_shown();
}

/// Closes the window without another question. The app then quits, because it has one window.
#[tauri::command]
pub fn close_window(window: WebviewWindow) -> tauri::Result<()> {
    window.destroy()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Counts the questions that reach the interface.
    fn watched() -> (Closing, Arc<AtomicUsize>) {
        let closing = Closing::default();
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        closing.watch(Channel::new(move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }));
        (closing, count)
    }

    #[test]
    fn asks_every_time_while_the_interface_answers() {
        let (closing, count) = watched();
        let start = Instant::now();
        for second in 0..5 {
            assert!(closing.ask(start + Duration::from_secs(second * 10)));
            closing.question_is_shown();
        }
        assert_eq!(count.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn lets_a_second_try_close_the_window_when_the_interface_does_not_answer() {
        let (closing, count) = watched();
        let start = Instant::now();
        assert!(closing.ask(start));
        assert!(!closing.ask(start + TIME_TO_ANSWER));
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn does_not_take_a_held_key_for_a_second_try() {
        let (closing, _) = watched();
        let start = Instant::now();
        for tenth in 0..10 {
            assert!(closing.ask(start + Duration::from_millis(tenth * 100)));
        }
    }

    #[test]
    fn does_not_ask_an_interface_that_is_gone() {
        assert!(!Closing::default().ask(Instant::now()));
        let closing = Closing::default();
        closing.watch(Channel::new(|_| Err(tauri::Error::WindowNotFound)));
        assert!(!closing.ask(Instant::now()));
    }
}
