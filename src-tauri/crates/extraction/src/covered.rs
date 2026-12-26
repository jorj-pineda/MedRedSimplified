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
use crate::{Bounds, Glyph, Placement, UNKNOWN_CHARACTER, quarter_turns_of, read_glyph};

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
    pub drawn: &'a Placement,
}

/// The places in the list of the letters that other text stands on and that nobody can see, and those
/// of the letters of text that PDFium does not read as a whole. Nothing if that takes too much work.
/// `letters_of` has the places of the letters of each token, and `read` the number of each piece of
/// text that PDFium reads.
pub fn covered_letters(
    drawing: &Drawing,
    letters: &[Letter],
    letters_of: &[Vec<Vec<usize>>],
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

    let known = KnownLetters::new(letters, letters_of);
    let mut incomplete: HashSet<u32> = HashSet::new();
    let mut covered = Vec::new();
    for hidden in drawings {
        spend(checks_left, drawing.work(drawing.page, 0.0))?;
        let mut page = source.pages.get(source.index).ok()?;
        page.set_rotation(source.rotation);
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        let mut copies = HashSet::new();
        find_copies(page.objects().iter(), &hidden, read, &mut 0, &mut copies);
        let all = hidden.union(&copies).copied().collect();
        move_text(page.objects().iter(), &all, FAR_AWAY, &mut 0).ok()?;
        let changes = drawing.changes(&page).ok()?;
        let mut readings = vec![read_words(&mut page, source.drawn).ok()?];
        if !copies.is_empty() {
            // The "5" of a new "50" can look like a copy of the old "5 mg", so read it too. But a
            // real copy of the old text can stand on the new one, so one reading is not enough.
            move_text(page.objects().iter(), &copies, -FAR_AWAY, &mut 0).ok()?;
            readings.push(read_words(&mut page, source.drawn).ok()?);
        }
        // PDFium leaves out a letter that stands on the same letter of other text. If "25" covers "15",
        // it only reads "2". Without the other text, it reads all of them.
        for words in readings {
            let mut now: HashMap<u32, usize> = HashMap::new();
            for letter in words.iter().flatten() {
                *now.entry(letter.order).or_default() += 1;
            }
            let was = |piece: &u32| counts.get(piece).copied().unwrap_or(0);
            now.retain(|piece, count| was(piece) < *count);
            incomplete.extend(now.keys().filter(|piece| counts.contains_key(piece)));
            for word in &words {
                if !word.iter().any(|letter| now.contains_key(&letter.order)) {
                    continue;
                }
                let same: Vec<Vec<usize>> = word
                    .iter()
                    .map(|letter| known.same(letter, checks_left))
                    .collect::<Option<_>>()?;
                let is_own = |letter: &NewLetter, at: &usize| letters[*at].order == letter.order;
                // If "50" covers "5", the "5" that PDFium read first is the old one, apart from the "0".
                // Nobody may take one of them for the new dose. But if a bold "50" and a "." were one
                // word before, the person sees the right text.
                if !known.are_one_token(&same) {
                    for (letter, same) in word.iter().zip(&same) {
                        covered.extend(same.iter().copied().filter(|at| {
                            is_own(letter, at) || hidden.contains(&letters[*at].order)
                        }));
                    }
                }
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

/// A letter that PDFium reads after other text has moved away.
struct NewLetter {
    value: char,
    center: (f32, f32),
    order: u32,
}

/// The letters that PDFium read first, by what and where they are.
struct KnownLetters<'a> {
    letters: &'a [Letter],
    /// Goes up with each token. Letters without a token have none.
    token_of: Vec<Option<usize>>,
    squares: HashMap<(char, i32, i32), Vec<usize>>,
}

impl<'a> KnownLetters<'a> {
    /// The side of a square, in points.
    const SIDE: f32 = 16.0;

    fn new(letters: &'a [Letter], letters_of: &[Vec<Vec<usize>>]) -> Self {
        let mut token_of = vec![None; letters.len()];
        for (token, places) in letters_of.iter().flatten().enumerate() {
            places.iter().for_each(|at| token_of[*at] = Some(token));
        }
        let mut squares: HashMap<_, Vec<_>> = HashMap::new();
        for (at, letter) in letters.iter().enumerate() {
            let (column, row) = Self::square(center(letter.area));
            let square = squares.entry((letter.value, column, row)).or_default();
            square.push(at);
        }
        Self {
            letters,
            token_of,
            squares,
        }
    }

    fn square((x, y): (f32, f32)) -> (i32, i32) {
        ((x / Self::SIDE) as i32, (y / Self::SIDE) as i32)
    }

    /// The places of the same letter in the same place. Nothing if that takes too much work.
    fn same(&self, letter: &NewLetter, checks_left: &mut usize) -> Option<Vec<usize>> {
        let (column, row) = Self::square(letter.center);
        let mut found = Vec::new();
        for (x, y) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
            let square = (letter.value, column + x, row + y);
            let places = self.squares.get(&square).map_or(&[][..], |places| places);
            spend(checks_left, 1 + places.len())?;
            let is_near = |at: &&usize| is_near(letter.center, &self.letters[**at]);
            found.extend(places.iter().filter(is_near));
        }
        Some(found)
    }

    /// Whether one token has each letter of a word.
    fn are_one_token(&self, word: &[Vec<usize>]) -> bool {
        let tokens = |same: &Vec<usize>| -> HashSet<usize> {
            same.iter().filter_map(|at| self.token_of[*at]).collect()
        };
        let all = word.iter().map(tokens).reduce(|a, b| &a & &b);
        all.is_some_and(|shared| !shared.is_empty())
    }
}

fn read_words(page: &mut PdfPage, drawn: &Placement) -> Result<Vec<Vec<NewLetter>>, PdfiumError> {
    order::number_text(page)?;
    let mut words = Vec::new();
    let mut word = Vec::new();
    let mut last: Option<(Glyph, usize)> = None;
    for character in page.text()?.chars().iter() {
        let is_letter = |value: &char| !value.is_whitespace() && !value.is_control();
        let turns = quarter_turns_of(&character);
        let glyph = match character.unicode_char().filter(is_letter) {
            Some(value) => Some(read_glyph(value, &character, &Placement::turned(turns))?),
            None => None,
        };
        let glyph = glyph.filter(|glyph| !glyph.hidden);
        // PDFium can join the end of a line and the start of the next one if they are close.
        let goes_on =
            glyph
                .as_ref()
                .zip(last.as_ref())
                .is_some_and(|(glyph, (last, last_turns))| {
                    let line = last.baseline + last.slope * (glyph.origin_x - last.origin_x);
                    turns == *last_turns
                        && (glyph.baseline - line).abs() < 0.5 * last.size.max(glyph.size)
                });
        if !goes_on && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if let Some(glyph) = &glyph {
            let area = Placement::turned(4 - turns).area(glyph.area);
            word.push(NewLetter {
                value: glyph.value,
                center: center(drawn.area(area)),
                order: glyph.order,
            });
        }
        last = glyph.map(|glyph| (glyph, turns));
    }
    words.push(word);
    Ok(words)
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
    a.value == b.value && is_near(center(b.area), a)
}

fn is_near((x, y): (f32, f32), letter: &Letter) -> bool {
    let (letter_x, letter_y) = center(letter.area);
    (letter_x - x).hypot(letter_y - y) < SAME_LETTER * letter.size
}

/// Finds the text that PDFium leaves out because it repeats one of the `hidden` pieces, such as for
/// bold text. The numbers are the same as in `order`.
fn find_copies(
    objects: PdfPageObjectsIterator,
    hidden: &HashSet<u32>,
    read: &HashSet<u32>,
    next: &mut u32,
    copies: &mut HashSet<u32>,
) {
    let mut last: Option<(Piece, bool)> = None;
    for object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            find_copies(group.iter(), hidden, read, next, copies);
        } else if let Some(text) = object.as_text_object() {
            let number = *next;
            *next += 1;
            let piece = Piece::of(text);
            if read.contains(&number) {
                last = piece.map(|piece| (piece, hidden.contains(&number)));
            } else if let (Some(piece), Some((last, true))) = (piece, &last)
                && piece.distance_as_copy(last).is_some()
            {
                copies.insert(number);
            }
        }
    }
}

/// Moves these pieces of text to the right.
fn move_text(
    objects: PdfPageObjectsIterator,
    pieces: &HashSet<u32>,
    distance: f32,
    next: &mut u32,
) -> Result<(), PdfiumError> {
    for mut object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            move_text(group.iter(), pieces, distance, next)?;
        } else if let Some(text) = object.as_text_object_mut() {
            if pieces.contains(next) {
                text.translate(PdfPoints::new(distance), PdfPoints::ZERO)?;
            }
            *next += 1;
        }
    }
    Ok(())
}
