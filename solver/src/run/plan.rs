//! The memory plan of a run: the threads, the batch of cases solved together, and what the combinations'
//! parts may keep in memory.

use std::collections::HashMap;

use crate::combine::{self, STATIONS};
use crate::model::{Id, Model};
use crate::structure::Structure;
use crate::timing;
use crate::Error;

/// Load cases solved together in one pass over the factor.
const SOLVE_BATCH: usize = 32;

/// The set-up is already in memory when a replay asks how many combination parts it can keep.
pub(crate) fn replay_plan(options: &crate::RunOptions) -> crate::memory::Plan {
    crate::memory::Plan {
        threads: 1,
        batch: 1,
        part_allowance: crate::memory::replay_allowance(&options.memory, options.resources),
    }
}

/// Will it fit in memory? The factor's size is known now, before anything large is made (see
/// `crate::memory`). What it leaves of the free memory may hold the combinations' parts.
pub(crate) fn memory_plan(
    model: &Model,
    structure: &Structure,
    options: &crate::RunOptions,
    points: &HashMap<Id, Vec<(usize, f64)>>,
) -> Result<(crate::memory::Estimate, Option<String>), Error> {
    let n_nodes = model.nodes.len();
    let single = |c: &&crate::model::LoadCombination| combine::is_single(model, c);
    // Combinations with a maximum and a minimum nested inside each other, counting itself.
    fn levels(model: &Model, c: &crate::model::LoadCombination) -> usize {
        1 + c
            .items
            .iter()
            .filter_map(|it| it.combo.as_ref())
            .filter_map(|id| model.load_combinations.iter().find(|x| &x.id == id))
            .filter(|sub| !combine::is_single(model, sub))
            .map(|sub| levels(model, sub))
            .max()
            .unwrap_or(0)
    }
    let sizes = crate::memory::Sizes {
        equations: structure.map.n_eq,
        joints: n_nodes,
        frames: structure.frames.len(),
        shells: structure.shells.len(),
        corners: structure.shells.iter().map(|sh| sh.nodes.len()).sum(),
        stations: STATIONS,
        factor_entries: structure.map.pattern.factor_entries(),
        work: 0,
        batch: 0,
        modes: model.modal.as_ref().map_or(0, |mc| mc.modes),
        levels: model
            .load_combinations
            .iter()
            .filter(|c| !single(c))
            .map(|c| levels(model, c))
            .max()
            .unwrap_or(0),
        layouts: 0,
        parts: 0,
        matrix_entries: structure.map.pattern.entries(),
    };
    let (layouts, parts) = combine::stored_parts(model, points);
    let sizes = crate::memory::Sizes {
        layouts,
        parts,
        ..sizes
    };
    let cases = model.load_cases.len() + model.load_combinations.iter().filter(single).count();
    let estimate = crate::memory::with_factor(
        crate::memory::plan_with(
            &sizes,
            |t| structure.map.pattern.work_bytes(t),
            options.resources.threads(),
            SOLVE_BATCH.min(cases),
            structure.map.n_eq,
            options.resources.available(),
            &options.memory,
        )?,
        structure.map.pattern.operations(),
        structure.map.pattern.supernodes().1,
    );
    timing::note(|| estimate.describe_with(&options.memory));
    let note = estimate.note();
    Ok((estimate, note))
}
