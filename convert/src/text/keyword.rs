//! ETABS keyword files (`.e2k`, `.$et`): `$ SECTION` lines, then records `KEYWORD token token ...`.
//!
//! Tokens are quoted text (may hold spaces, may be empty or one space), bare words and numbers. A closing
//! quote may touch the next token (`RELEASE "PI"LENGTHOFFI 250`): the reader splits there. Numbers keep the
//! text as written, so a file read and written again has the same digits. The `LOG` section is free text and
//! is kept line by line. Nothing is dropped: every non-blank line becomes a section, a record, a free-text
//! line or a [`BadLine`].

use super::{is_number, BadLine};

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    /// Was in double quotes.
    Text(String),
    /// A bare word: a keyword, a key or an unquoted option value.
    Word(String),
    /// A number, as written.
    Number(String),
}

impl Token {
    /// The token's text (without quotes).
    pub fn as_str(&self) -> &str {
        match self {
            Token::Text(s) | Token::Word(s) | Token::Number(s) => s,
        }
    }

    /// The value of a number token.
    pub fn number(&self) -> Option<f64> {
        match self {
            Token::Number(s) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn is_word(&self) -> bool {
        matches!(self, Token::Word(_))
    }

    fn write(&self, out: &mut String) {
        match self {
            Token::Text(s) => {
                out.push('"');
                out.push_str(s);
                out.push('"');
            }
            Token::Word(s) | Token::Number(s) => out.push_str(s),
        }
    }
}

/// One line of a section: its keyword and the tokens after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// Line number in the file (1-based); 0 for records made by a writer.
    pub line: usize,
    pub keyword: String,
    pub tokens: Vec<Token>,
}

impl Record {
    pub fn new(keyword: &str, tokens: Vec<Token>) -> Record {
        Record {
            line: 0,
            keyword: keyword.to_string(),
            tokens,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub line: usize,
    /// The name after `$ `, trimmed.
    pub name: String,
    pub records: Vec<Record>,
    /// Free-text lines (the `LOG` section), as written.
    pub free_text: Vec<String>,
}

impl Section {
    pub fn new(name: &str) -> Section {
        Section {
            line: 0,
            name: name.to_string(),
            records: Vec::new(),
            free_text: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeywordFile {
    /// The first line `$ File ... saved ...`, without the `$ `.
    pub header: Option<String>,
    pub sections: Vec<Section>,
    pub bad_lines: Vec<BadLine>,
}

impl KeywordFile {
    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }
}

/// Sections whose lines are free text, not records.
const FREE_TEXT: [&str; 1] = ["LOG"];

/// Splits one record line into tokens.
pub fn tokenize(line: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some(&(i, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let start = i + 1;
            let mut end = None;
            for (j, d) in chars.by_ref() {
                if d == '"' {
                    end = Some(j);
                    break;
                }
            }
            let end = end.ok_or_else(|| "a quote is not closed".to_string())?;
            tokens.push(Token::Text(line[start..end].to_string()));
            continue;
        }
        let start = i;
        let mut end = line.len();
        while let Some(&(j, d)) = chars.peek() {
            if d.is_whitespace() || d == '"' {
                end = j;
                break;
            }
            chars.next();
        }
        let word = &line[start..end];
        tokens.push(if is_number(word) {
            Token::Number(word.to_string())
        } else {
            Token::Word(word.to_string())
        });
    }
    Ok(tokens)
}

/// Reads a keyword file. Never fails: lines it cannot read are in `bad_lines`.
pub fn parse(text: &str) -> KeywordFile {
    let mut file = KeywordFile::default();
    for (n, raw) in text.lines().enumerate() {
        let line = n + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = raw.strip_prefix('$') {
            let name = rest.trim();
            if file.sections.is_empty() && file.header.is_none() && name.starts_with("File ") {
                file.header = Some(name.to_string());
                continue;
            }
            file.sections.push(Section {
                line,
                name: name.to_string(),
                records: Vec::new(),
                free_text: Vec::new(),
            });
            continue;
        }
        let Some(section) = file.sections.last_mut() else {
            file.bad_lines.push(BadLine {
                line,
                text: raw.to_string(),
                message: "a line before the first section".to_string(),
            });
            continue;
        };
        if FREE_TEXT.contains(&section.name.as_str()) {
            section.free_text.push(raw.to_string());
            continue;
        }
        match tokenize(trimmed) {
            Ok(tokens) => match tokens.split_first() {
                Some((Token::Word(k), rest)) => section.records.push(Record {
                    line,
                    keyword: k.clone(),
                    tokens: rest.to_vec(),
                }),
                _ => file.bad_lines.push(BadLine {
                    line,
                    text: raw.to_string(),
                    message: "a record must start with a keyword".to_string(),
                }),
            },
            Err(message) => file.bad_lines.push(BadLine {
                line,
                text: raw.to_string(),
                message,
            }),
        }
    }
    file
}

/// Writes a keyword file in the programs' layout: the header, then each section with its records indented
/// by two spaces, a blank line between sections.
pub fn write(file: &KeywordFile) -> String {
    let mut out = String::new();
    if let Some(h) = &file.header {
        out.push_str("$ ");
        out.push_str(h);
        out.push_str("\n\n");
    }
    for (i, s) in file.sections.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str("$ ");
        out.push_str(&s.name);
        out.push('\n');
        for r in &s.records {
            out.push_str("  ");
            out.push_str(&r.keyword);
            for t in &r.tokens {
                out.push_str("  ");
                t.write(&mut out);
            }
            out.push('\n');
        }
        for l in &s.free_text {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Token {
        Token::Word(s.into())
    }
    fn t(s: &str) -> Token {
        Token::Text(s.into())
    }
    fn n(s: &str) -> Token {
        Token::Number(s.into())
    }

    #[test]
    fn tokens() {
        assert_eq!(
            tokenize(r#"LINEASSIGN  "B1"  "L1"  SECTION "S_BEAM"  RELEASE "PI"LENGTHOFFI 250 RIGIDZONE 0.5"#).unwrap(),
            vec![w("LINEASSIGN"), t("B1"), t("L1"), w("SECTION"), t("S_BEAM"), w("RELEASE"), t("PI"), w("LENGTHOFFI"), n("250"), w("RIGIDZONE"), n("0.5")]
        );
        assert_eq!(
            tokenize(r#"POINTASSIGN  "4"  "Story1"  SPRINGPROP " "  DIAPH "D1""#).unwrap(),
            vec![
                w("POINTASSIGN"),
                t("4"),
                t("Story1"),
                w("SPRINGPROP"),
                t(" "),
                w("DIAPH"),
                t("D1")
            ]
        );
        assert_eq!(
            tokenize(r#"MATERIAL  "A"  WEIGHTPERVOLUME 7.6972865E-05 X "" Y -3"#).unwrap(),
            vec![
                w("MATERIAL"),
                t("A"),
                w("WEIGHTPERVOLUME"),
                n("7.6972865E-05"),
                w("X"),
                t(""),
                w("Y"),
                n("-3")
            ]
        );
        assert_eq!(
            tokenize(r#"DIAPHRAGM "D1"    TYPE RIGID"#).unwrap(),
            vec![w("DIAPHRAGM"), t("D1"), w("TYPE"), w("RIGID")]
        );
        assert!(tokenize(r#"STORY "L1  HEIGHT 3"#).is_err());
    }

    #[test]
    fn sections_header_log_and_bad_lines() {
        let text = "$ File C:\\x\\m.$et saved 1/1/2026\n\n$ PROGRAM INFORMATION\n  PROGRAM  \"ETABS\"  VERSION \"23.3.1\"  \n\n$ PIER/SPANDREL NAMES \n  PIERNAME  \"P1\"\n  \"oops\"\n  STORY \"x\n$ LOG\n  STARTCOMMENTS  \nfree text here\n  END\n$ END OF MODEL FILE\n";
        let f = parse(text);
        assert_eq!(
            f.header.as_deref(),
            Some("File C:\\x\\m.$et saved 1/1/2026")
        );
        let names: Vec<&str> = f.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "PROGRAM INFORMATION",
                "PIER/SPANDREL NAMES",
                "LOG",
                "END OF MODEL FILE"
            ]
        );
        assert_eq!(f.sections[0].records[0].line, 4);
        assert_eq!(
            f.sections[0].records[0].tokens,
            vec![t("ETABS"), w("VERSION"), t("23.3.1")]
        );
        assert_eq!(f.sections[2].free_text.len(), 3);
        assert_eq!(
            f.bad_lines.iter().map(|b| b.line).collect::<Vec<_>>(),
            [8, 9]
        );
        let again = parse(&write(&f));
        assert_eq!(again.sections.len(), f.sections.len());
        for (a, b) in again.sections.iter().zip(&f.sections) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.free_text, b.free_text);
            let strip = |s: &Section| {
                s.records
                    .iter()
                    .map(|r| (r.keyword.clone(), r.tokens.clone()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(strip(a), strip(b));
        }
    }
}
