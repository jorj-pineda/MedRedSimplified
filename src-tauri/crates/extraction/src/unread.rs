//! Finds places where the page shows something that its text does not tell.
//!
//! A scan, a picture, handwriting, or a drawn check box can hold instructions that the PDF does not
//! store as text. The other way around, the PDF can store text that the page covers or strikes out.

use std::collections::{HashMap, HashSet};

use pdfium_render::prelude::*;

use crate::covered::{Source, covered_letters};
use crate::rules::{Rule, Rules, hide_paths, spend};
use crate::{Bounds, Line, Token, UNKNOWN_CHARACTER};

/// Pixels for each point, on pages up to this many pixels wide and high.
const SCALE: f32 = 2.0;
const MOST_PIXELS: f32 = 2400.0;

/// Neighboring pixels with a larger difference show ink. The largest possible one is 255. Text
/// needs more of it, because pale text is hard to read.
const INK: u8 = 5;
const READABLE_INK: u8 = 15;

/// Longer straight lines are borders or lines to write on. In points. A picture has no lines that
/// the PDF names, and its letters can have long strokes.
const LONG_LINE: f32 = 25.0;
const LONG_LINE_IN_PICTURE: f32 = 36.0;

/// A line that is wider on each side can be a picture. In points.
const MOST_WIDTH: f32 = 6.0;

/// Text of at least this size is a title or a watermark if it is also this many times as large as
/// the small text of the page. The lines on it belong to other text. Large print for people who see
/// badly is smaller, and it can stand above a very small footer.
const WATERMARK_SIZE: f32 = 24.0;
const WATERMARK_RATIO: f32 = 3.0;

/// The page is searched in squares of this many pixels.
const CELL: usize = 6;

/// A drawn line is checked in pieces of this many pixels.
const PIECE: usize = 24;

/// The lines of one mark can be this far apart. In points.
const REACH: f32 = 2.0;

/// A piece of a line is visible if more than this part of it is. Its dashes can be far apart.
const SHOWN: f32 = 0.1;

/// A plain round shape can be a logo from this height or width. A smaller one can be a filled
/// circle of a form. In points.
const LOGO_SIZE: f32 = 20.0;
const MOST_LOGO_SIZE: f32 = 100.0;

/// A logo is at least this many times as high as the text beside it. A mark for one line is smaller.
const LOGO_RATIO: f32 = 2.5;

/// This part of the way from the middle of a round shape to its sides has no other color.
const ALWAYS_FILLED: f32 = 0.75;

/// A page with more areas counts as one unread area.
pub const MOST_AREAS: usize = 100;

/// The page as a person sees it. This keeps only the edges of what is drawn.
pub struct Drawing {
    width: usize,
    height: usize,
    /// Pixels for each point.
    scale: f32,
    pub page: Bounds,
    /// Red, green and blue.
    colors: Vec<[u8; 3]>,
    /// The colors of the page without the lines that can cross out text. Empty if there are none.
    without_lines: Vec<[u8; 3]>,
    /// The difference between each pixel and the ones before it.
    ink: Vec<u8>,
}

/// The width, the height, and the colors of the drawn page.
fn draw(page: &PdfPage, scale: f32) -> Result<(usize, usize, Vec<[u8; 3]>), PdfiumError> {
    let pixels = |length: f32| (length * scale).round().max(1.0) as i32;
    let size = PdfRenderConfig::new()
        .set_fixed_size(pixels(page.width().value), pixels(page.height().value))
        // Notes that a reader program adds are listed on their own.
        .render_annotations(false);
    let bitmap = page.render_with_config(&size)?;
    let bytes = bitmap.as_rgba_bytes();
    let pixels = bytes.as_chunks::<4>().0.iter();
    let colors = pixels.map(|pixel| [pixel[0], pixel[1], pixel[2]]);
    Ok((
        bitmap.width() as usize,
        bitmap.height() as usize,
        colors.collect(),
    ))
}

impl Drawing {
    /// Draws the page with and without the lines that can cross out text. This hides them in the copy
    /// of the page in memory.
    pub fn new(page: &mut PdfPage, rules: Option<&[Rule]>) -> Result<Self, PdfiumError> {
        let (page_width, page_height) = (page.width().value, page.height().value);
        let scale = SCALE.min(MOST_PIXELS / page_width.max(page_height));
        let (width, height, colors) = draw(page, scale)?;
        let without_lines = if rules.is_some_and(|rules| rules.iter().any(is_stroke)) {
            hide_paths(page, is_stroke)?;
            draw(page, scale)?.2
        } else {
            Vec::new()
        };
        let difference = |a: usize, b: usize| difference(colors[a], colors[b]);
        let mut ink = vec![0; width * height];
        for y in 1..height {
            for x in 1..width {
                let at = y * width + x;
                ink[at] = difference(at, at - 1).max(difference(at, at - width));
            }
        }
        Ok(Self {
            width,
            height,
            scale,
            page: whole(page_width, page_height),
            colors,
            without_lines,
            ink,
        })
    }

    /// The pixels of an area, as columns and rows from the top.
    fn pixels(&self, area: Bounds, margin: f32) -> [std::ops::Range<usize>; 2] {
        let pixel = |length: f32, most: usize| (length * self.scale).clamp(0.0, most as f32);
        let column = |x: f32| pixel(x, self.width);
        let row = |y: f32| pixel(self.page.top - y, self.height);
        [
            column(area.left - margin) as usize..column(area.right + margin).ceil() as usize,
            row(area.top + margin) as usize..row(area.bottom - margin).ceil() as usize,
        ]
    }

    /// How much work it is to look at an area, or to erase it. A file can hold many huge letters.
    pub fn work(&self, area: Bounds, margin: f32) -> usize {
        let [columns, rows] = self.pixels(area, margin);
        columns.len() * rows.len() / 16 + 1
    }

    /// Whether a person can see this character.
    fn shows(&self, letter: &Letter) -> bool {
        self.has_ink(letter, &self.ink)
    }

    /// Whether some pixels where this character stands have such a difference.
    pub fn has_ink(&self, letter: &Letter, ink: &[u8]) -> bool {
        // Underscores stand at the very bottom.
        let below = Bounds {
            bottom: -0.5 / self.scale,
            left: 0.0,
            right: 0.0,
            top: 0.0,
        };
        let below = turned_back(below, letter.quarter_turns);
        let inner = letter.inner_area();
        let inner = Bounds {
            left: inner.left + below.left,
            bottom: inner.bottom + below.bottom,
            right: inner.right + below.right,
            top: inner.top + below.top,
        };
        self.has_ink_in(inner, ink)
    }

    /// Whether some pixels in this area have such a difference.
    pub fn has_ink_in(&self, area: Bounds, ink: &[u8]) -> bool {
        let [columns, mut rows] = self.pixels(area, 0.0);
        rows.any(|y| {
            let row = &ink[y * self.width..][columns.clone()];
            row.iter().any(|ink| *ink > READABLE_INK)
        })
    }

    /// How much each pixel changes if the page looks like this one instead.
    pub fn changes(&self, page: &PdfPage) -> Result<Vec<u8>, PdfiumError> {
        let (_, _, colors) = draw(page, self.scale)?;
        let pairs = self.colors.iter().zip(colors);
        Ok(pairs.map(|(old, new)| difference(*old, new)).collect())
    }

    fn color_at(&self, at: (f32, f32)) -> Option<[u8; 3]> {
        self.pixel_at(at).map(|at| self.colors[at])
    }

    fn pixel_at(&self, (x, y): (f32, f32)) -> Option<usize> {
        let (column, row) = (x * self.scale, (self.page.top - y) * self.scale);
        let is_on_page =
            (0.0..self.width as f32).contains(&column) && (0.0..self.height as f32).contains(&row);
        is_on_page.then(|| row as usize * self.width + column as usize)
    }

    /// Whether an area shows only one filled shape without corners, in one color. No letter looks like
    /// that: a letter has a corner, a gap, or a hole. A black box does not count, because it can
    /// cover something.
    fn is_plain_round_shape(&self, area: Bounds) -> bool {
        let (width, height) = (area.right - area.left, area.top - area.bottom);
        let (short, long) = (width.min(height), width.max(height));
        // A very large page has fewer pixels, so small words can be missing in them.
        if self.scale < SCALE {
            return false;
        }
        if short < LOGO_SIZE || long > MOST_LOGO_SIZE || short < 0.6 * long {
            return false;
        }
        let [columns, rows] = self.pixels(area, 1.0);
        let color = |x: usize, y: usize| self.colors[y * self.width + x];
        let paper = color(columns.start, rows.start);
        let Some(filled) = self.color_at(center(area)) else {
            return false;
        };
        if difference(paper, filled) <= INK {
            return false;
        }
        let (wide, high) = (columns.len(), rows.len());
        let at = |x: usize, y: usize| color(columns.start + x, rows.start + y);
        // Where the shape starts and ends in each row and each column.
        let ends = |count: usize, is_ink: &dyn Fn(usize) -> bool| {
            let first = (0..count).find(|at| is_ink(*at))?;
            let last = (0..count).rfind(|at| is_ink(*at))?;
            Some((first, last))
        };
        // Where two shapes of the same color meet, the drawn color can be off by one.
        let is_paper = |x: usize, y: usize| difference(at(x, y), paper) <= 1;
        let of_rows: Vec<_> = (0..high)
            .map(|y| ends(wide, &|x| !is_paper(x, y)))
            .collect();
        let of_columns: Vec<_> = (0..wide)
            .map(|x| ends(high, &|y| !is_paper(x, y)))
            .collect();
        let is_inside = |ends: Option<(usize, usize)>, at: usize| {
            ends.is_some_and(|(first, last)| (first..=last).contains(&at))
        };
        // Only the pixels at the very edge mix the color of the shape with the paper.
        let is_edge = |x: usize, y: usize| {
            let mut near = (y.saturating_sub(1)..=(y + 1).min(high - 1))
                .flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(wide - 1)).map(move |x| (x, y)));
            near.any(|(x, y)| is_paper(x, y)) && is_blend(at(x, y), paper, filled)
        };
        // Two circles that overlap leave a notch. It can cut into the rows or into the columns.
        let (mut are_rows_filled, mut are_columns_filled) = (true, true);
        let mut filled_pixels = 0;
        for (y, row) in of_rows.into_iter().enumerate() {
            for (x, column) in of_columns.iter().copied().enumerate() {
                if difference(at(x, y), filled) <= 1 {
                    filled_pixels += 1;
                    continue;
                }
                let part = |at: usize, count: usize| (2 * at + 1) as f32 / count as f32 - 1.0;
                if part(x, wide).hypot(part(y, high)) < ALWAYS_FILLED {
                    return false;
                }
                if is_paper(x, y) {
                    are_rows_filled &= !is_inside(row, x);
                    are_columns_filled &= !is_inside(column, y);
                } else if !is_edge(x, y) {
                    return false;
                }
            }
        }
        let corner = (short * self.scale / 10.0) as usize;
        let has_corner = [corner, high - 1 - corner]
            .into_iter()
            .any(|y| !is_paper(corner, y) || !is_paper(wide - 1 - corner, y));
        // A circle fills 79% of the box around it, and a box with round corners fills more.
        let is_round = !has_corner && (filled_pixels as f32) < 0.9 * (wide * high) as f32;
        is_round && (are_rows_filled || are_columns_filled)
    }

    /// Whether a person can see this line. It is visible if the page looks different without it. The
    /// letters that it crosses can hide a part of it.
    fn shows_line(&self, line: &Rule) -> bool {
        let steps = self.steps(length(line));
        let (across, up) = (line.to.0 - line.from.0, line.to.1 - line.from.1);
        let points = (0..steps).filter_map(|step| {
            let part = (step as f32 + 0.5) / steps as f32;
            self.pixel_at((line.from.0 + part * across, line.from.1 + part * up))
        });
        let changed =
            points.filter(|at| difference(self.colors[*at], self.without_lines[*at]) > INK);
        changed.count() as f32 > SHOWN * steps as f32
    }

    /// How many pixels a line of this length has.
    fn steps(&self, length: f32) -> usize {
        (length * self.scale).ceil().clamp(1.0, 4.0 * MOST_PIXELS) as usize
    }

    fn erase(&mut self, area: Bounds, margin: f32) {
        let [columns, rows] = self.pixels(area, margin);
        for y in rows {
            self.ink[y * self.width..][columns.clone()].fill(0);
        }
    }

    /// Erases straight lines that run along the rows or columns of the image.
    fn erase_long_lines(&mut self) {
        let longest = (LONG_LINE_IN_PICTURE * self.scale) as usize;
        let mut is_line = vec![false; self.ink.len()];
        let mut find = |count: usize, place: &dyn Fn(usize) -> usize| {
            let mut start = 0;
            for end in 0..=count {
                if end < count && self.ink[place(end)] > INK {
                    continue;
                }
                if end - start >= longest {
                    (start..end).for_each(|at| is_line[place(at)] = true);
                }
                start = end + 1;
            }
        };
        for y in 0..self.height {
            find(self.width, &|x| y * self.width + x);
        }
        for x in 0..self.width {
            find(self.height, &|y| y * self.width + x);
        }
        for (ink, is_line) in self.ink.iter_mut().zip(is_line) {
            if is_line {
                *ink = 0;
            }
        }
    }

    /// Boxes around the ink that is left, except for small dots and thin lines.
    fn areas(&self) -> Vec<Bounds> {
        let (columns, rows) = (self.width.div_ceil(CELL), self.height.div_ceil(CELL));
        // The pixels with ink in each cell: how many, and the box around them.
        let mut cells = vec![(0, Pixels::NONE); columns * rows];
        for (at, _) in self.ink.iter().enumerate().filter(|(_, ink)| **ink > INK) {
            let (x, y) = (at % self.width, at / self.width);
            let (count, pixels) = &mut cells[y / CELL * columns + x / CELL];
            *count += 1;
            *pixels = pixels.union(Pixels([x, y, x + 1, y + 1]));
        }
        let mut areas = Vec::new();
        for first in 0..cells.len() {
            let mut pixels = Pixels::NONE;
            let mut open = vec![first];
            while let Some(at) = open.pop() {
                let (count, found) = std::mem::replace(&mut cells[at], (0, Pixels::NONE));
                if count < 2 {
                    continue;
                }
                pixels = pixels.union(found);
                // Words of the same line join more easily than two lines do.
                let (x, y) = (at % columns, at / columns);
                for near_y in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                    for near_x in x.saturating_sub(2)..=(x + 2).min(columns - 1) {
                        open.push(near_y * columns + near_x);
                    }
                }
            }
            let [left, top, right, bottom] = pixels.0.map(|pixel| pixel as f32 / self.scale);
            let (width, height) = (right - left, bottom - top);
            if pixels != Pixels::NONE && width.min(height) >= 4.0 && width + height > 11.0 {
                areas.push(Bounds {
                    left,
                    bottom: self.page.top - bottom,
                    right,
                    top: self.page.top - top,
                });
            }
        }
        areas
    }
}

/// A box of pixels: left, top, right and bottom.
#[derive(Clone, Copy, PartialEq)]
struct Pixels([usize; 4]);

impl Pixels {
    const NONE: Self = Self([usize::MAX, usize::MAX, 0, 0]);

    fn union(self, other: Self) -> Self {
        let ([a, b, c, d], [e, f, g, h]) = (self.0, other.0);
        Self([a.min(e), b.min(f), c.max(g), d.max(h)])
    }
}

fn difference(a: [u8; 3], b: [u8; 3]) -> u8 {
    let differences = a.into_iter().zip(b).map(|(a, b)| a.abs_diff(b));
    differences.max().unwrap_or(0)
}

/// Whether a color lies between two others, as at the edge of a shape.
fn is_blend(color: [u8; 3], from: [u8; 3], to: [u8; 3]) -> bool {
    let most = f32::from(difference(from, to));
    let part = f32::from(difference(color, from)) / most;
    let channels = color.into_iter().zip(from.into_iter().zip(to));
    let mut differences = channels.map(|(color, (from, to))| {
        let (color, from, to) = (f32::from(color), f32::from(from), f32::from(to));
        (from + part * (to - from) - color).abs()
    });
    part <= 1.0 && differences.all(|difference| difference <= f32::from(INK))
}

fn most_common(colors: impl IntoIterator<Item = [u8; 3]>) -> Option<[u8; 3]> {
    let mut counts = HashMap::new();
    for color in colors {
        *counts.entry(color).or_insert(0) += 1;
    }
    let most = counts
        .into_iter()
        .max_by_key(|(color, count)| (*count, *color));
    most.map(|(color, _)| color)
}

/// Which part of some colors is this one, from 0 to 1.
fn share(colors: &[[u8; 3]], wanted: [u8; 3]) -> f32 {
    let found = colors
        .iter()
        .filter(|color| difference(**color, wanted) <= INK);
    found.count() as f32 / colors.len().max(1) as f32
}

fn turned_back(area: Bounds, quarter_turns: usize) -> Bounds {
    area.turned_upright((4 - quarter_turns) % 4)
}

fn whole(width: f32, height: f32) -> Bounds {
    Bounds {
        left: 0.0,
        bottom: 0.0,
        right: width,
        top: height,
    }
}

/// A character that the page draws.
pub struct Letter {
    pub value: char,
    pub area: Bounds,
    /// Like in `Line`.
    pub quarter_turns: usize,
    /// How far the line that it stands on is above the bottom of its area.
    pub base: f32,
    pub slope: f32,
    pub size: f32,
    /// Like in `Glyph`. All letters of one piece of text have the same number.
    pub order: u32,
}

impl Letter {
    /// The areas of the letters beside this one can reach over its sides.
    pub fn inner_area(&self) -> Bounds {
        let area = self.area.turned_upright(self.quarter_turns);
        let side = 0.2 * (area.right - area.left);
        let inner = Bounds {
            left: area.left + side,
            right: area.right - side,
            ..area
        };
        turned_back(inner, self.quarter_turns)
    }
}

/// What the app found on a page. All places are on the drawn page.
pub struct Shown<'a> {
    pub drawing: Result<Drawing, PdfiumError>,
    pub size: (f32, f32),
    pub lines: &'a [Line],
    /// For each token of each line, the places of its letters in `letters`.
    pub letters_of: &'a [Vec<Vec<usize>>],
    /// The characters that are not hidden.
    pub letters: &'a [Letter],
    /// The numbers of the pieces of text that PDFium reads.
    pub read: &'a HashSet<u32>,
    pub source: Source<'a>,
    pub rules: Option<Vec<Rule>>,
    pub notes: Result<Vec<Bounds>, PdfiumError>,
    /// How much work the app may still do in this document.
    pub checks_left: &'a mut usize,
}

pub struct Unread {
    /// The areas of a page that a person must read on the page itself. If the app cannot check the
    /// page, this is the whole page.
    pub areas: Vec<Bounds>,
    /// For each token of each line, whether the page does not clearly show it.
    pub covered: Vec<Vec<bool>>,
}

pub fn find_unread(shown: Shown) -> Unread {
    let page = whole(shown.size.0, shown.size.1);
    let mut covered = Vec::new();
    let areas = find_areas(shown, &mut covered).unwrap_or_else(|| vec![page]);
    let on_page = areas.into_iter().map(|area| Bounds {
        left: area.left.max(page.left),
        bottom: area.bottom.max(page.bottom),
        right: area.right.min(page.right),
        top: area.top.min(page.top),
    });
    let areas = on_page.filter(|area| area.left < area.right && area.bottom < area.top);
    Unread {
        areas: areas.collect(),
        covered,
    }
}

fn find_areas(shown: Shown, covered: &mut Vec<Vec<bool>>) -> Option<Vec<Bounds>> {
    let (lines, letters) = (shown.lines, shown.letters);
    let mut drawing = shown.drawing.ok()?;
    let mut areas = shown.notes.ok()?;
    let mut rules = shown.rules?;
    let checks_left = shown.checks_left;
    // A scribble can consist of very short lines.
    let strokes: Vec<Rule> = rules.iter().copied().filter(is_stroke).collect();
    rules.retain(|rule| length(rule) > 3.0);
    let tokens = || {
        let all = lines.iter().flat_map(|line| &line.tokens);
        all.filter(|token| !token.hidden)
    };
    let page = drawing.page;
    let looked_at = letters.iter().map(|letter| letter.area);
    let erased = tokens().map(|token| token.bounds);
    let work = looked_at.chain(erased).map(|area| drawing.work(area, 1.5));
    spend(checks_left, work.sum())?;
    let mut missing: Vec<usize> = letters
        .iter()
        .enumerate()
        .filter(|(_, letter)| {
            !letter.value.is_whitespace()
                && !letter.value.is_control()
                && letter.value != UNKNOWN_CHARACTER
                && letter.area.right - letter.area.left > 0.5
                && !drawing.shows(letter)
        })
        // Text can stand outside the visible part of the page.
        .filter(|(_, letter)| holds(page, letter))
        .map(|(at, _)| at)
        .collect();
    let letters_at = LettersByPlace::new(letters);
    let covered_letters = covered_letters(
        &drawing,
        letters,
        shown.letters_of,
        &letters_at,
        shown.read,
        shown.source,
        checks_left,
    );
    missing.extend(covered_letters?);
    // The bar of a fraction runs through an unknown character.
    let is_word = |token: &Token| token.text.chars().any(char::is_alphanumeric);
    let mut is_letter_missing = vec![false; letters.len()];
    missing.iter().for_each(|at| is_letter_missing[*at] = true);
    let of_token = |letters: &Vec<usize>| letters.iter().any(|at| is_letter_missing[*at]);
    let of_line = |tokens: &Vec<Vec<usize>>| tokens.iter().map(of_token).collect();
    let is_missing: Vec<Vec<bool>> = shown.letters_of.iter().map(of_line).collect();
    *covered = is_missing.clone();
    // A quarter of the letters is smaller. Those can be raised digits.
    let mut sizes: Vec<f32> = letters.iter().map(|letter| letter.size).collect();
    sizes.sort_by(f32::total_cmp);
    let small_size = sizes.get(sizes.len() / 4).copied().unwrap_or_default();
    let mut near = Rules::new(Some(rules.clone()), checks_left);
    for (line, is_missing) in lines.iter().zip(&is_missing) {
        let mut words: Option<Bounds> = None;
        for (token, is_missing) in line.tokens.iter().zip(is_missing) {
            let area = token.bounds;
            let is_wrong = !token.hidden
                && (*is_missing
                    || is_word(token) && {
                        is_struck_out(
                            token,
                            line.quarter_turns,
                            &letters_at,
                            small_size,
                            &mut near,
                            &drawing,
                        )?
                    });
            // Words next to each other become one area.
            if is_wrong {
                words = Some(words.map_or(area, |words| words.union(area)));
            } else {
                areas.extend(words.take());
            }
        }
        areas.extend(words);
    }

    let watermark_size = WATERMARK_SIZE.max(WATERMARK_RATIO * small_size);
    let mut marks: Vec<Bounds> = Vec::new();
    // The sides of a frame can reach a little too far.
    for group in connected(strokes.iter().collect(), REACH) {
        if is_frame(&group) {
            continue;
        }
        let mark = crossed_out(&group, &letters_at, watermark_size, &drawing, checks_left)?;
        let Some(mut mark) = mark else {
            continue;
        };
        // The two lines of an X become one area.
        spend(checks_left, marks.len())?;
        marks.retain(|other| {
            let is_apart = other.left > mark.right
                || other.right < mark.left
                || other.bottom > mark.top
                || other.top < mark.bottom;
            if !is_apart {
                mark = mark.union(*other);
            }
            is_apart
        });
        marks.push(mark);
    }
    for mark in &marks {
        spend(checks_left, drawing.work(*mark, 1.5))?;
        drawing.erase(*mark, 1.5);
    }
    areas.extend(marks);

    drawing.erase_long_lines();
    for rule in borders(&rules, letters, lines, checks_left)? {
        for piece in level_pieces(rule, drawing.scale) {
            let margin = 1.5 + (rule.width / 2.0).min(MOST_WIDTH);
            spend(checks_left, drawing.work(piece, margin))?;
            drawing.erase(piece, margin);
        }
    }
    for token in tokens() {
        drawing.erase(token.bounds, 1.5);
    }
    let mut unexplained = drawing.areas();
    // Without any text that a person can read, the whole page is unread.
    let is_readable = |(token, is_missing): (&Token, &bool)| {
        let is_known = |value| value != UNKNOWN_CHARACTER;
        !token.hidden && !is_missing && token.text.chars().any(is_known)
    };
    let mut all = lines
        .iter()
        .flat_map(|line| &line.tokens)
        .zip(is_missing.iter().flatten());
    let shows_something = tokens().next().is_some() || !unexplained.is_empty();
    if shows_something && !all.any(is_readable) {
        return None;
    }
    if let Some(logo) = find_logo(&drawing, &unexplained, tokens()) {
        unexplained.remove(logo);
    }
    areas.extend(unexplained);
    (areas.len() <= MOST_AREAS).then_some(areas)
}

/// The logo of a page, if it cannot say anything: one plain round shape at the top of the page. It
/// reaches above all text, and it is much larger than the text beside it. Any other drawing can be a
/// word or a mark, and two such shapes can be marks too.
fn find_logo<'a>(
    drawing: &Drawing,
    areas: &[Bounds],
    tokens: impl Iterator<Item = &'a Token>,
) -> Option<usize> {
    let is_plain = |(_, area): &(usize, &Bounds)| drawing.is_plain_round_shape(**area);
    let mut plain = areas.iter().enumerate().filter(is_plain);
    let (at, logo) = plain.next()?;
    let is_at_top = logo.bottom > 0.8 * drawing.page.top;
    if plain.next().is_some() || !is_at_top {
        return None;
    }
    let mut words = tokens.map(|token| token.bounds);
    let is_above = words.all(|word| {
        let is_beside = center(word).1 > logo.bottom;
        let height = word.top - word.bottom;
        word.top < logo.top && !(is_beside && LOGO_RATIO * height > logo.top - logo.bottom)
    });
    is_above.then_some(at)
}

/// The borders of boxes and tables, and lines to write on. They run along the text, which can be
/// crooked. Other lines can cross out a part of the page.
/// Nothing if that takes too much work.
fn borders<'a>(
    rules: &'a [Rule],
    letters: &[Letter],
    lines: &[Line],
    checks_left: &mut usize,
) -> Option<Vec<&'a Rule>> {
    let slopes = letters.iter().map(|letter| slope_step(letter.slope));
    let slopes: HashSet<i32> = slopes.collect();
    // The end of a box can be round.
    let can_be_side = |rule: &Rule| {
        if rule.bend.is_some() {
            length(rule) < 3.0 * LONG_LINE
        } else {
            is_along(rule, &slopes)
        }
    };
    let sides = rules.iter().filter(|rule| can_be_side(rule)).collect();
    // Lines that share their ends form boxes. A check box has only short sides and no text.
    let mut borders = Vec::new();
    // Ends in the same place can differ by the last bit.
    for group in connected(sides, 0.1) {
        let is_long = |rule: &&Rule| rule.bend.is_none() && length(rule) >= LONG_LINE;
        let area = group.iter().map(|rule| box_of(rule)).reduce(Bounds::union);
        // Small boxes beside each other, for each digit of a date.
        let is_row = !group.iter().any(|rule| rule.bend.is_some()) && is_grid(&group);
        if group.iter().any(is_long) || is_row {
            borders.extend(group);
            continue;
        }
        let tokens = || lines.iter().flat_map(|line| &line.tokens);
        spend(checks_left, tokens().count())?;
        let has_text = |area: Bounds| {
            tokens().any(|token| {
                let (x, y) = center(token.bounds);
                let is_inside =
                    (area.left..area.right).contains(&x) && (area.bottom..area.top).contains(&y);
                !token.hidden && is_inside
            })
        };
        if area.is_some_and(has_text) {
            borders.extend(group);
        }
    }
    Some(borders)
}

fn holds(area: Bounds, letter: &Letter) -> bool {
    let (x, y) = center(letter.area);
    (area.left..area.right).contains(&x) && (area.bottom..area.top).contains(&y)
}

pub fn center(area: Bounds) -> (f32, f32) {
    let (x, y) = (area.left + area.right, area.bottom + area.top);
    (x / 2.0, y / 2.0)
}

fn slope_step(slope: f32) -> i32 {
    (200.0 * slope).round() as i32
}

/// Whether a line runs along some text of the page, or at a right angle to it.
fn is_along(rule: &Rule, slopes: &HashSet<i32>) -> bool {
    let (across, up) = (rule.to.0 - rule.from.0, rule.to.1 - rule.from.1);
    let slope = slope_step(if across.abs() > up.abs() {
        up / across
    } else {
        -across / up
    });
    (slope - 1..=slope + 1).any(|slope| slopes.contains(&slope))
}

/// Puts lines together whose ends are about as close as this, in points.
fn connected(rules: Vec<&Rule>, reach: f32) -> Vec<Vec<&Rule>> {
    let place = |length: f32| (length / reach).floor() as i32;
    let ends = |rule: &Rule| [rule.from, rule.to].map(|end| (place(end.0), place(end.1)));
    let mut at_corner: HashMap<_, Vec<usize>> = HashMap::new();
    for (index, rule) in rules.iter().enumerate() {
        for end in ends(rule) {
            at_corner.entry(end).or_default().push(index);
        }
    }
    let mut groups = Vec::new();
    let mut is_open = vec![true; rules.len()];
    for first in 0..rules.len() {
        let mut group = Vec::new();
        let mut open = vec![first];
        while let Some(index) = open.pop() {
            if std::mem::replace(&mut is_open[index], false) {
                group.push(rules[index]);
                for (x, y) in ends(rules[index]) {
                    for (across, up) in (-1..=1).flat_map(|x| [(x, -1), (x, 0), (x, 1)]) {
                        let near = (x.saturating_add(across), y.saturating_add(up));
                        open.extend(at_corner.remove(&near).unwrap_or_default());
                    }
                }
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
    }
    groups
}

/// Whether a person can have drawn this line across the text. The sides of a filled shape can be the
/// background of the text. Boxes and tables have level and upright lines, and `is_struck_out` finds
/// level lines through text.
fn is_stroke(rule: &Rule) -> bool {
    rule.width > 0.0 && (rule.bend.is_some() || is_slanted(rule.from, rule.to))
}

/// Whether some lines form a frame, such as the one around a tilted stamp. It can stand behind the
/// text. Its middle is free. The lines of an X are not connected, and a zigzag does not go around
/// anything.
fn is_frame(group: &[&Rule]) -> bool {
    let sides = || group.iter().filter(|rule| rule.bend.is_none());
    let Some(longest) = sides().max_by(|a, b| length(a).total_cmp(&length(b))) else {
        return false;
    };
    let size = length(longest);
    let (x, y) = along(longest);
    // Places along the longest side, and at a right angle to it.
    let turned = |at: (f32, f32)| [(at.0 * x + at.1 * y) / size, (at.1 * x - at.0 * y) / size];
    let sides: Vec<[[f32; 2]; 2]> = sides()
        .map(|side| [turned(side.from), turned(side.to)])
        .collect();
    let places = |axis: usize| sides.iter().flatten().map(move |end| end[axis]);
    let edges = [0, 1].map(|axis| {
        (
            places(axis).fold(f32::MAX, f32::min),
            places(axis).fold(f32::MIN, f32::max),
        )
    });
    let has_side = |axis: usize, edge: f32| {
        let is_at_edge = |at: &[f32; 2]| (at[axis] - edge).abs() < REACH;
        sides.iter().any(|side| side.iter().all(is_at_edge))
    };
    let found = [0, 1].map(|axis| [edges[axis].0, edges[axis].1].map(|edge| has_side(axis, edge)));
    let is_wide = edges.iter().all(|(start, end)| end - start > 2.0 * REACH);
    if !is_wide || !found.iter().flatten().all(|found| *found) {
        return false;
    }
    // A scribble, or a slash that starts at a corner, goes through the middle. A line between two
    // parts of a stamp does too, but it runs along the sides.
    let middle = edges.map(|(start, end)| {
        let third = (end - start) / 3.0;
        (start + third, end - third)
    });
    let is_through = |piece: &Rule| {
        let ([x1, y1], [x2, y2]) = (turned(piece.from), turned(piece.to));
        let (across, up) = ((x2 - x1).abs(), (y2 - y1).abs());
        let is_along = across.min(up) <= 0.1 * across.max(up);
        !is_along && part_inside((x1, y1), (x2, y2), middle).is_some()
    };
    let mut pieces = group.iter().flat_map(|rule| straight_pieces(rule));
    !pieces.any(|piece| is_through(&piece))
}

/// The area of some connected lines and the letters under them, if the page shows them across the
/// text: a slash, one line of an X, or a scribble. The outer nothing means too much work.
fn crossed_out(
    group: &[&Rule],
    letters: &LettersByPlace,
    watermark_size: f32,
    drawing: &Drawing,
    checks_left: &mut usize,
) -> Option<Option<Bounds>> {
    let mut pieces = Vec::new();
    for rule in group {
        for piece in short_pieces(rule, drawing) {
            let near = letters.near(box_of(&piece), drawing.page, checks_left)?;
            let is_curve = rule.bend.is_some();
            let crossed = near.into_iter().filter(|letter| {
                letter.size < watermark_size && runs_through(&piece, is_curve, letter)
            });
            let crossed = crossed.map(|letter| letter.area).reduce(Bounds::union);
            pieces.push((piece, crossed));
        }
    }
    if pieces.iter().all(|(_, crossed)| crossed.is_none()) {
        return Some(None);
    }
    // Something can cover a line, and a part of the page can cut it off.
    let mut area: Option<Bounds> = None;
    let mut is_crossing = false;
    for (piece, crossed) in pieces {
        spend(checks_left, drawing.steps(length(&piece)))?;
        if drawing.shows_line(&piece) {
            is_crossing |= crossed.is_some();
            for shown in [Some(box_of(&piece)), crossed].into_iter().flatten() {
                area = Some(area.map_or(shown, |area| area.union(shown)));
            }
        }
    }
    Some(area.filter(|_| is_crossing))
}

/// The part of a line on the page, as straight pieces of a few letters each.
fn short_pieces(rule: &Rule, drawing: &Drawing) -> Vec<Rule> {
    let mut pieces = Vec::new();
    for piece in straight_pieces(rule) {
        let page = drawing.page;
        let sides = [(page.left, page.right), (page.bottom, page.top)];
        let Some((start, end)) = part_inside(piece.from, piece.to, sides) else {
            continue;
        };
        let count = drawing
            .steps(length(&piece) * (end - start))
            .div_ceil(PIECE);
        let at = |step: usize| {
            let part = start + (end - start) * step as f32 / count as f32;
            let between = |from: f32, to: f32| from + part * (to - from);
            (
                between(piece.from.0, piece.to.0),
                between(piece.from.1, piece.to.1),
            )
        };
        pieces.extend((0..count).map(|step| Rule {
            from: at(step),
            to: at(step + 1),
            ..piece
        }));
    }
    pieces
}

/// Straight lines that follow a curve, or the line itself.
fn straight_pieces(rule: &Rule) -> Vec<Rule> {
    let Some([a, b]) = rule.bend else {
        return vec![*rule];
    };
    // A long curve needs more pieces, so that each one stays on the drawn line.
    let way: f32 = [(rule.from, a), (a, b), (b, rule.to)]
        .map(|(from, to)| (to.0 - from.0).hypot(to.1 - from.1))
        .iter()
        .sum();
    let count = (way / 10.0).ceil().clamp(8.0, 100.0) as usize;
    let at = |step: usize| {
        let part = step as f32 / count as f32;
        let left = 1.0 - part;
        let mix = |from: f32, a: f32, b: f32, to: f32| {
            left.powi(3) * from
                + 3.0 * left.powi(2) * part * a
                + 3.0 * left * part.powi(2) * b
                + part.powi(3) * to
        };
        (
            mix(rule.from.0, a.0, b.0, rule.to.0),
            mix(rule.from.1, a.1, b.1, rule.to.1),
        )
    };
    let piece = |step| Rule {
        from: at(step),
        to: at(step + 1),
        bend: None,
        ..*rule
    };
    (0..count).map(piece).collect()
}

/// Whether a line crosses the middle of a letter, where all letters have ink. A straight line along
/// the text or at a right angle to it can be the side of a box, such as a stamp.
fn runs_through(piece: &Rule, is_curve: bool, letter: &Letter) -> bool {
    let area = letter.area.turned_upright(letter.quarter_turns);
    let half = (area.right - area.left) / 2.0;
    let middle = (
        area.left + half,
        area.bottom + letter.base + half * letter.slope,
    );
    // The place along the line of the text, and above it, from the middle of the letter.
    let place = |at: (f32, f32)| {
        let at = box_of(&point(at)).turned_upright(letter.quarter_turns);
        let (across, up) = (at.left - middle.0, at.bottom - middle.1);
        let long = 1.0_f32.hypot(letter.slope);
        (
            (across + up * letter.slope) / long,
            (up - across * letter.slope) / long,
        )
    };
    let (from, to) = (place(piece.from), place(piece.to));
    let core = [(-half, half), (0.1 * letter.size, 0.5 * letter.size)];
    // A wide stroke along the text is a highlighter. If it hid the text, the letters would be missing.
    let is_marker = is_curve && piece.width > 0.5 * letter.size;
    let least = if is_marker { 0.3 } else { 0.1 };
    let is_across = is_curve && !is_marker || slant(from, to) > least;
    is_across && part_inside(from, to, core).is_some()
}

/// Whether a line is clearly not level and not upright.
fn is_slanted(from: (f32, f32), to: (f32, f32)) -> bool {
    slant(from, to) > 0.1
}

/// How far a line is from level or upright. This is 0 along or up the page, and 1 halfway between.
fn slant(from: (f32, f32), to: (f32, f32)) -> f32 {
    let (across, up) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
    across.min(up) / across.max(up).max(f32::MIN_POSITIVE)
}

/// The part of the way from one point to another that is inside a box, from 0 to 1.
fn part_inside(from: (f32, f32), to: (f32, f32), sides: [(f32, f32); 2]) -> Option<(f32, f32)> {
    let (mut start, mut end) = (0.0_f32, 1.0_f32);
    for ((from, to), (low, high)) in [(from.0, to.0), (from.1, to.1)].into_iter().zip(sides) {
        if from == to {
            if !(low..high).contains(&from) {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - from) / (to - from), (high - from) / (to - from));
        start = start.max(a.min(b));
        end = end.min(a.max(b));
    }
    (start < end).then_some((start, end))
}

/// Whether some lines form more than one box, in rows and columns. Then each row has a corner in each
/// column. The outline of a plus sign has not.
fn is_grid(sides: &[&Rule]) -> bool {
    let first = sides[0];
    let (across, up) = (first.to.0 - first.from.0, first.to.1 - first.from.1);
    let length = length(first);
    let corners = sides.iter().flat_map(|side| [side.from, side.to]);
    // The page can be crooked, so this measures along the first side.
    let corners: Vec<[f32; 2]> = corners
        .map(|(x, y)| {
            [
                (x * across + y * up) / length,
                (y * across - x * up) / length,
            ]
        })
        .collect();
    let [columns, rows] = [0, 1].map(|axis| {
        let mut places: Vec<f32> = corners.iter().map(|corner| corner[axis]).collect();
        places.sort_by(f32::total_cmp);
        places.dedup_by(|b, a| *b - *a < 1.0);
        places
    });
    let index = |places: &[f32], place: f32| places.partition_point(|other| *other <= place);
    let filled: HashSet<_> = corners
        .iter()
        .map(|corner| (index(&columns, corner[0]), index(&rows, corner[1])))
        .collect();
    filled.len() > 4 && filled.len() == columns.len() * rows.len()
}

/// Boxes along a line. A sloping line needs more of them, because each one rises by at most a pixel.
/// A round corner is one box.
fn level_pieces(rule: &Rule, scale: f32) -> impl Iterator<Item = Bounds> {
    let (from, across, up) = (rule.from, rule.to.0 - rule.from.0, rule.to.1 - rule.from.1);
    let rise = if rule.bend.is_some() {
        0.0
    } else {
        across.abs().min(up.abs())
    };
    let count = (rise * scale).ceil().clamp(1.0, MOST_PIXELS) as usize;
    let at = move |step: usize| {
        let part = step as f32 / count as f32;
        (from.0 + part * across, from.1 + part * up)
    };
    (0..count).map(move |step| {
        box_of(&Rule {
            from: at(step),
            to: at(step + 1),
            bend: None,
            width: 0.0,
        })
    })
}

fn along(rule: &Rule) -> (f32, f32) {
    (rule.to.0 - rule.from.0, rule.to.1 - rule.from.1)
}

fn length(rule: &Rule) -> f32 {
    (rule.to.0 - rule.from.0).hypot(rule.to.1 - rule.from.1)
}

fn box_of(rule: &Rule) -> Bounds {
    Bounds {
        left: rule.from.0.min(rule.to.0),
        bottom: rule.from.1.min(rule.to.1),
        right: rule.from.0.max(rule.to.0),
        top: rule.from.1.max(rule.to.1),
    }
}

fn point(at: (f32, f32)) -> Rule {
    Rule {
        from: at,
        to: at,
        bend: None,
        width: 0.0,
    }
}

/// The letters in each square of the page.
pub struct LettersByPlace<'a>(HashMap<(i32, i32), Vec<&'a Letter>>);

impl<'a> LettersByPlace<'a> {
    /// The side of a square, in points.
    const SIDE: f32 = 16.0;

    fn new(letters: &'a [Letter]) -> Self {
        let mut squares: HashMap<_, Vec<_>> = HashMap::new();
        for letter in letters {
            let (x, y) = center(letter.area);
            let square = (Self::square(x), Self::square(y));
            squares.entry(square).or_default().push(letter);
        }
        Self(squares)
    }

    fn square(length: f32) -> i32 {
        (length / Self::SIDE).floor() as i32
    }

    /// The letters that can touch an area of the page. Nothing if that takes too much work.
    pub fn near(
        &self,
        area: Bounds,
        page: Bounds,
        checks_left: &mut usize,
    ) -> Option<Vec<&Letter>> {
        let squares = |from: f32, to: f32, most: f32| {
            Self::square(from.max(0.0)) - 1..=Self::square(to.min(most)) + 1
        };
        let mut found = Vec::new();
        for column in squares(area.left, area.right, page.right) {
            for row in squares(area.bottom, area.top, page.top) {
                let letters = self.0.get(&(column, row)).map_or(&[][..], |found| found);
                spend(checks_left, 1 + letters.len())?;
                found.extend(letters);
            }
        }
        Some(found)
    }

    /// The letters in an area of the page, also those of other words. Nothing if that takes too much
    /// work.
    pub fn inside(&self, area: Bounds, page: Bounds, rules: &mut Rules) -> Option<Vec<&'a Letter>> {
        let mut found = Vec::new();
        for column in
            Self::square(area.left.max(page.left))..=Self::square(area.right.min(page.right))
        {
            for row in
                Self::square(area.bottom.max(page.bottom))..=Self::square(area.top.min(page.top))
            {
                let letters = self.0.get(&(column, row)).map_or(&[][..], |found| found);
                rules.spend(1 + letters.len())?;
                found.extend(letters.iter().filter(|letter| {
                    let (x, y) = center(letter.area);
                    (area.left..area.right).contains(&x) && (area.bottom..area.top).contains(&y)
                }));
            }
        }
        Some(found)
    }
}

/// Whether the page shows a line through a word. Nothing if that takes too much work.
fn is_struck_out(
    token: &Token,
    quarter_turns: usize,
    letters: &LettersByPlace,
    small_size: f32,
    rules: &mut Rules,
    drawing: &Drawing,
) -> Option<bool> {
    let area = token.bounds.turned_upright(quarter_turns);
    let (width, height) = (area.right - area.left, area.top - area.bottom);
    let near = rules.between(token.bounds.bottom, token.bounds.top)?;
    if near.is_empty() {
        return Some(false);
    }
    let found = letters.inside(token.bounds, drawing.page, rules)?;
    // The first letter can be a raised digit, and a letter that reaches out of the word belongs to
    // a watermark behind it.
    let is_of_word = |letter: &&&Letter| {
        let all = letter.area.union(token.bounds);
        let bounds = token.bounds;
        all.top - all.bottom < bounds.top - bounds.bottom + 0.1
            && all.right - all.left < bounds.right - bounds.left + 0.1
    };
    let of_word = found.iter().filter(is_of_word);
    let letter = of_word.max_by(|a, b| a.size.total_cmp(&b.size));
    let watermark_size = WATERMARK_SIZE.max(WATERMARK_RATIO * small_size);
    if letter.is_some_and(|letter| letter.size >= watermark_size) {
        return Some(false);
    }
    let middle = (area.left + area.right) / 2.0;
    let text_slope = letter.map_or(0.0, |letter| letter.slope);
    // The line that the word stands on, at the middle of the word. A form field has no letters.
    let (base, size) = letter.map_or((area.bottom, height), |letter| {
        let place = letter.area.turned_upright(quarter_turns);
        let rise = letter.slope * (middle - place.left);
        (place.bottom + letter.base + rise, letter.size)
    });
    for rule in near {
        let upright = |at: (f32, f32)| {
            let at = box_of(&point(at)).turned_upright(quarter_turns);
            (at.left, at.bottom)
        };
        let (mut a, mut b) = (upright(rule.from), upright(rule.to));
        if a.0 > b.0 {
            (a, b) = (b, a);
        }
        let slope = (b.1 - a.1) / (b.0 - a.0);
        let covered = b.0.min(area.right) - a.0.max(area.left);
        let line_at = |x: f32| a.1 + slope * (x - a.0);
        // Above the line of the text, in sizes of the font.
        let place = (line_at(middle) - base) / size;
        let is_near = (slope - text_slope).abs() < 0.3
            && covered > 0.5 * width
            && (-0.3..1.2).contains(&place);
        if !is_near {
            continue;
        }
        // The line also shows in the gaps beside the word, where letters leave no ink.
        let gap = 0.2 * size;
        let (left, right) = (a.0.max(area.left - gap), b.0.min(area.right + gap));
        let steps = drawing.steps(width + 2.0 * gap);
        rules.spend(2 * steps)?;
        // The colors at a distance above the line.
        let colors = |left: f32, right: f32, above: f32| -> Vec<[u8; 3]> {
            let points = (0..steps).map(|step| {
                let x = left + (step as f32 + 0.5) / steps as f32 * (right - left);
                let at = box_of(&point((x, line_at(x) + above)));
                let at = turned_back(at, quarter_turns);
                (at.left, at.bottom)
            });
            points.filter_map(|at| drawing.color_at(at)).collect()
        };

        // A thick line gives one color where each letter has ink. The letters on a highlight or in
        // a dark box interrupt it.
        let across = |height: f32| {
            let (left, right) = (left.min(area.left), right.max(area.right));
            colors(left, right, (height - place) * size)
        };
        let solid: Vec<[u8; 3]> = [0.25, 0.4]
            .into_iter()
            .filter_map(|height| {
                let through = across(height);
                let color = most_common(through.iter().copied())?;
                // The thinnest letters are one pixel wide.
                (share(&through, color) == 1.0).then_some(color)
            })
            .collect();
        if letter.is_some() && !solid.is_empty() {
            // Raised digits have no ink there, so the line must also end above and below.
            rules.spend(2 * steps)?;
            let around = [-0.28, 0.85].map(|height| most_common(across(height)));
            let ends = |color: &[u8; 3]| {
                let mut others = around.iter().flatten();
                others.all(|other| difference(*other, *color) > INK)
            };
            if solid.iter().any(ends) {
                return Some(true);
            }
        }

        // A thin line has the same background above and below. The side of a highlight does not.
        if !(0.12..0.62).contains(&place) {
            continue;
        }
        rules.spend(9 * steps)?;
        let on_line = [-0.5, 0.0, 0.5].map(|above| colors(left, right, above));
        let is_thin = [0.1, 0.2, 0.3].into_iter().any(|distance| {
            let distance = (distance * size).max(1.0);
            let beside = [distance, -distance].map(|above| colors(left, right, above));
            // The background shows between the letters.
            let in_gaps = |colors: &Vec<[u8; 3]>| {
                let gap = (colors.len() as f32 * gap / (right - left)) as usize;
                let last = colors.len().saturating_sub(gap.max(1));
                [&colors[..gap.min(last)], &colors[last..]].concat()
            };
            let background = most_common(beside.iter().flat_map(in_gaps));
            background.is_some_and(|background| {
                let is_covered =
                    |line: &Vec<_>| !line.is_empty() && share(line, background) <= 0.05;
                beside.iter().all(|side| share(side, background) >= 0.1)
                    && on_line.iter().any(is_covered)
            })
        });
        if is_thin {
            return Some(true);
        }
    }
    Some(false)
}
