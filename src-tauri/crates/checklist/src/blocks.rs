//! Joins the lines of a sentence that wraps, and keeps the line number of every part.

use crate::rules::{self, Style};
use crate::{Category, Heading, Topic};

/// One paragraph or list entry.
pub struct Block {
    pub text: String,
    pub bulleted: bool,
    /// An empty box on a form where other boxes have a mark.
    pub unmarked: bool,

    /// Where each line starts in `text`, with its line number.
    lines: Vec<(usize, usize)>,
}

impl Block {
    pub fn whole(&self) -> Heading {
        self.excerpt(0, self.text.len())
    }

    /// Part of the block, with the numbers of the lines that it covers.
    pub fn excerpt(&self, start: usize, end: usize) -> Heading {
        let mut lines = Vec::new();
        for (index, (line_start, number)) in self.lines.iter().enumerate() {
            let next = self.lines.get(index + 1);
            let line_end = next.map_or(self.text.len(), |(next_start, _)| *next_start);
            if *line_start < end && line_end > start {
                lines.push(*number);
            }
        }
        Heading {
            text: self.text[start..end].to_string(),
            lines,
        }
    }

    fn add_line(&mut self, text: &str, number: usize) {
        // "follow-" and "up" are one word.
        let ends_with_hyphen = rules::ends_with_split_word(&self.text);
        if !self.text.is_empty() && !ends_with_hyphen {
            self.text.push(' ');
        }
        self.lines.push((self.text.len(), number));
        self.text.push_str(text);
    }
}

/// Page headers and footers are left out, so that they do not split a list or a sentence.
pub fn read(lines: &[&str]) -> Vec<Block> {
    let has_marks = lines.iter().any(|line| rules::is_marked_box(line.trim()));
    let mut blocks: Vec<Block> = Vec::new();
    let mut after_break = true;
    let mut in_warning_signs = false;

    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        let (mut bulleted, mut text) = rules::split_bullet(line);
        // In "Increase to" and "10. Then rest", the number belongs to the sentence.
        let is_open = !after_break
            && blocks.last().is_some_and(|block| {
                rules::ends_mid_sentence(tail(&block.text)) && rules::heading(&block.text).is_none()
            });
        if bulleted && is_open && line.starts_with(|c: char| c.is_ascii_digit()) {
            (bulleted, text) = (false, line);
        }
        if rules::is_page_header(text) {
            continue;
        }
        if text.is_empty() && !bulleted {
            after_break = true;
            continue;
        }
        if let Some(open) = blocks.last_mut()
            && !after_break
            && !bulleted
            && continues(open, text, in_warning_signs)
        {
            open.add_line(text, index + 1);
            continue;
        }
        if let Some(finished) = blocks.last()
            && let Some(topic) = rules::heading(&finished.text)
        {
            in_warning_signs = matches!(topic, Topic::Items(Category::WarningSign(_)));
        }
        let mut block = Block {
            text: String::new(),
            bulleted,
            unmarked: has_marks && rules::is_empty_box(line),

            lines: Vec::new(),
        };
        // A bullet can be alone on its line, with its text on the next one.
        if !text.is_empty() {
            block.add_line(text, index + 1);
        }
        blocks.push(block);
        after_break = false;
    }
    blocks.retain(|block| !block.text.is_empty());
    blocks
}

/// The end of a text. Only this part decides whether the next line continues it, and checking
/// more would make a long paragraph slow.
fn tail(text: &str) -> &str {
    let mut start = text.len().saturating_sub(300);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let tail = &text[start..];
    let sentence = tail.rfind(". ").map_or(0, |end| end + 2);
    &tail[sentence..]
}

/// Whether `next` is the rest of the sentence at the end of `block`.
fn continues(block: &Block, next: &str, in_warning_signs: bool) -> bool {
    if block.text.is_empty() || rules::ends_list_introduction(next) {
        return true;
    }
    if rules::heading(next).is_some() {
        return false;
    }
    let previous = tail(&block.text);
    let next_is_lowercase = next.starts_with(char::is_lowercase);
    if rules::only_forbids(previous) {
        return next_is_lowercase && previous.contains(char::is_lowercase);
    }
    if previous.ends_with(':') {
        return false;
    }
    // "Call 911 if you have chest pain, or if you" and "faint" are one sentence.
    if next_is_lowercase && rules::names_symptom(previous) && rules::introduces_signs(previous) {
        return true;
    }
    if rules::heading(&block.text).is_some() {
        return false;
    }
    if rules::ends_mid_sentence(previous) {
        return true;
    }
    if previous.ends_with(',') {
        // "Chest pain," and "Fainting," are often separate signs. Anywhere else, a separate line
        // could lose its "do not", as in "Do not take aspirin," and "Ibuprofen, or naproxen".
        return !in_warning_signs || !next.starts_with(char::is_uppercase);
    }
    if rules::starts_new_entry(previous, next) {
        return false;
    }
    if next_is_lowercase {
        // Short signs without bullets, such as "T > 101.5" and "redness".
        // "every 6" and "hours" are not two signs.
        let is_short = block.text.chars().count() < 50;
        let is_unit =
            previous.ends_with(|c: char| c.is_ascii_digit()) && rules::starts_with_unit(next);
        if in_warning_signs && !block.bulleted && is_short && !is_unit {
            return false;
        }
        // In a list without bullets, lowercase entries do not continue each other.
        return block.bulleted || !block.text.starts_with(char::is_lowercase);
    }
    let is_finished = previous.ends_with(['.', '!', '?', ':', ';']);
    if next.starts_with(|c: char| c.is_ascii_digit() || c == '(' || c == '>') {
        return !is_finished && !block.text.starts_with('>') && !rules::starts_with_date(next);
    }
    // The next entry of a list has its own bullet, so a long line without a period wraps.
    block.bulleted
        && !is_finished
        && previous.chars().count() >= 60
        && rules::style(next) == Style::Plain
        && !rules::starts_with_instruction(next)
}
