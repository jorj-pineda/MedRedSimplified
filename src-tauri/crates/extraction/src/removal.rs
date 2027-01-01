//! Finds pieces of text that nobody can see because something was drawn over them.
//!
//! PDFium does not read a letter that stands on the same letter of other text. So if a white box
//! covers "15 mg" and a new "25 mg" stands on it, PDFium can read "2 mg". The reader must not trust
//! any text near such a piece. The proof that nobody can see a piece is that the page looks the same
//! without it.

use std::collections::{HashMap, HashSet};

use pdfium_render::prelude::*;

use crate::covered::{FAR_AWAY, Source, grown, move_text, touch};
use crate::rules::spend;
use crate::unread::Drawing;
use crate::{Bounds, Placement};

/// Text on top of each other needs one drawing for each layer. A page with more is not checked.
const MOST_DRAWINGS: usize = 24;

/// How many pairs of pieces can share a place before the app gives up. This limits the memory.
const MOST_PAIRS: usize = 1_000_000;

/// A piece of text in the PDF.
#[derive(Clone, Copy)]
struct Piece {
    /// Like in `order`.
    number: u32,
    /// Its place on the drawn page.
    area: Bounds,
}

/// The numbers of pieces of text.
pub struct Covering {
    /// Text that nobody can see.
    pub gone: HashSet<u32>,
    /// The other text that shares its place.
    pub on_text: HashSet<u32>,
}

/// Looks for text that shares its place with other text. Nothing if that takes too much work.
pub fn find_gone(drawing: &Drawing, source: Source, checks_left: &mut usize) -> Option<Covering> {
    let page = source.page_without(&HashSet::new())?;
    let mut pieces = Vec::new();
    list_pieces(
        page.objects().iter(),
        PdfMatrix::IDENTITY,
        source.drawn,
        &mut 0,
        &mut pieces,
    )
    .ok()?;
    pieces.sort_by(|a, b| a.area.bottom.total_cmp(&b.area.bottom));
    let mut pairs_left = MOST_PAIRS;
    let mut on_it: Vec<Vec<usize>> = vec![Vec::new(); pieces.len()];
    for (at, piece) in pieces.iter().enumerate() {
        for (other_at, other) in pieces.iter().enumerate().skip(at + 1) {
            spend(checks_left, 1)?;
            if other.area.bottom > piece.area.top {
                break;
            }
            if touch(inner(piece.area), inner(other.area)) {
                spend(&mut pairs_left, 1)?;
                on_it[at].push(other_at);
                on_it[other_at].push(at);
            }
        }
    }
    let is_on_text = |at: &usize| !on_it[*at].is_empty();
    let to_try = (0..pieces.len()).filter(is_on_text).collect();
    let mut gone = HashSet::new();
    let drawings = split_by_place(&on_it, to_try, checks_left)?;
    if drawings.len() > MOST_DRAWINGS {
        return None;
    }
    for tried in drawings {
        spend(checks_left, drawing.work(drawing.page, 0.0))?;
        let hidden = tried.iter().map(|at| pieces[*at].number);
        let hidden = hidden.chain(gone.iter().copied()).collect();
        let changes = drawing.changes(&source.page_without(&hidden)?).ok()?;
        for at in tried {
            let piece = pieces[at];
            spend(checks_left, drawing.work(piece.area, 0.0))?;
            if !drawing.has_ink_in(piece.area, &changes) {
                gone.insert(piece.number);
            }
        }
    }
    let is_left = |at: &usize| is_on_text(at) && !gone.contains(&pieces[*at].number);
    let on_text = (0..pieces.len()).filter(is_left);
    let on_text = on_text.map(|at| pieces[at].number).collect();
    Some(Covering { gone, on_text })
}

/// Pieces of text that touch each other go into different drawings, because two equal digits in one
/// place hide each other.
fn split_by_place(
    on_it: &[Vec<usize>],
    to_try: Vec<usize>,
    checks_left: &mut usize,
) -> Option<Vec<Vec<usize>>> {
    let mut drawing_of: HashMap<usize, usize> = HashMap::new();
    let mut drawings: Vec<Vec<usize>> = Vec::new();
    for at in to_try {
        spend(checks_left, on_it[at].len())?;
        let used: HashSet<&usize> = on_it[at]
            .iter()
            .filter_map(|at| drawing_of.get(at))
            .collect();
        let free = (0..).find(|number| !used.contains(number))?;
        if free == drawings.len() {
            drawings.push(Vec::new());
        }
        drawing_of.insert(at, free);
        drawings[free].push(at);
    }
    Some(drawings)
}

impl<'a> Source<'a> {
    /// A new copy of the page without these pieces of text.
    pub fn page_without(&self, hidden: &HashSet<u32>) -> Option<PdfPage<'a>> {
        let mut page = self.pages.get(self.index).ok()?;
        page.set_rotation(self.rotation);
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        move_text(page.objects().iter(), hidden, FAR_AWAY, &mut 0).ok()?;
        Some(page)
    }

    /// A new copy of the page without any text.
    pub fn page_without_text(&self) -> Option<PdfPage<'a>> {
        let page = self.page_without(&HashSet::new())?;
        let all = (0..count_text(page.objects().iter())).collect();
        move_text(page.objects().iter(), &all, FAR_AWAY, &mut 0).ok()?;
        Some(page)
    }
}

fn count_text(objects: PdfPageObjectsIterator) -> u32 {
    let count = |object: PdfPageObject| match object.as_x_object_form_object() {
        Some(group) => count_text(group.iter()),
        None => object.as_text_object().is_some() as u32,
    };
    objects.map(count).sum()
}

fn list_pieces(
    objects: PdfPageObjectsIterator,
    to_page: PdfMatrix,
    drawn: &Placement,
    next: &mut u32,
    pieces: &mut Vec<Piece>,
) -> Result<(), PdfiumError> {
    for object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            let to_page = group.matrix()?.multiply(to_page);
            list_pieces(group.iter(), to_page, drawn, next, pieces)?;
        } else if object.as_text_object().is_some() {
            let number = *next;
            *next += 1;
            let area = object.bounds()?;
            let corners = [
                (area.x1(), area.y1()),
                (area.x2(), area.y2()),
                (area.x3(), area.y3()),
                (area.x4(), area.y4()),
            ];
            let corners = corners.map(|(x, y)| {
                let (x, y) = to_page.apply_to_points(x, y);
                let (x, y) = drawn.point(x.value, y.value);
                Bounds {
                    left: x,
                    bottom: y,
                    right: x,
                    top: y,
                }
            });
            let area = corners.into_iter().reduce(Bounds::union);
            pieces.extend(area.map(|area| Piece { number, area }));
        }
    }
    Ok(())
}

/// The areas of text beside or above each other can overlap a little. Without this, most pages would
/// need more drawings.
fn inner(area: Bounds) -> Bounds {
    let side = 0.2 * (area.right - area.left).min(area.top - area.bottom);
    grown(area, -side)
}
