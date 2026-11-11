//! Digits, for labelling points and curves with their numbers. Three pixels wide
//! and five tall, because nothing larger is needed and no font file is.

/// Rows from the top; the three low bits of each row are the pixels, left to right.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

const MINUS: [u8; 5] = [0b000, 0b000, 0b111, 0b000, 0b000];

/// Width and height of a glyph, and the gap between two.
pub const GLYPH_W: usize = 3;
pub const GLYPH_H: usize = 5;
pub const GAP: usize = 1;

/// The rows of a character, if the font has it.
pub fn glyph(c: char) -> Option<[u8; 5]> {
    match c {
        '0'..='9' => Some(DIGITS[c as usize - '0' as usize]),
        '-' => Some(MINUS),
        _ => None,
    }
}

/// How wide a text is, in glyph pixels.
pub fn text_width(text: &str) -> usize {
    let n = text.chars().filter(|c| glyph(*c).is_some()).count();
    if n == 0 {
        0
    } else {
        n * GLYPH_W + (n - 1) * GAP
    }
}
