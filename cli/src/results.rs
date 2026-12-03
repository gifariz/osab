use std::path::PathBuf;

use crate::USAGE;

/// `osab results <folder> list | get | make | delete-derived`.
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
            }
        }
        "get" => {
            let id = case.ok_or("get: --case is needed")?;
            let k = kind.ok_or("get: --kind is needed")?;
            let i = stored
                .entry(&id, step.as_deref())
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            let mut v = folder::get(&mut stored, i, k)?;
            v["id"] = serde_json::json!(id);
            if let Some(s) = &stored.cases()[i].step {
                v["step"] = s.clone();
            }
            let text = serde_json::to_string(&v).expect("json");
            match output {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?
                }
                None => println!("{text}"),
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
        "delete-derived" => {
            stored.delete_derived()?;
            println!("{}: stored kinds but primary deleted", dir.display());
        }
        _ => return Err(USAGE.to_string()),
    }
    Ok(())
}
