//! Record files beside the model: the solver never reads a
//! file, so the time functions that name one get their values here, before the run. The results folder and the
//! fingerprints then take the model with its values in: an edited record runs its cases again.
//!
//! A function's file is looked for at (1) its path relative to the model's folder, (2) its file name alone in
//! the model's folder, (3) the copy inside the model (`values` or `points`, the copy last read), with a note.
//! None of them: the function keeps no values, and the run refuses the cases that use it; the others run.
//!
//! Reading: `skip` header lines left out, then every number in reading order, separated by spaces, tabs, commas
//! or line ends; `count` stops early. `columns` `"values"`: values at equal steps `dt`; `"time-value"`: pairs.

use std::path::{Path, PathBuf};

use osab_solver::model::history::{Columns, TimeFunction};
use osab_solver::Model;

/// Reads a model file and fills the values of its time functions that name a record file (from the file's
/// folder): the model and the notes of the reading. A model whose functions name no file is the file's model
/// as it is.
pub fn read_model(path: &Path) -> Result<(Model, Vec<String>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut model: Model = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let notes = resolve_records(&mut model, folder);
    Ok((model, notes))
}

/// Fills the values of every time function of `model` that names a record file, looked for from `folder` (the
/// model file's folder). Returns the notes: a copy used, a file not found or not read. Returns at once when no
/// function names a file.
pub fn resolve_records(model: &mut Model, folder: &Path) -> Vec<String> {
    let mut notes = Vec::new();
    if model.time_functions.iter().all(|f| f.file.is_none()) {
        return notes;
    }
    for f in &mut model.time_functions {
        let Some(file) = f.file.clone() else {
            continue;
        };
        let mut looked: Vec<PathBuf> = vec![folder.join(&file)];
        if let Some(name) = Path::new(&file).file_name() {
            let alone = folder.join(name);
            if !looked.contains(&alone) {
                looked.push(alone);
            }
        }
        let found = looked.iter().find(|p| p.is_file());
        let has_copy = !(f.values.is_empty() && f.points.is_empty());
        let where_ = || {
            looked
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(" or ")
        };
        match found.map(|p| (p, read_file(p, f))) {
            Some((_, Ok(()))) => {}
            Some((p, Err(e))) if has_copy => notes.push(format!(
                "time function {}: the record file {} could not be read ({e}): its copy inside the model is used",
                f.id,
                p.display()
            )),
            Some((p, Err(e))) => notes.push(format!(
                "Warning: time function {}: the record file {} could not be read ({e}): the cases that use it do \
                 not run",
                f.id,
                p.display()
            )),
            None if has_copy => notes.push(format!(
                "time function {}: the record file was not found at {}: its copy inside the model is used",
                f.id,
                where_()
            )),
            None => notes.push(format!(
                "Warning: time function {}: the record file was not found at {}: the cases that use it do not run",
                f.id,
                where_()
            )),
        }
    }
    notes
}

/// Reads a record file into the function's `values` (or `points`): on an error the function is left as it was.
fn read_file(path: &Path, f: &mut TimeFunction) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let numbers = read_numbers(&text, f.skip, f.count, f.columns)?;
    match f.columns {
        Some(Columns::TimeValue) => {
            let points: Vec<[f64; 2]> = numbers.chunks(2).map(|p| [p[0], p[1]]).collect();
            if points.windows(2).any(|w| w[1][0] < w[0][0]) {
                return Err("its times go back".into());
            }
            f.points = points;
            f.values.clear();
        }
        _ => {
            f.values = numbers;
            f.points.clear();
        }
    }
    Ok(())
}

/// The numbers of a record file after `skip` lines, at most `count` values (pairs for time-value columns).
pub fn read_numbers(
    text: &str,
    skip: usize,
    count: Option<usize>,
    columns: Option<Columns>,
) -> Result<Vec<f64>, String> {
    let per = if columns == Some(Columns::TimeValue) {
        2
    } else {
        1
    };
    let most = count.map(|c| c * per);
    let mut out = Vec::new();
    for (k, line) in text.lines().enumerate().skip(skip) {
        for token in line
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
        {
            if most.is_some_and(|m| out.len() >= m) {
                return Ok(out);
            }
            let v: f64 = token.parse().map_err(|_| {
                format!(
                    "line {}: \"{token}\" is not a number (numbers that touch are not read)",
                    k + 1
                )
            })?;
            if !v.is_finite() {
                return Err(format!(
                    "line {}: \"{token}\" is not a finite number",
                    k + 1
                ));
            }
            out.push(v);
        }
    }
    if out.is_empty() {
        return Err("no numbers after the header lines".into());
    }
    if out.len() % per != 0 {
        return Err("an odd count of numbers for time-value pairs".into());
    }
    Ok(out)
}
