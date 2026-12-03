//! SAFE table files (`.f2k`, `.$sf`): `TABLE:  "NAME"` lines, then rows of `Field=Value` pairs.
//!
//! A field name or value holding spaces is quoted (`"Unique Name"=1`, `CurrUnits="lb, in, F"`); a row
//! ending in ` _` continues on the next line; `END TABLE DATA` ends the data. The first line names the file
//! and when it was saved. Nothing is dropped: every non-blank line is part of a table, a row or a
//! [`BadLine`].

use super::BadLine;

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Line number of the row's first line (1-based); 0 for rows made by a writer.
    pub line: usize,
    pub fields: Vec<Field>,
}

impl Row {
    pub fn new(fields: &[(&str, &str)]) -> Row {
        Row {
            line: 0,
            fields: fields
                .iter()
                .map(|(n, v)| Field {
                    name: n.to_string(),
                    value: v.to_string(),
                })
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.value.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub line: usize,
    pub name: String,
    pub rows: Vec<Row>,
}

impl Table {
    pub fn new(name: &str) -> Table {
        Table {
            line: 0,
            name: name.to_string(),
            rows: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableFile {
    /// The first line (`File ... was saved on ...`).
    pub header: Option<String>,
    pub tables: Vec<Table>,
    /// `END TABLE DATA` was found.
    pub end: bool,
    pub bad_lines: Vec<BadLine>,
}

impl TableFile {
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|t| t.name == name)
    }
}

/// Splits a row into its fields.
pub fn split_row(text: &str) -> Result<Vec<Field>, String> {
    let mut fields = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (name, after) = take(rest, true)?;
        let after = after
            .strip_prefix('=')
            .ok_or_else(|| format!("no '=' after the field name {name}"))?;
        let (value, after) = take(after, false)?;
        fields.push(Field { name, value });
        rest = after.trim_start();
    }
    Ok(fields)
}

/// Reads a name (up to '=') or a value (up to a space), quoted or not; returns it and the rest.
fn take(s: &str, name: bool) -> Result<(String, &str), String> {
    if let Some(q) = s.strip_prefix('"') {
        let end = q
            .find('"')
            .ok_or_else(|| "a quote is not closed".to_string())?;
        return Ok((q[..end].to_string(), &q[end + 1..]));
    }
    let end = s
        .find(|c: char| {
            if name {
                c == '=' || c.is_whitespace()
            } else {
                c.is_whitespace()
            }
        })
        .unwrap_or(s.len());
    if name && end == 0 {
        return Err("a field without a name".to_string());
    }
    Ok((s[..end].to_string(), &s[end..]))
}

/// Reads a table file. Never fails: lines it cannot read are in `bad_lines`.
pub fn parse(text: &str) -> TableFile {
    let mut file = TableFile::default();
    let mut pending: Option<(usize, String)> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = n + 1;
        let (start, mut joined) = match pending.take() {
            Some((start, mut acc)) => {
                acc.push(' ');
                acc.push_str(raw.trim());
                (start, acc)
            }
            None => (line, raw.trim().to_string()),
        };
        if let Some(stem) = joined.strip_suffix(" _") {
            joined = stem.to_string();
            pending = Some((start, joined));
            continue;
        }
        let s = joined.trim();
        if s.is_empty() {
            continue;
        }
        if file.tables.is_empty() && file.header.is_none() && s.starts_with("File ") {
            file.header = Some(s.to_string());
            continue;
        }
        if let Some(name) = s.strip_prefix("TABLE:") {
            let name = name.trim();
            let name = name
                .strip_prefix('"')
                .and_then(|n| n.strip_suffix('"'))
                .unwrap_or(name);
            file.tables.push(Table {
                line: start,
                name: name.to_string(),
                rows: Vec::new(),
            });
            continue;
        }
        if s == "END TABLE DATA" {
            file.end = true;
            continue;
        }
        let Some(table) = file.tables.last_mut() else {
            file.bad_lines.push(BadLine {
                line: start,
                text: s.to_string(),
                message: "a row before the first table".to_string(),
            });
            continue;
        };
        match split_row(s) {
            Ok(fields) => table.rows.push(Row {
                line: start,
                fields,
            }),
            Err(message) => file.bad_lines.push(BadLine {
                line: start,
                text: s.to_string(),
                message,
            }),
        }
    }
    if let Some((line, text)) = pending {
        file.bad_lines.push(BadLine {
            line,
            text,
            message: "the file ends inside a continued row".to_string(),
        });
    }
    file
}

fn quoted(s: &str, out: &mut String) {
    if s.is_empty() || s.contains(|c: char| c.is_whitespace() || c == '=' || c == '"') {
        out.push('"');
        out.push_str(s);
        out.push('"');
    } else {
        out.push_str(s);
    }
}

/// Rows longer than this are continued on the next line with ` _`, as the program does.
const ROW_WIDTH: usize = 220;

/// Writes a table file in the program's layout.
pub fn write(file: &TableFile) -> String {
    let mut out = String::new();
    if let Some(h) = &file.header {
        out.push_str(h);
        out.push_str("\n \n");
    }
    for t in &file.tables {
        out.push_str("TABLE:  \"");
        out.push_str(&t.name);
        out.push_str("\"\n");
        for r in &t.rows {
            let mut line = String::from("  ");
            for f in &r.fields {
                let mut pair = String::new();
                quoted(&f.name, &mut pair);
                pair.push('=');
                quoted(&f.value, &mut pair);
                if line.len() + 3 + pair.len() > ROW_WIDTH && !line.trim().is_empty() {
                    out.push_str(&line);
                    out.push_str(" _\n");
                    line = String::from("       ");
                }
                line.push_str("   ");
                line.push_str(&pair);
            }
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str(" \n");
    }
    if file.end {
        out.push_str("END TABLE DATA\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows() {
        let f = split_row(r#"Name=SLAB   "Modeling Type"=Shell-Thin   CurrUnits="lb, in, F"   Orthotropic?=No   Empty=   "#).unwrap();
        let pairs: Vec<(&str, &str)> = f
            .iter()
            .map(|f| (f.name.as_str(), f.value.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("Name", "SLAB"),
                ("Modeling Type", "Shell-Thin"),
                ("CurrUnits", "lb, in, F"),
                ("Orthotropic?", "No"),
                ("Empty", "")
            ]
        );
        assert!(split_row("Name SLAB").is_err());
        assert!(split_row("Name=\"SLAB").is_err());
    }

    #[test]
    fn continuation_header_end() {
        let text = "File D:\\x\\m.$sf was saved on 11/18/2026 at 7:36:16 PM\n \nTABLE:  \"SLAB PROPERTY DEFINITIONS\"\n   Name=SLAB   \"Slab Thickness\"=8 _\n        \"m22 Modifier\"=1   Color=Green\n   Name=S2   \"Slab Thickness\"=10\n \nTABLE:  \"PROGRAM CONTROL\"\n   ProgramName=SAFE   Version=23.3.2\n \nEND TABLE DATA\n";
        let f = parse(text);
        assert!(f.header.as_deref().unwrap().starts_with("File D:"));
        assert!(f.end);
        assert!(f.bad_lines.is_empty());
        let t = f.table("SLAB PROPERTY DEFINITIONS").unwrap();
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0].line, 4);
        assert_eq!(t.rows[0].get("m22 Modifier"), Some("1"));
        assert_eq!(t.rows[1].line, 6);
        let again = parse(&write(&f));
        assert_eq!(again.tables.len(), 2);
        for (a, b) in again.tables.iter().zip(&f.tables) {
            assert_eq!(a.name, b.name);
            let strip = |t: &Table| t.rows.iter().map(|r| r.fields.clone()).collect::<Vec<_>>();
            assert_eq!(strip(a), strip(b));
        }
    }

    #[test]
    fn long_rows_are_continued() {
        let mut t = Table::new("T");
        let fields: Vec<(String, String)> = (0..40)
            .map(|i| (format!("Field {i}"), format!("{i}")))
            .collect();
        let refs: Vec<(&str, &str)> = fields
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        t.rows.push(Row::new(&refs));
        let file = TableFile {
            header: None,
            tables: vec![t],
            end: true,
            bad_lines: vec![],
        };
        let text = write(&file);
        assert!(text.contains(" _\n"));
        assert!(text.lines().all(|l| l.len() <= ROW_WIDTH + 2));
        assert_eq!(parse(&text).tables[0].rows[0].fields.len(), 40);
    }
}
