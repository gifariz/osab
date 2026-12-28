use std::collections::HashMap;

use osab_solver::later::{Kind, Replay};
use serde_json::{json, Value};

use super::{kind_name, Stored};
use crate::{Mesher, Session};

/// A kind of every case of the folder (`osab results make --cases all`): what [`make`] makes for the cases
/// that do not have it yet, load cases, combinations with a maximum and a minimum and spectrum cases alike
/// (a cracked case's are its run's, all stored).
pub fn make_all(stored: &mut Stored, kind: Kind) -> Result<usize, String> {
    let cases: Vec<usize> = (0..stored.cases().len()).collect();
    make(stored, &cases, kind)
}

/// Works out a kind of the given cases that is not stored yet and stores it: from their displacements, or,
/// when one is worked out from its parts (a combination with a maximum and a minimum, a spectrum case), by a
/// replay of the run that stores every case without it. Returns how many were made.
pub fn make(stored: &mut Stored, cases: &[usize], kind: Kind) -> Result<usize, String> {
    make_with_mesher(&osab_mesh::StandardMesher, stored, cases, kind)
}

/// Works out missing results using the mesher that made the run's analysis model.
pub fn make_with_mesher(
    mesher: &dyn Mesher,
    stored: &mut Stored,
    cases: &[usize],
    kind: Kind,
) -> Result<usize, String> {
    let todo: Vec<usize> = cases
        .iter()
        .copied()
        .filter(|&k| !stored.stored(k, kind))
        .collect();
    if todo.is_empty() {
        return Ok(0);
    }
    if let Some(&k) = todo.iter().find(|&&k| {
        let entry = &stored.cases()[k];
        !(entry.keeps(kind_name(kind)) || (kind == Kind::Primary && entry.keeps("components")))
    }) {
        return Err(format!(
            "case {}: {} was not selected in output.envelopes",
            stored.cases()[k].name(),
            kind_name(kind)
        ));
    }
    // A cracked case's kinds are made by its run (with its cracked stiffness) and all stored: one missing was
    // lost (its block cut short or its index line gone), and its displacements with the model's stiffness would
    // give other numbers.
    if let Some(&k) = todo.iter().find(|&&k| stored.cases()[k].made_by_run()) {
        return Err(format!(
            "case {}: its stored {} are missing (the folder is damaged); {}: run the analysis again",
            stored.cases()[k].name(),
            kind_name(kind),
            stored.cases()[k].made_by_run_only()
        ));
    }
    if todo
        .iter()
        .any(|&k| !stored.cases()[k].from_displacements())
    {
        return replay_kind(mesher, stored, kind);
    }
    let model = stored.run_model()?;
    let pdelta = stored.run_state()?;
    let mut made = 0;
    let mut failed: Option<String> = None;
    Session::with_mesher(mesher, &model, pdelta.as_ref(), &mut |session| {
        for &k in &todo {
            let u = match stored.displacements(k) {
                Ok(u) => u,
                Err(e) => {
                    failed = Some(e);
                    return Ok(());
                }
            };
            let id = stored.cases()[k].run_id();
            let c = session.derive(&id, kind, &u)?;
            if let Err(e) = stored.put(k, kind, &c) {
                failed = Some(e);
                return Ok(());
            }
            made += 1;
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    match failed {
        Some(e) => Err(e),
        None => Ok(made),
    }
}

/// Makes a kind of every case again in the run's order (`crate::replay`): combinations with a maximum
/// and a minimum and spectrum cases need their parts' or modes' values. Stores it for every case that has
/// none yet; returns how many.
fn replay_kind(mesher: &dyn Mesher, stored: &mut Stored, kind: Kind) -> Result<usize, String> {
    let model = stored.run_model()?;
    let pdelta = stored.run_state()?;
    let modes = stored.mode_states()?;
    let other_modes = stored.other_mode_states()?;
    let torques = stored.torques()?;
    // A second reader for the displacements while the first stores.
    let reader = Stored::open(stored.dir())?;
    let numbers: HashMap<String, usize> = reader
        .cases()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.from_displacements())
        .map(|(i, c)| (c.run_id().0, i))
        .collect();
    let displacements = |id: &osab_solver::Id| -> Result<Vec<f64>, osab_solver::Error> {
        match numbers.get(&id.0) {
            Some(&k) => reader.displacements(k),
            // Its own results are its run's; a replay asks for its end for the cases that continue it.
            None if end_entry(&reader, &id.0).is_some() => reader.end_displacements(&id.0),
            None => Err(format!("{id}: no stored displacements")),
        }
        .map_err(osab_solver::Error::Invalid)
    };
    let replay = Replay {
        kind,
        state: pdelta.as_ref(),
        modes: &modes,
        other_modes: &other_modes,
        torques: &torques,
        displacements: &displacements,
    };
    // Each entry by its case and step: a folder a run added to lists its kept cases first, then the cases
    // run then, so the replay's order (the run's) need not be the folder's.
    let places: HashMap<(String, Option<Value>), usize> = stored
        .cases()
        .iter()
        .enumerate()
        .map(|(k, c)| ((c.id.clone(), c.step.clone()), k))
        .collect();
    let mut made = 0;
    crate::replay_with(mesher, &model, replay, &mut |c| {
        let Some(&k) = places.get(&(c.id.0.clone(), c.step.map(|s| json!(s)))) else {
            // A case with steps comes as one result here; its maximum and minimum are its run's.
            if end_entry(&reader, &c.id.0).is_some() {
                return Ok(());
            }
            return Err(osab_solver::Error::Invalid(format!(
                "the replay made {}, which the run did not make",
                c.id
            )));
        };
        let entry = &stored.cases()[k];
        // A cracked case's kinds are its run's (with its cracked stiffness), never the replay's.
        if !entry.made_by_run() && !stored.stored(k, kind) {
            stored
                .put(k, kind, &c)
                .map_err(osab_solver::Error::Invalid)?;
            made += 1;
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    Ok(made)
}

/// The first entry of a case with steps.
fn end_entry(reader: &Stored, id: &str) -> Option<usize> {
    let of = |c: &super::CaseEntry| c.id == id && c.steps.is_some();
    reader.cases().iter().position(of)
}

/// A kind of a case: stored, or worked out, stored and returned. With `primary`, the displacements are
/// added (as the case's `displacements`, by joint). A derived kind whose stored block cannot be read
/// (damaged on disk) is made again, once ([`Stored::readable_block`]); `primary` and a cracked case's
/// kinds cannot be (their run made them).
pub fn get(stored: &mut Stored, case: usize, kind: Kind) -> Result<Value, String> {
    get_with_mesher(&osab_mesh::StandardMesher, stored, case, kind)
}

/// Reads a stored kind, recovering it with the run's mesher when needed.
pub fn get_with_mesher(
    mesher: &dyn Mesher,
    stored: &mut Stored,
    case: usize,
    kind: Kind,
) -> Result<Value, String> {
    let mut v = match stored.readable_block(case, kind)? {
        Some(v) => v,
        None => {
            make_with_mesher(mesher, stored, &[case], kind)?;
            stored
                .block(case, kind)?
                .ok_or_else(|| format!("{}: not stored", kind_name(kind)))?
        }
    };
    if kind == Kind::Primary && stored.cases()[case].keeps("primary") {
        let u = stored.displacements(case)?;
        let ids = stored.joint_ids()?;
        let d: Vec<Value> = ids
            .iter()
            .zip(u.as_chunks::<6>().0)
            .map(|(id, x)| {
                json!({"node": id, "ux": x[0], "uy": x[1], "uz": x[2], "rx": x[3], "ry": x[4], "rz": x[5]})
            })
            .collect();
        v["displacements"] = Value::Array(d);
    }
    Ok(v)
}
