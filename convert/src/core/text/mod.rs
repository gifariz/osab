//! The two text layouts, format only (no structural meaning): ETABS keyword files and SAFE table files.

pub mod keyword;
pub mod table;

/// A line the reader could not read (an unterminated quote, a record before any section, ...). The importer
/// lists each one as an unknown and goes on.
#[derive(Debug, Clone, PartialEq)]
pub struct BadLine {
    pub line: usize,
    pub text: String,
    pub message: String,
}

/// How the file's bytes were decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    /// Not valid UTF-8: read as Windows-1252 (the programs write names in the PC's code page).
    Windows1252,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Windows1252 => "Windows-1252",
        }
    }
}

/// Decodes a text model: UTF-8 (a byte order mark is dropped), else Windows-1252.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), Encoding::Utf8),
        Err(_) => (
            bytes.iter().map(|&b| cp1252(b)).collect(),
            Encoding::Windows1252,
        ),
    }
}

/// One Windows-1252 byte as a character (0x80-0x9F hold the typographic characters; the rest equal Latin-1).
fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}',
        '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}',
        '\u{178}',
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// True when `s` is a number as the programs write them: an optional sign, digits with an optional point,
/// an optional exponent (`1`, `-0.5`, `.25`, `7.6972865E-05`). Words such as `E5`, `inf` or `NaN` are not.
pub fn is_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let start = i;
    let mut digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 || i == start {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp {
            return false;
        }
    }
    i == b.len()
}

/// A number written for a text model: the shortest text that reads back as the same value.
pub fn format_number(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let a = v.abs();
    if (1e-5..1e15).contains(&a) {
        format!("{v}")
    } else {
        format!("{v:E}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for s in [
            "1",
            "-0.5",
            ".25",
            "7.6972865E-05",
            "1E-09",
            "+3",
            "12.",
            "0",
        ] {
            assert!(is_number(s), "{s}");
        }
        for s in [
            "E5", "inf", "NaN", "-", ".", "1E", "1e+", "1.2.3", "12a", "PI",
        ] {
            assert!(!is_number(s), "{s}");
        }
    }

    #[test]
    fn written_numbers_read_back() {
        for v in [
            0.0,
            1.0,
            -0.5,
            3000.0,
            7.6972865e-5,
            1e-9,
            2.5e20,
            0.1 + 0.2,
            1.0 / 3.0,
        ] {
            let s = format_number(v);
            assert!(is_number(&s), "{s}");
            assert_eq!(s.parse::<f64>().unwrap(), v, "{s}");
        }
    }

    #[test]
    fn decoding() {
        assert_eq!(
            decode(b"\xEF\xBB\xBFabc"),
            ("abc".to_string(), Encoding::Utf8)
        );
        let (s, e) = decode(b"caf\xE9 \x80");
        assert_eq!(e, Encoding::Windows1252);
        assert_eq!(s, "caf\u{e9} \u{20ac}");
    }
}
