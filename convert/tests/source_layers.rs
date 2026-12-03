//! SAFE source under `convert/src/safe/` may not name the ETABS modules in imports or inline paths.
//! Every Rust file in that tree is checked, skipping comments and string and character literals.
//! The single exception is SAFE export's use of ETABS's existing frame label classifier (see C1).
//! Each of its two current import sites must occur once, so the exception cannot hide new imports
//! or outlive either of its current sites.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const FRAME_PREFIX_IMPORT: &[&str] = &[
    "use",
    "crate",
    "::",
    "etabs",
    "::",
    "labels",
    "::",
    "frame_prefix",
    ";",
];
const FRAME_PREFIX_FILES: &[&str] = &["export/objects.rs", "export/prepare.rs"];

#[test]
fn safe_only_imports_the_existing_frame_prefix_from_etabs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/safe");
    let mut remaining = BTreeSet::from_iter(FRAME_PREFIX_FILES.iter().copied());
    let mut problems = Vec::new();
    check_dir(&root, &root, &mut remaining, &mut problems);
    for file in remaining {
        problems.push(format!(
            "safe/{file}: allowed import crate::etabs::labels::frame_prefix is no longer used"
        ));
    }
    problems.sort_unstable();
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

fn check_dir(root: &Path, dir: &Path, remaining: &mut BTreeSet<&str>, problems: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display())) {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            check_dir(root, &path, remaining, problems);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let file = path.strip_prefix(root).unwrap().to_str().unwrap();
            let file = file.replace('\\', "/");
            let source =
                fs::read_to_string(&path).unwrap_or_else(|err| panic!("safe/{file}: {err}"));
            check_source(&file, &source, remaining, problems);
        }
    }
}

fn check_source(
    file: &str,
    source: &str,
    remaining: &mut BTreeSet<&str>,
    problems: &mut Vec<String>,
) {
    let tokens = tokens(source);
    let words: Vec<_> = tokens.iter().map(|&(word, _)| word).collect();
    let mut use_start = None;
    for (index, &word) in words.iter().enumerate() {
        let next = words.get(index + 1).copied();
        let before = &words[..index];
        match word {
            // A `use` tree begins with a path, an absolute prefix or a group.
            "use" if next.is_some_and(|word| word_len(word) != 0 || matches!(word, "::" | "{")) => {
                use_start = Some(index)
            }
            ";" => use_start = None,
            "etabs"
                if next == Some("::")
                    || before.ends_with(&["crate", "::"])
                    || before.ends_with(&["super", "::"])
                    || (use_start.is_some() && !before.ends_with(&["as"])) =>
            {
                if use_start.is_some_and(|start| {
                    words[start..].starts_with(FRAME_PREFIX_IMPORT) && index == start + 3
                }) && remaining.remove(file)
                {
                    continue;
                }
                let line = source[..tokens[index].1].matches('\n').count() + 1;
                let code = source.lines().nth(line - 1).unwrap().trim();
                problems.push(format!("safe/{file}:{line}: forbidden ETABS path: {code}"));
            }
            _ => {}
        }
    }
}

/// The tokens relevant to paths and `use` trees, with their byte offsets in the source.
fn tokens(source: &str) -> Vec<(&str, usize)> {
    let mut tokens = Vec::new();
    let mut rest = source;
    loop {
        rest = rest.trim_start();
        let Some(first) = rest.chars().next() else {
            break;
        };
        if let Some(body) = rest.strip_prefix("//") {
            rest = body.split_once('\n').map_or("", |(_, tail)| tail);
            continue;
        }
        if let Some(body) = rest.strip_prefix("/*") {
            rest = after_block_comment(body);
            continue;
        }
        let offset = source.len() - rest.len();
        if let Some(tail) = after_literal(rest) {
            tokens.push(("", offset));
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("::") {
            tokens.push(("::", offset));
            rest = tail;
        } else {
            let word = rest.strip_prefix("r#").unwrap_or(rest);
            let len = word_len(word);
            let (token, tail) = if len == 0 {
                rest.split_at(first.len_utf8())
            } else {
                word.split_at(len)
            };
            tokens.push((token, offset));
            rest = tail;
        }
    }
    tokens
}

fn word_len(text: &str) -> usize {
    text.find(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .unwrap_or(text.len())
}

fn after_block_comment(mut rest: &str) -> &str {
    let mut depth = 1;
    while let Some(i) = rest.find(['/', '*']) {
        if let Some(tail) = rest[i..].strip_prefix("*/") {
            depth -= 1;
            if depth == 0 {
                return tail;
            }
            rest = tail;
        } else if let Some(tail) = rest[i..].strip_prefix("/*") {
            depth += 1;
            rest = tail;
        } else {
            rest = &rest[i + 1..];
        }
    }
    ""
}

fn after_literal(text: &str) -> Option<&str> {
    // Byte and C string prefixes have the same quoting rules.
    let text = text.strip_prefix(['b', 'c']).unwrap_or(text);
    if let Some(raw) = text.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        let body = raw[hashes..].strip_prefix('"')?;
        let end = format!("\"{}", &raw[..hashes]);
        return Some(body.split_once(&end).map_or("", |(_, tail)| tail));
    }
    if let Some(body) = text.strip_prefix('"') {
        let mut escaped = false;
        for (i, ch) in body.char_indices() {
            if !escaped && ch == '"' {
                return Some(&body[i + 1..]);
            }
            escaped = !escaped && ch == '\\';
        }
        return Some("");
    }
    // A lifetime has no closing quote immediately after its first character.
    let body = text.strip_prefix('\'')?;
    if let Some(escape) = body.strip_prefix('\\') {
        let len = escape.chars().next()?.len_utf8();
        return escape[len..].split_once('\'').map(|(_, tail)| tail);
    }
    body[body.chars().next()?.len_utf8()..].strip_prefix('\'')
}
