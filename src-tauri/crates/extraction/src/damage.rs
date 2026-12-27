//! Finds damage inside a PDF. PDFium shows a page without the parts that it cannot read, and does not
//! say so.
//!
//! Most PDFs pack their text, and the packed data ends with a checksum. So this unpacks everything
//! except pictures, wherever it is in the file. Between the data, a PDF has short descriptions. A part of
//! a file that got lost is often full of zeros, so this looks for zeros there.
//!
//! Other damage in the descriptions, and in data without a checksum, stays unknown.

use flate2::{Decompress, FlushDecompress, Status};

/// How much unpacked data the app checks. A harmful PDF could take hours without a limit.
const MOST_BYTES: u64 = 1_000_000_000;

/// The longest description in front of packed data that the app looks at.
const LONGEST_HEADER: usize = 4096;

/// More zeros in a row than a description has.
const ZEROS: [u8; 16] = [0; 16];

/// Whether a part of this file is damaged, or too large to check.
pub fn is_damaged(pdf: &[u8]) -> bool {
    !is_whole(pdf, MOST_BYTES)
}

fn is_whole(pdf: &[u8], mut bytes_left: u64) -> bool {
    // The data of a protected PDF looks like damage. Its checksums need the key.
    let is_protected =
        |word: &[u8]| word.starts_with(b"/Encrypt") && !word[8].is_ascii_alphabetic();
    if pdf.windows(9).any(is_protected) {
        return true;
    }
    let end = pdf
        .iter()
        // Some programs fill the end of the file with zeros.
        .rposition(|byte| *byte != 0)
        .map_or(0, |last| last + 1);
    // Where the last data ends.
    let mut description = 0;
    let mut at = 0;
    while let Some(found) = find(&pdf[at..], b"stream") {
        let start = at + found;
        at = start + b"stream".len();
        // Names can contain this word too, such as the font Bitstream Vera.
        let ends_line = matches!(pdf.get(at), Some(b'\r' | b'\n'));
        if pdf[..start].ends_with(b"end") || !ends_line {
            continue;
        }
        if find(&pdf[description..start], &ZEROS).is_some() {
            return false;
        }
        let data = &pdf[at..];
        let length = match packing_of(&pdf[description..start]) {
            Some(packing) => unpack(data, packing, &mut bytes_left),
            None => find(data, b"endstream"),
        };
        let Some(length) = length else {
            return false;
        };
        at += length + padding(&data[length..]);
        description = at;
    }
    find(&pdf[description..end.max(description)], &ZEROS).is_none()
}

/// How many zeros fill the space between the packed data and its end mark.
fn padding(after: &[u8]) -> usize {
    let zeros = after.iter().take_while(|byte| **byte == 0).count();
    let is_padding = after[zeros..].trim_ascii_start().starts_with(b"endstream");
    if is_padding { zeros } else { 0 }
}

enum Packing {
    Bytes,
    /// The packed bytes are written as text, with five characters for four bytes.
    Text,
}

/// How the data after this header is packed. Nothing if this is not a header, or if the data has no
/// checksum or is a picture.
fn packing_of(before: &[u8]) -> Option<Packing> {
    let header = before.trim_ascii_end();
    if !header.ends_with(b">>") {
        return None;
    }
    let header = &header[header.len().saturating_sub(LONGEST_HEADER)..];
    let start = header.windows(4).rposition(|word| word == b" obj")?;
    let header = &header[start..];
    // Pictures and small previews are not text. Neither are color profiles, and an old version of macOS
    // wrote a wrong checksum for them.
    let is_no_text = [&b"/BitsPerComponent"[..], b"/ImageMask", b"/Alternate"]
        .iter()
        .any(|word| find(header, word).is_some());
    let filter = &header[find(header, b"/Filter")? + b"/Filter".len()..];
    let mut names = filter
        .split(|byte| b" \r\n\t[/".contains(byte))
        .filter(|name| !name.is_empty())
        .map(|name| name.split(|byte| b"]>".contains(byte)).next().unwrap());
    let is_flate = |name: &[u8]| name == b"FlateDecode" || name == b"Fl";
    let first = names.next()?;
    if is_no_text {
        None
    } else if is_flate(first) {
        Some(Packing::Bytes)
    } else if (first == b"ASCII85Decode" || first == b"A85") && is_flate(names.next()?) {
        Some(Packing::Text)
    } else {
        None
    }
}

/// Unpacks the data without keeping it. Returns how long the packed data is, or nothing if it is damaged
/// or too large.
fn unpack(data: &[u8], packing: Packing, bytes_left: &mut u64) -> Option<usize> {
    let packed = data.strip_prefix(b"\r").unwrap_or(data);
    let packed = packed.strip_prefix(b"\n").unwrap_or(packed);
    let line_end = data.len() - packed.len();
    match packing {
        Packing::Bytes => Some(line_end + unpack_bytes(packed, bytes_left)?),
        Packing::Text => {
            let length = find(packed, b"~")?;
            unpack_bytes(&from_text(&packed[..length])?, bytes_left)?;
            Some(line_end + length)
        }
    }
}

fn unpack_bytes(data: &[u8], bytes_left: &mut u64) -> Option<usize> {
    let mut state = Decompress::new(true);
    let mut unpacked = vec![0; 64 * 1024];
    loop {
        let (read, wrote) = (state.total_in(), state.total_out());
        let rest = &data[usize::try_from(read).ok()?..];
        let status = state
            .decompress(rest, &mut unpacked, FlushDecompress::None)
            .ok()?;
        *bytes_left = bytes_left.checked_sub(state.total_out() - wrote)?;
        if status == Status::StreamEnd {
            return usize::try_from(state.total_in()).ok();
        }
        if (state.total_in(), state.total_out()) == (read, wrote) {
            return None;
        }
    }
}

/// The bytes that this text stands for.
fn from_text(text: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut group = Vec::new();
    for letter in text.iter().filter(|letter| !letter.is_ascii_whitespace()) {
        match letter {
            b'z' if group.is_empty() => bytes.extend([0; 4]),
            b'!'..=b'u' => group.push(*letter),
            _ => return None,
        }
        if group.len() == 5 {
            bytes.extend(&four_bytes(&group)?);
            group.clear();
        }
    }
    if group.len() > 1 {
        let count = group.len() - 1;
        group.resize(5, b'u');
        bytes.extend(&four_bytes(&group)?[..count]);
    }
    Some(bytes)
}

fn four_bytes(group: &[u8]) -> Option<[u8; 4]> {
    let digits = group.iter().map(|letter| u64::from(letter - b'!'));
    let value = digits.fold(0, |sum, digit| sum * 85 + digit);
    Some(u32::try_from(value).ok()?.to_be_bytes())
}

fn find(data: &[u8], word: &[u8]) -> Option<usize> {
    data.windows(word.len()).position(|found| found == word)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::ZlibEncoder;

    use super::{MOST_BYTES, is_damaged, is_whole};

    fn packed(text: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(text).unwrap();
        encoder.finish().unwrap()
    }

    fn as_text(bytes: &[u8]) -> Vec<u8> {
        let mut text = Vec::new();
        for four in bytes.chunks(4) {
            let mut group = [0; 4];
            group[..four.len()].copy_from_slice(four);
            let value = u32::from_be_bytes(group);
            if value == 0 && four.len() == 4 {
                text.push(b'z');
                continue;
            }
            let digits = [85 * 85 * 85 * 85, 85 * 85 * 85, 85 * 85, 85, 1];
            let letters = digits.map(|place| b'!' + u8::try_from(value / place % 85).unwrap());
            text.extend(&letters[..=four.len()]);
        }
        text.extend(b"~>");
        text
    }

    /// A part of a PDF with this data in it, between two descriptions.
    fn part(header: &str, data: &[u8]) -> Vec<u8> {
        let start = format!("%PDF-1.4\n1 0 obj <<{header}>>\nstream\r\n");
        [start.as_bytes(), data, b"\nendstream\nendobj\n2 0 obj <<>>"].concat()
    }

    fn with_wrong_checksum(text: &[u8]) -> Vec<u8> {
        let mut data = packed(text);
        *data.last_mut().unwrap() ^= 1;
        data
    }

    const TEXT: &[u8] = b"BT (Take 5 mg of warfarin) Tj ET";

    #[test]
    fn finds_a_wrong_checksum() {
        for header in [
            "/Filter/FlateDecode",
            "/Filter /FlateDecode /Length 40",
            "/Length 40/Filter[/FlateDecode]",
            "/Filter [ /Fl ]",
        ] {
            assert!(!is_damaged(&part(header, &packed(TEXT))), "{header}");
            let damaged = part(header, &with_wrong_checksum(TEXT));
            assert!(is_damaged(&damaged), "{header}");
        }
    }

    #[test]
    fn finds_damage_in_data_that_is_written_as_text() {
        // Lengths that leave a rest of 0 to 3 bytes, and four zeros in a row.
        for length in 0..40 {
            let text = [TEXT, &b"abcdefghijklmnopqrstuvwxyz0123456789ABCD"[..length]].concat();
            for header in [
                "/Filter[/ASCII85Decode/FlateDecode]",
                "/Filter [ /A85 /Fl ]",
            ] {
                assert!(!is_damaged(&part(header, &as_text(&packed(&text)))));
                let damaged = as_text(&with_wrong_checksum(&text));
                assert!(is_damaged(&part(header, &damaged)));
            }
        }
        assert_eq!(super::from_text(b"z !!"), Some(vec![0; 5]));
        assert_eq!(super::from_text(b"uuuuu"), None, "more than four bytes");
        let header = "/Filter[/ASCII85Decode/FlateDecode]";
        let mut other_letter = as_text(&packed(TEXT));
        other_letter.insert(10, b'v');
        assert!(is_damaged(&part(header, &other_letter)));
    }

    #[test]
    fn finds_data_that_stops_early() {
        let whole = packed(TEXT);
        let short = &whole[..whole.len() - 6];
        let pdf = [b"1 0 obj <</Filter/FlateDecode>> stream\n", short].concat();
        assert!(is_damaged(&pdf));
        assert!(is_damaged(b"1 0 obj <</Length 90>> stream\nBT (Take 5 mg"));
    }

    #[test]
    fn checks_the_data_after_other_descriptions() {
        let font = b"3 0 obj <</FontName/BitstreamVeraSans/Alternate 1>> endobj\n";
        let pdf = |data: &[u8]| [&font[..], &part("/Filter/FlateDecode", data)].concat();
        assert!(!is_damaged(&pdf(&packed(TEXT))));
        assert!(is_damaged(&pdf(&with_wrong_checksum(TEXT))));
    }

    #[test]
    fn finds_zeros_between_the_data() {
        let whole = part("/Filter/FlateDecode", &packed(TEXT));
        let zeros = [0; 16];
        assert!(is_damaged(&[&zeros[..], &whole].concat()));
        assert!(is_damaged(&[&whole[..], &zeros, b"trailer"].concat()));
        assert!(!is_damaged(
            &[&whole[..], &zeros[..15], b"trailer"].concat()
        ));
        // Some programs fill the end of the file with zeros.
        assert!(!is_damaged(&[&whole[..], &[0; 4096]].concat()));
        // Zeros can also fill the space up to the end mark of the data.
        let padded = [&packed(TEXT)[..], &zeros].concat();
        assert!(!is_damaged(&part("/Filter/FlateDecode", &padded)));
        let lost_end = [&packed(TEXT)[..], &zeros, b"obj"].concat();
        assert!(is_damaged(&part("/Filter/FlateDecode", &lost_end)));
        // Data without packing may contain zeros.
        assert!(!is_damaged(&part("/Length 16", &zeros)));
    }

    #[test]
    fn does_not_check_pictures_color_profiles_and_protected_files() {
        let damaged = with_wrong_checksum(TEXT);
        for header in [
            "/BitsPerComponent 8",
            "/ImageMask true",
            "/Alternate/DeviceRGB",
        ] {
            let header = format!("{header}/Filter/FlateDecode");
            assert!(!is_damaged(&part(&header, &damaged)), "{header}");
        }
        assert!(!is_damaged(&part("/Filter/DCTDecode", &damaged)));
        let file = part("/Filter/FlateDecode", &damaged);
        assert!(!is_damaged(&[&file[..], b"<</Encrypt 9 0 R>>"].concat()));
        assert!(is_damaged(&[&file[..], b"(/Encryption)"].concat()));
    }

    #[test]
    fn stops_at_the_limit_for_unpacked_data() {
        let large = packed(&vec![b' '; 300_000]);
        let one = part("/Filter/FlateDecode", &large);
        assert!(is_whole(&one, 300_000));
        assert!(!is_whole(&one, 299_999));
        // The limit is for all data together.
        let two = [&one[..], &one].concat();
        assert!(is_whole(&two, 600_000));
        assert!(!is_whole(&two, 599_999));
        assert!(is_whole(&two, MOST_BYTES));
    }
}
