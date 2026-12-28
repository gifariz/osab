//! The memory plan of a run: the threads, the batch of cases solved together, and what the combinations'
//! parts may keep in memory.

use crate::combine;
use crate::model::Model;
use crate::structure::Structure;
use crate::timing;
use crate::Error;

/// Load cases solved together in one pass over the factor.
const SOLVE_BATCH: usize = 32;

/// The set-up is already in memory when a replay asks how many combination parts it can keep. A replay
/// factorizes nothing; its recovery uses the run's threads, as a run's does.
pub(crate) fn replay_plan(options: &crate::RunOptions) -> crate::memory::Plan {
    crate::memory::Plan {
        threads: options.resources.threads(),
        batch: 1,
        woodbury_limit: usize::MAX,
        history_limit: 1,
        part_allowance: crate::memory::replay_allowance(&options.memory, options.resources),
    }
}

pub(super) fn waits_for_static(model: &Model, hc: &crate::model::history::HistoryCase) -> bool {
    hc.continue_from.is_some()
        || (hc.kind == crate::model::history::HistoryType::Direct
            && hc.uses_modal()
            && match &hc.modal {
                Some(id) => model.modal_case(id),
                None => model.first_modal(),
            }
            .is_some_and(|m| m.stiffness_from.is_some()))
}

/// The widest stretch and a common upper bound per case. As in Cases::history, a
/// modal history or a dependency within a stretch ends it. The two passes never overlap.
fn histories(structure: &Structure) -> (usize, Vec<super::history_together::DirectCaseSizes>) {
    use crate::model::history::HistoryType;
    let model = structure.model;
    let mut sizes = Vec::new();
    let mut width = 0;
    for late in [false, true] {
        let mut ids = std::collections::HashSet::new();
        for case in model
            .history_cases
            .iter()
            .filter(|c| waits_for_static(model, c) == late)
        {
            if case.kind != HistoryType::Direct {
                ids.clear();
                continue;
            }
            if case
                .continue_from
                .as_ref()
                .is_some_and(|id| ids.contains(id))
            {
                ids.clear();
            }
            ids.insert(&case.id);
            width = width.max(ids.len());
            let modes = match &case.modal {
                Some(id) => model.modal_case(id),
                None => model.first_modal(),
            }
            .map_or(0, |mc| mc.modes);
            sizes.push(super::history_together::DirectCaseSizes::of(
                structure, case, modes, 0,
            ));
        }
    }
    (width, sizes)
}

/// Will it fit in memory? The factor's size is known now, before anything large is made (see
/// `crate::memory`). What it leaves of the free memory may hold the combinations' parts.
pub(crate) fn memory_plan(
    model: &Model,
    structure: &Structure,
    options: &crate::RunOptions,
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
        shells: structure.shells.len()
            + structure.simplified_walls.len()
            + structure.simplified_slabs.len(),
        corners: structure
            .shells
            .iter()
            .map(|sh| sh.nodes.len())
            .sum::<usize>()
            + 4 * structure.simplified_walls.len()
            + 4 * structure.simplified_slabs.len(),
        // Stations per frame (the mean, rounded up).
        stations: structure
            .stations
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            .div_ceil(structure.frames.len().max(1)),
        factor_entries: structure.map.pattern.factor_entries(),
        work: 0,
        batch: 0,
        // The modal cases run one after another; the modes of all of them are kept.
        modes: model.modal_cases().iter().map(|mc| mc.modes).sum(),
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
        timed: None,
        stage_ends: if model.staged_field().is_some() {
            model
                .load_cases
                .iter()
                .filter_map(Model::case_source)
                .chain(
                    model
                        .modal_cases()
                        .iter()
                        .filter_map(|m| m.stiffness_from.as_ref()),
                )
                .chain(
                    model
                        .buckling_cases
                        .iter()
                        .filter_map(|b| b.stiffness_from.as_ref()),
                )
                .chain(
                    model
                        .history_cases
                        .iter()
                        .filter_map(|h| h.continue_from.as_ref()),
                )
                .filter(|id| model.chain_has_staged(id))
                .collect::<std::collections::HashSet<_>>()
                .len()
        } else {
            0
        },
        nonlinear: model
            .load_cases
            .iter()
            .filter(|c| {
                c.nonlinear.is_some()
                    || c.stiffness_from.is_some()
                    || (!c.stiffness.is_model()
                        && model
                            .p_delta
                            .as_ref()
                            .is_some_and(|p| p.method == crate::model::PDeltaMethod::Loads))
            })
            .count()
            + model
                .modal_cases()
                .iter()
                .filter(|mc| mc.stiffness_from.is_some())
                .count(),
        first_order: crate::cases::first_order::FirstOrder::needed(model)
            || model
                .load_cases
                .iter()
                .any(crate::cases::nonlinear_static::own_p_delta),
    };
    let (layouts, parts) = combine::stored_parts(model);
    let sizes = crate::memory::Sizes {
        timed: time_storage(structure, sizes.result_values() as u64)?,
        layouts,
        parts,
        ..sizes
    };
    let cases = model.load_cases.len() + model.load_combinations.iter().filter(single).count();
    let (width, direct) = histories(structure);
    let free = options.resources.available();
    let estimate = crate::memory::with_factor(
        crate::memory::plan_with(
            &sizes,
            |t| structure.map.pattern.work_bytes(t),
            options.resources.threads(),
            SOLVE_BATCH.min(cases),
            structure.map.n_eq,
            free,
            &options.memory,
            |woodbury_limit, held| {
                use super::history_together::{
                    plan_side_by_side, DirectCaseMemory, DirectCaseSizes,
                };
                let Some(per_case) = direct
                    .iter()
                    .map(|s| {
                        DirectCaseMemory::of(&DirectCaseSizes {
                            woodbury_limit,
                            ..*s
                        })
                        .total()
                    })
                    .max()
                else {
                    return crate::memory::Histories::default();
                };
                let budget = free.map(|f| {
                    crate::memory::free_for_usable(crate::memory::usable(f).saturating_sub(held))
                });
                let plan = plan_side_by_side(
                    width,
                    per_case,
                    budget,
                    structure.resources.threads(),
                    options.history_side_by_side(),
                );
                crate::memory::Histories {
                    at_once: plan.side_by_side,
                    per_case,
                }
            },
        )?,
        structure.map.pattern.operations(),
        structure.map.pattern.supernodes().1,
    );
    timing::note(|| estimate.describe_with(&options.memory));
    let note = estimate.note();
    Ok((estimate, note))
}

/// Stage cases run one at a time. Count only the events a creeping member
/// lives through. Charge saved equilibria even in a stage with no time steps.
fn time_storage(
    structure: &Structure,
    values: u64,
) -> Result<Option<crate::memory::TimeStorage>, Error> {
    let model = structure.model;
    let mut peak = None;
    let mut bytes = 0;
    // One shared snapshot at each branch point, even across intervening static cases.
    let mut kept = 0_u64;
    for case in &model.load_cases {
        if !case.nonlinear.as_ref().is_some_and(|n| n.timed()) {
            continue;
        }
        let mut active = std::collections::HashMap::new();
        let mut creeping = 0_u64;
        let mut walls = std::collections::HashMap::new();
        let mut sections = std::collections::HashMap::new();
        let mut hidden = vec![0u64; model.areas.len()];
        for w in &structure.wall_joints {
            hidden[w.area] += 1
        }
        for e in &model.edge_constraints {
            hidden[structure.area_index[&e.area]] += 2
        }
        let mut wall_copies = 0;

        let mut item = crate::memory::TimeStorage {
            case: case.id.0.clone(),
            saved: 0,
            frame_events: 0,
            copies: 0,
        };
        // Replay the inventories to include inherited members and event arrays.
        // Only this case's saved rows occupy its results buffer.
        let mut chain = vec![case];
        while let Some(prev) = model.previous_stages(chain.last().unwrap()) {
            if chain.len() >= model.load_cases.len() {
                break;
            }
            chain.push(prev);
        }
        for source in chain.into_iter().rev() {
            let n = source.nonlinear.as_ref().unwrap();
            for stage in source.stages() {
                let parts = stage.resolve(model).map_err(Error::Invalid)?;
                let removing = parts
                    .remove
                    .iter()
                    .any(|p| !p.frames.is_empty() || !p.areas.is_empty() || !p.links.is_empty());
                for id in parts.remove.iter().flat_map(|p| &p.frames) {
                    if active.remove(id) == Some(true) {
                        creeping -= 1
                    }
                }
                for id in parts.add.iter().flat_map(|p| &p.frames) {
                    let Some(&i) = structure.element_index.get(id) else {
                        continue;
                    };
                    let f = &model.frames[i];
                    let Some(t) = model
                        .material(&f.material)
                        .and_then(|m| m.time.as_ref())
                        .filter(|t| t.active())
                    else {
                        continue;
                    };
                    if t.aging == Some(true) {
                        // The stage's view and the one before it hold every frame and its block.
                        item.copies = 2 * 3_500 * model.frames.len() as u64;
                    }
                    let creep = t.creep == Some(true);
                    active.insert(id.clone(), creep);
                    creeping += u64::from(creep);
                }
                for id in parts.remove.iter().flat_map(|p| &p.areas) {
                    walls.remove(id);
                }
                // Count in units of six numbers. Reserve hidden connections from the
                // host's entry, even if the frame that activates them arrives later.
                for (group, change) in parts.add.iter().map(|p| (p, None)).chain(
                    parts
                        .change
                        .iter()
                        .zip(&stage.change)
                        .map(|(p, c)| (p, Some(&c.section))),
                ) {
                    for id in &group.areas {
                        let ai = structure.area_index[id];
                        let a = &model.areas[ai];
                        if let Some(sec) = change {
                            sections.insert(ai, sec.clone());
                        }
                        walls.remove(id);
                        let Some(sec) = model.area_section(sections.get(&ai).unwrap_or(&a.section))
                        else {
                            continue;
                        };
                        let Some(t) = model
                            .material(sec.analysed().0)
                            .and_then(|m| m.time.as_ref())
                            .filter(|t| t.active())
                        else {
                            continue;
                        };
                        if !structure.timed_wall(ai) {
                            continue;
                        }
                        if t.aging == Some(true) {
                            wall_copies = 2
                                * (16_000
                                    * (structure.shells.len() + structure.simplified_walls.len())
                                        as u64
                                    + 3_500 * structure.wall_joints.len() as u64
                                    + 6_000 * structure.edge_ties.len() as u64)
                        }
                        walls.insert(
                            id.clone(),
                            if t.creep == Some(true) {
                                a.nodes.len() as u64 - 1 + hidden[ai]
                            } else {
                                0
                            },
                        );
                    }
                }
                let steps = if active.is_empty() && walls.is_empty() {
                    0
                } else {
                    crate::cases::staged::time_ends(stage, n).len() as u64
                };
                item.frame_events = item.frame_events.saturating_add(
                    (creeping + walls.values().sum::<u64>()).saturating_mul(1 + steps),
                );
                if source.id == case.id && n.save_stages.as_deref() == Some("each") {
                    let sub = n.stage_steps.unwrap_or(1);
                    let own = if sub > 1 && !removing && stage.change.is_empty() {
                        1 + sub as u64
                    } else {
                        1
                    };
                    item.saved = item.saved.saturating_add(own + steps);
                }
            }
        }
        if case.has_timed_follower(model) {
            kept = kept.saturating_add(item.frame_events)
        }
        item.copies += wall_copies;
        if item.bytes(values) > bytes {
            bytes = item.bytes(values);
            peak = Some(item)
        }
    }
    if let Some(item) = &mut peak {
        item.frame_events = item.frame_events.saturating_add(kept)
    }
    Ok(peak)
}
