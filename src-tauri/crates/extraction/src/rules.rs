//! Finds the lines and boxes that the page draws around its text.
//!
//! PDFium joins text on the same line even if it stands in two separate boxes. Then a medicine in
//! one box could get the dose from the next one.

use pdfium_render::prelude::*;

/// How much work the app does in one document to check lines. Some PDFs would take minutes without
/// a limit.
pub const MOST_CHECKS: usize = 200_000_000;

/// A page is cut into this many strips, so that the app only checks the lines near the text.
const STRIPS: usize = 32;

/// The lines of a page, for text in one direction.
pub struct Rules<'a> {
    list: Vec<Rule>,
    /// The places in the list of the lines that touch each strip, from the bottom up. Nothing if
    /// it takes too much work to find them.
    strips: Option<Vec<Vec<usize>>>,
    bottom: f32,
    strip_height: f32,
    /// What is left of `MOST_CHECKS`.
    checks_left: &'a mut usize,
}

impl<'a> Rules<'a> {
    /// Without a list, reading the lines takes too much work.
    pub fn new(list: Option<Vec<Rule>>, checks_left: &'a mut usize) -> Self {
        let is_read = list.is_some();
        let mut list = list.unwrap_or_default();
        list.retain(|rule| {
            let numbers = [rule.from.0, rule.from.1, rule.to.0, rule.to.1];
            numbers.iter().all(|number| number.is_finite())
        });
        let heights = || list.iter().flat_map(|rule| [rule.from.1, rule.to.1]);
        let bottom = heights().fold(f32::MAX, f32::min);
        let top = heights().fold(f32::MIN, f32::max);
        let mut rules = Self {
            strips: None,
            bottom,
            strip_height: (top - bottom) / STRIPS as f32,
            list,
            checks_left,
        };
        if is_read {
            rules.strips = rules.find_strips();
        }
        rules
    }

    fn find_strips(&mut self) -> Option<Vec<Vec<usize>>> {
        let mut strips = vec![Vec::new(); STRIPS];
        for (place, rule) in self.list.iter().enumerate() {
            let first = self.strip_at(rule.from.1.min(rule.to.1));
            let last = self.strip_at(rule.from.1.max(rule.to.1));
            spend(self.checks_left, last - first + 1)?;
            for strip in &mut strips[first..=last] {
                strip.push(place);
            }
        }
        Some(strips)
    }

    fn strip_at(&self, height: f32) -> usize {
        // Without any height, this is not a number and becomes strip 0.
        let strip = (height - self.bottom) / self.strip_height;
        (strip as usize).min(STRIPS - 1)
    }

    /// The lines that can touch this range of heights. Nothing if too much work is done already.
    pub fn between(&mut self, bottom: f32, top: f32) -> Option<Vec<Rule>> {
        let first = self.strip_at(bottom);
        // Damaged positions can put the top below the bottom.
        let last = self.strip_at(top).max(first);
        let strips = &self.strips.as_ref()?[first..=last];
        let checks = strips.iter().map(Vec::len).sum();
        spend(self.checks_left, checks)?;
        let mut found = Vec::new();
        for (strip, places) in (first..).zip(strips) {
            for rule in places.iter().map(|place| self.list[*place]) {
                // A line can touch many strips. Take it from the first one only.
                let own_first = self.strip_at(rule.from.1.min(rule.to.1));
                if strip == own_first.max(first) {
                    found.push(rule);
                }
            }
        }
        Some(found)
    }

    pub fn spend(&mut self, checks: usize) -> Option<()> {
        spend(self.checks_left, checks)
    }
}

/// Uses up this much work. Nothing if less is left.
pub fn spend(checks_left: &mut usize, checks: usize) -> Option<()> {
    *checks_left = checks_left.checked_sub(checks)?;
    Some(())
}

/// A straight line between two points. The sides of boxes are lines too.
#[derive(Clone, Copy)]
pub struct Rule {
    pub from: (f32, f32),
    pub to: (f32, f32),
    /// The two points that pull a curve away from the straight way between its ends.
    pub bend: Option<[(f32, f32); 2]>,
    /// How wide the page draws it. The sides of a filled shape have no width.
    pub width: f32,
    /// Whether it is the side of a filled shape, which can cover text.
    pub is_filled: bool,
}

impl Rule {
    /// Where the way from `a` to `b` crosses this line, from 0 at `a` to 1 at `b`.
    fn crossing(&self, a: (f32, f32), b: (f32, f32)) -> Option<f32> {
        let way = (b.0 - a.0, b.1 - a.1);
        let line = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        let start = (self.from.0 - a.0, self.from.1 - a.1);
        let area = cross(way, line);
        let (on_way, on_line) = (cross(start, line) / area, cross(start, way) / area);
        let is_inside = |place: f32| (0.0..=1.0).contains(&place);
        (is_inside(on_way) && is_inside(on_line)).then_some(on_way)
    }
}

fn cross(a: (f32, f32), b: (f32, f32)) -> f32 {
    a.0 * b.1 - a.1 * b.0
}

/// Where a piece of text ends or starts, in the middle of its small letters.
pub struct End {
    pub point: (f32, f32),
    /// How far the point is above the line that the text stands on.
    pub height: f32,
    pub text_size: f32,
}

/// Whether drawn lines may keep the text that ends at `a` apart from the text that starts at `b`.
///
/// This is so if a line runs between them like the line between two rows, or if `a` stands in one
/// box and `b` in another one, with a free space between the boxes. The cells of a table share
/// their sides, and the lines of a table go on after them. Two boxes that only have room for one
/// row are cells too. Larger cells with a space between them look the same as separate boxes.
///
/// It is also so if finding out takes too many checks.
pub fn may_be_apart(rules: &mut Rules, a: &End, b: &End) -> bool {
    let text_size = a.text_size.max(b.text_size);
    let (start, end) = (a.point, b.point);
    let length = (end.0 - start.0).hypot(end.1 - start.1);
    let along = ((end.0 - start.0) / length, (end.1 - start.1) / length);
    let up = (-along.1, along.0);
    // How far a point is along the way from `a` to `b`, and above it.
    let on_way = |point: (f32, f32)| {
        let from_start = (point.0 - start.0, point.1 - start.1);
        (dot(from_start, along), dot(from_start, up))
    };
    let mut sides: Vec<Side> = Vec::new();
    let (low, high) = (start.1.min(end.1), start.1.max(end.1));
    let Some(crossing) = rules.between(low, high) else {
        return true;
    };
    for rule in crossing {
        let Some(place) = rule.crossing(start, end) else {
            continue;
        };
        let (from, to) = (on_way(rule.from), on_way(rule.to));
        let (forward, height) = (to.0 - from.0, to.1 - from.1);
        if height.abs() < 0.3 * forward.abs() {
            let height_at = |place: f32| from.1 + (place - from.0) * height / forward;
            let (at_a, at_b) = (height_at(0.0) + a.height, height_at(length) + b.height);
            let is_below = |height: f32, end: &End| height < 0.1 * end.text_size;
            let is_above = |height: f32, end: &End| height > 0.5 * end.text_size;
            if is_below(at_a, a) && is_above(at_b, b) || is_above(at_a, a) && is_below(at_b, b) {
                return true;
            }
            continue;
        }
        sides.push(Side {
            place: place * length,
            bottom: from.1.min(to.1),
            top: from.1.max(to.1),
        });
    }
    if sides.len() < 2 {
        return false;
    }
    // Sorting takes about as long as this many checks.
    if spend(rules.checks_left, 20 * sides.len()).is_none() {
        return true;
    }
    sides.sort_by(|a, b| a.place.total_cmp(&b.place));
    // Sides in the same place are one side, whichever the page draws first.
    sides.dedup_by(|next, last| {
        let is_same = next.place - last.place < 0.5;
        if is_same {
            last.bottom = last.bottom.min(next.bottom);
            last.top = last.top.max(next.top);
        }
        is_same
    });

    // Only the lines near the sides matter.
    let bottom = sides.iter().map(|side| side.bottom).fold(0.0, f32::min) - text_size;
    let top = sides.iter().map(|side| side.top).fold(0.0, f32::max) + text_size;
    let corners = [-1.0, length + 1.0].into_iter().flat_map(|place| {
        [bottom - 1.0, top + 1.0].map(|height| start.1 + place * along.1 + height * up.1)
    });
    let (lowest, highest) = corners.fold((f32::MAX, f32::MIN), |(lowest, highest), height| {
        (lowest.min(height), highest.max(height))
    });
    let Some(mut near) = rules.between(lowest, highest) else {
        return true;
    };
    near.retain(|rule| {
        let (from, to) = (on_way(rule.from), on_way(rule.to));
        from.0.min(to.0) < length + 1.0
            && from.0.max(to.0) > -1.0
            && from.1.min(to.1) < top + 1.0
            && from.1.max(to.1) > bottom - 1.0
    });
    // Each side is checked up to four times.
    if spend(rules.checks_left, 4 * sides.len() * near.len()).is_none() {
        return true;
    }

    // Whether a line passes this place between these heights.
    let has_rule = |place: f32, bottom: f32, top: f32| {
        let point = |height: f32| {
            (
                start.0 + place * along.0 + height * up.0,
                start.1 + place * along.1 + height * up.1,
            )
        };
        let (bottom, top) = (point(bottom), point(top));
        near.iter().any(|rule| rule.crossing(bottom, top).is_some())
    };
    // The corners of a box can be round.
    let is_box = |side: &Side, step: f32| {
        has_rule(
            side.place + step,
            side.bottom - text_size,
            side.top + text_size,
        )
    };
    let goes_on =
        |side: &Side, step: f32| has_rule(side.place + step, side.bottom - 1.0, side.top + 1.0);
    sides.windows(2).any(|pair| {
        let (left, right) = (&pair[0], &pair[1]);
        let is_row = |side: &Side| side.top - side.bottom < 2.5 * text_size;
        right.place - left.place > 0.5 * text_size
            && !(is_row(left) && is_row(right))
            && is_box(left, -1.0)
            && is_box(right, 1.0)
            && !goes_on(left, 1.0)
            && !goes_on(right, -1.0)
    })
}

/// The side of a box on the way between two pieces of text. The heights are from that way.
struct Side {
    place: f32,
    bottom: f32,
    top: f32,
}

fn dot(a: (f32, f32), b: (f32, f32)) -> f32 {
    a.0 * b.0 + a.1 * b.1
}

/// Reads the lines and boxes of a page, in the points that the page is stored in. Nothing if that
/// takes too much work.
pub fn read_rules(
    page: &PdfPage,
    checks_left: &mut usize,
) -> Result<Option<Vec<Rule>>, PdfiumError> {
    let mut rules = Vec::new();
    let objects = page.objects().iter();
    let is_read = read_group(objects, PdfMatrix::IDENTITY, &mut rules, checks_left)?;
    Ok(is_read.then_some(rules))
}

fn read_group(
    objects: PdfPageObjectsIterator,
    to_page: PdfMatrix,
    rules: &mut Vec<Rule>,
    checks_left: &mut usize,
) -> Result<bool, PdfiumError> {
    for object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            let to_page = group.matrix()?.multiply(to_page);
            if !read_group(group.iter(), to_page, rules, checks_left)? {
                return Ok(false);
            }
        } else if let Some(path) = object.as_path_object() {
            let is_filled =
                path.fill_mode()? != PdfPathFillMode::None && path.fill_color()?.alpha() > 0;
            let is_stroked = path.is_stroked()? && path.stroke_color()?.alpha() > 0;
            if !is_filled && !is_stroked {
                continue;
            }
            // Reading a line takes about as long as this many checks.
            let checks = 20 * path.segments().len() as usize;
            if spend(checks_left, checks).is_none() {
                return Ok(false);
            }
            let to_page = path.matrix()?.multiply(to_page);
            let mut look = look_of(path, to_page)?;
            if !is_stroked {
                look.width = 0.0;
            }
            look.is_filled = is_filled;
            read_path(path, is_filled, look, to_page, rules);
        }
    }
    Ok(true)
}

/// Leaves out the paths that have such a line when the page is drawn again. This changes the copy of
/// the page in memory.
pub fn hide_paths(page: &mut PdfPage, is_wanted: fn(&Rule) -> bool) -> Result<(), PdfiumError> {
    page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
    hide_in(page.objects().iter(), PdfMatrix::IDENTITY, is_wanted)
}

fn hide_in(
    objects: PdfPageObjectsIterator,
    to_page: PdfMatrix,
    is_wanted: fn(&Rule) -> bool,
) -> Result<(), PdfiumError> {
    for mut object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            hide_in(group.iter(), group.matrix()?.multiply(to_page), is_wanted)?;
        } else if let Some(path) = object.as_path_object_mut()
            && path.is_stroked()?
        {
            let mut rules = Vec::new();
            let to_page = path.matrix()?.multiply(to_page);
            read_path(path, false, look_of(path, to_page)?, to_page, &mut rules);
            if rules.iter().any(is_wanted) {
                path.set_fill_and_stroke_mode(path.fill_mode()?, false)?;
            }
        }
    }
    Ok(())
}

/// A line without a length that looks like the lines of this path.
fn look_of(path: &PdfPagePathObject, to_page: PdfMatrix) -> Result<Rule, PdfiumError> {
    Ok(Rule {
        from: (0.0, 0.0),
        to: (0.0, 0.0),
        bend: None,
        // Without a width, the page draws the thinnest line it can.
        width: (path.stroke_width()?.value * to_page.a().hypot(to_page.b())).max(0.01),
        is_filled: false,
    })
}

/// Adds the sides of a path. Each one looks like this line.
fn read_path(
    path: &PdfPagePathObject,
    is_filled: bool,
    look: Rule,
    to_page: PdfMatrix,
    rules: &mut Vec<Rule>,
) {
    let mut start = (0.0, 0.0);
    let mut last = start;
    let mut bend = Vec::new();
    // Filling a shape also closes it.
    let closing = |last, start| Rule {
        from: last,
        to: start,
        ..look
    };
    for segment in path.segments().transform(to_page).iter() {
        let point = (segment.x().value, segment.y().value);
        // A curve has three points. It only ends at the last one.
        if segment.segment_type() == PdfPathSegmentType::BezierTo && bend.len() < 2 {
            bend.push(point);
            continue;
        }
        if segment.segment_type() == PdfPathSegmentType::MoveTo {
            if is_filled {
                rules.push(closing(last, start));
            }
            start = point;
        } else {
            rules.push(Rule {
                from: last,
                to: point,
                bend: <[_; 2]>::try_from(std::mem::take(&mut bend)).ok(),
                ..look
            });
        }
        last = point;
    }
    if is_filled {
        rules.push(closing(last, start));
    }
}
