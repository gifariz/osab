use std::fs;
use std::path::Path;

/// Whether a string has a gap of ten or more spaces inside its text. Spaces that open a string are the
/// indentation of the file it writes.
fn has_long_space_run(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut spaces = 0;
    let mut long_run = false;
    let mut text = false;
    for (i, &byte) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'"' {
                if long_run {
                    return true;
                }
                in_string = false;
            } else if byte == b'\\' {
                escaped = true;
            }
            if byte == b' ' {
                spaces += 1;
                long_run |= text && spaces >= 10;
            } else {
                spaces = 0;
                text = true;
            }
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
            break;
        } else if byte == b'"'
            && !(i > 0 && bytes[i - 1] == b'\'' && bytes.get(i + 1) == Some(&b'\''))
        {
            in_string = true;
            long_run = false;
            text = false;
            spaces = 0;
        }
    }
    false
}

fn check_file(path: &Path) {
    let text = fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    for (i, line) in text.lines().enumerate() {
        assert!(
            !has_long_space_run(line),
            "{}:{}: string literal contains ten or more consecutive spaces",
            path.display(),
            i + 1
        );
    }
}

fn check_dir(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            check_dir(&path);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            check_file(&path);
        }
    }
}

#[test]
fn converter_string_literals_have_no_long_space_runs() {
    check_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
}
