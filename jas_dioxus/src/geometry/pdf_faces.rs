//! The faces a PDF need not hold, as every reader has them: which is nearest to a
//! font of the drawing, the code of a letter in them, and how wide each letter is.

/// A standard face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Face {
    pub name: &'static str,
    /// Its row of [`WIDTHS`]; none for Courier, whose letters are all 600.
    widths: Option<usize>,
}

/// The standard face nearest to a font of the drawing, as a run spells it,
/// `<style> <weight> <family>`. Bold is `bold`, `bolder` or 600 and more, as in
/// CSS; italic is `italic` or `oblique`.
pub(crate) fn nearest(font: &str) -> Face {
    let [style, weight, family] = parts(font);
    let family = family.to_lowercase();
    let bold = matches!(weight, "bold" | "bolder") || weight.parse::<f64>().is_ok_and(|n| n >= 600.0);
    let italic = matches!(style, "italic" | "oblique");
    let has = |names: &[&str]| names.iter().any(|n| family.contains(n));
    let faces = if has(&["courier", "mono", "consolas", "menlo"]) {
        [("Courier", None), ("Courier-Bold", None), ("Courier-Oblique", None), ("Courier-BoldOblique", None)]
    } else if !family.contains("sans") && has(&["times", "serif", "georgia", "garamond", "palatino", "baskerville", "cambria", "didot"]) {
        [("Times-Roman", Some(2)), ("Times-Bold", Some(3)), ("Times-Italic", Some(4)), ("Times-BoldItalic", Some(5))]
    } else {
        [("Helvetica", Some(0)), ("Helvetica-Bold", Some(1)), ("Helvetica-Oblique", Some(0)), ("Helvetica-BoldOblique", Some(1))]
    };
    let (name, widths) = faces[bold as usize + 2 * italic as usize];
    Face { name, widths }
}

/// The style, the weight and the family of a run's font.
pub(crate) fn parts(font: &str) -> [&str; 3] {
    let mut words = font.splitn(3, ' ');
    [(); 3].map(|_| words.next().unwrap_or(""))
}

impl Face {
    /// How wide `text` is at `size`, as [`string`] writes it.
    pub fn width(&self, text: &str, size: f64) -> f64 {
        let of = |c: char| self.widths.map_or(600, |row| WIDTHS[row][code(c) as usize - 0x20]);
        spelled(text).chars().map(|c| of(c) as f64).sum::<f64>() * size / 1000.0
    }
}

/// `text` in letters the faces have, where others say the same: the ligatures,
/// minus, hyphens and spaces that programs which set type write.
fn spelled(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{2212}' => out.push('–'),
            '\u{2010}' | '\u{2011}' => out.push('-'),
            '\u{2000}'..='\u{200a}' | '\u{202f}' => out.push(' '),
            // What only says where a word may be broken, or how two letters stand.
            '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{fe00}'..='\u{fe0f}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The code of a letter in the encoding the faces are given, Windows Latin 1. A
/// letter it has not is a question mark; a tab or a break is a space.
fn code(c: char) -> u8 {
    // 0x80 to 0x9f, the part that is not Unicode's own.
    const HIGH: [char; 32] = ['€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0',
                              '\0', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ'];
    match c {
        '\n' | '\r' | '\t' => b' ',
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
        _ => HIGH.iter().position(|h| *h == c && c != '\0').map_or(b'?', |i| 0x80 + i as u8),
    }
}

/// `text` between the parentheses of a string.
pub(crate) fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in spelled(text).chars().map(code) {
        match c {
            b'(' | b')' | b'\\' => { out.push('\\'); out.push(c as char); }
            b' '..=b'~' => out.push(c as char),
            _ => out.push_str(&format!("\\{c:03o}")),
        }
    }
    out
}

/// Whether a character can be encoded by the standard WinAnsi faces without
/// falling back to a question mark.
pub(crate) fn can_encode(c: char) -> bool {
    if c == '?' { return true; }
    spelled(&c.to_string()).chars().all(|ch| ch == '?' || code(ch) != b'?')
}

/// The width of each letter from 0x20 on, in thousandths of the size, as the
/// faces' metrics files say. A slanted Helvetica is as wide as an upright one.
#[rustfmt::skip]
const WIDTHS: [[u16; 224]; 6] = [
    // Helvetica
    [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
        556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
        1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
        667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
        333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
        556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 350,
        556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350,
        350, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667,
        278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
        400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
        667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
        722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
        556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
        556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
    ],
    // Helvetica-Bold
    [
        278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
        556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611,
        975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778,
        667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556,
        333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611,
        611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 350,
        556, 350, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350,
        350, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 350, 500, 667,
        278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333,
        400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
        722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
        722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
        556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
        611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
    ],
    // Times-Roman
    [
        250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444,
        921, 722, 667, 667, 722, 611, 556, 722, 722, 333, 389, 722, 611, 889, 722, 722,
        556, 722, 667, 556, 611, 722, 722, 944, 722, 722, 611, 333, 278, 333, 469, 500,
        333, 444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500, 278, 778, 500, 500,
        500, 500, 333, 389, 278, 500, 500, 722, 500, 500, 444, 480, 200, 480, 541, 350,
        500, 350, 333, 500, 444, 1000, 500, 500, 333, 1000, 556, 333, 889, 350, 611, 350,
        350, 333, 333, 444, 444, 350, 500, 1000, 333, 980, 389, 333, 722, 350, 444, 722,
        250, 333, 500, 500, 500, 500, 200, 500, 333, 760, 276, 500, 564, 333, 760, 333,
        400, 564, 300, 300, 333, 500, 453, 250, 333, 300, 310, 500, 750, 750, 750, 444,
        722, 722, 722, 722, 722, 722, 889, 667, 611, 611, 611, 611, 333, 333, 333, 333,
        722, 722, 722, 722, 722, 722, 722, 564, 722, 722, 722, 722, 722, 722, 556, 500,
        444, 444, 444, 444, 444, 444, 667, 444, 444, 444, 444, 444, 278, 278, 278, 278,
        500, 500, 500, 500, 500, 500, 500, 564, 500, 500, 500, 500, 500, 500, 500, 500,
    ],
    // Times-Bold
    [
        250, 333, 555, 500, 500, 1000, 833, 278, 333, 333, 500, 570, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500, 333, 333, 570, 570, 570, 500,
        930, 722, 667, 722, 722, 667, 611, 778, 778, 389, 500, 778, 667, 944, 722, 778,
        611, 778, 722, 556, 667, 722, 722, 1000, 722, 722, 667, 333, 278, 333, 581, 500,
        333, 500, 556, 444, 556, 444, 333, 500, 556, 278, 333, 556, 278, 833, 556, 500,
        556, 556, 444, 389, 333, 556, 500, 722, 500, 500, 444, 394, 220, 394, 520, 350,
        500, 350, 333, 500, 500, 1000, 500, 500, 333, 1000, 556, 333, 1000, 350, 667, 350,
        350, 333, 333, 500, 500, 350, 500, 1000, 333, 1000, 389, 333, 722, 350, 444, 722,
        250, 333, 500, 500, 500, 500, 220, 500, 333, 747, 300, 500, 570, 333, 747, 333,
        400, 570, 300, 300, 333, 556, 540, 250, 333, 300, 330, 500, 750, 750, 750, 500,
        722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 389, 389, 389, 389,
        722, 722, 778, 778, 778, 778, 778, 570, 778, 722, 722, 722, 722, 722, 611, 556,
        500, 500, 500, 500, 500, 500, 722, 444, 444, 444, 444, 444, 278, 278, 278, 278,
        500, 556, 500, 500, 500, 500, 500, 570, 500, 556, 556, 556, 556, 500, 556, 500,
    ],
    // Times-Italic
    [
        250, 333, 420, 500, 500, 833, 778, 214, 333, 333, 500, 675, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500, 333, 333, 675, 675, 675, 500,
        920, 611, 611, 667, 722, 611, 611, 722, 722, 333, 444, 667, 556, 833, 667, 722,
        611, 722, 611, 500, 556, 722, 611, 833, 611, 556, 556, 389, 278, 389, 422, 500,
        333, 500, 500, 444, 500, 444, 278, 500, 500, 278, 278, 444, 278, 722, 500, 500,
        500, 500, 389, 389, 278, 500, 444, 667, 444, 444, 389, 400, 275, 400, 541, 350,
        500, 350, 333, 500, 556, 889, 500, 500, 333, 1000, 500, 333, 944, 350, 556, 350,
        350, 333, 333, 556, 556, 350, 500, 889, 333, 980, 389, 333, 667, 350, 389, 556,
        250, 389, 500, 500, 500, 500, 275, 500, 333, 760, 276, 500, 675, 333, 760, 333,
        400, 675, 300, 300, 333, 500, 523, 250, 333, 300, 310, 500, 750, 750, 750, 500,
        611, 611, 611, 611, 611, 611, 889, 667, 611, 611, 611, 611, 333, 333, 333, 333,
        722, 667, 722, 722, 722, 722, 722, 675, 722, 722, 722, 722, 722, 556, 611, 500,
        500, 500, 500, 500, 500, 500, 667, 444, 444, 444, 444, 444, 278, 278, 278, 278,
        500, 500, 500, 500, 500, 500, 500, 675, 500, 500, 500, 500, 500, 444, 500, 444,
    ],
    // Times-BoldItalic
    [
        250, 389, 555, 500, 500, 833, 778, 278, 333, 333, 500, 570, 250, 333, 250, 278,
        500, 500, 500, 500, 500, 500, 500, 500, 500, 500, 333, 333, 570, 570, 570, 500,
        832, 667, 667, 667, 722, 667, 667, 722, 778, 389, 500, 667, 611, 889, 722, 722,
        611, 722, 667, 556, 611, 722, 667, 889, 667, 611, 611, 333, 278, 333, 570, 500,
        333, 500, 500, 444, 500, 444, 333, 500, 556, 278, 278, 500, 278, 778, 556, 500,
        500, 500, 389, 389, 278, 556, 444, 667, 500, 444, 389, 348, 220, 348, 570, 350,
        500, 350, 333, 500, 500, 1000, 500, 500, 333, 1000, 556, 333, 944, 350, 611, 350,
        350, 333, 333, 500, 500, 350, 500, 1000, 333, 1000, 389, 333, 722, 350, 389, 611,
        250, 389, 500, 500, 500, 500, 220, 500, 333, 747, 266, 500, 606, 333, 747, 333,
        400, 570, 300, 300, 333, 576, 500, 250, 333, 300, 300, 500, 750, 750, 750, 500,
        667, 667, 667, 667, 667, 667, 944, 667, 667, 667, 667, 667, 389, 389, 389, 389,
        722, 722, 722, 722, 722, 722, 722, 570, 722, 722, 722, 722, 722, 611, 611, 500,
        500, 500, 500, 500, 500, 500, 722, 444, 444, 444, 444, 444, 278, 278, 278, 278,
        500, 556, 500, 500, 500, 500, 500, 570, 500, 556, 556, 556, 556, 444, 500, 444,
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters of Western languages are printed, and what the faces have not
    /// is a question mark, one for each letter.
    #[test]
    fn a_string_is_written_in_the_faces_encoding() {
        assert_eq!(string("Été 5€ (a\\b)"), "\\311t\\351 5\\200 \\(a\\\\b\\)");
        assert_eq!(string("日本"), "??");
        // What other programs write for letters the faces do have.
        assert_eq!(string("\u{fb01}x\u{fb03} \u{2212}0.5\u{2009}a\u{2011}b\u{200b}"), "fixffi \\2260.5 a-b");
        // A letter that is never seen is not a question mark: what joins two, or says how one looks.
        assert_eq!(string("a\u{200d}b\u{200c}\u{2060}c\u{fe0f}"), "abc");
    }

    /// Widths a reader of the faces' metrics files can check by hand, one in each
    /// row and one past the first 128 letters.
    #[test]
    fn a_letter_is_as_wide_as_its_face_says() {
        for (font, text, wide) in [
            ("normal normal Arial", "Wi", 944.0 + 222.0), ("italic normal Arial", "Wi", 944.0 + 222.0), ("normal bold Arial", "Wi", 944.0 + 278.0),
            ("normal normal Georgia", "Wi", 944.0 + 278.0), ("normal 700 Georgia", "Wi", 1000.0 + 278.0),
            ("oblique normal Georgia", "Wi", 833.0 + 278.0), ("italic bold Georgia", "Wi", 889.0 + 278.0),
            ("normal normal Courier New", "Wi", 1200.0), ("normal normal Arial", "é—", 556.0 + 1000.0), ("normal normal Arial", "日", 556.0),
            ("normal normal Arial", "\u{fb01}", 278.0 + 222.0),
        ] {
            assert_eq!(nearest(font).width(text, 1000.0), wide, "{font}: {text}");
        }
    }
}
