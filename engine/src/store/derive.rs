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
    // A cracked case's kinds are made by its run (with its cracked stiffness) and all stored: one missing was
    // lost (its block cut short or its index line gone), and its displacements with the model's stiffness would
    // give other numbers.
    if let Some(&k) = todo.iter().find(|&&k| stored.cases()[k].cracked) {
        return Err(format!(
            "case {}: its stored {} are missing (the folder is damaged); a cracked case's results are made by its run only: run the analysis again",
            stored.cases()[k].name(),
            kind_name(kind)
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
        let k = numbers
            .get(&id.0)
            .ok_or_else(|| osab_solver::Error::Invalid(format!("{id}: no stored displacements")))?;
        reader
            .displacements(*k)
            .map_err(osab_solver::Error::Invalid)
    };
    let replay = Replay {
        kind,
        state: pdelta.as_ref(),
        modes: &modes,
        torques: &torques,
        displacements: &displacements,
    };
    let mut next = 0;
    let mut made = 0;
    crate::replay_with(mesher, &model, replay, &mut |c| {
        let k = next;
        next += 1;
        let entry = stored.cases().get(k).ok_or_else(|| {
            osab_solver::Error::Invalid("the replay made more cases than the run".into())
        })?;
        if entry.id != c.id.0 || entry.step != c.step.map(|s| json!(s)) {
            return Err(osab_solver::Error::Invalid(format!(
                "the replay made {} where the run made {}",
                c.id, entry.id
            )));
        }
        // A cracked case's kinds are its run's (with its cracked stiffness), never the replay's.
        if !entry.cracked && !stored.stored(k, kind) {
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
    if kind == Kind::Primary {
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
