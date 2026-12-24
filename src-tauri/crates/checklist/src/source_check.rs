//! Compares the result with the raw source, so that no word disappears.
//!
//! This file does not use `blocks` or `rules` on purpose. A mistake there must not hide itself here.

use std::collections::HashMap;

use crate::{Checklist, UNKNOWN_CHARACTER};

/// The number of each line with a word that is not in `found`, and the text to show for it. That is
/// the whole line, or only the number at its start if no other word is missing.
pub fn missing_text<'a>(lines: &[&'a str], found: &Checklist) -> Vec<(usize, &'a str)> {
    let mut texts: Vec<(&[usize], &str)> = Vec::new();
    for item in &found.items {
        texts.push((&item.lines, &item.text));
        if let Some(heading) = &item.heading {
            texts.push((&heading.lines, &heading.text));
        }
    }
    for entry in &found.unsorted {
        texts.push((&entry.lines, &entry.text));
    }
    // Many items can have the same heading, but it shows each of its words only once.
    texts.sort();
    texts.dedup();

    // How often each text shows each word, and which texts show a part of each line.
    let mut words: Vec<HashMap<&str, usize>> = Vec::new();
    let mut texts_of_line: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
    for (index, (numbers, text)) in texts.iter().enumerate() {
        let mut counts = HashMap::new();
        for word in text.split_whitespace() {
            *counts.entry(word).or_insert(0) += 1;
        }
        words.push(counts);
        for number in *numbers {
            texts_of_line[number - 1].push(index);
        }
    }

    let mut missing = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let mut is_missing = false;
        let mut missing_mark = None;
        for (place, word) in line.split_whitespace().enumerate() {
            if !has_letter_or_digit(word) || place == 0 && is_list_mark(lines, index, word) {
                continue;
            }
            // Each shown word stands for one word of the source.
            let mut is_shown = false;
            for text in &texts_of_line[index] {
                if let Some(count) = words[*text].get_mut(word)
                    && *count > 0
                {
                    *count -= 1;
                    is_shown = true;
                    break;
                }
            }
            if is_shown || is_split_word(lines, index, word, &texts_of_line, &texts) {
                continue;
            }
            if place == 0 && list_mark(word).is_some() {
                missing_mark = Some(word);
            } else {
                is_missing = true;
            }
        }
        if is_missing {
            missing.push((index + 1, line.trim()));
        } else if let Some(mark) = missing_mark {
            missing.push((index + 1, mark));
        }
    }
    missing
}

pub fn has_letter_or_digit(text: &str) -> bool {
    text.contains(|c: char| c.is_alphanumeric() || c == UNKNOWN_CHARACTER)
}

/// Whether the word is a half of "follow-" and "up", which the text shows as "follow-up".
fn is_split_word(
    lines: &[&str],
    index: usize,
    word: &str,
    texts_of_line: &[Vec<usize>],
    texts: &[(&[usize], &str)],
) -> bool {
    let last_word = |line: &&str| {
        line.split_whitespace()
            .next_back()
            .unwrap_or("")
            .to_string()
    };
    let first_word = |line: &&str| line.split_whitespace().next().unwrap_or("").to_string();
    let mut joined = Vec::new();
    if word.ends_with('-') {
        joined.extend(
            lines
                .get(index + 1)
                .map(|next| word.to_string() + &first_word(next)),
        );
    }
    let above = index
        .checked_sub(1)
        .map_or(String::new(), |above| last_word(&lines[above]));
    if above.ends_with('-') {
        joined.push(above + word);
    }
    joined.iter().any(|joined| {
        texts_of_line[index]
            .iter()
            .any(|text| texts[*text].1.contains(joined.as_str()))
    })
}

/// Whether the first word of a line is only the mark of a list entry. It must be a box, or a number
/// or letter that continues the count of the nearest marked line above or below, or starts a count
/// after a colon or at the top. The line above must be finished, because an open sentence such as
/// "See Dr. Park in Suite" might need the number.
fn is_list_mark(lines: &[&str], index: usize, word: &str) -> bool {
    if matches!(word, "[x]" | "[X]") {
        return true;
    }
    let first_words = lines
        .iter()
        .filter_map(|line| line.split_whitespace().next());
    if word == "o" {
        return first_words.filter(|other| *other == "o").nth(1).is_some();
    }
    let Some((value, shape)) = list_mark(word) else {
        return false;
    };
    let value_of = |line: &&str| {
        let (value, other_shape) = list_mark(line.split_whitespace().next()?)?;
        (other_shape == shape).then_some(value)
    };
    let above = lines[..index].iter().rev().find_map(value_of);
    let below = lines[index + 1..].iter().find_map(value_of);
    let is_in_order = above.is_some_and(|above| above + 1 == value)
        || below.is_some_and(|below| below == value + 1);
    // An empty line does not finish a sentence.
    let mut lines_above = lines[..index].iter().rev().map(|line| line.trim());
    let text_above = lines_above.find(|line| !line.is_empty()).unwrap_or("");
    let is_finished = text_above.is_empty() || text_above.ends_with(['.', ':', '!', '?', ';']);
    let is_first = value == 1 && (index == 0 || lines[index - 1].trim().ends_with(':'));
    is_finished && (is_first || is_in_order)
}

/// The value and the shape of "12.", "(3)", and "b)". Letters count from 1.
fn list_mark(word: &str) -> Option<(u32, String)> {
    let name = word.trim_matches(['(', ')', '.']);
    let shape = word.replacen(name, "", 1);
    if !matches!(shape.as_str(), "." | ")" | "()") {
        return None;
    }
    let mut characters = name.chars();
    match (characters.next()?, characters.next()) {
        (letter @ 'a'..='z', None) => {
            Some((letter as u32 - 'a' as u32 + 1, format!("letter {shape}")))
        }
        _ if name.len() <= 2 => Some((name.parse().ok()?, shape)),
        _ => None,
    }
}
