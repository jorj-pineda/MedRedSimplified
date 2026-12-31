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

/// Whether the text ends with a number that can count a step: one or two digits at the start of a line
/// or of a column. In "Take 1" and "5 x 10", the number belongs to the words before it.
fn ends_with_step_number(kept: &[Item]) -> bool {
    let end = kept.len() - usize::from(matches!(kept.last(), Some(Item::Space)));
    let is_digit =
        |item: &&Item| matches!(item, Item::Glyph(glyph) if glyph.value.is_ascii_digit());
    let count = kept[..end].iter().rev().take_while(is_digit).count();
    let start = end - count;
    let Some(Item::Glyph(first)) = kept.get(start) else {
        return false;
    };
    let before = kept[..start]
        .iter()
        .rev()
        .find(|item| !matches!(item, Item::Space));
    let is_apart = match before {
        Some(Item::Glyph(before)) => first.area.left - before.area.right > first.size,
        _ => true,
    };
    (1..=2).contains(&count) && is_apart
}

/// Whether raised words or a fraction start with these digits, as in "2 mg" beside the large number
/// of a step. The numbers of footnotes, such as 2,3, do not.
fn starts_raised_text(items: &[Item], digits: &Digits, before: Glyph) -> bool {
    // Text that stands nearer to the number than to these digits belongs to the number.
    let lowest = (digits.first.height_above(&before) / 2.0).max(0.1 * before.size);
    // The unit of a small dose is as small as its number.
    let is_raised = |glyph: &Glyph| {
        let height = glyph.height_above(&before);
        (lowest..before.size).contains(&height) && is_same_size(glyph, &digits.first)
    };
    if let Some((slash, next)) = next_glyph(items, digits.end)
        && next.value == '/'
    {
        // In 10⁹/L, the unit belongs to the whole number.
        return is_raised(next)
            && next_glyph(items, slash + 1)
                .is_some_and(|(_, next)| next.value.is_ascii_digit() && is_raised(next));
    }
    let mut letters = 0;
    let mut is_after_space = false;
    for item in &items[digits.end..] {
        match item {
            Item::LineEnd => return false,
            Item::Space => is_after_space = true,
            Item::Glyph(glyph) => {
                if !is_raised(glyph) {
                    return false;
                }
                letters = if glyph.value.is_alphabetic() {
                    letters + 1
                } else {
                    0
                };
                if letters == 2 || (letters == 1 && is_after_space) {
                    return true;
                }
                is_after_space = false;
            }
        }
    }
    false
}

/// Whether a fraction starts here that does not belong to the number before it. The number of a step
/// is larger than the whole dose, so the word after the fraction is as small as the fraction. In
/// 1 1/2 tablets, only the fraction can be smaller. Without a word, nothing shows that it is a step.
fn starts_other_fraction(items: &[Item], digits: &Digits) -> bool {
    let is_slash = |c: char| matches!(c, '/' | '\u{2044}' | '\u{2215}');
    let is_fraction = next_glyph(items, digits.end).is_some_and(|(_, next)| is_slash(next.value));
    let on_line = items[digits.end..]
        .iter()
        .take_while(|item| !matches!(item, Item::LineEnd));
    let mut end = digits.area.right;
    let mut word = None;
    for item in on_line {
        if let Item::Glyph(glyph) = item {
            // The next column says nothing about this one.
            if glyph.area.left - end > glyph.size {
                break;
            }
            if glyph.value.is_alphabetic() {
                word = Some(glyph);
                break;
            }
            end = glyph.area.right;
        }
    }
    is_fraction && word.is_some_and(|word| is_same_size(word, &digits.first))
}

fn is_same_size(a: &Glyph, b: &Glyph) -> bool {
    (0.85..1.18).contains(&(a.size / b.size))
}

/// Whether the line has a clearly larger or smaller digit right before these digits.
fn has_digits_of_another_size(kept: &[Item], digits: &Digits) -> bool {
    let before = match kept {
        [.., Item::Glyph(before)] | [.., Item::Glyph(before), Item::Space] => before,
        _ => return false,
    };
    before.value.is_ascii_digit() && !before.hidden && !is_same_size(&digits.first, before)
}

/// Writes these digits and the ones that they touch as one unknown character. A large 1 and a small
/// 2 can be step 1 and "2 mg", or 12 mg after somebody changed a digit.
fn withhold_with_digits_before(kept: &mut Vec<Item>, digits: &Digits) {
    let mut unknown = Glyph {
        value: crate::UNKNOWN_CHARACTER,
        area: digits.area,
        is_bold: false,
        ..digits.first
    };
    while let Some(Item::Glyph(before)) = kept.last()
        && before.value.is_ascii_digit()
    {
        unknown = Glyph {
            area: unknown.area.union(before.area),
            value: unknown.value,
            is_bold: false,
            ..*before
        };
        kept.pop();
    }
    kept.push(Item::Glyph(unknown));
}

/// The 3 in 10³, if PDFium ended the line before it. It does so if the digit is raised by a third of
/// the text size, as in Google Docs. The end of the line above is at least one text size higher.
fn raised_digits_after_break(items: &[Item], start: usize, before: Glyph) -> Option<Digits> {
    if !matches!(items.get(start), Some(Item::LineEnd)) {
        return None;
    }
    let (at, _) = next_glyph(items, start)?;
    let has_only_breaks = items[start..at]
        .iter()
        .all(|item| matches!(item, Item::LineEnd));
    let is_other = || {
        fraction_at(items, at).is_some()
            || stacked_digits_at(items, at).is_some()
            || is_part_of_decimal(items, at)
    };
    // In a row of small text beside a large number, more raised text follows. After a real raised
    // digit, the text returns to its normal height.
    let is_alone = |digits: &Digits| {
        next_glyph(items, digits.end).is_none_or(|(_, next)| {
            !(0.1..1.0).contains(&(next.height_above(&before) / before.size))
        })
    };
    raised_digits_at(items, at, before).filter(|digits| {
        has_only_breaks
            && is_alone(digits)
            && digits.first.height_above(&before) < 0.7 * before.size
            && !is_other()
    })
}

fn is_part_of_decimal(items: &[Item], at: usize) -> bool {
    digits_at(items, at).is_some_and(|digits| is_start_of_decimal(items, &digits))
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
            && let Some(digits) = raised_digits_after_break(items, at, before)
        {
            at = keep_superscript(&mut kept, items, &digits, before);
            continue;
        }
        if let Some(Item::Glyph(before)) = kept.last().copied()
            && let Some(digits) = raised_digits_at(items, at, before)
        {
            let is_number = is_start_of_decimal(items, &digits)
                || ends_with_step_number(&kept) && starts_raised_text(items, &digits, before);
            if is_number {
                // A raised 12.5 is a number of its own, apart from the text that it touches.
                kept.push(
                    if before.value.is_ascii_digit() && starts_other_fraction(items, &digits) {
                        Item::LineEnd
                    } else {
                        Item::Space
                    },
                );
                kept.extend(&items[at..digits.end]);
                at = digits.end;
            } else {
                at = keep_superscript(&mut kept, items, &digits, before);
            }
            continue;
        }
        // Digits cannot start in the middle of a number.
        let digits = digits_at(items, at);
        let end = digits.as_ref().map_or(at + 1, |digits| digits.end);
        if let Some(digits) = &digits
            && ends_with_step_number(&kept)
            && has_digits_of_another_size(&kept, digits)
        {
            if matches!(kept.last(), Some(Item::Glyph(_))) {
                withhold_with_digits_before(&mut kept, digits);
                at = end;
                continue;
            }
            if starts_other_fraction(items, digits) {
                // The large number of a step and 1/2 are not 1 1/2.
                kept.push(Item::LineEnd);
            }
        }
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

/// The tallest field that is part of a row, compared with the height of the text. A box for notes can
/// stand beside many lines that have nothing to do with it.
const TALLEST_FIELD: f32 = 2.5;

/// Adds what each form field shows, on lines of its own after the text of the same row. Check boxes
/// come before it if all of them are on its left, as on the page. After it, a box would stand right
/// above the next instruction.
///
/// Nearness does not show which label a field belongs to: it can be on either side, above, or in
/// another column. So this never joins a value or a box with other text. Their positions stay
/// available. A field with an unknown place comes last.
///
/// Also gives the rows where text stands to the right of a value. There the lines have another order
/// than the page, as in `Medicine: How much:` before `Warfarin`, so a person must look at the page.
pub fn add_fields(lines: Vec<ReadLine>, mut fields: Vec<Field>) -> (Vec<ReadLine>, Vec<Bounds>) {
    let left = |field: &Field| field.area.map_or(f32::INFINITY, |area| area.left);
    fields.sort_by(|a, b| left(a).total_cmp(&left(b)));
    let middle = |b: Bounds| (b.bottom + b.top) / 2.0;
    let areas: Vec<Bounds> = lines.iter().map(|read| line_bounds(&read.line)).collect();
    // The new lines, by the place of the old line that follows them.
    let mut new_lines: Vec<Vec<ReadLine>> = (0..=lines.len()).map(|_| Vec::new()).collect();
    let mut changed_rows: Vec<Bounds> = Vec::new();
    let places: Vec<Bounds> = fields.iter().filter_map(|field| field.area).collect();
    let boxes: Vec<Bounds> = fields
        .iter()
        .filter(|field| matches!(field.value, FieldValue::Mark(_)))
        .filter_map(|field| field.area)
        .collect();
    let is_before_text = |area: Bounds| {
        let in_row = |other: &&Bounds| share_a_row(**other, area);
        let text = areas.iter().filter(in_row).map(|line| line.left);
        let text = text.fold(f32::INFINITY, f32::min);
        boxes.iter().filter(in_row).all(|other| other.right <= text)
    };
    for Field { value, area } in fields {
        let is_box = matches!(value, FieldValue::Mark(_));
        let place = area.and_then(|area| {
            if is_box && is_before_text(area) {
                let first = areas.iter().position(|line| share_a_row(*line, area));
                if first.is_some() {
                    return first;
                }
            }
            let in_row = areas.iter().rposition(|line| share_a_row(*line, area));
            let below = areas.iter().position(|line| middle(*line) < middle(area));
            in_row.map(|line| line + 1).or(below)
        });
        let place = place.unwrap_or(areas.len());
        let values = field_lines(value, area.unwrap_or(OFF_THE_PAGE));
        if let Some(area) = area.filter(|_| !is_box && !values.is_empty()) {
            let tokens = lines.iter().flat_map(|read| &read.line.tokens);
            let height = |b: Bounds| b.top - b.bottom;
            let is_in_row = |word: Bounds| {
                share_a_row(word, area) && height(area) < TALLEST_FIELD * height(word)
            };
            let row: Vec<Bounds> = tokens
                .filter(|token| !token.hidden && is_in_row(token.bounds))
                .map(|token| token.bounds)
                .collect();
            if row.iter().any(|word| word.right > area.right) {
                let is_low = |b: Bounds| {
                    row.iter()
                        .any(|word| height(b) < TALLEST_FIELD * height(*word))
                };
                let fields = places
                    .iter()
                    .filter(|place| share_a_row(**place, area) && is_low(**place));
                let whole = row.iter().chain(fields).fold(area, |a, b| a.union(*b));
                if !changed_rows.contains(&whole) {
                    changed_rows.push(whole);
                }
            }
        }
        new_lines[place].extend(values.into_iter().map(|line| ReadLine {
            letters: vec![Vec::new(); line.tokens.len()],
            line,
        }));
    }
    let last = new_lines.pop().unwrap_or_default();
    let old = new_lines.into_iter().zip(lines);
    let lines = old.flat_map(|(new, line)| new.into_iter().chain([line]));
    (lines.chain(last).collect(), changed_rows)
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
