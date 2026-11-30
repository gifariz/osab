//! Helpers shared by the converter's tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use osab_convert::{import_bytes, ImportOptions, Imported};
use osab_solver::Model;
use serde_json::{Map, Value};

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn fixtures() -> PathBuf {
    crate_dir().join("tests").join("fixtures")
}

pub fn repo() -> PathBuf {
    crate_dir()
        .parent()
        .expect("the crate sits in the repository")
        .to_path_buf()
}

/// Repository files under `dir` (recursively) with one of these extensions (`$et`, `e2k`, ...), sorted: those
/// git tracks or would add (not ignored), so files that lie in a local folder (`checks/.csi`, a reference run's
/// work folder) do not change what a test reads. Without git, every file under `dir`. A new file counts as soon as
/// it is there: a private text (a real project's model) must never lie un-ignored under `tests/` or `checks/`.
pub fn files_with(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let has_ext = |p: &Path| {
        p.extension()
            .map(|x| extensions.iter().any(|e| x.eq_ignore_ascii_case(e)))
            .unwrap_or(false)
    };
    let listed = std::process::Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .arg(dir)
        .current_dir(repo())
        .output()
        .ok()
        .filter(|o| o.status.success());
    if let Some(o) = listed {
        let mut out: Vec<PathBuf> = o
            .stdout
            .split(|b| *b == 0)
            .filter(|f| !f.is_empty())
            .map(|f| repo().join(String::from_utf8_lossy(f).as_ref()))
            .filter(|p| has_ext(p) && p.exists())
            .collect();
        out.sort();
        out.dedup();
        return out;
    }
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name != "target" && name != "node_modules" && name != ".csi" {
                    stack.push(p);
                }
            } else if has_ext(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Imports a fixture; panics with the path on an error.
pub fn import_file(path: &Path) -> Imported {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    import_bytes(&bytes, &ImportOptions::default())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Numbers to 12 significant digits, arrays of objects with an `id` sorted by it.
pub fn normalize(v: Value) -> Value {
    match v {
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(0.0);
            let r = if x == 0.0 {
                0.0
            } else {
                format!("{x:.11e}").parse::<f64>().unwrap()
            };
            serde_json::Number::from_f64(r)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        }
        Value::Array(a) => {
            let mut a: Vec<Value> = a.into_iter().map(normalize).collect();
            if a.iter()
                .all(|x| x.get("id").and_then(Value::as_str).is_some())
            {
                a.sort_by(|x, y| x["id"].as_str().cmp(&y["id"].as_str()));
            }
            Value::Array(a)
        }
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, normalize(v))).collect()),
        other => other,
    }
}

/// The model's top-level parts named in `keys` (except `version`), normalized.
pub fn part(model: &Model, keys: &[&str]) -> Value {
    let v = normalize(serde_json::to_value(model).unwrap());
    let mut out = Map::new();
    for k in keys.iter().filter(|k| **k != "version") {
        if let Some(x) = v.get(*k) {
            out.insert(k.to_string(), x.clone());
        }
    }
    Value::Object(out)
}

/// `actual` holds everything in `expected`: the same keys with matching values (numbers to 1e-9
/// relative), arrays of the same length matching item by item.
pub fn contains(actual: &Value, expected: &Value, path: &str) -> Result<(), String> {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            for (k, ev) in e {
                let av = a.get(k).ok_or_else(|| format!("{path}.{k}: missing"))?;
                contains(av, ev, &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(e)) => {
            if a.len() != e.len() {
                return Err(format!("{path}: {} items, expected {}", a.len(), e.len()));
            }
            for (i, (av, ev)) in a.iter().zip(e).enumerate() {
                contains(av, ev, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
            if (a - e).abs() <= 1e-9 * e.abs().max(1e-12) {
                Ok(())
            } else {
                Err(format!("{path}: {a}, expected {e}"))
            }
        }
        (a, e) if a == e => Ok(()),
        (a, e) => Err(format!("{path}: {a}, expected {e}")),
    }
}
