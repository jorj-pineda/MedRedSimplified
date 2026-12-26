//! Finds text that the page does not show because something was drawn over it, although other text
//! stands in the same place. A new dose on a white box over the old one is such text.
//!
//! The place of the letters cannot tell this, because the areas of slanted letters overlap anyway. So
//! this takes the text out of a copy of the page and draws it again. If nothing changes where a letter
//! stands, nobody can see that letter.

use std::collections::{HashMap, HashSet};

use pdfium_render::prelude::*;

use crate::order;
use crate::repeats::Piece;
use crate::rules::{Rules, spend};
use crate::unread::{Drawing, Letter, LettersByPlace, center};
use crate::{Bounds, UNKNOWN_CHARACTER};

/// Text on top of each other needs one drawing for each layer. A page with more is not checked.
const MOST_DRAWINGS: usize = 12;

/// The same for letters on one letter, before the app even looks for the layers.
const MOST_LETTERS: usize = 100;

/// How far the hidden text moves, in points. The page does not reach there.
const FAR_AWAY: f32 = 100_000.0;

/// How far apart the same letter in two pieces of text can start to count as one, compared with its
/// size.
const SAME_LETTER: f32 = 0.2;

/// A page of the PDF, to open a new copy of it.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub pages: &'a PdfPages<'a>,
    pub index: PdfPageIndex,
    /// Reading the text turns the page, and this also turns new copies.
    pub rotation: PdfPageRenderRotation,
}

/// The places in the list of the letters that other text stands on and that nobody can see, and those
/// of the letters of text that PDFium does not read as a whole. Nothing if that takes too much work.
/// `read` has the number of each piece of text that PDFium reads.
pub fn covered_letters(
    drawing: &Drawing,
    letters: &[Letter],
    by_place: &LettersByPlace,
    read: &HashSet<u32>,
    source: Source,
    checks_left: &mut usize,
) -> Option<Vec<usize>> {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for letter in letters {
        *counts.entry(letter.order).or_default() += 1;
    }
    // The letters that share their place with other text, and the numbers of that text.
    let mut shared: Vec<(usize, HashSet<u32>)> = Vec::new();
    // Pieces of text that no other piece repeats as a whole.
    let mut unique = HashSet::new();
    let mut work = Rules::new(None, checks_left);
    for (at, letter) in letters.iter().enumerate() {
        if !can_check(letter) {
            continue;
        }
        // This also finds the center of a letter that is three times as large and stands here.
        let near = by_place.inside(grown(letter.area, letter.size), drawing.page, &mut work)?;
        let inner = letter.inner_area();
        let others = near.iter().filter(|other| other.order != letter.order);
        let on_it = others.filter(|other| can_check(other) && touch(inner, other.area));
        let on_it: Vec<_> = on_it.collect();
        if on_it.len() > MOST_LETTERS {
            return None;
        }
        if !on_it
            .iter()
            .any(|other| is_repeat(letter, other) && counts[&letter.order] == counts[&other.order])
        {
            unique.insert(letter.order);
        }
        if !on_it.is_empty() {
            shared.push((at, on_it.iter().map(|other| other.order).collect()));
        }
    }
    // Some PDFs draw all text twice. Without one copy, the page looks the same.
    shared.retain(|(at, _)| unique.contains(&letters[*at].order));

    // Text that shares a place goes into different drawings.
    let mut apart: HashMap<u32, HashSet<u32>> = HashMap::new();
    for (at, others) in &shared {
        let piece = letters[*at].order;
        spend(checks_left, others.len())?;
        apart.entry(piece).or_default().extend(others);
        for other in others {
            apart.entry(*other).or_default().insert(piece);
        }
    }
    let mut pieces: Vec<u32> = shared.iter().map(|(at, _)| letters[*at].order).collect();
    pieces.sort_unstable();
    pieces.dedup();
    let mut drawings: Vec<HashSet<u32>> = Vec::new();
    for piece in pieces {
        let others = &apart[&piece];
        spend(checks_left, others.len() * (drawings.len() + 1))?;
        match drawings
            .iter_mut()
            .find(|hidden| hidden.is_disjoint(others))
        {
            Some(hidden) => _ = hidden.insert(piece),
            None => drawings.push(HashSet::from([piece])),
        }
    }
    if drawings.len() > MOST_DRAWINGS {
        return None;
    }

    let mut incomplete = HashSet::new();
    let mut covered = Vec::new();
    for hidden in drawings {
        spend(checks_left, drawing.work(drawing.page, 0.0))?;
        let mut page = source.pages.get(source.index).ok()?;
        page.set_rotation(source.rotation);
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        hide_text(page.objects().iter(), &hidden, read, &mut 0).ok()?;
        let changes = drawing.changes(&page).ok()?;
        // PDFium leaves out a letter that stands on the same letter of other text. If "25" covers "15",
        // it only reads "2". Without the other text, it reads all of them.
        for (piece, count) in count_letters(&mut page).ok()? {
            if counts.get(&piece).is_some_and(|read| *read < count) {
                incomplete.insert(piece);
            }
        }
        covered.extend(shared.iter().map(|(at, _)| *at).filter(|at| {
            let letter = &letters[*at];
            hidden.contains(&letter.order) && !drawing.has_ink(letter, &changes)
        }));
    }
    covered.extend((0..letters.len()).filter(|at| incomplete.contains(&letters[*at].order)));
    Some(covered)
}

/// How many letters PDFium reads in each piece of text.
fn count_letters(page: &mut PdfPage) -> Result<HashMap<u32, usize>, PdfiumError> {
    order::number_text(page)?;
    let mut counts = HashMap::new();
    for character in page.text()?.chars().iter() {
        let is_letter = |value: char| !value.is_whitespace() && !value.is_control();
        if character.unicode_char().is_some_and(is_letter) {
            *counts.entry(order::number_of(&character)?).or_default() += 1;
        }
    }
    Ok(counts)
}

fn can_check(letter: &Letter) -> bool {
    // A drawn line can cover a line of underscores, and the page looks the same.
    !letter.value.is_whitespace()
        && !letter.value.is_control()
        && letter.value != UNKNOWN_CHARACTER
        && letter.value != '_'
        && letter.area.right - letter.area.left > 0.5
}

fn grown(area: Bounds, margin: f32) -> Bounds {
    Bounds {
        left: area.left - margin,
        bottom: area.bottom - margin,
        right: area.right + margin,
        top: area.top + margin,
    }
}

fn touch(a: Bounds, b: Bounds) -> bool {
    a.left < b.right && b.left < a.right && a.bottom < b.top && b.bottom < a.top
}

fn is_repeat(a: &Letter, b: &Letter) -> bool {
    let ((a_x, a_y), (b_x, b_y)) = (center(a.area), center(b.area));
    a.value == b.value && (a_x - b_x).hypot(a_y - b_y) < SAME_LETTER * a.size
}

/// Hides these pieces of text. The numbers are the same as in `order`. PDFium leaves out a piece that
/// repeats the one before it, such as for bold text, and that one is hidden with it.
fn hide_text(
    objects: PdfPageObjectsIterator,
    hidden: &HashSet<u32>,
    read: &HashSet<u32>,
    next: &mut u32,
) -> Result<(), PdfiumError> {
    let mut last: Option<(Piece, bool)> = None;
    for mut object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            hide_text(group.iter(), hidden, read, next)?;
        } else if let Some(text) = object.as_text_object_mut() {
            let number = *next;
            *next += 1;
            let piece = Piece::of(text);
            let is_hidden = if read.contains(&number) {
                hidden.contains(&number)
            } else {
                last.as_ref().is_some_and(|(last, is_hidden)| {
                    let distance = piece
                        .as_ref()
                        .and_then(|piece| piece.distance_as_copy(last));
                    *is_hidden && distance.is_some()
                })
            };
            if is_hidden {
                text.translate(PdfPoints::new(FAR_AWAY), PdfPoints::ZERO)?;
            }
            if read.contains(&number) {
                last = piece.map(|piece| (piece, is_hidden));
            }
        }
    }
    Ok(())
}
