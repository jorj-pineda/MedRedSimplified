//! Finds lists that the app can translate in one piece, with the line that introduces them.
//!
//! "Drive" means the opposite below "Do not:". So the items of such a list are never translated one
//! by one. In one piece, the model sees the whole list, and the checks compare each item.
//!
//! This needs clear signs for where the list starts and ends. An item that is left out, such as one
//! on the next page, stays in English, because the first line still introduces it. See
//! `introductions`. A list about medicines always stays in English, because a stopped medicine must
//! never look like a current one.

use extraction::{Line, Page};

use crate::doses;

use super::{
    Link, bottom, continues, groups, has_word, height, introductions, is_finished, is_in, is_large,
    is_measured, is_next_line_of_paragraph, joined_text, left, starts_item, token_height, words,
};

/// `lock` and the model know only this bullet.
const BULLET: char = '•';

/// The items below one of these can be medicines that the app does not know, as in "Hold: Zorvexa".
const MEDICINES: &str = "
    discontinue discontinued dose doses drug drugs held hold holding medication medications medicine
    medicines paused pause pill pills prescription prescriptions restart resume start stop stopped stopping take taken
    taking
";

/// Joins the lines of each list with its introduction.
pub fn join(page: &Page, links: &mut [Link], body: f32) {
    let is_out_of_order = introductions::out_of_order(page);
    for (start, end) in groups(links) {
        let Some(last) = last_line(page, links, start, end) else {
            continue;
        };
        // The PDF can store another item after the line below the list.
        let is_in_order = !is_out_of_order[start..]
            .iter()
            .take(last + 2 - start)
            .any(|is| *is);
        let mut items = page.lines[end + 1..=last].iter();
        let has_medicine = has_word(&joined_text(&page.lines[start..=end]), MEDICINES)
            || items.any(|line| doses::is_about_medicine(&line.text()));
        if is_in_order && !has_medicine && !is_below_open_line(page, links, start, body) {
            links[start..last].fill(Link::SameList);
        }
    }
}

/// Another line above can be about the list too, as in "For the first 24 hours:" and then "Do not:".
/// Some of these lines look like labels, so `introductions` does not find them all. The search ends
/// at the closest line of large text.
fn is_below_open_line(page: &Page, links: &[Link], start: usize, body: f32) -> bool {
    let is_open = |line: usize| {
        links[line] != Link::SameList && introductions::ends_open(&page.lines[line].text())
    };
    let part = (0..start).rfind(|line| is_large(&page.lines[*line], body));
    (part.unwrap_or(0)..start).any(is_open)
}

/// Returns the last line of the list below an introduction, if both have clear ends.
fn last_line(page: &Page, links: &[Link], start: usize, end: usize) -> Option<usize> {
    let lines = &page.lines;
    let introduction = &lines[start..=end];
    let is_introduction = introduction.iter().all(|line| is_measured(page, line))
        && introduction[introduction.len() - 1].text().ends_with(':')
        && introductions::has_guard(&joined_text(introduction))
        && !starts_item(&introduction[0])
        && !continues(&introduction[0]);
    let has_clear_start = start == 0
        || links[start - 1] == Link::Separate
        || is_far_below(&lines[start - 1], &lines[start]);
    if !is_introduction || !has_clear_start {
        return None;
    }

    let first = lines.get(end + 1).filter(|line| is_item(page, line))?;
    let is_below = is_close_below(&lines[end], first);
    if !is_below || left(first) < left(&introduction[0]) - height(first) / 2.0 {
        return None;
    }
    let mut last = end + 1;
    while let Some(line) = lines.get(last + 1) {
        let above = &lines[last];
        if is_item(page, line) {
            let is_same_level = (left(line) - left(first)).abs() < height(line) / 2.0;
            if !is_same_level || !is_close_below(above, line) {
                return None;
            }
        } else if !is_rest_of_item(page, first, above, line) {
            let is_clear =
                is_far_below(above, line) || is_finished(above) && is_below_line(above, line);
            return (is_clear && is_measured(page, line) && !starts_item(line) && !continues(line))
                .then_some(last);
        }
        last += 1;
    }
    Some(last)
}

/// Words that start an instruction to get help.
const GET_HELP: &str = "call contact get go seek";

/// Who or what gives the help.
const HELP: &str = "911 clinic doctor emergency help hospital nurse provider surgeon";

/// Whether the introduction of a list says when to get help, as in "Call 911 right away if you have:".
/// At the start of a new part of the document, such a list does not depend on the lines above it. With
/// another word that changes the meaning, as in "Call your doctor before you take:", it does.
pub fn says_when_to_get_help(introduction: &str) -> bool {
    // "Away" is also a guard, as in "Stay away from".
    let introduction = &introduction.to_lowercase().replace("right away", "");
    let is_first = words(introduction)
        .next()
        .is_some_and(|word| is_in(GET_HELP, &word));
    let conditions = words(introduction).filter(|word| is_in("if when", word));
    let has_other_guard = words(introduction)
        .filter(|word| !is_in("if when", word))
        .any(|word| introductions::has_guard(&word));
    is_first && has_word(introduction, HELP) && conditions.count() == 1 && !has_other_guard
}

/// A bullet with its text.
fn is_item(page: &Page, line: &Line) -> bool {
    let has_text = line.tokens.len() > 1;
    is_measured(page, line) && has_text && line.tokens[0].text == BULLET.to_string()
}

/// The line starts below the text of the item, and not below its bullet.
fn is_rest_of_item(page: &Page, item: &Line, above: &Line, line: &Line) -> bool {
    let size = token_height(&line.tokens[0]);
    let text_left = item.tokens[1].bounds.left;
    is_measured(page, line)
        && !starts_item(line)
        && (left(line) - text_left).abs() < size / 4.0
        && is_next_line_of_paragraph(above, line)
}

fn is_below_line(above: &Line, below: &Line) -> bool {
    bottom(above) - bottom(below) > height(below) / 2.0
}

fn is_close_below(above: &Line, below: &Line) -> bool {
    is_below_line(above, below) && bottom(above) - bottom(below) < 3.0 * height(below)
}

/// The space above the line is wider than between the lines of a sentence.
fn is_far_below(above: &Line, below: &Line) -> bool {
    bottom(above) - bottom(below) > 1.8 * height(above).max(height(below))
}
