use std::path::PathBuf;

use crate::USAGE;

/// `osab results <folder> list | get | history | make | delete-derived`.
pub(super) fn results(args: &[String]) -> Result<(), String> {
    use osab_engine::store::{self as folder, kind_name, kind_named, Stored};
    let (dir, what) = match args {
        [dir, what, ..] => (PathBuf::from(dir), what.as_str()),
        _ => return Err(USAGE.to_string()),
    };
    let mut stored = Stored::open(&dir)?;
    let mut case = None;
    let mut step: Option<String> = None;
    let mut kind = None;
    let mut cases: Option<String> = None;
    let mut output = None;
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--case" => case = Some(it.next().ok_or(USAGE)?.clone()),
            "--step" => step = Some(it.next().ok_or(USAGE)?.clone()),
            "--kind" => {
                let k = it.next().ok_or(USAGE)?;
                kind = Some(kind_named(k).ok_or_else(|| {
                    format!("--kind: unknown kind {k} (primary, frames, shells, stories, piers)")
                })?);
            }
            "--cases" => cases = Some(it.next().ok_or(USAGE)?.clone()),
            "-o" => output = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let number = |stored: &Stored, id: &str| {
        stored
            .case_number(id)
            .ok_or_else(|| format!("{}: no case {id}", dir.display()))
    };
    match what {
        "list" => {
            println!(
                "{}: {} cases, {} joints, {} modes",
                dir.display(),
                stored.cases().len(),
                stored.joints(),
                stored.modes()
            );
            for k in osab_solver::later::Kind::ALL {
                let n = (0..stored.cases().len())
                    .filter(|&c| stored.stored(c, k))
                    .count();
                println!(
                    "  {:8} stored for {n} case(s), {:.1} MB",
                    kind_name(k),
                    stored.size(k) as f64 * 1e-6
                );
            }
            for (i, c) in stored.cases().iter().enumerate() {
                let kinds: Vec<&str> = osab_solver::later::Kind::ALL
                    .into_iter()
                    .filter(|k| stored.stored(i, *k))
                    .map(kind_name)
                    .collect();
                println!("  {}: {}", c.name(), kinds.join(", "));
                if c.step.as_ref().and_then(|s| s.as_str()) == Some("max")
                    && !c.stage_names.is_empty()
                {
                    println!("    stages: {}", c.stage_names.join(", "));
                }
            }
        }
        "get" => {
            let id = case.ok_or("get: --case is needed")?;
            let k = kind.ok_or("get: --kind is needed")?;
            // Numbered snapshots live under the bounds entry. Their memory
            // components are read from the block written at that step.
            let snapshot = step
                .as_deref()
                .and_then(|x| x.parse::<u32>().ok())
                .and_then(|n| {
                    let i = stored.entry(&id, Some("max")).ok()?;
                    stored.cases()[i].steps.as_ref().map(|_| (i, n))
                });
            let mut v = if let Some((i, n)) = snapshot {
                let rows = stored.steps(i)?;
                let index = rows
                    .iter()
                    .filter(|r| r.snapshot())
                    .position(|r| r.number == n)
                    .ok_or_else(|| format!("case {id}: no snapshot at step {n}"))?;
                let mut block = stored.snapshot_block(i, index, k)?.ok_or_else(|| {
                    format!("case {id}: {} was not stored at step {n}", kind_name(k))
                })?;
                block["step"] = serde_json::json!(n);
                block
            } else {
                let i = stored
                    .entry(&id, step.as_deref())
                    .map_err(|e| format!("{}: {e}", dir.display()))?;
                let mut block = folder::get(&mut stored, i, k)?;
                if let Some(s) = &stored.cases()[i].step {
                    block["step"] = s.clone();
                }
                block
            };
            v["id"] = serde_json::json!(id);
            let text = serde_json::to_string(&v).expect("json");
            match output {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?
                }
                None => println!("{text}"),
            }
        }
        "history" => {
            // A case with steps: its step table and histories as CSV (number, level, time, then a column
            // per monitor).
            let id = case.ok_or("history: --case is needed")?;
            let i = stored
                .entry(&id, Some("max"))
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            let rows = stored.steps(i)?;
            let (columns, history) = stored.history(i)?;
            let mut text = String::from("number,level,time");
            for c in &columns {
                text.push(',');
                text.push_str(&c.monitor);
            }
            text.push('\n');
            for (k, r) in rows.iter().enumerate() {
                text.push_str(&format!("{},{:e},{:e}", r.number, r.level, r.time));
                for v in history.get(k).into_iter().flatten() {
                    text.push_str(&format!(",{v:e}"));
                }
                text.push('\n');
            }
            match output {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?
                }
                None => print!("{text}"),
            }
        }
        "make" => {
            let k = kind.ok_or("make: --kind is needed")?;
            let made = match cases.as_deref() {
                // Every case, combinations with a maximum and a minimum and spectrum cases too.
                None | Some("all") => folder::make_all(&mut stored, k)?,
                Some(ids) => {
                    let list: Vec<usize> = ids
                        .split(',')
                        .map(|id| number(&stored, id))
                        .collect::<Result<_, _>>()?;
                    folder::make(&mut stored, &list, k)?
                }
            };
            println!("{}: {made} case(s) worked out and stored", kind_name(k));
        }
        "acceptance" => {
            let acc = folder::acceptance(&mut stored)?;
            // Beside the results, which a program may read: checks without a value have not passed.
            for (check, why) in acc
                .checks
                .iter()
                .filter_map(|c| Some((&c.id, c.why.as_ref()?)))
            {
                eprintln!(
                    "note: acceptance check {check}: nothing to check: {}",
                    why.text
                );
            }
            let text = serde_json::to_string_pretty(&acc).expect("acceptance json");
            match output {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?
                }
                None => println!("{text}"),
            }
        }
        "delete-derived" => {
            stored.delete_derived()?;
            println!("{}: stored kinds but primary deleted", dir.display());
        }
        _ => return Err(USAGE.to_string()),
    }
    Ok(())
}
