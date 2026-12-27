//! Puts text back together from its position on the page.
//!
//! PDFium returns text in the order that the PDF draws it. These steps join pieces only when their
//! positions leave little doubt. Otherwise the pieces stay on separate lines.

use crate::rules::{self, Rules};
use crate::{Bounds, Line, Token};

/// One character that the page draws.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub value: char,
    pub area: Bounds,
    /// Where the character starts on the line that it stands on.
    pub origin_x: f32,
    pub baseline: f32,
    /// How much the line rises for each point to the right.
    pub slope: f32,
    pub size: f32,
    pub hidden: bool,
    pub is_bold: bool,
    /// This character may belong to another word than the one before it, although no space is between them.
    pub may_be_apart: bool,
    /// Whether the right side of the area is where the next character starts, and not where the ink
    /// ends.
    pub has_width: bool,
    /// Text with a lower number is drawn earlier.
    pub order: u32,
    /// The place of its letter in the list of all letters of the page. Hidden text has none.
    pub letter: Option<usize>,
}

impl Glyph {
    /// How far this character stands above the line of another one, or below it if negative.
    ///
    /// Lines can slope, because a scanned page is often a little crooked. But if two characters
    /// slope differently, they do not share a line, and the slope of one says nothing about the
    /// other. Then this compares their heights on the page.
    pub fn height_above(&self, other: &Glyph) -> f32 {
        let is_parallel = (self.slope - other.slope).abs() < 0.001;
        let slope = if is_parallel { other.slope } else { 0.0 };
        let line = other.baseline + (self.origin_x - other.origin_x) * slope;
        (self.baseline - line) / 1.0_f32.hypot(slope)
    }
}

#[derive(Clone, Copy)]
pub enum Item {
    Glyph(Glyph),
    Space,
    LineEnd,
}

/// What a form field shows.
pub enum FieldValue {
    Text(String),
    /// A check box or a round button, drawn as one character.
    Mark(char),
    /// Something the app cannot read.
    Unknown,
}

pub struct Field {
    pub value: FieldValue,
    /// Missing if the place on the drawn page is not known.
    pub area: Option<Bounds>,
}

/// Digits that stand next to each other with the same size and baseline.
#[derive(Clone, Copy)]
struct Digits {
    start: usize,
    end: usize,
    area: Bounds,
    first: Glyph,
}

fn digits_at(items: &[Item], start: usize) -> Option<Digits> {
    let Some(Item::Glyph(first)) = items.get(start) else {
        return None;
    };
    let mut found = Digits {
        start,
        end: start,
        area: first.area,
        first: *first,
    };
    while let Some(Item::Glyph(glyph)) = items.get(found.end) {
        let same = glyph.height_above(first).abs() < 0.1 * first.size
            && (glyph.size - first.size).abs() < 0.1 * first.size;
        if !glyph.value.is_ascii_digit() || glyph.hidden || !same {
            break;
        }
        found.area = found.area.union(glyph.area);
        found.end += 1;
    }
    (found.end > start).then_some(found)
}

fn next_glyph(items: &[Item], from: usize) -> Option<(usize, &Glyph)> {
    items[from..].iter().enumerate().find_map(|(i, item)| {
        let Item::Glyph(glyph) = item else {
            return None;
        };
        Some((from + i, glyph))
    })
}

fn last_glyph(items: &[Item]) -> Option<&Glyph> {
    items.iter().rev().find_map(|item| match item {
        Item::Glyph(glyph) => Some(glyph),
        _ => None,
    })
}

/// Marks the places where PDFium may have left out the space between two words, because they stand
/// close together.
///
/// Inside a word, each letter starts where the one before it ends. But some text has extra room
/// after every letter, fonts move some letters closer together, and some PDFs round the place of
/// each letter. So a wide gap does not prove that a word ends, and a wrong space could change a dose.
/// The text stays as it is. To avoid needless marks, a letter beside the wide gap must stand as close
/// as usual, or both must stand alone, as in `5 5`.
pub fn mark_close_words(items: &mut [Item]) {
    for line in items.split_inclusive_mut(|item| matches!(item, Item::LineEnd)) {
        let gaps: Vec<Option<f32>> = line.windows(2).map(gap_between).collect();
        let usual_on_line = usual_gap(&gaps).unwrap_or_default();
        let usual_in_text = usual_gaps_in_text(line, &gaps, usual_on_line);
        // A label can have another size and places that are not rounded.
        let mut is_rounded = Vec::with_capacity(line.len());
        while is_rounded.len() < line.len() {
            let rest = &line[is_rounded.len()..];
            let mut glyphs = rest.iter().enumerate().filter_map(|(at, item)| match item {
                Item::Glyph(glyph) => Some((at, glyph)),
                _ => None,
            });
            let first = glyphs.next();
            let other =
                first.and_then(|(_, first)| glyphs.find(|(_, next)| !is_alike(first, next)));
            let part = &rest[..other.map_or(rest.len(), |(at, _)| at)];
            is_rounded.extend(vec![has_rounded_places(part); part.len()]);
        }
        // A few letters say too little, so they follow the rest of the line.
        let is_line_rounded = is_rounded.contains(&Some(true));
        for (at, gap) in gaps.iter().enumerate() {
            let before = at.checked_sub(1).and_then(|before| gaps[before]);
            let after = gaps.get(at + 1).copied().flatten();
            let is_apart = |usual: f32| {
                let is_wide = gap.is_some_and(|gap| gap - usual > CLOSE_SPACE);
                let mut beside = [before, after].into_iter().flatten().peekable();
                let stands_alone = beside.peek().is_none();
                is_wide && (stands_alone || beside.any(|gap| (gap - usual).abs() < 0.02))
            };
            if let Item::Glyph(next) = &mut line[at + 1] {
                next.may_be_apart = !is_rounded[at].unwrap_or(is_line_rounded)
                    && (is_apart(usual_on_line) || usual_in_text[at].is_some_and(is_apart));
            }
        }
    }
}

/// For each gap, the usual one in the text that the PDF draws at once, if the line has much wider ones.
/// A heading with extra room after every letter can share the line with a dose, and then the usual gap
/// of the line would hide that two words of the dose stand close together.
fn usual_gaps_in_text(line: &[Item], gaps: &[Option<f32>], on_line: f32) -> Vec<Option<f32>> {
    // A space has no number, so it belongs to the text before it.
    let mut order = None;
    let orders: Vec<Option<u32>> = line
        .iter()
        .map(|item| {
            if let Item::Glyph(glyph) = item {
                order = Some(glyph.order);
            }
            order
        })
        .collect();
    let mut usual = Vec::with_capacity(gaps.len());
    for text in orders.chunk_by(|a, b| a == b) {
        let start = usual.len();
        // The gap after the last letter leads to other text.
        let inside = &gaps[start..start + text.len() - 1];
        let has_enough = inside.iter().flatten().count() >= 5;
        let found = has_enough.then(|| usual_gap(inside)).flatten();
        let found = found.filter(|usual| on_line - usual.max(0.0) > 0.05);
        usual.extend(vec![found; text.len() - 1]);
        usual.push(None);
    }
    usual
}

/// The gap in the middle, if they are sorted.
fn usual_gap(gaps: &[Option<f32>]) -> Option<f32> {
    let mut sizes: Vec<f32> = gaps.iter().copied().flatten().collect();
    sizes.sort_by(f32::total_cmp);
    sizes.get(sizes.len() / 2).copied()
}

/// How much wider the space between two words is than the gaps inside them, compared to the text
/// size. Normal spaces are at least 0.2, and PDFium finds most gaps wider than that.
const CLOSE_SPACE: f32 = 0.09;

/// Whether all characters stand on a grid, because the program that made the PDF rounds their places.
/// Then a gap can be up to one step too wide. The steps are often points or pixels, but a printer can
/// make the page smaller or larger. Nothing if there are too few characters to tell.
fn has_rounded_places(line: &[Item]) -> Option<bool> {
    let distances: Vec<f32> = line
        .windows(2)
        .filter_map(|pair| match pair {
            [Item::Glyph(last), Item::Glyph(next)] => Some((next.origin_x - last.origin_x).abs()),
            _ => None,
        })
        .collect();
    if distances.len() < 3 {
        return None;
    }
    let longest = distances.iter().copied().reduce(f32::max)?;
    let size = last_glyph(line)?.size;
    // Smaller steps make no wide gaps, and the letters of Helvetica stand on steps of 0.056 by nature.
    // Letters on larger steps also fit the half steps.
    let is_step = |step: &f32| (0.06..0.12).contains(&(step / size));
    let mut steps = (1..=40).map(|count| longest / count as f32).filter(is_step);
    // The PDF can also round the scaled places to hundredths.
    Some(steps.any(|step| {
        distances.iter().all(|distance| {
            let steps = distance / step;
            (steps - steps.round()).abs() * step < 0.004 * size
        })
    }))
}

fn is_alike(last: &Glyph, next: &Glyph) -> bool {
    (next.size - last.size).abs() < 0.05 * last.size
}

/// The room between two characters, compared to the text size. On a sloping line, or if the letters
/// lean, all gaps look narrower by the same amount.
///
/// Characters of another size have none. The 3 of 10³ belongs to the 10 even if it stands a little
/// apart.
fn gap_between(pair: &[Item]) -> Option<f32> {
    let [Item::Glyph(last), Item::Glyph(next)] = pair else {
        return None;
    };
    if !last.has_width || last.hidden {
        return None;
    }
    let (across, up) = (next.origin_x - last.origin_x, next.baseline - last.baseline);
    let slope = last.slope;
    // Where the next character starts if it stands on the same line.
    let start = last.origin_x + (across + up * slope) / (1.0 + slope * slope);
    is_alike(last, next).then_some((start - last.area.right) / last.size)
}

/// Digits that the reader writes in one piece.
struct Joined {
    glyphs: Vec<Glyph>,
    area: Bounds,
    /// The character that `low` and `high` start from.
    line: Glyph,
    /// The heights of the lowest and highest digits.
    low: f32,
    high: f32,
    /// The place of the next item.
    end: usize,
}

/// Finds a small raised digit, a slash, and a small lower digit.
fn fraction_at(items: &[Item], start: usize) -> Option<Joined> {
    let top = digits_at(items, start)?;
    let (at, slash) = next_glyph(items, top.end)?;
    if !matches!(slash.value, '/' | '\u{2044}' | '\u{2215}') || slash.hidden {
        return None;
    }
    let (at, _) = next_glyph(items, at + 1)?;
    let bottom = digits_at(items, at)?;
    let (size, line) = (top.first.size, bottom.first);
    let height = top.first.height_above(&line);
    let touches = |a: Bounds, b: Bounds| (-0.8..0.5).contains(&((b.left - a.right) / size));
    // The next line of text is at least one text size lower.
    let raised = (0.2..1.0).contains(&(height / size));
    let on_the_line =
        slash.height_above(&line) > -0.2 * size && slash.height_above(&top.first) < 0.2 * size;
    let same_size = (size - line.size).abs() < 0.2 * size;
    let close = touches(top.area, slash.area) && touches(slash.area, bottom.area);
    if !(raised && on_the_line && same_size && close) {
        return None;
    }
    let slash = Glyph {
        value: '/',
        ..*slash
    };
    let digits = |found: &Digits| glyphs_in(&items[found.start..found.end]);
    let mut glyphs = digits(&top);
    glyphs.push(slash);
    glyphs.extend(digits(&bottom));
    // The joined fraction stands on one line.
    for glyph in &mut glyphs {
        glyph.baseline = line.baseline + (glyph.origin_x - line.origin_x) * line.slope;
        glyph.slope = line.slope;
    }
    Some(Joined {
        glyphs,
        area: top.area.union(bottom.area),
        line,
        low: 0.0,
        high: height,
        end: bottom.end,
    })
}

/// Two numbers that stand right above each other. PDFium can turn 1 above 2 into 12.
struct Stacked {
    first: Digits,
    /// The digits as one unknown character, if they may be a fraction with a bar.
    withheld: Option<Joined>,
}

/// Finds digits right above or below other digits.
///
/// Positions cannot tell a fraction from an underlined number above another one, so this withholds
/// both. Compact lines of numbers can be just as close, but no text stands between their heights.
fn stacked_digits_at(items: &[Item], start: usize) -> Option<Stacked> {
    let first = digits_at(items, start)?;
    let (at, _) = next_glyph(items, first.end)?;
    let second = digits_at(items, at)?;
    let (a, b) = (first.area, second.area);
    let shared = a.right.min(b.right) - a.left.max(b.left);
    let height = second.first.height_above(&first.first);
    let (low, high) = (height.min(0.0), height.max(0.0));
    let size = first.first.size.max(second.first.size);
    let distance = (high - low) / size;
    if shared < 0.2 * (a.right - a.left).min(b.right - b.left) || distance < 0.3 {
        return None;
    }
    // The 3 of 10³ belongs to the 10, not to a number on the next line.
    if let Some(Item::Glyph(before)) = start.checked_sub(1).and_then(|at| items.get(at))
        && is_raised_after(&first, *before)
        && second.first.height_above(before) < -0.5 * before.size
    {
        return None;
    }
    let area = a.union(b);
    let between = low + 0.2 * (high - low)..high - 0.2 * (high - low);
    let shows_a_stack = |glyph: Glyph| {
        let gap = (glyph.area.left - area.right).max(area.left - glyph.area.right);
        let is_near = distance < 2.0 && gap < 2.0 * size;
        let is_larger = distance < 1.1 && size < 0.75 * glyph.size;
        !glyph.hidden
            && between.contains(&glyph.height_above(&first.first))
            && (is_near || is_larger)
    };
    // Withholding the 5 of 12.5 would leave 12.
    let is_whole = !is_part_of_a_value(items, &first) && !is_part_of_a_value(items, &second);
    let is_withheld = is_whole && glyphs_in(items).into_iter().any(shows_a_stack);
    let withheld = is_withheld.then(|| Joined {
        glyphs: vec![Glyph {
            value: crate::UNKNOWN_CHARACTER,
            area,
            baseline: first.first.baseline + low,
            is_bold: false,
            ..first.first
        }],
        area,
        line: first.first,
        low,
        high,
        end: second.end,
    });
    Some(Stacked { first, withheld })
}

/// Whether another character touches the digits on the same line, such as the point in 12.5.
fn is_part_of_a_value(items: &[Item], digits: &Digits) -> bool {
    let before = digits.start.checked_sub(1).and_then(|at| items.get(at));
    [before, items.get(digits.end)].into_iter().any(|item| {
        let Some(Item::Glyph(glyph)) = item else {
            return false;
        };
        let gap = (glyph.area.left - digits.area.right).max(digits.area.left - glyph.area.right);
        glyph.height_above(&digits.first).abs() < 0.1 * digits.first.size
            && gap < 0.2 * digits.first.size
    })
}

fn glyphs_in(items: &[Item]) -> Vec<Glyph> {
    let glyphs = items.iter().filter_map(|item| match item {
        Item::Glyph(glyph) => Some(*glyph),
        _ => None,
    });
    glyphs.collect()
}

/// Whether the digits touch the character before them and stand higher, such as the 3 in 10³.
fn is_raised_after(digits: &Digits, before: Glyph) -> bool {
    digits.first.height_above(&before) > 0.2 * before.size
        && (digits.area.left - before.area.right).abs() < 0.3 * before.size
}

/// Raised digits that are smaller than the character before them. In slanted text, each character
/// is higher than the last one, but all have the same size.
fn raised_digits_at(items: &[Item], start: usize, before: Glyph) -> Option<Digits> {
    let digits = digits_at(items, start)?;
    let is_small = digits.first.size < 0.95 * before.size;
    (is_small && is_raised_after(&digits, before) && !before.hidden).then_some(digits)
}

/// Whether the digits go on as in 12.5 or 1,000. Footnotes such as 1,2 and the end of a sentence
/// do not.
fn is_start_of_decimal(items: &[Item], digits: &Digits) -> bool {
    let Some(Item::Glyph(mark)) = items.get(digits.end) else {
        return false;
    };
    let is_on_line =
        |glyph: &Glyph| glyph.height_above(&digits.first).abs() < 0.1 * digits.first.size;
    let next = digits_at(items, digits.end + 1).filter(|next| is_on_line(&next.first));
    let count = next.map_or(0, |next| next.end - next.start);
    is_on_line(mark) && (mark.value == '.' && count > 0 || mark.value == ',' && count == 3)
}

fn superscript(digit: char) -> char {
    match digit {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        other => other,
    }
}

/// Keeps each raised fraction in one piece, apart from a whole number before it, and keeps other
/// raised digits raised. Otherwise 1 1/2 can become 11/2, and 10³ can become 103.
pub fn keep_raised_digits(items: &[Item]) -> Vec<Item> {
    let mut kept: Vec<Item> = Vec::new();
    let mut at = 0;
    while at < items.len() {
        if let Some(fraction) = fraction_at(items, at) {
            at = keep_joined(&mut kept, items, fraction);
            continue;
        }
        if let Some(Stacked { first, withheld }) = stacked_digits_at(items, at) {
            at = match withheld {
                Some(unknown) => keep_joined(&mut kept, items, unknown),
                None => {
                    kept.extend(&items[at..first.end]);
                    kept.push(Item::LineEnd);
                    first.end
                }
            };
            continue;
        }
        if let Some(Item::Glyph(before)) = kept.last().copied()
            && let Some(digits) = raised_digits_at(items, at, before)
        {
            if is_start_of_decimal(items, &digits) {
                // A raised 12.5 is a number of its own, apart from the text that it touches.
                kept.push(Item::Space);
                kept.extend(&items[at..digits.end]);
                at = digits.end;
            } else {
                at = keep_superscript(&mut kept, items, &digits, before);
            }
            continue;
        }
        // Digits cannot start in the middle of a number.
        let end = digits_at(items, at).map_or(at + 1, |digits| digits.end);
        kept.extend(&items[at..end]);
        at = end;
    }
    kept
}

/// Puts the rows of a crooked page back together.
///
/// PDFium orders text by its height on the page. On a line that slopes, the end of one row can be
/// as high as the start of the next, and PDFium then writes both on one line. So this splits a line
/// where the text moves to another row. As on a level page, it only joins text that the PDF draws
/// one after the other on the same line. Two columns can stand on the same line too.
pub fn separate_sloping_rows(items: &[Item]) -> Vec<Item> {
    /// How many lines away PDFium can move the end of a row.
    const LINES_BACK: usize = 8;

    // The numbers of the text pieces with visible text here. Between two neighbors in this list,
    // the PDF draws nothing else.
    let mut drawn: Vec<u32> = glyphs_in(items).iter().map(|glyph| glyph.order).collect();
    drawn.sort_unstable();
    drawn.dedup();
    let place = |glyph: &Glyph| drawn.partition_point(|order| *order < glyph.order);

    let mut rows: Vec<Vec<Item>> = Vec::new();
    for line in items.split(|item| matches!(item, Item::LineEnd)) {
        let pieces = split_at_gaps(line);
        let is_split = pieces.len() > 1;
        // The row that got the piece before this one.
        let mut current: Option<usize> = None;
        for piece in pieces {
            // PDFium ends a line with two characters, so there are empty lines too.
            let Some((_, &first)) = next_glyph(&piece.items, 0) else {
                continue;
            };
            let start = rows.len().saturating_sub(LINES_BACK);
            // Another row that also fits makes the place of this piece a guess.
            let fits_another = |row: usize| {
                (start..rows.len()).any(|other| {
                    other != row
                        && last_glyph(&rows[other]).is_some_and(|last| may_fit(&first, last))
                })
            };
            if let Some(row) = current
                && !piece.is_on_another_row
                && !fits_another(row)
            {
                rows[row].extend(piece.items);
                continue;
            }
            let before = (start..rows.len()).rev().find_map(|row| {
                let last = last_glyph(&rows[row])?;
                (place(last)..=place(last) + 1)
                    .contains(&place(&first))
                    .then_some((row, *last))
            });
            current = Some(match before {
                Some((row, last)) if continues_row(&first, &last) && !fits_another(row) => {
                    rows[row].push(Item::Space);
                    rows[row].extend(piece.items);
                    row
                }
                // The end of a row must not stand below the start of the next one.
                Some((row, _)) if is_split => {
                    rows.insert(row + 1, piece.items);
                    row + 1
                }
                _ => {
                    rows.push(piece.items);
                    rows.len() - 1
                }
            });
        }
    }
    rows.join(&Item::LineEnd)
}

/// Part of a line from PDFium.
struct Piece {
    items: Vec<Item>,
    /// Whether this stands on another row than the piece before it.
    is_on_another_row: bool,
}

/// Splits a sloping line where the text moves to another row, and at each wide gap.
fn split_at_gaps(line: &[Item]) -> Vec<Piece> {
    let mut pieces = vec![Piece {
        items: Vec::new(),
        is_on_another_row: false,
    }];
    // The last character on the line itself, and the last one of all.
    let mut last: Option<Glyph> = None;
    let mut before: Option<Glyph> = None;
    for item in line {
        if let Item::Glyph(glyph) = item {
            // Exponents can stand high above their line.
            if !before.is_some_and(|before| is_exponent_after(glyph, &before)) {
                if let Some(last) = last
                    && let Some((_, distance)) = sloping_distances(glyph, &last)
                {
                    let is_on_another_row = distance > 0.7;
                    if is_on_another_row || glyph.area.left - last.area.right > last.size {
                        pieces.push(Piece {
                            items: Vec::new(),
                            is_on_another_row,
                        });
                    }
                }
                last = Some(*glyph);
            }
            before = Some(*glyph);
        }
        let piece = pieces.last_mut().expect("there is a piece");
        piece.items.push(*item);
    }
    pieces
}

/// How far one character stands from the line of another one, compared with the larger text size.
/// Gives the smaller and the larger result for both slopes, or nothing if both lines are level.
///
/// In the text of a scan, the slopes are not exact. Far from each other, two characters can then
/// seem to share a line by chance.
fn sloping_distances(a: &Glyph, b: &Glyph) -> Option<(f32, f32)> {
    let is_level = a.slope.abs() < 0.001 && b.slope.abs() < 0.001;
    let distance = |slope: f32| {
        let rise = a.baseline - b.baseline - (a.origin_x - b.origin_x) * slope;
        (rise / 1.0_f32.hypot(slope)).abs() / a.size.max(b.size)
    };
    let (one, other) = (distance(a.slope), distance(b.slope));
    (!is_level).then_some((one.min(other), one.max(other)))
}

fn continues_row(glyph: &Glyph, last: &Glyph) -> bool {
    glyph.area.left > last.area.right
        && sloping_distances(glyph, last).is_some_and(|(_, largest)| largest < 0.2)
}

fn may_fit(glyph: &Glyph, last: &Glyph) -> bool {
    glyph.area.left > last.area.right
        && sloping_distances(glyph, last).is_some_and(|(smallest, _)| smallest < 0.5)
}

/// Whether this is a raised digit that touches the text before it, such as the 3 of 10³.
fn is_exponent_after(glyph: &Glyph, last: &Glyph) -> bool {
    let is_superscript = ('0'..='9').any(|digit| superscript(digit) == glyph.value);
    is_superscript && (glyph.area.left - last.area.right).abs() < 0.3 * last.size
}

/// Whether drawn lines may keep two characters apart. Only a wide gap has room for them.
pub fn may_be_apart(last: &Glyph, next: &Glyph, rules: &mut Rules) -> bool {
    let gap = next.area.left - last.area.right;
    if gap < 0.5 * last.size.max(next.size) {
        return false;
    }
    let end = |glyph: &Glyph, x: f32| {
        let height = 0.25 * glyph.size;
        let baseline = glyph.baseline + (x - glyph.origin_x) * glyph.slope;
        rules::End {
            point: (x, baseline + height),
            height,
            text_size: glyph.size,
        }
    };
    let (last, next) = (end(last, last.area.right), end(next, next.origin_x));
    rules::may_be_apart(rules, &last, &next)
}

/// Adds the digits and returns the place of the next item.
fn keep_joined(kept: &mut Vec<Item>, items: &[Item], joined: Joined) -> usize {
    let (area, end) = (joined.area, joined.end);
    let size = joined.glyphs[0].size;
    let gap =
        |glyph: &Glyph| (glyph.area.left - area.right).max(area.left - glyph.area.right) / size;
    let on_same_row = |glyph: &Glyph| {
        let rows = joined.low - 0.1 * size..joined.high;
        !glyph.hidden
            && rows.contains(&glyph.height_above(&joined.line))
            && (-0.5..2.0).contains(&gap(glyph))
    };

    // Text on both sides belongs to the same line, even if PDFium ended the line.
    if let Some(before) = last_glyph(kept).copied().filter(on_same_row) {
        let had_break = !matches!(kept.last(), Some(Item::Glyph(_)));
        while !matches!(kept.last(), Some(Item::Glyph(_))) {
            kept.pop();
        }
        if had_break || before.value.is_ascii_digit() || gap(&before) > 0.3 {
            kept.push(Item::Space);
        }
    }
    kept.extend(joined.glyphs.into_iter().map(Item::Glyph));

    match next_glyph(items, end) {
        Some((next, glyph)) if on_same_row(glyph) => {
            // A digit here would otherwise become part of the fraction.
            if glyph.value.is_ascii_digit() || (next > end && gap(glyph) > 0.1) {
                kept.push(Item::Space);
            }
            next
        }
        _ => end,
    }
}

/// Adds the raised digits and returns the place of the next item.
fn keep_superscript(kept: &mut Vec<Item>, items: &[Item], digits: &Digits, before: Glyph) -> usize {
    for item in &items[digits.start..digits.end] {
        if let Item::Glyph(digit) = item {
            let value = superscript(digit.value);
            kept.push(Item::Glyph(Glyph { value, ..*digit }));
        }
    }
    // PDFium can end the line when the text returns to its normal height.
    let Some((next, glyph)) = next_glyph(items, digits.end) else {
        return digits.end;
    };
    let gap = (glyph.area.left - digits.area.right) / before.size;
    let same_row = glyph.height_above(&before).abs() < 0.1 * before.size;
    if !same_row || !(-0.3..2.0).contains(&gap) {
        return digits.end;
    }
    if next > digits.end && gap > 0.15 {
        kept.push(Item::Space);
    }
    next
}

pub fn line_bounds(line: &Line) -> Bounds {
    let areas = line.tokens.iter().map(|token| token.bounds);
    areas
        .reduce(Bounds::union)
        .expect("a line has at least one token")
}

/// Whether two boxes share at least half the height of the smaller one.
fn share_a_row(a: Bounds, b: Bounds) -> bool {
    let shared = a.top.min(b.top) - a.bottom.max(b.bottom);
    shared >= 0.5 * (a.top - a.bottom).min(b.top - b.bottom)
}

/// For something with an unknown place. No page reaches this far.
const OFF_THE_PAGE: Bounds = Bounds {
    left: -10_000_001.0,
    bottom: -10_000_001.0,
    right: -10_000_000.0,
    top: -10_000_000.0,
};

/// A line, and which letters of the page are in each of its tokens. The value of a form field has
/// none.
pub struct ReadLine {
    pub line: Line,
    pub letters: Vec<Vec<usize>>,
}

/// The widest space between a label and its field, compared with the height of the label.
const WIDEST_LABEL_GAP: f32 = 4.0;

/// Adds what each form field shows.
///
/// Nearness alone does not show which label a field belongs to: it can be on either side, above, or
/// in another column. So a value goes on the line of a label only if the label ends with a colon and
/// stands right before it. The value gets the mark `may_be_apart`, and ends the line. Everything
/// else gets a line of its own after its row. A field with an unknown place comes last.
pub fn add_fields(
    mut lines: Vec<ReadLine>,
    mut fields: Vec<Field>,
    rules: &mut Rules,
) -> Vec<ReadLine> {
    let left = |field: &Field| field.area.map_or(f32::INFINITY, |area| area.left);
    fields.sort_by(|a, b| left(a).total_cmp(&left(b)));
    let middle = |b: Bounds| (b.bottom + b.top) / 2.0;
    let areas: Vec<Bounds> = lines.iter().map(|read| line_bounds(&read.line)).collect();
    // An empty field can be the one that belongs to the label.
    let places: Vec<Bounds> = fields.iter().filter_map(|field| field.area).collect();
    let mut label_for = |field: &Field| label_of(field.area?, &lines, &places, rules);
    let labels: Vec<Option<(usize, usize)>> = fields.iter().map(&mut label_for).collect();
    // The new lines, by the place of the old line that follows them.
    let mut new_lines: Vec<Vec<ReadLine>> = (0..=lines.len()).map(|_| Vec::new()).collect();
    let mut joined = Vec::new();
    for (Field { value, area }, label) in fields.into_iter().zip(labels) {
        let is_text = matches!(value, FieldValue::Text(_));
        let mut values = field_lines(value, area.unwrap_or(OFF_THE_PAGE));
        if let Some(label) = label.filter(|_| is_text && values.len() == 1) {
            joined.push((label, values.remove(0).tokens));
            continue;
        }
        let place = area.and_then(|area| {
            let in_row = areas.iter().rposition(|line| share_a_row(*line, area));
            let below = areas.iter().position(|line| middle(*line) < middle(area));
            in_row.map(|line| line + 1).or(below)
        });
        let place = place.unwrap_or(areas.len());
        new_lines[place].extend(values.into_iter().map(|line| ReadLine {
            letters: vec![Vec::new(); line.tokens.len()],
            line,
        }));
    }
    // From the last word to the first, so that the places of the others stay the same.
    joined.sort_by_key(|(label, _)| std::cmp::Reverse(*label));
    for ((line, label), mut value) in joined {
        let ReadLine { line: row, letters } = &mut lines[line];
        let rest = ReadLine {
            letters: letters.split_off(label + 1),
            line: Line {
                tokens: row.tokens.split_off(label + 1),
                quarter_turns: row.quarter_turns,
            },
        };
        value[0].may_be_apart = true;
        letters.extend(vec![Vec::new(); value.len()]);
        row.tokens.extend(value);
        if !rest.line.tokens.is_empty() {
            new_lines[line + 1].insert(0, rest);
        }
    }
    let last = new_lines.pop().unwrap_or_default();
    let old = new_lines.into_iter().zip(lines);
    old.flat_map(|(new, line)| new.into_iter().chain([line]))
        .chain(last)
        .collect()
}

/// The word with a colon right before a field, as its line and its place there. Nothing if something
/// stands between them, or if text above can be the right label.
fn label_of(
    field: Bounds,
    lines: &[ReadLine],
    fields: &[Bounds],
    rules: &mut Rules,
) -> Option<(usize, usize)> {
    let words = || {
        let lines = lines.iter().enumerate();
        lines.flat_map(|(line, read)| {
            let tokens = read.line.tokens.iter().enumerate();
            tokens.map(move |(index, token)| ((line, index), token))
        })
    };
    let (place, label) = words()
        .filter(|(_, token)| share_a_row(token.bounds, field) && token.bounds.left < field.left)
        .max_by(|(_, a), (_, b)| a.bounds.right.total_cmp(&b.bounds.right))?;
    let is_label = label.text.ends_with(':');
    let label = label.bounds;
    let height = label.top - label.bottom;
    if !is_label || field.left - label.right > WIDEST_LABEL_GAP * height {
        return None;
    }

    let is_between = |other: &Bounds| {
        share_a_row(*other, field) && other.left < field.left && other.right > label.right
    };
    // A title can stand above both. Other text above the field can be its label.
    let is_label_above = |((line, index), token): ((usize, usize), &Token)| {
        let word = token.bounds;
        let height = word.top - word.bottom;
        let gap = word.bottom - field.top;
        if !(-0.5 * height..1.5 * height).contains(&gap)
            || word.left > field.right
            || word.right < field.left
        {
            return false;
        }
        let before = lines[line].line.tokens[..=index].windows(2).rev();
        let same_text = before.take_while(|pair| {
            pair[1].bounds.left - pair[0].bounds.right < height && !pair[1].may_be_apart
        });
        let start = same_text
            .last()
            .map_or(word.left, |pair| pair[0].bounds.left);
        start > label.right
    };
    if fields.iter().any(is_between) || words().any(is_label_above) {
        return None;
    }

    let near = rules.between(label.bottom - 0.3 * height, label.top)?;
    let is_apart = near.iter().any(|rule| {
        let (left, right) = (rule.from.0.min(rule.to.0), rule.from.0.max(rule.to.0));
        let (bottom, top) = (rule.from.1.min(rule.to.1), rule.from.1.max(rule.to.1));
        let is_near = bottom < label.top && top > label.bottom - 0.3 * height;
        // The page can draw a box around the field, or one line from the label to its end.
        let is_box =
            left > field.left - 0.5 * height && top - bottom < 1.5 * (field.top - field.bottom);
        let is_line_below = top - bottom < 0.3 * height && right > (field.left + field.right) / 2.0;
        is_near && left < field.left && right > label.right && !is_box && !is_line_below
    });
    (!is_apart).then_some(place)
}

fn field_lines(value: FieldValue, area: Bounds) -> Vec<Line> {
    let text = match value {
        FieldValue::Text(text) => text,
        FieldValue::Mark(mark) => mark.to_string(),
        FieldValue::Unknown => crate::UNKNOWN_CHARACTER.to_string(),
    };
    let shown = |value: char| match value {
        value if value.is_control() => crate::UNKNOWN_CHARACTER,
        value => value,
    };
    let to_token = |word: &str| Token {
        text: word.chars().map(shown).collect(),
        bounds: area,
        hidden: false,
        is_bold: false,
        may_be_apart: false,
    };
    text.split(['\r', '\n'])
        .map(|line| Line {
            tokens: line.split_whitespace().map(to_token).collect(),
            quarter_turns: 0,
        })
        .filter(|line| !line.tokens.is_empty())
        .collect()
}
