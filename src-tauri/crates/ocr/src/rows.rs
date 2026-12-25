//! Puts the pieces of text on a page into printed lines, by position.
//!
//! The engine returns pieces in an order that breaks up table rows, most of all on a tilted page.

/// One piece of text, in image pixels from the top-left corner.
pub struct Found {
    pub text: String,
    pub confidence: f32,
    /// The top-left, top-right, bottom-right, and bottom-left corners of a box along the text.
    pub corners: Vec<(f32, f32)>,
}

impl Found {
    /// Left, top, right, and bottom of an upright box around the piece.
    pub fn edges(&self) -> (f32, f32, f32, f32) {
        let xs = || self.corners.iter().map(|corner| corner.0);
        let ys = || self.corners.iter().map(|corner| corner.1);
        (
            xs().fold(f32::INFINITY, f32::min),
            ys().fold(f32::INFINITY, f32::min),
            xs().fold(f32::NEG_INFINITY, f32::max),
            ys().fold(f32::NEG_INFINITY, f32::max),
        )
    }

    fn center(&self) -> (f32, f32) {
        let (left, top, right, bottom) = self.edges();
        ((left + right) / 2.0, (top + bottom) / 2.0)
    }

    /// The length and angle of the upper edge, and the height of the text.
    fn shape(&self) -> (f32, f32, f32) {
        let [a, b, _, d] = self.corners[..] else {
            let (left, top, right, bottom) = self.edges();
            return (right - left, 0.0, bottom - top);
        };
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        let angle = (b.1 - a.1).atan2(b.0 - a.0);
        (length, angle, (d.0 - a.0).hypot(d.1 - a.1))
    }
}

/// Groups pieces into rows from top to bottom, and each row from left to right.
pub fn group(mut pieces: Vec<Found>) -> Vec<Vec<Found>> {
    pieces.retain(|piece| !piece.corners.is_empty());
    let (sin, cos) = tilt(&pieces).sin_cos();
    // Where a piece stands along its row, and how far down the row is, as if the page were straight.
    let along = |piece: &Found| piece.center().0 * cos + piece.center().1 * sin;
    let down = |piece: &Found| piece.center().1 * cos - piece.center().0 * sin;

    pieces.sort_by(|a, b| down(a).total_cmp(&down(b)));
    let mut rows: Vec<Vec<Found>> = Vec::new();
    for piece in pieces {
        // Compare with the piece just above, so that a slight curve in the paper does not split a row.
        let is_near = |above: &Found| {
            let height = above.shape().2.min(piece.shape().2);
            down(&piece) - down(above) < height * 0.4
        };
        // Two pieces of one printed line never stand above each other. This keeps the second line of
        // a table cell out of the first one, even if it is as short as "70". Boxes are a little wider
        // than their text, so the ends of neighbors can touch.
        let overlaps = |other: &Found| {
            let (width, other_width) = (piece.shape().0, other.shape().0);
            let shared = (width + other_width) / 2.0 - (along(&piece) - along(other)).abs();
            shared > width.min(other_width) * 0.5
        };
        match rows.last_mut() {
            Some(row) if row.last().is_some_and(is_near) && !row.iter().any(overlaps) => {
                row.push(piece);
            }
            _ => rows.push(vec![piece]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| along(a).total_cmp(&along(b)));
    }
    rows
}

/// The angle of the text on the page. Short pieces have no clear angle, so long ones decide.
fn tilt(pieces: &[Found]) -> f32 {
    let mut long: Vec<(f32, f32)> = pieces
        .iter()
        .map(Found::shape)
        .filter(|(length, _, height)| *length > height * 4.0)
        .map(|(length, angle, _)| (angle, length))
        .collect();
    long.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = long.iter().map(|(_, length)| length).sum::<f32>() / 2.0;
    let mut passed = 0.0;
    for (angle, length) in long {
        passed += length;
        if passed >= half {
            return angle;
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text at a place on a straight page that is then turned by some degrees.
    fn piece(text: &str, x: f32, y: f32, degrees: f32) -> Found {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let turn = |x: f32, y: f32| (x * cos - y * sin, x * sin + y * cos);
        let width = text.len() as f32 * 12.0;
        Found {
            text: text.to_string(),
            confidence: 1.0,
            corners: vec![
                turn(x, y),
                turn(x + width, y),
                turn(x + width, y + 24.0),
                turn(x, y + 24.0),
            ],
        }
    }

    /// The text of each row, with a bar between pieces.
    fn rows_of(pieces: Vec<Found>) -> Vec<String> {
        let text = |row: &Vec<Found>| {
            let texts: Vec<&str> = row.iter().map(|piece| piece.text.as_str()).collect();
            texts.join(" | ")
        };
        group(pieces).iter().map(text).collect()
    }

    fn lab_rows_at(degrees: f32) -> Vec<String> {
        let mut pieces = vec![piece("Synthetic test document", 100.0, 60.0, degrees)];
        // The engine can return a table column by column.
        for (x, column) in [
            (900.0, ["3.5-5.1", "98-107", "22-29"]),
            (100.0, ["Potassium", "Chloride", "Carbon dioxide"]),
            (600.0, ["L", "H", "L"]),
            (450.0, ["3.4", "108", "20"]),
        ] {
            for (y, text) in [100.0, 134.0, 168.0].into_iter().zip(column) {
                pieces.push(piece(text, x, y, degrees));
            }
        }
        rows_of(pieces)
    }

    #[test]
    fn lab_rows_stay_together_on_a_tilted_page() {
        for degrees in [0.0, 1.0, -1.0, 3.0, -3.0, 6.0, -6.0] {
            assert_eq!(
                lab_rows_at(degrees),
                [
                    "Synthetic test document",
                    "Potassium | 3.4 | L | 3.5-5.1",
                    "Chloride | 108 | H | 98-107",
                    "Carbon dioxide | 20 | L | 22-29",
                ],
                "{degrees} degrees"
            );
        }
    }

    /// Each instruction has two lines, and the other cells stand between them in height.
    #[test]
    fn the_second_line_of_a_table_cell_stays_below_the_first() {
        for degrees in [0.0, 3.0, -3.0] {
            let mut pieces = Vec::new();
            for (y, [medicine, dose, first, second, reason]) in [
                (
                    100.0,
                    [
                        "Prednisone",
                        "5 mg",
                        "Take 3 tablets daily for 5 days, then",
                        "2 tablets",
                        "Swelling",
                    ],
                ),
                (
                    160.0,
                    [
                        "Warfarin",
                        "2.5 mg",
                        "Do NOT take until your visit on",
                        "03/10/2026",
                        "Blood thinner",
                    ],
                ),
            ] {
                pieces.push(piece(second, 400.0, y + 18.0, degrees));
                pieces.push(piece(medicine, 100.0, y + 9.0, degrees));
                pieces.push(piece(first, 400.0, y, degrees));
                pieces.push(piece(dose, 260.0, y + 9.0, degrees));
                pieces.push(piece(reason, 900.0, y + 9.0, degrees));
            }
            assert_eq!(
                rows_of(pieces),
                [
                    "Prednisone | 5 mg | Take 3 tablets daily for 5 days, then | Swelling",
                    "2 tablets",
                    "Warfarin | 2.5 mg | Do NOT take until your visit on | Blood thinner",
                    "03/10/2026",
                ],
                "{degrees} degrees"
            );
        }
    }

    #[test]
    fn a_short_second_line_stays_below_a_long_first_line() {
        for degrees in [0.0, 3.0, -3.0] {
            let long = "Check your blood sugar before each meal and call if it is lower than";
            let pieces = vec![
                piece("70", 400.0, 118.0, degrees),
                piece("Insulin", 100.0, 109.0, degrees),
                piece(long, 400.0, 100.0, degrees),
                piece("10 units", 260.0, 109.0, degrees),
            ];
            let first = format!("Insulin | 10 units | {long}");
            assert_eq!(rows_of(pieces), [first.as_str(), "70"], "{degrees} degrees");
        }
    }

    /// Every column stands a third of a line lower than the one before it.
    #[test]
    fn shifted_columns_do_not_join_all_lines() {
        let mut pieces = Vec::new();
        for (line, number) in ["one", "two", "three", "four"].into_iter().enumerate() {
            for (column, name) in ["left", "middle", "right"].into_iter().enumerate() {
                let (x, y) = (column as f32 * 300.0, (line * 3 + column) as f32 * 9.0);
                pieces.push(piece(&format!("{name} {number}"), x, y, 0.0));
            }
        }
        assert_eq!(
            rows_of(pieces),
            [
                "left one | middle one | right one",
                "left two | middle two | right two",
                "left three | middle three | right three",
                "left four | middle four | right four",
            ]
        );
    }

    #[test]
    fn no_pieces_make_no_rows() {
        assert!(group(Vec::new()).is_empty());
    }
}
