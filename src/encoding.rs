//! Files that are not plain UTF-8: a byte order mark, UTF-16, and the old Windows code pages.
//! A file is saved again the way it was read.
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The code page for files that are not Unicode: true is cp1253 (Greek), false cp1252 (Western).
pub static GREEK: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Enc { #[default] Utf8, Utf8Bom, Utf16Le, Utf16Be, Cp1252, Cp1253 }

impl Enc {
    pub const ALL: [Enc; 6] = [Enc::Utf8, Enc::Utf8Bom, Enc::Utf16Le, Enc::Utf16Be, Enc::Cp1252, Enc::Cp1253];
    pub fn name(self) -> &'static str {
        match self { Enc::Utf8 => "UTF-8", Enc::Utf8Bom => "UTF-8 BOM", Enc::Utf16Le => "UTF-16 LE", Enc::Utf16Be => "UTF-16 BE", Enc::Cp1252 => "Windows-1252", Enc::Cp1253 => "Windows-1253" }
    }
}

const WESTERN: [u16; 32] = [0x20AC, 0, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0, 0x17D, 0,
    0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0, 0x17E, 0x178];

/// The character of one byte. A byte without one becomes a private character, so it is saved unchanged.
pub fn of_byte(b: u8, greek: bool) -> char {
    let c = match b {
        0..=0x7F => b as u32,
        0x80..=0x9F => {
            // cp1253 has fewer of these
            let c = WESTERN[(b - 0x80) as usize] as u32;
            if greek && matches!(b, 0x88 | 0x8A | 0x8C | 0x8E | 0x98 | 0x9A | 0x9C | 0x9E | 0x9F) { 0 } else { c }
        }
        _ if !greek => b as u32,
        0xA1 => 0x385, 0xA2 => 0x386, 0xAA => 0, 0xAF => 0x2015, 0xB4 => 0x384, 0xB8 => 0x388, 0xB9 => 0x389, 0xBA => 0x38A,
        0xBC => 0x38C, 0xBE => 0x38E, 0xBF => 0x38F, 0xD2 | 0xFF => 0,
        0xC0..=0xFE => 0x390 + (b - 0xC0) as u32,
        _ => b as u32,
    };
    char::from_u32(if c == 0 && b != 0 { 0xF700 + b as u32 } else { c }).unwrap_or('?')
}

/// None for a file that is not text.
pub fn decode(bytes: &[u8], fallback: Enc) -> Option<(String, Enc)> {
    let wide = |b: &[u8], le: bool| {
        if b.len() % 2 != 0 { return None; }
        let units = b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
        char::decode_utf16(units).collect::<Result<String, _>>().ok()
    };
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) { if let Ok(s) = std::str::from_utf8(rest) { return Some((s.into(), Enc::Utf8Bom)); } }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) { return wide(rest, true).map(|s| (s, Enc::Utf16Le)); }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) { return wide(rest, false).map(|s| (s, Enc::Utf16Be)); }
    if let Ok(s) = std::str::from_utf8(bytes) { return Some((s.into(), Enc::Utf8)); }
    if bytes.contains(&0) { return None; }
    let greek = match fallback { Enc::Cp1252 => false, Enc::Cp1253 => true, _ => GREEK.load(Relaxed) };
    Some((bytes.iter().map(|&b| of_byte(b, greek)).collect(), if greek { Enc::Cp1253 } else { Enc::Cp1252 }))
}

/// The bytes to write, or the first character that this encoding cannot hold.
pub fn encode(text: &str, enc: Enc) -> Result<Vec<u8>, char> {
    Ok(match enc {
        Enc::Utf8 => text.as_bytes().to_vec(),
        Enc::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Enc::Utf16Le => [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Enc::Utf16Be => [0xFE, 0xFF].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
        Enc::Cp1252 | Enc::Cp1253 => {
            let back: std::collections::HashMap<char, u8> = (0..=255u8).map(|b| (of_byte(b, enc == Enc::Cp1253), b)).collect();
            text.chars().map(|c| back.get(&c).copied().ok_or(c)).collect::<Result<_, _>>()?
        }
    })
}

/// The text of a file, read with the encoding it was opened with.
pub fn read(p: &Path, enc: Enc) -> io::Result<(String, Enc)> {
    decode(&std::fs::read(p)?, enc).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "This is not a text file"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_as_it_was_read() {
        let greek = [0xCA, 0xE1, 0xEB, 0xDC, b' ', 0xA2, 0x81, 0xFF];
        let (s, e) = decode(&greek, Enc::Cp1253).unwrap();
        assert!(s.starts_with("Καλά Ά"));
        assert_eq!(encode(&s, e).unwrap(), greek);
        let all: Vec<u8> = (1..=255).collect();
        for e in [Enc::Cp1252, Enc::Cp1253] { assert_eq!(encode(&decode(&all, e).unwrap().0, e).unwrap(), all); }
        for e in Enc::ALL { let bytes = encode("abc é\r\n", if e == Enc::Cp1253 { Enc::Utf8 } else { e }).unwrap(); assert_eq!(decode(&bytes, Enc::Cp1252).unwrap().0, "abc é\r\n"); }
        assert_eq!(encode("α", Enc::Cp1252), Err('α'));
        assert!(decode(&[0, 159, 1], Enc::Cp1252).is_none());
    }
}
