//! Puts text back together from its position on the page.
//!
//! PDFium returns text in the order that the PDF draws it. These steps join pieces only when their
//! positions leave little doubt. Otherwise the pieces stay on separate lines.

use crate::{Bounds, Line, Token};

/// One character that the page draws.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub value: char,
    pub area: Bounds,
    /// The height of the line that the character stands on.
    pub baseline: f32,
    pub size: f32,
    pub hidden: bool,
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
    pub area: Bounds,
}

/// Digits that stand next to each other with the same size and baseline.
#[derive(Clone, Copy)]
struct Digits {
    start: usize,
    end: usize,
    area: Bounds,
    baseline: f32,
    size: f32,
}

fn digits_at(items: &[Item], start: usize) -> Option<Digits> {
    let Some(Item::Glyph(first)) = items.get(start) else {
        return None;
    };
    let mut found = Digits {
        start,
        end: start,
        area: first.area,
        baseline: first.baseline,
        size: first.size,
    };
    while let Some(Item::Glyph(glyph)) = items.get(found.end) {
        let same = (glyph.baseline - found.baseline).abs() < 0.1 * found.size
            && (glyph.size - found.size).abs() < 0.1 * found.size;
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

/// Digits that the reader writes in one piece.
struct Joined {
    glyphs: Vec<Glyph>,
    area: Bounds,
    /// The lowest and highest baselines, and the place of the next item.
    low: f32,
    high: f32,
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
    let touches = |a: Bounds, b: Bounds| (-0.8..0.5).contains(&((b.left - a.right) / top.size));
    // The next line of text is at least one text size lower.
    let raised = (0.2..1.0).contains(&((top.baseline - bottom.baseline) / top.size));
    let on_the_line = slash.baseline > bottom.baseline - 0.2 * top.size
        && slash.baseline < top.baseline + 0.2 * top.size;
    let same_size = (top.size - bottom.size).abs() < 0.2 * top.size;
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
        glyph.baseline = bottom.baseline;
    }
    Some(Joined {
        glyphs,
        area: top.area.union(bottom.area),
        low: bottom.baseline,
        high: top.baseline,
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
    let low = first.baseline.min(second.baseline);
    let high = first.baseline.max(second.baseline);
    let size = first.size.max(second.size);
    let distance = (high - low) / size;
    if shared < 0.2 * (a.right - a.left).min(b.right - b.left) || distance < 0.3 {
        return None;
    }
    // The 3 of 10³ belongs to the 10, not to a number on the next line.
    if let Some(Item::Glyph(before)) = start.checked_sub(1).and_then(|at| items.get(at))
        && is_raised_after(&first, *before)
        && second.baseline < before.baseline - 0.5 * before.size
    {
        return None;
    }
    let area = a.union(b);
    let between = low + 0.2 * (high - low)..high - 0.2 * (high - low);
    let shows_a_stack = |glyph: Glyph| {
        let gap = (glyph.area.left - area.right).max(area.left - glyph.area.right);
        let is_near = distance < 2.0 && gap < 2.0 * size;
        let is_larger = distance < 1.1 && size < 0.75 * glyph.size;
        !glyph.hidden && between.contains(&glyph.baseline) && (is_near || is_larger)
    };
    // Withholding the 5 of 12.5 would leave 12.
    let is_whole = !is_part_of_a_value(items, &first) && !is_part_of_a_value(items, &second);
    let is_withheld = is_whole && glyphs_in(items).into_iter().any(shows_a_stack);
    let withheld = is_withheld.then(|| Joined {
        glyphs: vec![Glyph {
            value: crate::UNKNOWN_CHARACTER,
            area,
            baseline: low,
            size: first.size,
            hidden: false,
        }],
        area,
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
        (glyph.baseline - digits.baseline).abs() < 0.1 * digits.size && gap < 0.2 * digits.size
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
    digits.baseline - before.baseline > 0.2 * before.size
        && (digits.area.left - before.area.right).abs() < 0.3 * before.size
}

/// Raised digits that are smaller than the character before them. In slanted text, each character
/// is higher than the last one, but all have the same size.
fn raised_digits_at(items: &[Item], start: usize, before: Glyph) -> Option<Digits> {
    let digits = digits_at(items, start)?;
    let is_small = digits.size < 0.95 * before.size;
    (is_small && is_raised_after(&digits, before) && !before.hidden).then_some(digits)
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
            at = keep_superscript(&mut kept, items, &digits, before);
            continue;
        }
        // Digits cannot start in the middle of a number.
        let end = digits_at(items, at).map_or(at + 1, |digits| digits.end);
        kept.extend(&items[at..end]);
        at = end;
    }
    kept
}

/// Adds the digits and returns the place of the next item.
fn keep_joined(kept: &mut Vec<Item>, items: &[Item], joined: Joined) -> usize {
    let (area, end) = (joined.area, joined.end);
    let size = joined.glyphs[0].size;
    let gap =
        |glyph: &Glyph| (glyph.area.left - area.right).max(area.left - glyph.area.right) / size;
    let on_same_row = |glyph: &Glyph| {
        let rows = joined.low - 0.1 * size..joined.high;
        !glyph.hidden && rows.contains(&glyph.baseline) && (-0.5..2.0).contains(&gap(glyph))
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
    let same_row = (glyph.baseline - before.baseline).abs() < 0.1 * before.size;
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

/// Adds what each form field shows, on lines of its own after the text of the same row.
///
/// Nearness does not show which label a field belongs to: it can be on either side, above, or in
/// another column. So this never joins a value or a box with other text. Their positions stay
/// available. On a turned page, the positions here do not show rows, so the fields come last.
pub fn add_fields(lines: Vec<Line>, mut fields: Vec<Field>, is_upright: bool) -> Vec<Line> {
    fields.sort_by(|a, b| a.area.left.total_cmp(&b.area.left));
    let middle = |b: Bounds| (b.bottom + b.top) / 2.0;
    let areas: Vec<Bounds> = lines.iter().map(line_bounds).collect();
    // The new lines, by the place of the old line that follows them.
    let mut new_lines: Vec<Vec<Line>> = (0..=lines.len()).map(|_| Vec::new()).collect();
    for Field { value, area } in fields {
        let in_row = areas.iter().rposition(|line| share_a_row(*line, area));
        let below = areas.iter().position(|line| middle(*line) < middle(area));
        let place = in_row.map(|line| line + 1).or(below);
        let place = place.filter(|_| is_upright).unwrap_or(areas.len());
        new_lines[place].extend(field_lines(value, area));
    }
    let last = new_lines.pop().unwrap_or_default();
    let old = new_lines.into_iter().zip(lines);
    old.flat_map(|(new, line)| new.into_iter().chain([line]))
        .chain(last)
        .collect()
}

fn field_lines(value: FieldValue, area: Bounds) -> Vec<Line> {
    let text = match value {
        FieldValue::Text(text) => text,
        FieldValue::Mark(mark) => mark.to_string(),
        FieldValue::Unknown => crate::UNKNOWN_CHARACTER.to_string(),
    };
    let to_token = |word: &str| Token {
        text: word.to_string(),
        bounds: area,
        hidden: false,
    };
    text.split(['\r', '\n'])
        .map(|line| Line {
            tokens: line.split_whitespace().map(to_token).collect(),
        })
        .filter(|line| !line.tokens.is_empty())
        .collect()
}
