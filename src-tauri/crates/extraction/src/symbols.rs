//! Reads the symbols that Microsoft Office writes with its fonts Symbol and Wingdings.
//!
//! Office gives such a symbol a private character, which says only its place in the font. So the
//! bullet of a list in Word is U+F0B7, and "≥" can be U+F0B3. Any other font can draw something
//! else for the same private character.

/// The places in Symbol that look the same as in ASCII.
const SAME_IN_SYMBOL: &str = "!#%&()+,./0123456789:;<=>?[]_{|}";

/// The character that the page shows, if the font has a known place for this private character.
pub fn read(private: char, font: &str) -> Option<char> {
    let place = u8::try_from(u32::from(private).checked_sub(0xF000)?).ok()?;
    // A PDF that holds only some letters of a font puts six random letters and a plus before the name.
    let name = font.rsplit('+').next().unwrap_or_default().to_lowercase();
    let family = name.split([',', '-']).next().unwrap_or_default();
    match family {
        "symbol" | "symbolmt" => in_symbol(place),
        "wingdings" => in_wingdings(place),
        _ => None,
    }
}

fn in_symbol(place: u8) -> Option<char> {
    if SAME_IN_SYMBOL.contains(char::from(place)) {
        return Some(char::from(place));
    }
    Some(match place {
        0x2D => '−',
        0x61 => 'α',
        0x62 => 'β',
        0x64 => 'δ',
        0x67 => 'γ',
        0x6D => 'µ',
        0x44 => 'Δ',
        0xA3 => '≤',
        0xAC => '←',
        0xAD => '↑',
        0xAE => '→',
        0xAF => '↓',
        0xB0 => '°',
        0xB1 => '±',
        0xB3 => '≥',
        0xB4 => '×',
        0xB7 => '•',
        0xB8 => '÷',
        0xB9 => '≠',
        0xBB => '≈',
        _ => return None,
    })
}

fn in_wingdings(place: u8) -> Option<char> {
    Some(match place {
        0x6C => '●',
        0x6E => '■',
        0x6F => '□',
        0x71 => '❑',
        0x72 => '❒',
        0x76 => '❖',
        0x9F => '•',
        0xA7 => '▪',
        0xA8 => '◻',
        0xD8 => '➢',
        0xE0 => '→',
        0xFB => '✗',
        0xFC => '✓',
        0xFD => '☒',
        0xFE => '☑',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_symbols_of_office_fonts_only() {
        for (font, private, shown) in [
            ("SymbolMT", '\u{F0B7}', '•'),
            ("ABCDEF+SymbolMT", '\u{F0B3}', '≥'),
            ("Symbol,Bold", '\u{F0A3}', '≤'),
            ("Symbol", '\u{F035}', '5'),
            ("ABCDEF+Wingdings-Regular", '\u{F0A7}', '▪'),
            ("Wingdings", '\u{F0FE}', '☑'),
            ("Wingdings", '\u{F0A8}', '◻'),
        ] {
            assert_eq!(read(private, font), Some(shown), "{font}");
        }
        // Another font can draw anything there, and nobody checked the other places.
        for (font, private) in [
            ("Calibri", '\u{F0B7}'),
            ("SymbolStd", '\u{F0B7}'),
            ("Wingdings2", '\u{F0A3}'),
            ("Wingdings", '\u{F0B3}'),
            ("Symbol", '\u{F041}'),
            ("Symbol", '\u{E0B7}'),
            ("Symbol", '\u{F1B7}'),
        ] {
            assert_eq!(read(private, font), None, "{font}");
        }
    }
}
