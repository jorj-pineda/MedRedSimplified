//! Joins the lines of a sentence that wraps, and keeps the line number of every part.

use crate::rules;
use crate::{Category, Topic};

/// One paragraph or list entry.
pub struct Block {
    pub text: String,
    pub bulleted: bool,
    /// Where each line starts in `text`, with its line number.
    lines: Vec<(usize, usize)>,
}

/// Part of a block, with the numbers of the lines that it covers.
pub struct Excerpt {
    pub text: String,
    pub lines: Vec<usize>,
}

impl Block {
    pub fn whole(&self) -> Excerpt {
        self.excerpt(0, self.text.len())
    }

    pub fn excerpt(&self, start: usize, end: usize) -> Excerpt {
        let mut lines = Vec::new();
        for (index, (line_start, number)) in self.lines.iter().enumerate() {
            let next = self.lines.get(index + 1);
            let line_end = next.map_or(self.text.len(), |(next_start, _)| *next_start);
            if *line_start < end && line_end > start {
                lines.push(*number);
            }
        }
        Excerpt {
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

pub fn read(lines: &[&str]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut after_break = true;
    let mut in_warning_signs = false;

    for (index, line) in lines.iter().enumerate() {
        let (bulleted, text) = rules::split_bullet(line.trim());
        // A page number can come between the two halves of a sentence.
        if rules::is_page_number(text) {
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

/// Whether `next` is the rest of the sentence at the end of `block`.
fn continues(block: &Block, next: &str, in_warning_signs: bool) -> bool {
    let previous = block.text.as_str();
    if previous.is_empty() || rules::ends_list_introduction(next) {
        return true;
    }
    if rules::heading(previous).is_some() || rules::heading(next).is_some() {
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
    if next.starts_with(char::is_lowercase) {
        // In a list without bullets, lowercase entries do not continue each other.
        return block.bulleted || !previous.starts_with(char::is_lowercase);
    }
    let is_finished = previous.ends_with(['.', '!', '?', ':', ';']);
    if next.starts_with(|c: char| c.is_ascii_digit() || c == '(') {
        return !is_finished && !rules::starts_with_date(next);
    }
    // The next entry of a list has its own bullet, so a long line without a period wraps.
    block.bulleted && !is_finished && previous.chars().count() >= 60
}
