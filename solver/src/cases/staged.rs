//! Staged construction: runs a nonlinear static case stage by stage on a changing view of the
//! structure, carrying loads in place and finding one equilibrium per stage.

use std::collections::HashSet;

use crate::cases::chain::{blocks_of, GeometricElems};
use crate::cases::first_order::FirstOrder;
use crate::cases::nonlinear_static::{size_of, OwnGeometry, Static, POLICY};
use crate::cases::steps::{solve_steps, Driver, Plan, StepIterations};
use crate::dof::NDF;
use crate::loads::{case_loads, LoadContext, Loaded, LOADED_FREE};
use crate::model::{ComboType, Geometry, Id, LoadCase, LoadOn, Model, NodeLoad, DOF_NAMES};
use crate::nonlinear::Response;
use crate::nonlinear::{solve_from, Control, Factors, Outcome, Start};
use crate::numerics::resources::Resources;
use crate::numerics::sparse::{Factor, SymMatrix};
use crate::recovery::Recover;
use crate::results::{CaseResults, Saved, StageMark, Step};
use crate::structure::blocks::{assemble, Block};
use crate::structure::laws::{ComponentState, Kept, Law, PAST_C};
use crate::structure::stage::{StageBase, StageView};
use crate::structure::Structure;
use crate::time::history::{ends, History};
use crate::Error;

/// One stage load applied to the structure and still active in later stages.
#[derive(Clone)]
pub(crate) struct ActiveLoad {
    /// Element loads and Membrane-transferred loads (not filtered by joint).
    loads: LoadCase,
    /// Pattern joint loads filtered to the joints active when this load was applied.
    joints: Vec<NodeLoad>,
    /// Self-weight multiplier (scaled).
    self_weight: f64,
    /// Frame indices whose self-weight this entry carries.
    weight_frames: HashSet<usize>,
    /// Area indices whose self-weight this entry carries.
    weight_areas: HashSet<usize>,
}

/// Removes frame loads, area loads and self-weight belonging to `frames`/`areas` from every active
/// load entry (used for removed elements, and later for changed elements with `"loads": "drop"`).
pub(crate) fn drop_element_loads(
    entries: &mut [ActiveLoad],
    frames: &HashSet<Id>,
    frame_idx: &HashSet<usize>,
    areas: &HashSet<Id>,
    area_idx: &HashSet<usize>,
) {
    for e in entries {
        if !frames.is_empty() {
            e.loads
                .frame_loads
                .retain(|fl| !frames.contains(fl.frame()));
            e.weight_frames.retain(|fi| !frame_idx.contains(fi));
        }
        if !areas.is_empty() {
            e.loads.area_loads.retain(|al| !areas.contains(&al.area));
            e.weight_areas.retain(|ai| !area_idx.contains(ai));
        }
    }
}

/// Adds one active load entry (its element loads, joint loads, and filtered self-weight) to `sum`.
fn add_active(model: &Model, sum: &mut LoadCase, e: &ActiveLoad) {
    sum.frame_loads.extend(e.loads.frame_loads.iter().cloned());
    sum.area_loads.extend(e.loads.area_loads.iter().cloned());
    sum.node_loads.extend(e.loads.node_loads.iter().cloned());
    sum.wind_loads.extend(e.loads.wind_loads.iter().cloned());
    sum.seismic_loads
        .extend(e.loads.seismic_loads.iter().cloned());
    sum.auto_wind.extend(e.loads.auto_wind.iter().cloned());
    sum.node_loads.extend(e.joints.iter().cloned());
    if e.self_weight != 0.0 && (!e.weight_frames.is_empty() || !e.weight_areas.is_empty()) {
        model.add_gravity_filtered(
            sum,
            e.self_weight,
            false,
            |fi| e.weight_frames.contains(&fi),
            |ai| e.weight_areas.contains(&ai),
        );
    }
}

/// Converts a scaled [`LoadCase`] (either from an unstaged nonlinear static source or filtered
/// through [`loads_there`]) into one [`ActiveLoad`] entry whose element loads and self-weight
/// can later be dropped if elements are removed or changed with `"loads": "drop"`.
pub(crate) fn active_load_from_case(
    model: &Model,
    view: &StageView,
    case: &LoadCase,
    scale: f64,
) -> ActiveLoad {
    let mut scaled = if scale == 1.0 {
        case.clone()
    } else {
        case.scaled(scale)
    };
    let sw = scaled.self_weight;
    scaled.self_weight = 0.0;
    let joints = std::mem::take(&mut scaled.node_loads);
    let (weight_frames, weight_areas) = if sw != 0.0 {
        (
            (0..model.frames.len())
                .filter(|&fi| view.frame_present(fi))
                .collect(),
            (0..model.areas.len())
                .filter(|&ai| view.area_present(ai))
                .collect(),
        )
    } else {
        (HashSet::new(), HashSet::new())
    };
    ActiveLoad {
        loads: scaled,
        joints,
        self_weight: sw,
        weight_frames,
        weight_areas,
    }
}

pub(crate) struct Staged {
    pub end: CaseResults,
    pub u: Vec<f64>,
    /// When saving each stage, the end is the last snapshot, following these earlier ones.
    pub earlier: Vec<CaseResults>,
}

/// The state of the last finished stage (S2-C): never touched by a stage that fails.
/// Handed on whole to any case that starts from this staged case (or a nonlinear case after one).
pub(crate) struct StageEnd {
    pub clock: Option<std::sync::Arc<Clock>>,
    pub view: StageView,
    /// Total joint displacements at the end of the last finished stage (original coordinates, ties placed).
    pub u: Vec<f64>,
    /// Active load entries in place at the end (for a continuing staged case that removes/changes parts).
    pub active_loads: Vec<ActiveLoad>,
    /// Summed LoadCase of all active loads in place at the end.
    pub sum_case: LoadCase,
    /// Loaded forces of `sum_case` at the end.
    pub loaded: Loaded,
    /// Right-hand side of the active loads in place on the equations (idle equations zeroed).
    pub rhs: Vec<f64>,
    /// Committed component memory at the end.
    pub kept: Option<Kept>,
    /// Elements with geometric stiffness K(P) at the end (made once from `u - start - free`).
    pub geometric: Option<GeometricElems>,
    /// Carried blocks of `geometric`, made once.
    pub geo_blocks: Option<Vec<Block>>,
    /// Reference load magnitude (largest load in place so far).
    pub largest_load: f64,
    /// Objects ever present over the chain so far (for the "in no stage" note).
    pub ever_frames: Vec<bool>,
    pub ever_areas: Vec<bool>,
    pub ever_links: Vec<bool>,
    /// Short reason when the staged case stopped (e.g. `BUILD stopped in stage S2`).
    pub stopped: Option<String>,
    /// Model clone at the end (absent parts null, changed parts new section, absent joint masses removed).
    pub model_at_end: Model,
}

/// Initial state for a staged case continuing from an earlier staged or unstaged nonlinear static case.
pub(crate) struct StageStart {
    clock: Option<std::sync::Arc<Clock>>,
    pub view: StageView,
    pub u: Vec<f64>,
    pub active_loads: Vec<ActiveLoad>,
    pub sum_case: LoadCase,
    pub loaded: Loaded,
    pub rhs: Vec<f64>,
    pub kept: Option<Kept>,
    pub geometric: Option<GeometricElems>,
    pub geo_blocks: Option<Vec<Block>>,
    pub largest_load: f64,
    pub ever_frames: Vec<bool>,
    pub ever_areas: Vec<bool>,
    pub ever_links: Vec<bool>,
}

/// One immutable snapshot for every branch that continues this timed case.
pub(crate) struct Clock {
    day: f64,
    loads: usize,
    history: History,
}
impl StageStart {
    pub(crate) fn from_stage_end(end: &StageEnd) -> Self {
        let mut view = end.view.clone();
        view.origin = None;
        Self {
            clock: end.clock.clone(),
            view,
            u: end.u.clone(),
            active_loads: end.active_loads.clone(),
            sum_case: end.sum_case.clone(),
            loaded: end.loaded.clone(),
            rhs: end.rhs.clone(),
            kept: end.kept.clone(),
            geometric: end.geometric.clone(),
            geo_blocks: end.geo_blocks.clone(),
            largest_load: end.largest_load,
            ever_frames: end.ever_frames.clone(),
            ever_areas: end.ever_areas.clone(),
            ever_links: end.ever_links.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_unstaged(
        structure: &Structure,
        base: StageBase<'_>,
        cx: &LoadContext<'_>,
        total_case: LoadCase,
        combination: Option<ComboType>,
        u: Vec<f64>,
        kept: Option<Kept>,
        geometric: Option<GeometricElems>,
    ) -> Result<Self, Error> {
        let model = structure.model;
        let view = StageView::all_present(structure, base)?;
        let (loaded, mut rhs) = case_loads(cx, &total_case, combination, &mut Vec::new())?;
        for (eq, &idle) in view.idle.iter().enumerate() {
            if idle {
                rhs[eq] = 0.0;
            }
        }
        let geo_blocks = geometric
            .as_ref()
            .map(|elems| blocks_of(&elems.0, &elems.1, &elems.2, &elems.3, &structure.ties));
        let ever_frames = (0..model.frames.len())
            .map(|fi| view.frame_present(fi))
            .collect();
        let ever_areas = (0..model.areas.len())
            .map(|ai| view.area_present(ai))
            .collect();
        let ever_links = (0..model.links.len())
            .map(|li| view.link_present(li))
            .collect();
        let active_entry = active_load_from_case(model, &view, &total_case, 1.0);
        let largest_load = size_of(&rhs);
        Ok(Self {
            clock: None,
            view,
            u,
            active_loads: vec![active_entry],
            sum_case: total_case,
            loaded,
            rhs,
            kept,
            geometric,
            geo_blocks,
            largest_load,
            ever_frames,
            ever_areas,
            ever_links,
        })
    }
}

/// Builds the first-order [`StageBase`] for a staged view or a case after a staged case.
pub(crate) fn stage_base<'a>(
    structure: &'a Structure<'a>,
    blocks: &'a [Block],
    first_order: Option<&'a FirstOrder>,
) -> StageBase<'a> {
    match first_order {
        Some(f) => StageBase {
            frames: &f.frames,
            shells: &f.shells,
            simplified_walls: &f.simplified_walls,
            simplified_slabs: &f.simplified_slabs,
            blocks,
            own: Some(&f.blocks),
        },
        None => StageBase {
            frames: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            blocks,
            own: None,
        },
    }
}

/// Filters `case`'s frame, area and joint loads to what is present in `view`, expands its
/// self-weight on `model_at_end` (new sections of changed elements, nothing for absent ones), and
/// records one note when any load on absent parts is left out.
pub(crate) fn loads_there(
    structure: &Structure<'_>,
    view: &StageView,
    model_at_end: &Model,
    case: &LoadCase,
    label: &str,
    source_name: &Id,
    notes: &mut Vec<String>,
) -> LoadCase {
    let model = structure.model;
    let mut out = case.clone();
    let sw = out.self_weight;
    out.self_weight = 0.0;

    let mut left_out = 0usize;
    let mut names: Vec<String> = Vec::new();
    let mut record = |name: String| {
        left_out += 1;
        if !names.contains(&name) {
            names.push(name);
        }
    };

    out.frame_loads.retain(|fl| {
        let ok = structure
            .element_index
            .get(fl.frame())
            .is_some_and(|&fi| view.frame_present(fi));
        if !ok {
            let display = structure
                .element_index
                .get(fl.frame())
                .and_then(|&fi| model.frames[fi].object.as_ref())
                .unwrap_or_else(|| fl.frame());
            record(format!("frame {display}"));
        }
        ok
    });
    out.area_loads.retain(|al| {
        let ok = structure
            .area_index
            .get(&al.area)
            .is_some_and(|&ai| view.area_present(ai));
        if !ok {
            let display = structure
                .area_index
                .get(&al.area)
                .and_then(|&ai| model.areas[ai].object.as_ref())
                .unwrap_or(&al.area);
            record(format!("area {display}"));
        }
        ok
    });
    out.node_loads.retain(|nl| {
        let ok = structure
            .node_index
            .get(&nl.node)
            .is_some_and(|&n| view.joint_present(n));
        if !ok {
            record(format!("joint {}", nl.node));
        }
        ok
    });

    if sw != 0.0 {
        model_at_end.add_gravity_filtered(
            &mut out,
            sw,
            false,
            |fi| view.frame_present(fi),
            |ai| view.area_present(ai),
        );
    }

    if left_out > 0 {
        let (noun, verb) = if left_out == 1 {
            ("load", "is")
        } else {
            ("loads", "are")
        };
        let shown = if names.len() > 5 {
            format!("{} and {} more", names[..5].join(", "), names.len() - 5)
        } else {
            names.join(", ")
        };
        notes.push(format!(
            "{label}: {left_out} {noun} on parts that are not there at the end of {source_name} {verb} left out ({shown})"
        ));
    }
    out
}

/// Checks `rhs` on `view`'s idle equations: returns `Err(why)` if any idle equation carries a load
/// above `LOADED_FREE` of the largest entry, otherwise zeros all idle entries.
pub(crate) fn check_idle_rhs(
    structure: &Structure<'_>,
    view: &StageView,
    rhs: &mut [f64],
    source_name: &Id,
) -> Result<(), String> {
    let largest = rhs.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for (eq, &is_idle) in view.idle.iter().enumerate() {
        if is_idle {
            if largest > 0.0 && rhs[eq].abs() > LOADED_FREE * largest {
                let (n, d) = structure.map.locate(eq);
                return Err(format!(
                    "joint {} {} has a load but nothing holds it there at the end of {source_name}",
                    structure.model.nodes[n].id,
                    DOF_NAMES[d].to_uppercase()
                ));
            }
            rhs[eq] = 0.0;
        }
    }
    Ok(())
}

/// Computes `(set, slopes)` and assembles the frozen end tangent of `end` (present blocks with
/// geometric stiffness if any, present components on their set at the end, 1 on idle diagonals).
pub(crate) fn end_tangent(
    structure: &Structure<'_>,
    base: StageBase<'_>,
    end: &StageEnd,
    resources: Resources,
) -> (SymMatrix, Vec<u32>, Vec<f64>) {
    let (set, slopes) = structure.laws.as_ref().map_or_else(Default::default, |l| {
        let eval = end.view.eval(structure, base, &end.u);
        l.set_at_staged(Some(&eval), &end.u, end.kept.as_ref())
    });
    let mut remade = vec![false; base.blocks.len()];
    if let Some(laws) = structure.laws.as_ref() {
        let mut b = structure.frames.len()
            + structure.shells.len()
            + structure.simplified_walls.len()
            + structure.simplified_slabs.len()
            + structure.edge_ties.len()
            + structure.wall_joints.len();
        for (li, l) in structure.linear_links.iter().enumerate() {
            if (0..6).any(|d| !l.fixed[d] && l.k[d] > 0.0) {
                if laws.links.contains(&li) {
                    remade[b] = true;
                }
                b += 1;
            }
        }
        let springs = &structure.joint_springs;
        for n in 0..springs.spring.len() {
            if springs.spring[n].iter().any(|k| *k > 0.0) || springs.has_spread[n] {
                remade[b] = laws.joints.iter().any(|(j, _)| *j == n);
                b += 1;
            }
        }
    }
    let mut m = end.view.assemble_tangent_with_geo(
        structure,
        base.block_base(),
        end.geo_blocks.as_deref(),
        &remade,
        resources,
    );
    if let Some(laws) = structure.laws.as_ref() {
        let extra = laws.blocks_staged(
            Some(&end.view),
            &structure.elements(),
            &structure.ties,
            &set,
            &slopes,
        );
        let active = end.view.active_map(&structure.map);
        assemble(&extra, &active, &mut m);
    }
    (m, set, slopes)
}

/// Factorizes the frozen end tangent `m` of staged case `named`. Returns `Err(why)` (without
/// stopping the run) when singular and not mending; emits a warning naming mended joints when
/// mended under `OnInstability::Continue`.
pub(crate) fn factorize_end_tangent<'a>(
    structure: &Structure<'_>,
    base_factor: &'a Factor,
    m: SymMatrix,
    mend: bool,
    case_label: &str,
    named: &Id,
    notes: &mut Vec<String>,
) -> Result<Factors<'a>, String> {
    let mut factors = Factors::new(base_factor, mend);
    if factors.refactor(m).is_err() {
        return Err(format!(
            "the stiffness at the end of {named} has no stiffness in a direction (a part held only by open gaps or springs)"
        ));
    }
    let mended = factors.mended();
    if !mended.is_empty() {
        let mut names: Vec<String> = Vec::new();
        for &eq in mended {
            let (n, d) = structure.map.locate(eq);
            let s = format!(
                "joint {} {}",
                structure.model.nodes[n].id,
                DOF_NAMES[d].to_uppercase()
            );
            if !names.contains(&s) {
                names.push(s);
            }
        }
        let more = names.len().saturating_sub(5);
        names.truncate(5);
        let suffix = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        notes.push(format!(
            "Warning: {case_label}: the stiffness at the end of {named} is not stable ({}{suffix}); continuing with tiny springs",
            names.join(", ")
        ));
    }
    Ok(factors)
}

/// Base factor, mended equations, and component set for a nonlinear static case continuing a staged end.
pub(crate) type StageContinueFactor = (Factor, Vec<usize>, Option<Vec<u32>>);

/// Factorizes the base stiffness for a nonlinear static case continuing a staged end `end`:
/// tries the end's tangent first, then linear stiffness of present parts, then open gaps/hooks
/// engaged, and finally mended factorization when `mend` is true.
#[allow(clippy::too_many_arguments)]
pub(crate) fn factorize_stage_continue(
    structure: &Structure<'_>,
    base: StageBase<'_>,
    end: &StageEnd,
    mend: bool,
    resources: Resources,
    case_label: &str,
    named: &Id,
    notes: &mut Vec<String>,
) -> Result<StageContinueFactor, String> {
    let (k_start, start_set, start_slopes) = end_tangent(structure, base, end, resources);
    match k_start.factorize() {
        Ok((factor, _)) => Ok((factor, Vec::new(), Some(start_set))),
        Err(bad_eq) => {
            let fallback = structure.laws.as_ref().map(|laws| {
                let k_lin = end.view.assemble_tangent_with_geo(
                    structure,
                    base.block_base(),
                    end.geo_blocks.as_deref(),
                    &[],
                    resources,
                );
                let linear_set = laws.base_set_in(Some(&end.view.components));
                (k_lin, linear_set)
            });
            let (mut k_try, mut fallback_set, mut try_res) = match fallback {
                Some((k_lin, linear_set)) => {
                    let res = k_lin.factorize();
                    (Some(k_lin), linear_set, res)
                }
                None => (None, Some(start_set.clone()), Err(bad_eq)),
            };
            if try_res.is_err() {
                if let Some(laws) = structure.laws.as_ref() {
                    let needs_engaged = laws.components.iter().enumerate().any(|(i, c)| {
                        end.view.components[i]
                            && c.k_lin == 0.0
                            && start_set.get(i).copied() == Some(0)
                            && matches!(c.law, Law::Compression { .. } | Law::Tension { .. })
                    });
                    if needs_engaged {
                        let mut engaged_set = start_set.clone();
                        let mut engaged_slopes = start_slopes.clone();
                        for (i, c) in laws.components.iter().enumerate() {
                            if end.view.components[i]
                                && matches!(c.law, Law::Compression { .. } | Law::Tension { .. })
                            {
                                engaged_set[i] = 1;
                                engaged_slopes[i] = c.law.stiffness();
                            }
                        }
                        let mut remade = vec![false; base.blocks.len()];
                        let mut b = structure.frames.len()
                            + structure.shells.len()
                            + structure.simplified_walls.len()
                            + structure.simplified_slabs.len()
                            + structure.edge_ties.len()
                            + structure.wall_joints.len();
                        for (li, l) in structure.linear_links.iter().enumerate() {
                            if (0..6).any(|d| !l.fixed[d] && l.k[d] > 0.0) {
                                if laws.links.contains(&li) {
                                    remade[b] = true;
                                }
                                b += 1;
                            }
                        }
                        let springs = &structure.joint_springs;
                        for n in 0..springs.spring.len() {
                            if springs.spring[n].iter().any(|k| *k > 0.0) || springs.has_spread[n] {
                                remade[b] = laws.joints.iter().any(|(j, _)| *j == n);
                                b += 1;
                            }
                        }
                        let mut k_eng = end.view.assemble_tangent_with_geo(
                            structure,
                            base.block_base(),
                            end.geo_blocks.as_deref(),
                            &remade,
                            resources,
                        );
                        let extra = laws.blocks_staged(
                            Some(&end.view),
                            &structure.elements(),
                            &structure.ties,
                            &engaged_set,
                            &engaged_slopes,
                        );
                        let active = end.view.active_map(&structure.map);
                        assemble(&extra, &active, &mut k_eng);
                        let res = k_eng.factorize();
                        if res.is_ok() {
                            k_try = Some(k_eng);
                            fallback_set = Some(engaged_set);
                            try_res = res;
                        }
                    }
                }
            }
            match try_res {
                Ok((factor, _)) => Ok((factor, Vec::new(), fallback_set)),
                Err(_) if mend => {
                    let k_mend = k_try.unwrap_or(k_start);
                    let (factor, _, mended_list) = k_mend.factorize_mended();
                    let eqs: Vec<usize> = mended_list.iter().map(|m| m.equation).collect();
                    if !eqs.is_empty() {
                        let mut names: Vec<String> = Vec::new();
                        for &eq in &eqs {
                            let (n, d) = structure.map.locate(eq);
                            let s = format!(
                                "joint {} {}",
                                structure.model.nodes[n].id,
                                DOF_NAMES[d].to_uppercase()
                            );
                            if !names.contains(&s) {
                                names.push(s);
                            }
                        }
                        let more = names.len().saturating_sub(5);
                        names.truncate(5);
                        let suffix = if more > 0 {
                            format!(" and {more} more")
                        } else {
                            String::new()
                        };
                        notes.push(format!(
                            "Warning: {case_label}: the stiffness at the end of {named} is not stable ({}{suffix}); continuing with tiny springs",
                            names.join(", ")
                        ));
                    }
                    Ok((factor, eqs, fallback_set))
                }
                Err(_) => Err(format!(
                    "the stiffness at the end of {named} has no stiffness in a direction (a part held only by open gaps or springs)"
                )),
            }
        }
    }
}

/// Combinations in model order that take `target` directly or through other combinations.
pub(crate) fn combinations_taking<'a>(model: &'a Model, target: &Id) -> Vec<&'a Id> {
    fn uses(model: &Model, c: &crate::model::LoadCombination, target: &Id) -> bool {
        c.items.iter().any(|it| {
            it.case.as_ref() == Some(target)
                || it.combo.as_ref().is_some_and(|cid| {
                    model
                        .load_combinations
                        .iter()
                        .find(|sub| &sub.id == cid)
                        .is_some_and(|sub| uses(model, sub, target))
                })
        })
    }
    model
        .load_combinations
        .iter()
        .filter(|c| uses(model, c, target))
        .map(|c| &c.id)
        .collect()
}

/// Standard warning for a case that is not run (naming up to 5 combinations that take it).
pub(crate) fn not_run_warning(model: &Model, kind_label: &str, id: &Id, why: &str) -> String {
    let combos = combinations_taking(model, id);
    if combos.is_empty() {
        format!("Warning: {kind_label} {id}: {why}, so {id} is not run")
    } else {
        let shown = if combos.len() > 5 {
            let first: Vec<&str> = combos[..5].iter().map(|c| c.0.as_str()).collect();
            format!("{} and {} more", first.join(", "), combos.len() - 5)
        } else {
            let all: Vec<&str> = combos.iter().map(|c| c.0.as_str()).collect();
            all.join(", ")
        };
        format!(
            "Warning: {kind_label} {id}: {why}, so {id} is not run, nor are the combinations that take it ({shown})"
        )
    }
}

/// Optional callback invoked at each stage's start with the stage index, new view, and stage's
/// working copy of `Kept` (used in tests to inject stress-free deformations).
type StageHook<'a> = &'a mut dyn FnMut(usize, &StageView, &mut Kept);

/// A hold may revisit the same fallback tangent many times. Name its
/// instability once and retain only the worst accepted unbalance.
#[derive(Default)]
struct StageWarnings {
    unstable: bool,
    worst: Option<(f64, usize)>,
}
impl StageWarnings {
    fn accepted(&mut self, notes: &mut Vec<String>, ratio: f64, message: String) {
        if let Some((old, index)) = self.worst {
            if ratio > old {
                notes[index] = message;
                self.worst = Some((ratio, index))
            }
        } else {
            self.worst = Some((ratio, notes.len()));
            notes.push(message);
        }
    }
}

fn failed_hold<T>(saved: &mut Vec<T>, before: usize, at: &str, why: String) -> String {
    saved.truncate(before);
    if let Some(rest) = why.strip_prefix(&format!("stage {at} (level ")) {
        if let Some((_, detail)) = rest.split_once("): ") {
            return format!("stage {at}: {detail}");
        }
    }
    why
}

#[test]
fn failed_time_step_discards_stage() {
    let mut rows = vec![("first", 0), ("second", 0), ("second", 1)];
    let reason = failed_hold(
        &mut rows,
        1,
        "second (day 62.67)",
        "stage second (day 62.67) (level 0.1250): open gap".into(),
    );
    assert_eq!(rows, [("first", 0)]);
    assert_eq!(reason, "stage second (day 62.67): open gap");
    let mut warnings = StageWarnings::default();
    let mut notes = vec![];
    for a in [0.01, 0.05, 0.02] {
        warnings.accepted(&mut notes, a, a.to_string())
    }
    assert_eq!(notes, ["0.05"]);
}

pub(crate) fn time_ends(
    stage: &crate::model::Stage,
    n: &crate::model::NonlinearCase,
) -> impl ExactSizeIterator<Item = f64> {
    let active = !(stage.add.is_empty()
        && stage.change.is_empty()
        && stage.remove.is_empty()
        && stage.loads.is_empty());
    ends(
        stage.days,
        n.time_steps.unwrap(),
        n.time_grid.as_deref(),
        active,
    )
}

struct StageFactor {
    generation: usize,
    initial: Vec<u32>,
    factor: Factor,
    mended: Vec<usize>,
    set: Option<Vec<u32>>,
}

struct Equilibrium {
    u: Vec<f64>,
    components: Vec<Option<ComponentState>>,
    substep: usize,
    points: Vec<crate::cases::steps::Reached>,
    kept: Kept,
}

/// Solve one change of equilibrium. Leave the previous stage intact on failure.
/// A cached factor belongs to this stage only and must match the initial component set.
#[allow(clippy::too_many_arguments)]
fn equilibrium(
    structure: &Structure,
    blocks: &[Block],
    base: StageBase<'_>,
    case: &LoadCase,
    next_view: &StageView,
    start_u: &[f64],
    p_new: &[f64],
    stage_kept: Option<&Kept>,
    pd_loads: Option<(&Loaded, &Loaded)>,
    kept_stage_geo: Option<&[Block]>,
    largest_load: f64,
    stage_steps: usize,
    substeps: bool,
    zero_start: bool,
    time_step: bool,
    mend: bool,
    resources: Resources,
    label: &str,
    last_label: Option<&str>,
    notes: &mut Vec<String>,
    total_factorizations: &mut usize,
    warnings: &mut StageWarnings,
    cached: &mut Option<StageFactor>,
) -> Result<Equilibrium, String> {
    let model = structure.model;
    let nl = case.nonlinear.as_ref();
    let mut u_eq = vec![0.0f64; structure.map.n_eq];
    for (kk, eq) in structure.map.eq.iter().enumerate() {
        if let Some(eq) = *eq {
            u_eq[eq] = start_u[kk];
        }
    }

    let own_geo = pd_loads.map(|(prior_l, inc_l)| OwnGeometry {
        frames: next_view.frames(base),
        shells: next_view.shells(base),
        simplified_walls: next_view.simplified_walls(base),
        simplified_slabs: next_view.simplified_slabs(base),
        fixed: &inc_l.fixed,
        elem_loads: &inc_l.elem_loads,
        carried: Some((&prior_l.fixed, &prior_l.elem_loads)),
    });

    let mut resp = Static::new(
        structure,
        blocks,
        base.own,
        own_geo,
        &[],
        None,
        resources,
        &[],
    )
    .with_memory(stage_kept)
    .with_tolerance(nl.and_then(|n| n.tolerance))
    .with_reference(largest_load)
    .in_time_step(time_step)
    .with_stage(next_view, base, &[], &u_eq);
    if let Some(gb) = kept_stage_geo {
        resp = resp.with_stage_geo(gb);
    }
    let (start_set, start_slopes) = resp.prepare_stage(start_u, p_new);

    // 4. Assemble and factorize the stage's own tangent at the start (S1-A, S2-B).
    if cached.as_ref().is_none_or(|f| f.initial != start_set) {
        let initial = start_set.clone();
        let k_stage = resp.stage_tangent();
        let (stage_factor, mended_eqs, base_set) = match k_stage.factorize() {
            Ok((factor, _)) => {
                *total_factorizations += 1;
                (factor, Vec::new(), Some(start_set))
            }
            Err(bad_eq) => {
                // If a component is open at the stage's start (e.g. a joint held only by an open
                // gap), try the tangent with components on their linear stiffness and `base_set`.
                // If an open gap/hook has zero linear stiffness, also try with open gaps/hooks
                // engaged so lift-off is detected rather than hidden behind a mending spring.
                let fallback = structure.laws.as_ref().map(|laws| {
                    let k_lin = next_view.assemble_tangent_with_geo(
                        structure,
                        base.block_base(),
                        kept_stage_geo,
                        &[],
                        resources,
                    );
                    let linear_set = laws.base_set_in(Some(&next_view.components));
                    (k_lin, linear_set)
                });
                let (mut k_try, mut fallback_set, mut try_res) = match fallback {
                    Some((k_lin, linear_set)) => {
                        let res = k_lin.factorize();
                        (Some(k_lin), linear_set, res)
                    }
                    None => (None, Some(start_set.clone()), Err(bad_eq)),
                };
                if try_res.is_err() {
                    if let Some(laws) = structure.laws.as_ref() {
                        let needs_engaged = laws.components.iter().enumerate().any(|(i, c)| {
                            next_view.components[i]
                                && c.k_lin == 0.0
                                && start_set.get(i).copied() == Some(0)
                                && matches!(c.law, Law::Compression { .. } | Law::Tension { .. })
                        });
                        if needs_engaged {
                            let mut engaged_set = start_set.clone();
                            let mut engaged_slopes = start_slopes.clone();
                            for (i, c) in laws.components.iter().enumerate() {
                                if next_view.components[i]
                                    && matches!(
                                        c.law,
                                        Law::Compression { .. } | Law::Tension { .. }
                                    )
                                {
                                    engaged_set[i] = 1;
                                    engaged_slopes[i] = c.law.stiffness();
                                }
                            }
                            let k_eng = resp.stage_tangent_for(&engaged_set, &engaged_slopes);
                            let res = k_eng.factorize();
                            if res.is_ok() {
                                k_try = Some(k_eng);
                                fallback_set = Some(engaged_set);
                                try_res = res;
                            }
                        }
                    }
                }
                match try_res {
                    Ok((factor, _)) => {
                        *total_factorizations += 1;
                        (factor, Vec::new(), fallback_set)
                    }
                    Err(bad_eq2) => {
                        if mend {
                            let k_mend = k_try.unwrap_or(k_stage);
                            let (factor, _, mended_list) = k_mend.factorize_mended();
                            *total_factorizations += 1;
                            let eqs: Vec<usize> = mended_list.iter().map(|m| m.equation).collect();
                            if !eqs.is_empty() && !warnings.unstable {
                                warnings.unstable = true;
                                let mut named: Vec<String> = Vec::new();
                                for &eq in &eqs {
                                    let (n, d) = structure.map.locate(eq);
                                    let s = format!(
                                        "joint {} {}",
                                        model.nodes[n].id,
                                        DOF_NAMES[d].to_uppercase()
                                    );
                                    if !named.contains(&s) {
                                        named.push(s);
                                    }
                                }
                                let more = named.len().saturating_sub(5);
                                named.truncate(5);
                                let suffix = if more > 0 {
                                    format!(" and {more} more")
                                } else {
                                    String::new()
                                };
                                notes.push(format!(
                                    "Warning: staged case {}: stage {label}: the structure built so far is not stable ({}{suffix}); continuing with tiny springs",
                                    case.id,
                                    named.join(", ")
                                ));
                            }
                            (factor, eqs, fallback_set)
                        } else {
                            let (n, d) = structure.map.locate(bad_eq2);
                            let why = format!(
                                "stage {label}: the structure built so far is not stable (joint {} {})",
                                model.nodes[n].id,
                                DOF_NAMES[d].to_uppercase()
                            );
                            let prev_desc = last_label.map_or_else(
                                || "no load".to_string(),
                                |prev| format!("stage {prev}"),
                            );
                            notes.push(format!(
                                "Warning: staged case {} stopped in stage {label}: {why}. Its results are those of {prev_desc}",
                                case.id
                            ));
                            return Err(why);
                        }
                    }
                }
            }
        };
        *cached = Some(StageFactor {
            generation: *total_factorizations,
            initial,
            factor: stage_factor,
            mended: mended_eqs,
            set: base_set,
        });
    }
    let fact = cached.as_ref().unwrap();
    resp.set_stage_factor(fact.set.clone(), &fact.mended, &u_eq);
    let mut factors = Factors::new(&fact.factor, mend).with_base_mended(fact.mended.clone());
    let from_zero = (zero_start || time_step) && u_eq.iter().all(|&x| x == 0.0);

    let has_stepwise = structure.laws.as_ref().is_some_and(|laws| {
        laws.components.iter().enumerate().any(|(i, c)| {
            next_view.components[i] && matches!(c.law, Law::Multilinear { .. } | Law::Memory(_))
        })
    });
    let mut points = Vec::new();
    let (next_u, end_components, end_substep) = if !has_stepwise && stage_steps <= 1 {
        let start = (!from_zero).then_some(Start { u_eq });
        let outcome = solve_from(
            &mut resp,
            &mut factors,
            Control::Load { steps: 1 },
            &POLICY,
            start,
        );
        *total_factorizations += resp.factorizations;
        match outcome {
            Outcome::Converged {
                iterations, state, ..
            } => {
                if let Some(a) = resp.accepted {
                    warnings.accepted(notes,a,format!(
                            "Warning: staged case {}: stage {label}: accepted at a relative unbalance of {a:.2e} after {iterations} iteration(s) and {} factorization(s), the open and closed parts not settled or digits lost",
                            case.id, resp.factorizations
                        ));
                }
                let mut movement = state.u;
                if time_step && resp.accepted.is_none() {
                    // Finish on the same factor so a hold does not accumulate the
                    // residual left by the convergence tolerance on an older modulus.
                    let mut eq = vec![0.; structure.map.n_eq];
                    for (i, e) in structure.map.eq.iter().enumerate() {
                        if let Some(e) = e {
                            eq[*e] = movement[i]
                        }
                    }
                    let mut r = vec![0.; eq.len()];
                    resp.trial(&eq, 1., &mut r);
                    let norm = size_of(&r);
                    factors.solve(&mut r);
                    let improved: Vec<_> = eq.iter().zip(&r).map(|(a, b)| a + b).collect();
                    resp.trial(&improved, 1., &mut r);
                    if size_of(&r) <= norm {
                        movement = resp.state().u
                    } else {
                        resp.trial(&eq, 1., &mut r);
                    }
                }
                let states = resp.kept_states();
                (movement, states, stage_steps)
            }
            Outcome::NotConverged { last, reached, .. } => {
                let level = reached.as_ref().map_or(0.0, |s| s.level);
                let detail = resp
                    .stop
                    .unwrap_or_else(|| "the stage did not converge".into());
                let why = format!("stage {label} (level {level:.4}): {detail}");
                let prev_desc = last_label
                    .map_or_else(|| "no load".to_string(), |prev| format!("stage {prev}"));
                notes.push(format!(
                        "Warning: staged case {} stopped in stage {label} (level {level:.4}, relative unbalance {last:.1e}): {detail}. Its results are those of {prev_desc}",
                        case.id
                    ));
                return Err(why);
            }
        }
    } else {
        let most_steps = nl
            .and_then(|n| n.max_steps)
            .unwrap_or_else(|| nl.map_or(1000, |n| n.most_steps()).max(stage_steps));
        let plan = Plan {
            driver: Driver::Load,
            fiber_edge: None,
            monitored: Vec::new(),
            target: None,
            min_steps: stage_steps,
            max_steps: if substeps { most_steps } else { 1 },
            positive_only: false,
            events: nl.is_some_and(|n| n.events_on(model)),
            most_steps,
            iterations: StepIterations::from_model(nl.and_then(|n| n.iterations.as_ref())),
            case: format!("case {}, stage {label}", case.id),
        };
        let path = solve_steps(
            &mut resp,
            &mut factors,
            structure.laws.as_ref(),
            &plan,
            Some(u_eq),
        );
        *total_factorizations += path.factorizations;
        if let Some(detail) = path.stopped {
            let level = path.saved.last().map_or(0.0, |s| s.level);
            let unbalance = path.unbalance;
            let why = format!("stage {label} (level {level:.4}): {detail}");
            let prev_desc =
                last_label.map_or_else(|| "no load".to_string(), |prev| format!("stage {prev}"));
            notes.push(format!(
                    "Warning: staged case {} stopped in stage {label} (level {level:.4}, relative unbalance {unbalance:.1e}): {detail}. Its results are those of {prev_desc}",
                    case.id
                ));
            return Err(why);
        }
        if let Some(a) = path.accepted {
            warnings.accepted(notes,a,format!(
                    "Warning: staged case {}: stage {label}: {} step(s), {} null step(s), {} factorization(s), steps accepted at a relative unbalance up to {a:.2e}",
                    case.id, path.steps, path.nulls, path.factorizations
                ));
        }
        points = path.saved;
        let end = points.pop().expect("at least one step");
        let end_sub = if substeps { end.path_step } else { stage_steps };
        (end.u, end.components, end_sub)
    };

    // Carry a new geometric tangent forward, together with its component set.
    if pd_loads.is_some()
        && case.nonlinear.as_ref().is_some_and(|n| n.timed())
        && factors.mended().is_empty()
        && fact.mended.is_empty()
    {
        if let (Some(factor), Some(set)) = (factors.into_tangent(), resp.stage_factor_set()) {
            *cached = Some(StageFactor {
                factor,
                set: Some(set.clone()),
                initial: set,
                mended: vec![],
                generation: *total_factorizations,
            });
        }
    }
    Ok(Equilibrium {
        u: next_u,
        components: end_components,
        substep: end_substep,
        points,
        kept: resp.kept().clone(),
    })
}

/// Solves staged construction case `case` stage by stage, returning its final results (with every
/// kind computed), final total joint displacements `u`, and (when `keep_end` is true) committed
/// [`StageEnd`]. Accepts an optional per-stage hook (used in tests to inject stress-free
/// deformations into `Kept.free`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_staged_end(
    structure: &Structure,
    blocks: &[Block],
    first_order: Option<&FirstOrder>,
    cx: &LoadContext<'_>,
    recover: &Recover<'_>,
    case: &LoadCase,
    combination: Option<ComboType>,
    mend: bool,
    keep_end: bool,
    initial: Option<StageStart>,
    resources: Resources,
    notes: &mut Vec<String>,
    mut on_stage_start: Option<StageHook<'_>>,
) -> Result<(Staged, Option<StageEnd>), Error> {
    let model = structure.model;
    let n_nodes = model.nodes.len();
    let base = stage_base(structure, blocks, first_order);
    let stage_steps = case
        .nonlinear
        .as_ref()
        .and_then(|n| n.stage_steps)
        .unwrap_or(1)
        .max(1);

    let each = case
        .nonlinear
        .as_ref()
        .is_some_and(|n| n.save_stages.as_deref() == Some("each"));
    let mut saved = Vec::new();
    let nl = case.nonlinear.as_ref();
    let own_pd = nl.is_some_and(|n| n.geometry == Geometry::PDelta);
    let tolerance = nl.and_then(|n| n.tolerance);
    let eq_limit = crate::recovery::balance::reported_limit(tolerance);
    let has_initial = initial.is_some();
    let clock = initial.as_ref().and_then(|i| i.clock.clone());
    let (
        mut view,
        mut kept,
        mut u,
        mut last_move,
        mut active_loads,
        mut last_active_loads,
        mut sum_case,
        mut last_sum_case,
        mut last_rhs,
        mut last_largest_load,
        mut last_loaded,
        mut ever_frames,
        mut ever_areas,
        mut ever_links,
        mut largest_load,
        prev_geometric,
        prev_geo_blocks,
    ) = match initial {
        Some(init) => {
            let mut sum = init.sum_case;
            sum.id = case.id.clone();
            let last_active = init.active_loads.clone();
            let last_sum = sum.clone();
            let last_m = init.u.clone();
            (
                init.view,
                init.kept
                    .or_else(|| structure.laws.as_ref().map(|l| l.fresh())),
                init.u,
                last_m,
                init.active_loads,
                last_active,
                sum,
                last_sum,
                init.rhs,
                init.largest_load,
                Some(init.loaded),
                init.ever_frames,
                init.ever_areas,
                init.ever_links,
                init.largest_load,
                init.geometric,
                init.geo_blocks,
            )
        }
        None => (
            StageView::empty(structure, base),
            structure.laws.as_ref().map(|l| l.fresh()),
            vec![0.0f64; n_nodes * NDF],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            LoadCase {
                id: case.id.clone(),
                ..Default::default()
            },
            LoadCase {
                id: case.id.clone(),
                ..Default::default()
            },
            vec![0.0f64; structure.map.n_eq],
            0.0f64,
            None,
            vec![false; model.frames.len()],
            vec![false; model.areas.len()],
            vec![false; model.links.len()],
            0.0f64,
            None,
            None,
        ),
    };
    let mut last_label: Option<String> = None;
    let mut stages_run = 0usize;
    let mut total_factorizations = 0usize;
    let mut past_c = false;
    let mut dropped_loads: Vec<(String, usize)> = Vec::new();
    let mut stopped_reason: Option<String> = None;
    let mut stopped_stage: Option<String> = None;

    let timed = nl.filter(|n| n.timed());
    let mut history = timed.map(|n| {
        clock.as_ref().map_or_else(
            || History::new(model.frames.len(), resources, n.creeps_from_ends()),
            |c| c.history.resume(model),
        )
    });
    let mut day = clock.as_ref().map_or(0., |c| c.day);
    let mut last_day = day;
    let mut last_substep = stage_steps;
    'stages: for (stage_idx, stage) in case.stages().iter().enumerate() {
        let label = stage.label(stage_idx);
        let stage_parts = stage
            .resolve(model)
            .map_err(|e| Error::Invalid(format!("load case {}: stage {label}: {e}", case.id)))?;
        let mut next_view = view.next(structure, base, stage, &u)?;
        if let Some(h) = &mut history {
            h.enter(structure, base, &mut next_view, stage, &stage_parts, day);
        }
        // Stiff edge ties (and any staged case continuing a previous end) solve about the
        // previous total displacement so small moves after activation stay accurate.
        let translated = has_initial || (stage_idx != 0 && !structure.edge_ties.is_empty());
        let start_u = if translated {
            next_view.origin = Some(u.clone());
            vec![0.; u.len()]
        } else {
            u.clone()
        };

        for (fi, seen) in ever_frames.iter_mut().enumerate() {
            *seen |= next_view.frame_present(fi);
        }
        for (ai, seen) in ever_areas.iter_mut().enumerate() {
            *seen |= next_view.area_present(ai);
        }
        for (li, seen) in ever_links.iter_mut().enumerate() {
            *seen |= next_view.link_present(li);
        }

        // 2. Loads in place: drop loads on removed elements and absent joints, then append this stage's.
        let has_removal = stage_parts
            .remove
            .iter()
            .any(|p| !p.frames.is_empty() || !p.areas.is_empty() || !p.links.is_empty());
        if has_removal {
            let mut rem_frames = HashSet::new();
            let mut rem_frame_idx = HashSet::new();
            let mut rem_areas = HashSet::new();
            let mut rem_area_idx = HashSet::new();
            for list in &stage_parts.remove {
                for id in &list.frames {
                    rem_frames.insert(id.clone());
                    if let Some(&fi) = structure.element_index.get(id) {
                        rem_frame_idx.insert(fi);
                    }
                }
                for id in &list.areas {
                    rem_areas.insert(id.clone());
                    if let Some(&ai) = structure.area_index.get(id) {
                        rem_area_idx.insert(ai);
                    }
                }
            }
            drop_element_loads(
                &mut active_loads,
                &rem_frames,
                &rem_frame_idx,
                &rem_areas,
                &rem_area_idx,
            );
            let mut dropped_joints = 0usize;
            for e in &mut active_loads {
                let before = e.joints.len();
                e.joints.retain(|nl| {
                    structure
                        .node_index
                        .get(&nl.node)
                        .is_some_and(|&n| next_view.joint_present(n))
                });
                dropped_joints += before - e.joints.len();
            }
            if dropped_joints > 0 {
                notes.push(format!(
                    "Staged case {}: stage {label} dropped {dropped_joints} joint load(s) on removed joints",
                    case.id
                ));
            }
        }

        let mut drop_frames = HashSet::new();
        let mut drop_frame_idx = HashSet::new();
        let mut drop_areas = HashSet::new();
        let mut drop_area_idx = HashSet::new();
        for (ch, list) in stage.change.iter().zip(&stage_parts.change) {
            if !ch.drop_loads() {
                continue;
            }
            for id in &list.frames {
                drop_frames.insert(id.clone());
                if let Some(&fi) = structure.element_index.get(id) {
                    drop_frame_idx.insert(fi);
                }
            }
            for id in &list.areas {
                drop_areas.insert(id.clone());
                if let Some(&ai) = structure.area_index.get(id) {
                    drop_area_idx.insert(ai);
                }
            }
        }
        let has_change_drop = !drop_frames.is_empty() || !drop_areas.is_empty();
        let drop_count = if has_change_drop {
            drop_element_loads(
                &mut active_loads,
                &drop_frames,
                &drop_frame_idx,
                &drop_areas,
                &drop_area_idx,
            );
            drop_frame_idx.len() + drop_area_idx.len()
        } else {
            0
        };

        let added_frames: HashSet<usize> = stage_parts
            .add
            .iter()
            .flat_map(|p| &p.frames)
            .filter_map(|id| structure.element_index.get(id).copied())
            .collect();
        let added_areas: HashSet<usize> = stage_parts
            .add
            .iter()
            .flat_map(|p| &p.areas)
            .filter_map(|id| structure.area_index.get(id).copied())
            .collect();

        let prev_len = active_loads.len();
        for (sl, group_parts) in stage.loads.iter().zip(&stage_parts.loads) {
            let applied = sl.applied.as_deref().ok_or_else(|| {
                Error::Invalid(format!(
                    "load case {}: stage {label}: loads not expanded",
                    case.id
                ))
            })?;

            let group_joints: HashSet<usize> = match (&sl.on, group_parts) {
                (LoadOn::Group(_), Some(gp)) => {
                    let mut set = HashSet::new();
                    for id in &gp.nodes {
                        if let Some(&n) = structure.node_index.get(id) {
                            set.insert(n);
                        }
                    }
                    for id in &gp.frames {
                        if let Some(&fi) = structure.element_index.get(id) {
                            for &n in &base.frames[fi].nodes {
                                set.insert(n);
                            }
                        }
                    }
                    for id in &gp.areas {
                        if let Some(&ai) = structure.area_index.get(id) {
                            for nid in &model.areas[ai].nodes {
                                set.insert(structure.node_index[nid]);
                            }
                        }
                    }
                    for id in &gp.links {
                        if let Some(li) = next_view.link_index(id) {
                            for nid in &model.links[li].nodes {
                                set.insert(structure.node_index[nid]);
                            }
                        }
                    }
                    set
                }
                _ => HashSet::new(),
            };

            let joints: Vec<NodeLoad> = applied
                .joints
                .iter()
                .filter(|nl| {
                    let Some(&n) = structure.node_index.get(&nl.node) else {
                        return false;
                    };
                    if !next_view.joint_present(n) {
                        return false;
                    }
                    match sl.on {
                        LoadOn::All => true,
                        LoadOn::Added => !view.joint_present(n),
                        LoadOn::Group(_) => group_joints.contains(&n),
                        LoadOn::Missing => false,
                    }
                })
                .cloned()
                .collect();

            let (weight_frames, weight_areas) = if applied.self_weight == 0.0 {
                (HashSet::new(), HashSet::new())
            } else {
                match (&sl.on, group_parts) {
                    (LoadOn::All, _) => (
                        (0..model.frames.len())
                            .filter(|&fi| next_view.frame_present(fi))
                            .collect(),
                        (0..model.areas.len())
                            .filter(|&ai| next_view.area_present(ai))
                            .collect(),
                    ),
                    (LoadOn::Added, _) => (added_frames.clone(), added_areas.clone()),
                    (LoadOn::Group(_), Some(gp)) => (
                        gp.frames
                            .iter()
                            .filter_map(|id| structure.element_index.get(id).copied())
                            .filter(|&fi| next_view.frame_present(fi))
                            .collect(),
                        gp.areas
                            .iter()
                            .filter_map(|id| structure.area_index.get(id).copied())
                            .filter(|&ai| next_view.area_present(ai))
                            .collect(),
                    ),
                    _ => (HashSet::new(), HashSet::new()),
                }
            };

            active_loads.push(ActiveLoad {
                loads: applied.loads.clone(),
                joints,
                self_weight: applied.self_weight,
                weight_frames,
                weight_areas,
            });
        }

        if has_removal || has_change_drop {
            sum_case = LoadCase {
                id: case.id.clone(),
                ..Default::default()
            };
            for entry in &active_loads {
                add_active(model, &mut sum_case, entry);
            }
        } else {
            for entry in &active_loads[prev_len..] {
                add_active(model, &mut sum_case, entry);
            }
        }

        let stage_cx = LoadContext {
            elems: next_view.frames(base),
            shells: next_view.shells(base),
            simplified_walls: next_view.simplified_walls(base),
            simplified_slabs: next_view.simplified_slabs(base),
            ..*cx
        };
        let (loaded, mut p_new) = case_loads(&stage_cx, &sum_case, combination, &mut Vec::new())?;
        if let Some(h) = &mut history {
            // Loads added by intervening static cases first creep at this equilibrium.
            let prior = clock
                .as_ref()
                .filter(|_| stage_idx == 0)
                .map_or(prev_len, |c| c.loads);
            if prior == 0 {
                h.apply(&loaded, Some(&loaded));
            } else if prior == active_loads.len() {
                h.apply(&loaded, None);
            } else {
                let mut inc = LoadCase::default();
                for entry in &active_loads[prior..] {
                    add_active(model, &mut inc, entry);
                }
                let added = case_loads(&stage_cx, &inc, combination, &mut Vec::new())?.0;
                h.apply(&loaded, Some(&added));
            }
        }
        // S2-A: for a case with its own P-Delta, separate the member loads carried at the stage's
        // start (after removals and change-drops, using the stage's new sections) from the new
        // loads added in this stage so `OwnGeometry` computes `carried + level * fixed` directly.
        let pd_loads = if own_pd {
            let mut prior = LoadCase {
                id: case.id.clone(),
                ..Default::default()
            };
            let mut inc = LoadCase::default();
            for entry in &active_loads[..prev_len] {
                add_active(model, &mut prior, entry);
            }
            for entry in &active_loads[prev_len..] {
                add_active(model, &mut inc, entry);
            }
            let prior_l = case_loads(&stage_cx, &prior, combination, &mut Vec::new())?.0;
            let inc_l = case_loads(&stage_cx, &inc, combination, &mut Vec::new())?.0;
            Some((prior_l, inc_l))
        } else {
            None
        };

        // During a hold all loads are already in place at level zero.
        let empty = if own_pd && timed.is_some() {
            Some(
                case_loads(
                    &stage_cx,
                    &LoadCase::default(),
                    combination,
                    &mut Vec::new(),
                )?
                .0,
            )
        } else {
            None
        };
        // R12: a load on an idle equation above LOADED_FREE of the largest load stops the stage.
        let largest_p = p_new.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let mut r12_stop: Option<String> = None;
        for (eq, &is_idle) in next_view.idle.iter().enumerate() {
            if is_idle {
                if largest_p > 0.0 && p_new[eq].abs() > LOADED_FREE * largest_p {
                    let (n, d) = structure.map.locate(eq);
                    r12_stop = Some(format!(
                        "stage {label}: joint {} {} has a load but nothing holds it there yet",
                        model.nodes[n].id,
                        DOF_NAMES[d].to_uppercase()
                    ));
                    break;
                }
                p_new[eq] = 0.0;
            }
        }
        if let Some(why) = r12_stop {
            let prev_desc = last_label
                .as_deref()
                .map_or_else(|| "no load".to_string(), |prev| format!("stage {prev}"));
            notes.push(format!(
                "Warning: staged case {} stopped in stage {label}: {why}. Its results are those of {prev_desc}",
                case.id
            ));
            stopped_reason = Some(why);
            stopped_stage = Some(label);
            break;
        }

        // 3. Stage load path (S1-F) and start tangent (S1-A, S2-B).
        let mut stage_kept = kept.clone();
        if let (Some(laws), Some(k)) = (structure.laws.as_ref(), stage_kept.as_mut()) {
            next_view.update_kept(&view, laws, k);
            if let Some(hook) = on_stage_start.as_deref_mut() {
                hook(stage_idx, &next_view, k);
            }
        }
        largest_load = largest_load.max(size_of(&p_new));
        let kept_stage_geo = (!own_pd).then_some(prev_geo_blocks.as_deref()).flatten();
        let kept_geo_elems = (!own_pd).then_some(prev_geometric.as_ref()).flatten();
        let substeps = each && stage_steps > 1 && !has_removal && stage.change.is_empty();
        let mut cached = None;
        let mut warnings = StageWarnings::default();
        let Equilibrium {
            u: mut next_u,
            components: end_components,
            substep: end_substep,
            points,
            kept: mut committed,
        } = match equilibrium(
            structure,
            blocks,
            base,
            case,
            &next_view,
            &start_u,
            &p_new,
            stage_kept.as_ref(),
            pd_loads.as_ref().map(|(p, i)| (p, i)),
            kept_stage_geo,
            largest_load,
            stage_steps,
            substeps,
            stage_idx == 0,
            false,
            mend,
            resources,
            &label,
            last_label.as_deref(),
            notes,
            &mut total_factorizations,
            &mut warnings,
            &mut cached,
        ) {
            Ok(end) => end,
            Err(why) => {
                stopped_reason = Some(why);
                stopped_stage = Some(label);
                break;
            }
        };
        let before = saved.len();
        let mut save = |snapshot: &StageView,
                        days: f64,
                        at: Vec<f64>,
                        loads: Loaded,
                        components: &[Option<ComponentState>],
                        free: &[f64],
                        substep: usize,
                        level: f64| {
            let mut result = recover_staged_snapshot(
                recover,
                structure,
                snapshot,
                base,
                own_pd,
                kept_geo_elems,
                case.id.clone(),
                combination,
                at,
                loads,
                components,
                free,
                eq_limit,
            );
            result.stage = Some(StageMark {
                number: (stage_idx + 1) as u32,
                name: label.clone(),
                substep: substep as u32,
                days,
            });
            result.step = Some(Step::Number(saved.len()));
            result.level = Some(level);
            result.saved = Some(Saved::Step { snapshot: true });
            saved.push(result);
        };
        let free = committed.free.as_slice();
        if substeps {
            // Loads already in place stay at full value, including their fixed-end forces.
            let mut prior = LoadCase {
                id: case.id.clone(),
                ..Default::default()
            };
            let mut increment = LoadCase::default();
            for entry in &active_loads[..prev_len] {
                add_active(model, &mut prior, entry);
            }
            for entry in &active_loads[prev_len..] {
                add_active(model, &mut increment, entry);
            }
            for point in points {
                let mut at = prior.clone();
                at.add(&increment, point.level);
                let (loads, _) = case_loads(&stage_cx, &at, combination, &mut Vec::new())?;
                save(
                    &next_view,
                    day,
                    point.u,
                    loads,
                    &point.components,
                    free,
                    point.path_step,
                    point.level,
                );
            }
        }
        if each {
            save(
                &next_view,
                day,
                next_u.clone(),
                loaded.clone(),
                &end_components,
                committed.free.as_slice(),
                end_substep,
                1.,
            );
        }
        let mut final_day = day;
        let mut final_substep = end_substep;
        if let (Some(h), Some(n)) = (&mut history, timed) {
            h.report.stage(structure, &stage_parts, &label);
            if h.present() {
                let ends = time_ends(stage, n);
                h.reserve(1 + ends.len());
                h.record(base, &next_view, &next_u, day, &loaded);
                if ends.len() > 0 {
                    h.report
                        .start(structure, base, &next_view, &next_u, &loaded)
                }
                let stands = |v: &StageView, u: &[f64]| -> Vec<f64> {
                    match &v.origin {
                        Some(o) => o.iter().zip(u).map(|(a, b)| a + b).collect(),
                        None => u.to_vec(),
                    }
                };
                let stood = own_pd.then(|| stands(&next_view, &next_u));
                for elapsed in ends {
                    let end = day + elapsed;
                    let (rebuild, reference) =
                        h.advance(structure, base, &mut next_view, &next_u, final_day, end);
                    if rebuild {
                        cached = None
                    }
                    let origin = next_view
                        .origin
                        .get_or_insert_with(|| vec![0.; next_u.len()]);
                    for (x, dx) in origin.iter_mut().zip(&next_u) {
                        *x += dx
                    }
                    let start = vec![0.; next_u.len()];
                    let generation = cached.as_ref().map(|f| f.generation);
                    let at = format!("{label} (day {end:.2})");
                    let step = match equilibrium(
                        structure,
                        blocks,
                        base,
                        case,
                        &next_view,
                        &start,
                        &p_new,
                        Some(&committed),
                        empty.as_ref().map(|l| (&loaded, l)),
                        None,
                        largest_load.max(reference),
                        1,
                        false,
                        false,
                        true,
                        mend,
                        resources,
                        &at,
                        last_label.as_deref(),
                        notes,
                        &mut total_factorizations,
                        &mut warnings,
                        &mut cached,
                    ) {
                        Ok(end) => end,
                        Err(why) => {
                            stopped_reason = Some(failed_hold(&mut saved, before, &at, why));
                            stopped_stage = Some(label);
                            break 'stages;
                        }
                    };
                    if generation != cached.as_ref().map(|f| f.generation) {
                        h.factored()
                    }
                    next_u = step.u;
                    h.report
                        .check(model, base, &next_view, &next_u, &loaded, &label);
                    committed = step.kept;
                    h.record(base, &next_view, &next_u, (final_day + end) * 0.5, &loaded);
                    final_day = end;
                    final_substep += 1;
                    if each {
                        save(
                            &next_view,
                            end,
                            next_u.clone(),
                            loaded.clone(),
                            &step.components,
                            &committed.free,
                            final_substep,
                            1.,
                        )
                    }
                }
                if let Some(from) = stood {
                    h.report
                        .lean(model, &from, &stands(&next_view, &next_u), &label)
                }
            }
            day += stage.days;
        }
        // 6. Commit only after every equilibrium in the stage has succeeded.
        last_day = final_day;
        last_substep = final_substep;
        last_loaded = Some(loaded);
        if keep_end {
            last_active_loads = active_loads.clone();
            last_sum_case = sum_case.clone();
            last_rhs = p_new;
            last_largest_load = largest_load;
        }
        if let Some(laws) = &structure.laws {
            past_c |= laws.past_c(&committed);
            kept = Some(committed);
        }
        view = next_view;
        if let Some(origin) = &view.origin {
            for ((total, &start), &movement) in u.iter_mut().zip(origin).zip(&next_u) {
                *total = start + movement;
            }
        } else {
            u.copy_from_slice(&next_u);
        }
        last_move = next_u;
        if drop_count > 0 {
            dropped_loads.push((label.clone(), drop_count));
        }
        last_label = Some(label);
        stages_run += 1;
    }

    if let Some(h) = &history {
        h.report.notes(&case.id, notes)
    }
    if !dropped_loads.is_empty() {
        if dropped_loads.len() == 1 {
            let (ref stage_label, count) = dropped_loads[0];
            let noun = if count == 1 { "element" } else { "elements" };
            notes.push(format!(
                "Staged case {}: stage {stage_label} drops the loads on {count} changed {noun}",
                case.id
            ));
        } else {
            let total: usize = dropped_loads.iter().map(|(_, n)| *n).sum();
            let noun = if total == 1 { "element" } else { "elements" };
            let list: Vec<String> = dropped_loads
                .iter()
                .map(|(s, n)| format!("{s} ({n})"))
                .collect();
            notes.push(format!(
                "Staged case {}: drops the loads on {total} changed {noun} across {} stages ({})",
                case.id,
                dropped_loads.len(),
                list.join(", ")
            ));
        }
    }
    if past_c && !notes.iter().any(|n| n == PAST_C) {
        notes.push(PAST_C.into());
    }
    notes.push(format!(
        "Staged case {}: {stages_run} stages, {total_factorizations} factorization(s)",
        case.id
    ));
    if stopped_reason.is_none() {
        let mut never = Vec::new();
        let mut seen_frames = HashSet::new();
        for (fi, &seen) in ever_frames.iter().enumerate() {
            let obj = model.frames[fi]
                .object
                .as_ref()
                .unwrap_or(&model.frames[fi].id);
            if seen {
                seen_frames.insert(obj);
            }
        }
        let mut added_frames = HashSet::new();
        for (fi, &seen) in ever_frames.iter().enumerate() {
            if !seen {
                let obj = model.frames[fi]
                    .object
                    .as_ref()
                    .unwrap_or(&model.frames[fi].id);
                if !seen_frames.contains(obj) && added_frames.insert(obj) {
                    never.push(format!("frame {obj}"));
                }
            }
        }
        let mut seen_areas = HashSet::new();
        for (ai, &seen) in ever_areas.iter().enumerate() {
            let obj = model.areas[ai]
                .object
                .as_ref()
                .unwrap_or(&model.areas[ai].id);
            if seen {
                seen_areas.insert(obj);
            }
        }
        let mut added_areas = HashSet::new();
        for (ai, &seen) in ever_areas.iter().enumerate() {
            if !seen {
                let obj = model.areas[ai]
                    .object
                    .as_ref()
                    .unwrap_or(&model.areas[ai].id);
                if !seen_areas.contains(obj) && added_areas.insert(obj) {
                    never.push(format!("area {obj}"));
                }
            }
        }
        for (li, &seen) in ever_links.iter().enumerate() {
            let id = &model.links[li].id.0;
            if !seen && !id.starts_with("~tie") && !id.starts_with("~hinge") {
                never.push(format!("link {}", model.links[li].id));
            }
        }
        if !never.is_empty() {
            let total = never.len();
            let shown = if total > 5 {
                format!("{} and {} more", never[..5].join(", "), total - 5)
            } else {
                never.join(", ")
            };
            notes.push(format!(
                "Staged case {}: {total} objects are in no stage and are never there ({shown})",
                case.id
            ));
        }
    }

    let end_states = match (&structure.laws, &kept) {
        (Some(laws), Some(k)) if laws.memory => laws.states_in(k, Some(&view.components)),
        _ => Vec::new(),
    };
    let end_free = kept.as_ref().map_or(&[][..], |k| k.free.as_slice());
    let (end_u, end_loads) = match last_loaded {
        Some(loaded) => (last_move, loaded),
        None => (
            vec![0.0; n_nodes * NDF],
            Loaded {
                id: case.id.clone(),
                combination,
                nodal: vec![0.0; n_nodes * NDF],
                fixed: vec![[0.0; 12]; structure.frames.len()],
                elem_loads: vec![Vec::new(); structure.frames.len()],
                shell_loads: vec![Vec::new(); model.areas.len()],
                applied_member: Vec::new(),
                lateral: Vec::new(),
                wind_response: Vec::new(),
            },
        ),
    };
    let (geometric, geo_blocks) =
        if keep_end && own_pd && stopped_reason.is_none() && stages_run > 0 {
            let fibers = structure
                .laws
                .as_ref()
                .map(|l| {
                    l.fiber_loads_in(Some(&view.components), |i, _| {
                        end_states
                            .get(i)
                            .and_then(|s| s.as_ref())
                            .map_or(0.0, |s| s.force)
                    })
                })
                .unwrap_or_default();
            let elems = crate::cases::pdelta::with_geometry_staged(
                &view,
                base.block_base(),
                &fibers,
                view.frames(base),
                view.shells(base),
                view.simplified_walls(base),
                view.simplified_slabs(base),
                &end_u,
                &end_loads.fixed,
                &end_loads.elem_loads,
            );
            let gb = blocks_of(&elems.0, &elems.1, &elems.2, &elems.3, &structure.ties);
            (Some(elems), Some(gb))
        } else if keep_end && !own_pd && stopped_reason.is_none() {
            (prev_geometric.clone(), prev_geo_blocks)
        } else {
            (None, None)
        };
    let end_result = if let Some(mut end) = saved.pop() {
        end.stopped = stopped_reason;
        end
    } else {
        let kept_end_geo = (!own_pd).then_some(prev_geometric.as_ref()).flatten();
        let mut result = recover_staged_snapshot(
            recover,
            structure,
            &view,
            base,
            own_pd,
            kept_end_geo,
            case.id.clone(),
            combination,
            end_u,
            end_loads.clone(),
            &end_states,
            end_free,
            eq_limit,
        );
        result.stopped = stopped_reason;
        result.stage = last_label.map(|name| StageMark {
            number: stages_run as u32,
            name,
            substep: last_substep as u32,
            days: last_day,
        });
        result
    };
    let stage_end = keep_end.then(|| {
        view.origin = None;
        let stopped = stopped_stage.map(|s| format!("{} stopped in stage {s}", case.id));
        let model_at_end = view.model_at_end(model);
        let clock = history
            .filter(|_| stopped.is_none() && case.has_timed_follower(model))
            .map(|history| {
                std::sync::Arc::new(Clock {
                    day,
                    loads: last_active_loads.len(),
                    history,
                })
            });
        StageEnd {
            clock,
            view,
            u: u.clone(),
            active_loads: last_active_loads,
            sum_case: last_sum_case,
            loaded: end_loads,
            rhs: last_rhs,
            kept,
            geometric,
            geo_blocks,
            largest_load: last_largest_load,
            ever_frames,
            ever_areas,
            ever_links,
            stopped,
            model_at_end,
        }
    });
    Ok((
        Staged {
            end: end_result,
            u,
            earlier: saved,
        },
        stage_end,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn recover_staged_snapshot(
    recover: &Recover<'_>,
    structure: &Structure<'_>,
    view: &StageView,
    base: StageBase<'_>,
    own_pd: bool,
    kept_geo: Option<&GeometricElems>,
    case_id: Id,
    combination: Option<ComboType>,
    at: Vec<f64>,
    loads: Loaded,
    components: &[Option<ComponentState>],
    free: &[f64],
    eq_limit: Option<f64>,
) -> CaseResults {
    let staged_view = recover.with_stage(view, base);
    let with_pd = own_pd.then(|| {
        let fibers = structure
            .laws
            .as_ref()
            .map(|l| {
                l.fiber_loads_in(Some(&view.components), |i, _| {
                    components
                        .get(i)
                        .and_then(|s| s.as_ref())
                        .map_or(0.0, |s| s.force)
                })
            })
            .unwrap_or_default();
        crate::cases::pdelta::with_geometry_staged(
            view,
            base.block_base(),
            &fibers,
            view.frames(base),
            view.shells(base),
            view.simplified_walls(base),
            view.simplified_slabs(base),
            &at,
            &loads.fixed,
            &loads.elem_loads,
        )
    });
    let pd_rec = with_pd
        .as_ref()
        .or(kept_geo)
        .map(|(f, s, w, sl)| staged_view.with_elements(f, s, w, sl, true));
    let staged_every = pd_rec.as_ref().unwrap_or(&staged_view).every_kind();
    let with = (!components.is_empty() || !free.is_empty())
        .then(|| staged_every.with_components(components, free));
    let mut result = with.as_ref().unwrap_or(&staged_every).case(
        case_id,
        combination,
        at,
        loads.nodal,
        loads.fixed,
        loads.elem_loads,
        loads.shell_loads,
        loads.applied_member,
        false,
        true,
    );
    if let Some(eq) = result.equilibrium.as_mut() {
        eq.limit = eq_limit;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use crate::prepare::prepare;
    use crate::structure::laws::{Owner, StageEval};
    use crate::structure::Structure;
    use serde_json::json;

    fn run_staged_end<'a>(
        m: &'a Model,
        case_idx: usize,
        hook: Option<StageHook<'_>>,
    ) -> (Staged, StageEnd, Vec<String>, Structure<'a>, Vec<Block>) {
        // Prepare on a leaked/owned model? No, pass prepared model in caller.
        let mut notes = Vec::new();
        let (mut structure, blocks) = Structure::build(
            m,
            &Default::default(),
            &mut notes,
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        structure.stations = crate::recovery::stations::layouts(&structure);
        let mass_springs = vec![[0.0; NDF]; m.nodes.len()];
        let recover = Recover::new(
            &structure,
            &crate::later::Kind::ALL,
            &mass_springs,
            &mut notes,
        );
        let floor = |g: &crate::diaphragm::Level, p: (f64, f64)| {
            structure.floors.at(m, &structure.groups, g, p)
        };
        let cx = LoadContext {
            model: m,
            elems: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: m.dimension.inactive(),
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &floor,
            periods: &[],
            modes: None,
        };
        let (staged, end) = solve_staged_end(
            &structure,
            &blocks,
            None,
            &cx,
            &recover,
            &m.load_cases[case_idx],
            None,
            m.on_instability == crate::model::OnInstability::Continue,
            true,
            None,
            Resources::default(),
            &mut notes,
            hook,
        )
        .unwrap();
        (staged, end.expect("kept"), notes, structure, blocks)
    }

    fn assert_stage_end_bit_equal(a: &StageEnd, b: &StageEnd, label: &str) {
        assert_eq!(a.view.components, b.view.components, "{label}: components");
        let a_starts: Vec<u64> = a
            .view
            .component_starts
            .iter()
            .map(|x| x.to_bits())
            .collect();
        let b_starts: Vec<u64> = b
            .view
            .component_starts
            .iter()
            .map(|x| x.to_bits())
            .collect();
        assert_eq!(a_starts, b_starts, "{label}: component_starts bits");
        let ka = a.kept.as_ref().expect("kept a");
        let kb = b.kept.as_ref().expect("kept b");
        let a_free: Vec<u64> = ka.free.iter().map(|x| x.to_bits()).collect();
        let b_free: Vec<u64> = kb.free.iter().map(|x| x.to_bits()).collect();
        assert_eq!(a_free, b_free, "{label}: kept.free bits");
        let a_d: Vec<u64> = ka.d.iter().map(|x| x.to_bits()).collect();
        let b_d: Vec<u64> = kb.d.iter().map(|x| x.to_bits()).collect();
        assert_eq!(a_d, b_d, "{label}: kept.d bits");
        assert_eq!(ka.memory.len(), kb.memory.len(), "{label}: memory len");
        for (i, (ma, mb)) in ka.memory.iter().zip(&kb.memory).enumerate() {
            assert_eq!(
                ma.as_ref()
                    .map(crate::structure::hysteresis::Memory::encode),
                mb.as_ref()
                    .map(crate::structure::hysteresis::Memory::encode),
                "{label}: memory[{i}] bits"
            );
        }
    }

    /// Test 13: a stage that cannot find balance (gap lift-off, and removing linear link beside
    /// open gap with stage_steps 1 and 4, plus a plastic link for non-trivial memory) ends with
    /// stage 1's numbers, `stopped` naming stage and level, and memory/starts/free/components
    /// equal to stage 1 to the bit.
    #[test]
    fn test_13_failed_stage_keeps_previous_stage_and_memory_to_the_bit() {
        // Part A: gap alone (closes at -0.001 m, k = 160,000 kN/m), checked with both linear
        // stiffness 0 and 160,000 so lift-off names joint 2 in UX in both cases (remark 4).
        // Stage 1: -20 kN -> ux = -0.001125 m, gap = -20 kN, reaction = +20 kN.
        // Stage 2: +40 kN (net +20 kN) -> no balance. Stage 3: nothing new.
        for k_lin in [None, Some(160000.0)] {
            let make_a = |stages: serde_json::Value| {
                let mut prop = json!({
                    "id": "GAP",
                    "nonlinear": {"U1": {"law": "gap", "stiffness": 160000.0, "opening": 0.001}}
                });
                if let Some(k) = k_lin {
                    prop["stiffness"] = json!({"U1": k});
                }
                let v = json!({
                    "version": 5,
                    "units": {"force": "kN", "length": "m"},
                    "materials": [],
                    "sections": [],
                    "frames": [],
                    "link_properties": [prop],
                    "nodes": [
                        {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                        {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
                    ],
                    "supports": [
                        {"node": "1", "fix": "fixed"},
                        {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                    ],
                    "links": [
                        {"id": "G1", "type": "linear", "nodes": ["1", "2"], "property": "GAP"}
                    ],
                    "load_patterns": [
                        {"id": "M20", "node_loads": [{"node": "2", "fx": -20.0}]},
                        {"id": "P40", "node_loads": [{"node": "2", "fx": 40.0}]}
                    ],
                    "load_cases": [{
                        "id": "C",
                        "nonlinear": {"stage_steps": 1, "stages": stages}
                    }]
                });
                prepare(&Model::from_json(&v.to_string()).unwrap())
                    .unwrap()
                    .0
            };
            let m_a1 = make_a(json!([
                {"name": "S1", "add": [{"group": "All"}], "loads": [{"pattern": "M20", "on": "all"}]}
            ]));
            let m_a3 = make_a(json!([
                {"name": "S1", "add": [{"group": "All"}], "loads": [{"pattern": "M20", "on": "all"}]},
                {"name": "S2", "loads": [{"pattern": "P40", "on": "all"}]},
                {"name": "S3"}
            ]));
            let (st_a1, end_a1, _, _, _) = run_staged_end(&m_a1, 0, None);
            let (st_a3, end_a3, notes_a3, _, _) = run_staged_end(&m_a3, 0, None);
            assert!(st_a1.end.stopped.is_none());
            let why_a = st_a3.end.stopped.as_deref().expect("part A must stop");
            assert!(
                why_a.contains("S2")
                    && why_a.contains("level 0.5000")
                    && why_a.contains("nothing holds joint 2 in UX: lift-off"),
                "k_lin={k_lin:?}: stopped must name stage, level and joint lift-off: {why_a}"
            );
            assert!(
                notes_a3.iter().any(|n| {
                    n.contains("stage S2")
                        && n.contains("level 0.5000")
                        && n.contains("nothing holds joint 2 in UX: lift-off")
                }),
                "k_lin={k_lin:?}: note must name stage, level and lift-off: {notes_a3:?}"
            );
            let ux_a = st_a3
                .end
                .displacements
                .iter()
                .find(|d| d.node.0 == "2")
                .unwrap()
                .values
                .ux;
            assert!((ux_a - (-0.001125)).abs() <= 1e-12);
            let gap_p_a = st_a3
                .end
                .links
                .iter()
                .find(|l| l.element.0 == "G1")
                .unwrap()
                .stations[0]
                .P;
            assert!((gap_p_a - (-20.0)).abs() <= 1e-9);
            let rx_a = st_a3
                .end
                .reactions
                .iter()
                .find(|r| r.node.0 == "1")
                .unwrap()
                .values
                .fx;
            assert!((rx_a - 20.0).abs() <= 1e-9);
            assert!(st_a3.end.equilibrium.as_ref().unwrap().is_ok());
            assert_stage_end_bit_equal(
                &end_a3,
                &end_a1,
                &format!("test 13 part A k_lin={k_lin:?}"),
            );
        }

        // Part B: linear link (80,000 kN/m) beside gap (plus a second independent node with a
        // plastic link so memory is non-trivial and verified bit-for-bit!).
        // Stage 1: add all, +40 kN at node 2 -> ux = +5e-4 m, link +40, gap 0, reaction -40.
        // Stage 2: remove linear link (and push plastic link so trial memory mutates before fail)
        // -> no balance, for stage_steps 1 and 4!
        let make_b = |stages: serde_json::Value, steps: usize| {
            let v = json!({
                "version": 5,
                "units": {"force": "kN", "length": "m"},
                "materials": [],
                "sections": [],
                "frames": [],
                "link_properties": [
                    {"id": "LIN", "stiffness": {"U1": 80000.0}},
                    {"id": "GAP", "nonlinear": {"U1": {"law": "gap", "stiffness": 160000.0, "opening": 0.001}}},
                    {
                        "id": "PL",
                        "stiffness": {"U1": 2000.0},
                        "nonlinear": {
                            "U1": {
                                "law": "plastic",
                                "hysteresis": "kinematic",
                                "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]]
                            }
                        }
                    }
                ],
                "nodes": [
                    {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0},
                    {"id": "3", "x": 0.0, "y": 5.0, "z": 0.0},
                    {"id": "4", "x": 1.0, "y": 5.0, "z": 0.0}
                ],
                "supports": [
                    {"node": "1", "fix": "fixed"},
                    {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                    {"node": "3", "fix": "fixed"},
                    {"node": "4", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                ],
                "links": [
                    {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "LIN"},
                    {"id": "G1", "type": "linear", "nodes": ["1", "2"], "property": "GAP"},
                    {"id": "P1", "type": "linear", "nodes": ["3", "4"], "property": "PL"}
                ],
                "groups": [
                    {"id": "REM", "links": ["L1"]}
                ],
                "load_patterns": [
                    {"id": "L_S1", "node_loads": [{"node": "2", "fx": 40.0}, {"node": "4", "fx": 30.0}]},
                    {"id": "L_S2", "node_loads": [{"node": "4", "fx": 10.0}]}
                ],
                "load_cases": [{
                    "id": "C",
                    "nonlinear": {"stage_steps": steps, "stages": stages}
                }]
            });
            prepare(&Model::from_json(&v.to_string()).unwrap())
                .unwrap()
                .0
        };
        for steps in [1usize, 4] {
            let m_b1 = make_b(
                json!([{"name": "S1", "add": [{"group": "All"}], "loads": [{"pattern": "L_S1", "on": "all"}]}]),
                steps,
            );
            let m_b2 = make_b(
                json!([
                    {"name": "S1", "add": [{"group": "All"}], "loads": [{"pattern": "L_S1", "on": "all"}]},
                    {"name": "S2", "remove": [{"group": "REM"}], "loads": [{"pattern": "L_S2", "on": "all"}]}
                ]),
                steps,
            );
            let (st_b1, end_b1, _, _, _) = run_staged_end(&m_b1, 0, None);
            let (st_b2, end_b2, notes_b2, _, _) = run_staged_end(&m_b2, 0, None);
            assert!(st_b1.end.stopped.is_none());
            let why_b = st_b2.end.stopped.as_deref().expect("part B must stop");
            assert!(
                why_b.contains("S2") && why_b.contains("level "),
                "steps={steps}: {why_b}"
            );
            assert!(
                notes_b2
                    .iter()
                    .any(|n| n.contains("stage S2") && n.contains("level ")),
                "steps={steps}: {notes_b2:?}"
            );
            let ux2 = st_b2
                .end
                .displacements
                .iter()
                .find(|d| d.node.0 == "2")
                .unwrap()
                .values
                .ux;
            assert!((ux2 - 5e-4).abs() <= 1e-12);
            let l1_p = st_b2
                .end
                .links
                .iter()
                .find(|l| l.element.0 == "L1")
                .unwrap()
                .stations[0]
                .P;
            assert!((l1_p - 40.0).abs() <= 1e-9);
            let g1_p = st_b2
                .end
                .links
                .iter()
                .find(|l| l.element.0 == "G1")
                .unwrap()
                .stations[0]
                .P;
            assert!(g1_p.abs() <= 1e-12);
            let rx1 = st_b2
                .end
                .reactions
                .iter()
                .find(|r| r.node.0 == "1")
                .unwrap()
                .values
                .fx;
            assert!((rx1 - (-40.0)).abs() <= 1e-9);
            assert!(st_b2.end.equilibrium.as_ref().unwrap().is_ok());
            assert_stage_end_bit_equal(&end_b2, &end_b1, &format!("test 13 part B steps={steps}"));
        }
    }

    /// Test 10b: THE TWO NUMBERS (start vs free) in one model holding a fiber wall AND a hinged
    /// frame coming in late between joints that have both moved by then.
    /// (1) At entry: 0 force and 0 unbalance (<= 1e-12 of start-only force).
    /// (2) In the next loaded stage, setting each component's `free` to its whole deformation since
    ///     entry gives 0 force and 0 unbalance while start, free and block movement are all != 0.
    /// (3) Half of it (below cracking/yield) gives half the force.
    /// (4) Unstaged twin with `free` equal to the imposed deformation gives 0 force.
    #[test]
    fn test_10b_the_two_numbers_fiber_wall_and_hinged_frame() {
        // Elastic scaffold columns C1 (N1->N3) and C2 (N2->N4) from z=0 to z=3, with upper columns
        // C3 (N3->N5) and C4 (N4->N6) from z=3 to z=6, loaded in stage 1 so N3, N4, N5, N6 ALL move!
        // Stage 2 adds late fiber wall W2 between (N3, N4, N6, N5) AND late hinged beam B2
        // (N3 -> N3H via ~hinge1 with plastic M3, N3H -> N4 via elastic frame), both between moved joints!
        let v = json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [
                {"id": "EL", "E": 30e6, "nu": 0.0},
                {
                    "id": "CONC",
                    "E": 30e6,
                    "nu": 0.0,
                    "nonlinear": {
                        "points": [[-0.002, -60000.0], [0.0, 0.0], [0.0005, 15000.0], [0.002, 0.0]],
                        "hysteresis": "concrete",
                        "energy_factor": 0.0
                    }
                },
                {
                    "id": "STEEL",
                    "E": 200e6,
                    "nu": 0.0,
                    "nonlinear": {
                        "points": [[-0.002, -400000.0], [0.0, 0.0], [0.002, 400000.0]],
                        "hysteresis": "kinematic"
                    }
                }
            ],
            "sections": [
                {"id": "COL", "A": 0.25, "I22": 5e-3, "I33": 5e-3, "J": 5e-3},
                {"id": "BM", "A": 0.12, "I22": 1e-3, "I33": 1e-3, "J": 1e-3}
            ],
            "area_sections": [{
                "id": "FW",
                "type": "shell-thin",
                "material": "CONC",
                "thickness": 0.2,
                "property_type": "wall",
                "wall_reinforcement": {
                    "vertical": 0.01,
                    "concrete": "CONC",
                    "steel": "STEEL",
                    "fibers": {"concrete": 4, "steel": 2},
                    "bars_out_of_concrete": true
                }
            }],
            "link_properties": [{
                "id": "HINGE_M3",
                "fixed": ["U1", "U2", "U3", "R1", "R2"],
                "stiffness": {"R3": 50000.0},
                "nonlinear": {
                    "R3": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.02, -1000.0], [0.0, 0.0], [0.02, 1000.0]]
                    }
                }
            }],
            "nodes": [
                {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "N2", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "N3", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "N4", "x": 2.0, "y": 0.0, "z": 3.0},
                {"id": "N5", "x": 0.0, "y": 0.0, "z": 6.0},
                {"id": "N6", "x": 2.0, "y": 0.0, "z": 6.0},
                {"id": "N3H", "x": 0.0, "y": 0.0, "z": 3.0}
            ],
            "supports": [
                {"node": "N1", "fix": "fixed"},
                {"node": "N2", "fix": "fixed"}
            ],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["N1", "N3"], "material": "EL", "section": "COL"},
                {"id": "C2", "type": "frame", "nodes": ["N2", "N4"], "material": "EL", "section": "COL"},
                {"id": "C3", "type": "frame", "nodes": ["N3", "N5"], "material": "EL", "section": "COL"},
                {"id": "C4", "type": "frame", "nodes": ["N4", "N6"], "material": "EL", "section": "COL"},
                {"id": "B2", "type": "frame", "nodes": ["N3H", "N4"], "material": "EL", "section": "BM"}
            ],
            "areas": [
                {"id": "W2", "nodes": ["N3", "N4", "N6", "N5"], "section": "FW"}
            ],
            "links": [
                {"id": "~hinge1", "type": "linear", "nodes": ["N3", "N3H"], "property": "HINGE_M3", "direction": [1, 0, 0]}
            ],
            "groups": [
                {"id": "SCAF", "frames": ["C1", "C2", "C3", "C4"]},
                {"id": "LATE", "frames": ["B2"], "areas": ["W2"], "links": ["~hinge1"]}
            ],
            "load_patterns": [
                {"id": "P1", "node_loads": [
                    {"node": "N3", "fx": 20.0, "fz": -500.0},
                    {"node": "N4", "fz": -200.0},
                    {"node": "N5", "fx": 30.0, "fz": -600.0},
                    {"node": "N6", "fz": -300.0}
                ]},
                {"id": "P3", "node_loads": [
                    {"node": "N3", "fx": 5.0, "fz": -100.0},
                    {"node": "N5", "fx": 10.0, "fz": -200.0},
                    {"node": "N6", "fz": -150.0}
                ]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "save_stages": "each",
                    "stages": [
                        {"name": "S1", "add": [{"group": "SCAF"}], "loads": [{"pattern": "P1", "on": "all"}]},
                        {"name": "S2_ADD", "add": [{"group": "LATE"}]},
                        {"name": "S3_LOAD", "loads": [{"pattern": "P3", "on": "all"}]}
                    ]
                }
            }]
        });

        let m = prepare(&Model::from_json(&v.to_string()).unwrap())
            .unwrap()
            .0;
        let (st, end3, _, s, blocks) = run_staged_end(&m, 0, None);
        let laws = s.laws.as_ref().unwrap();
        let base = StageBase {
            frames: &s.frames,
            shells: &s.shells,
            simplified_walls: &s.simplified_walls,
            simplified_slabs: &s.simplified_slabs,
            blocks: &blocks,
            own: None,
        };
        assert_eq!(st.earlier.len(), 2);
        let snap2 = &st.earlier[1];
        let snap3 = &st.end;

        // (1) At entry (S2_ADD): every fiber & hinge force is 0, unbalance <= 1e-12 of start-only force.
        assert!(snap2.equilibrium.as_ref().unwrap().is_ok());
        assert!(!snap2.components.is_empty());
        let start_force_scale: f64 = laws
            .components
            .iter()
            .enumerate()
            .map(|(i, c)| (c.k_lin * end3.view.component_starts[i]).abs())
            .fold(0.0f64, f64::max);
        assert!(
            start_force_scale > 1.0,
            "start must be non-zero: {start_force_scale}"
        );
        for cv in &snap2.components {
            assert!(
                cv.force.abs() <= 1e-12 * start_force_scale,
                "entry force {}: {}",
                cv.element,
                cv.force
            );
            assert!(
                cv.deformation.abs() <= 1e-12,
                "entry def {}: {}",
                cv.element,
                cv.deformation
            );
        }

        // Collect S3 reference deformations and forces (with free = 0).
        let u3 = &st.u;
        let eval3 = end3.view.eval(&s, base, u3);
        let kept3 = end3.kept.as_ref().unwrap();
        let ref_d: Vec<f64> = laws
            .components
            .iter()
            .enumerate()
            .map(|(i, c)| eval3.component_deformations(i, c, 0.0).own)
            .collect();
        let ref_f: Vec<f64> = snap3.components.iter().map(|cv| cv.force).collect();
        // Verify start, total, and own are all non-zero for BOTH fiber wall and hinge!
        let mut saw_fiber = false;
        let mut saw_hinge = false;
        for (i, c) in laws.components.iter().enumerate() {
            assert!(end3.view.components[i]);
            let d0 = eval3.component_deformations(i, c, 0.0);
            assert!(d0.total.abs() > 1e-9, "comp {i} block move non-zero");
            assert!(ref_d[i].abs() > 1e-9, "comp {i} own non-zero");
            match c.owner {
                Owner::Fiber(_) => {
                    saw_fiber = true;
                    assert!(
                        end3.view.component_starts[i].abs() > 1e-9,
                        "fiber start != 0"
                    );
                }
                Owner::Link(_) => {
                    saw_hinge = true;
                    // Hinge connects N3 to N3H: N3H entered with N3's start? No, N3H was absent in S1!
                    // Check own != 0 and total != 0; verify both fiber wall and hinge are tested!
                }
                _ => {}
            }
        }
        assert!(saw_fiber && saw_hinge);

        // (2) & (3): Evaluate at u3 with free = 1.0 * ref_d and free = 0.5 * ref_d!
        // Also check Static::trial residual matches (pure non-component force) to 1e-12!
        let mut u3_eq = vec![0.0; s.map.n_eq];
        for (kk, eq) in s.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                u3_eq[eq] = u3[kk];
            }
        }
        let eval_at_free = |frac: f64| {
            let mut k = laws.fresh();
            for i in 0..laws.components.len() {
                k.free[i] = frac * ref_d[i];
            }
            let trial = laws.evaluate_staged(Some(&eval3), u3, &k, None, Resources::default());
            // Check trial forces and equilibrium with Recover::with_stage + with_components!
            let mut k_after = k.clone();
            for (i, t) in trial.iter().enumerate() {
                k_after.d[i] = t.deformation;
                k_after.memory[i] = t.memory.clone();
            }
            let states = laws.states_in(&k_after, Some(&end3.view.components));
            let corr = laws.corrections_staged(
                &eval3,
                u3,
                &trial.iter().map(|t| t.force).collect::<Vec<_>>(),
                &k.free,
            );
            (trial, states, corr, k)
        };
        let (tr1, st1, _corr1, k1) = eval_at_free(1.0);
        for (i, t) in tr1.iter().enumerate() {
            let c = &laws.components[i];
            let def = eval3.component_deformations(i, c, k1.free[i]);
            assert!(def.total.abs() > 1e-9, "block total != 0 for comp {i}");
            assert!(k1.free[i].abs() > 1e-9, "free != 0 for comp {i}");
            assert!(def.own.abs() <= 1e-12, "own == 0 for comp {i}");
            assert!(
                t.force.abs() <= 1e-12 * start_force_scale,
                "free=1.0 force == 0 for comp {i}: {}",
                t.force
            );
            assert!(
                st1[i].unwrap().force.abs() <= 1e-12 * start_force_scale,
                "recovered state force == 0 for comp {i}"
            );
        }
        let (tr_half, _, _, _) = eval_at_free(0.5);
        for (i, t) in tr_half.iter().enumerate() {
            let full_f =
                laws.evaluate_staged(Some(&eval3), u3, &laws.fresh(), None, Resources::default())
                    [i]
                    .force;
            let tol = 1e-9 * full_f.abs().max(1e-12);
            assert!(
                (t.force - 0.5 * full_f).abs() <= tol,
                "free=0.5 comp {i}: got {}, want {}",
                t.force,
                0.5 * full_f
            );
        }
        // Also run stage 3 end-to-end with hook injecting `free = 0.5 * ref_d` and verify
        // equilibrium closes and `kept.free` is preserved in StageEnd!
        let mut hook = |stage_idx: usize, _v: &StageView, k: &mut Kept| {
            if stage_idx == 2 {
                for i in 0..k.free.len() {
                    k.free[i] = 0.5 * ref_d[i];
                }
            }
        };
        let (st_hook, end_hook, _, _, _) = run_staged_end(&m, 0, Some(&mut hook));
        assert!(st_hook.end.equilibrium.as_ref().unwrap().is_ok());
        assert_eq!(end_hook.kept.as_ref().unwrap().free.len(), kept3.free.len());
        for (i, &f) in end_hook.kept.as_ref().unwrap().free.iter().enumerate() {
            assert!((f - 0.5 * ref_d[i]).abs() <= 1e-15);
        }

        // (4) Unstaged twin with `free` equal to the imposed deformation gives 0 force.
        let mut k_un = laws.fresh();
        for (i, c) in laws.components.iter().enumerate() {
            k_un.free[i] = c.deformation(u3);
        }
        let tr_un = laws.evaluate(u3, &k_un, None, Resources::default());
        for (i, t) in tr_un.iter().enumerate() {
            assert!(
                t.force.abs() <= 1e-12 * start_force_scale,
                "unstaged free=imposed comp {i}: {}",
                t.force
            );
        }
        let _ = ref_f;
    }

    #[test]
    fn factorize_end_tangent_reports_singular_staged_end_without_stopping_run() {
        // A joint held only by an open gap at the end of BUILD (k_lin = 1000 so base factorizes,
        // gap is open at u = 0 with opening = 0.001 so end tangent has zero diagonal on UX).
        let raw = Model::from_json(
            &json!({
                "version": 5,
                "units": {"force": "kN", "length": "m"},
                "on_instability": "stop",
                "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "C", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
                ],
                "supports": [
                    {"node": "1", "fix": "fixed"},
                    {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                ],
                "link_properties": [{
                    "id": "GAP",
                    "stiffness": {"U1": 1000.0},
                    "nonlinear": {"U1": {"law": "gap", "stiffness": 1000.0, "opening": 0.001}}
                }],
                "links": [{"id": "G1", "type": "linear", "nodes": ["1", "2"], "property": "GAP"}],
                "groups": [{"id": "G", "links": ["G1"]}],
                "load_patterns": [{"id": "C", "node_loads": [{"node": "2", "fx": -10.0}]}],
                "load_cases": [{
                    "id": "BUILD",
                    "nonlinear": {
                        "stages": [{"name": "S1", "add": [{"group": "G"}], "loads": [{"pattern": "C", "on": "all"}]}]
                    }
                }]
            })
            .to_string(),
        )
        .unwrap();
        let (m, _) = prepare(&raw).unwrap();
        let (_st, mut end, _notes, structure, blocks) = run_staged_end(&m, 0, None);
        assert!(end.stopped.is_none());
        // Open the gap at the end state so the frozen end tangent has zero stiffness in UX.
        end.u.fill(0.0);
        let base = stage_base(&structure, &blocks, None);
        let (mat, _, _) = end_tangent(&structure, base, &end, Resources::default());
        let mut k0 = SymMatrix::with_resources(structure.map.pattern.clone(), Resources::default());
        crate::structure::blocks::assemble(&blocks, &structure.map, &mut k0);
        let (base_factor, _) = k0.factorize().unwrap();
        let mut notes = Vec::new();
        let err = match factorize_end_tangent(
            &structure,
            &base_factor,
            mat,
            false,
            "load case X",
            &Id::from("BUILD"),
            &mut notes,
        ) {
            Ok(_) => panic!("singular staged end tangent must fail factorization"),
            Err(why) => why,
        };
        assert_eq!(
            err,
            "the stiffness at the end of BUILD has no stiffness in a direction (a part held only by open gaps or springs)"
        );
    }
}
