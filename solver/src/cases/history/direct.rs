//! Linear direct integration of history cases (Newmark and HHT-alpha).
//!
//! Integrates M a + C v + K u = q(t) step by step on the active equations:
//! - Newmark average acceleration (gamma = 0.5, beta = 0.25, w = 1) or HHT-alpha
//!   (-1/3 <= alpha <= 0, gamma = 0.5 - alpha, beta = (1 - alpha)^2 / 4, w = 1 - alpha),
//!   evaluating restoring force, damping and applied load at x* = w x1 + (1 - w) x0 and
//!   inertia M a1 at the step end.
//! - Rayleigh damping C_ray = a0 M + a1 K_d, where K_d is the first-order initial elastic
//!   stiffness without geometric stiffness, with each component entering by its damping rule
//!   (plastic link: backbone initial slope; gap/hook: contact state; undamped hinge links: none).
//! - Modal damping C_m = sum_i (2 zeta_i omega_i) (M phi_i)(M phi_i)^T from the named modal
//!   case (checked to share the same mass source), carried as a low-rank Woodbury update
//!   outside the sparse matrix (falling back to unbalance iteration if the n x r block exceeds
//!   the memory allowance).
//! - Substeps land on every time of the merged output-and-knot grid, capped by `substeps.max`
//!   (default `steps.dt`).
//! - From rest, the initial state has u0 = 0, v0 = 0 and zero relative acceleration a0 = 0
//!   (absolute acceleration at t = 0 equals the ground acceleration).
//! - A history that continues another history takes its functions' values at its start as balanced: only the change
//!   from them acts, unless its `first_value` is "applied".
//! - Results are aggregated while running: monitor history rows on the output grid, running
//!   Max/Min with the governing step of each value, peak-so-far snapshots replaced on the fly,
//!   and the discrete energy balance logged at the end.
//! - For the run log only: the case's time by part, its
//!   factorizations by reason and in a `FactorRecord`, its memory by kind (a block after the
//!   summary line, the times also in `--timing`); with progress on, a line per substep attempt
//!   of a nonlinear history while it runs, and after a failed attempt the components that
//!   changed branch in it with the largest unbalance. No result and no number reads any of it.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};

mod modal_damping;
use modal_damping::*;
mod sources;
use sources::*;
mod record;
use record::*;
mod linear;
use linear::*;
mod start;
use start::*;
mod diagnose;
use diagnose::*;
mod factor;
use factor::*;
mod stepper;
use stepper::*;
mod search;
use search::*;
mod run;
use run::*;

mod restart_codec;
pub use restart_codec::{
    HistoryRestart, HistoryRestartComponent, HistoryRestartCounters, HistoryRestartEnvelope,
    HistoryRestartFactor,
};

use super::damping;
use super::function::{Curve, Signal};
use super::grid::grid;
use crate::cases::chain::blocks_of;
use crate::cases::first_order::FirstOrder;
use crate::cases::modal::{accel_load, masses_of, OtherModal};
use crate::cases::{staged::stage_base, ContinuedHistory, HistoryStage};
use crate::combine;
use crate::dof::NDF;
use crate::eigen::SymSparse;
use crate::loads::{case_loads, LoadContext, Loaded};
use crate::model::history::{HingeDamping, HistoryCase, Integration};
use crate::model::spectrum::{Accel, SpectrumLoad};
#[cfg(test)]
use crate::model::Model;
use crate::model::{Id, LawKind, LoadCase, OnInstability, LINK_DIRECTIONS};
use crate::nonlinear::{
    Attempt, FactorReason, FactorReasons, FactorRecord, HistoryTimes, MemoryByKind,
};
use crate::numerics::resources::{Resources, Setting};
use crate::recovery::history::{Kinds, MonitorNeeds};
use crate::results::monitors::{history_columns, monitor_values_with_kinematics};
use crate::results::{CaseResults, HistoryRecord, ModalResults, Saved, Step, StepRecord};
use crate::sparse::{Factor, Mended, SymMatrix};
use crate::structure::blocks::{assemble, Block, Scatter};
use crate::structure::element::Element;
use crate::structure::hysteresis::Backbone;
#[cfg(test)]
use crate::structure::laws::ComponentState;
use crate::structure::laws::{Kept, Law, Laws, Owner, Set};
use crate::structure::laws::{StageEval, StageMask};
use crate::structure::stage::{StageBase, StageView};
use crate::structure::Structure;
use crate::timing::Watch;
use crate::Error;

/// Default maximum Newton iterations per nonlinear direct-integration substep (9c1;
/// `iterations.newton`).
const MAX_NEWTON_ITER: usize = 40;
/// A stall can end an attempt only after this many completed iterations.
const FIRST_STALL_ITERATION: usize = 10;
/// Operations (multiplications and additions, matching [`crate::sparse::Pattern::operations`]) to
/// evaluate one nonlinear component in `trial`:
/// - deformation dot product `b · u` in `Component::deformation` (~12 ops for a typical 6-DOF row);
/// - hysteretic response in `Hysteretic::respond` (`sliver`, direction/branch test, slider or
///   path update, backbone piece lookup and slope interpolation, extreme tracking, branch mix:
///   ~45 ops);
/// - force weighting, fiber correction (`f - k_lin * d`), and nodal scatter `b^T f` (~17 ops).
///
/// Total ~74, rounded to 80.
const COMPONENT_OPS: f64 = 80.0;
/// Default relative unbalance tolerance for nonlinear direct integration (9c1).
const DEFAULT_NONLINEAR_TOL: f64 = 1e-5;
/// Default work-ratio stopping tolerance for the nonlinear direct line search.
const DEFAULT_SEARCH_TOLERANCE: f64 = 0.1;
/// A substep size within this share of the factorized size is that size (EQ6, EQ6-NL). A span of
/// the merged grid is the difference of two rounded times, so it is off by up to about an ulp of its
/// later time: past 64 s, 1.4e-14 s, 2.8e-12 of a 0.005 s span, over a4's 1e-12. 1e-9 of a substep
/// is never more than the grid's own tolerance for one time (1e-9 of the output step), and it holds
/// the round-off while the case's end is under about 2e6 substep sizes.
const SAME_SIZE: f64 = 1e-9;

/// How finely times up to `t` are written: two of them that differ by less are one time.
fn time_rounding(t: f64) -> f64 {
    32.0 * f64::EPSILON * t.abs()
}

/// The fewest equal parts, none longer than `h_max`, of the `span` that ends at time `end`. What the rounding of the
/// times adds to the span (or 1e-12 of it) starts no further part.
fn equal_parts(span: f64, h_max: f64, end: f64) -> f64 {
    let parts = span / h_max;
    let written = parts - time_rounding(end) / h_max;
    (parts * (1.0 - 1e-12)).min(written).ceil().max(1.0)
}

/// Discrete energy balance at the end of a direct history (in model force x length units).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct EnergyBalance {
    pub(crate) input: f64,
    pub(crate) kinetic: f64,
    pub(crate) strain: f64,
    pub(crate) damping: f64,
    pub(crate) hysteretic: f64,
    /// Fiber share of hysteretic work, included in the total.
    pub(crate) fiber_hysteretic: f64,
    /// Discrete-integrator algorithmic work (`sum(M a1 . du + K u* . du) - (kinetic + strain)` for HHT;
    /// zero for Newmark average acceleration).
    pub(crate) algorithmic: f64,
    pub(crate) error: f64,
}

/// Kinematics at one output sample on every joint DOF (`n_nodes * 6`).
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct SampleKinematics {
    pub(crate) time: f64,
    pub(crate) u: Vec<f64>,
    pub(crate) v: Vec<f64>,
    pub(crate) a_rel: Vec<f64>,
    pub(crate) a_abs: Vec<f64>,
}

/// Resolves the joint masses for a direct history case (its named mass source, else the default).
pub(crate) fn direct_masses<'a>(
    structure: &'a Structure<'_>,
    case: &HistoryCase,
) -> Result<Cow<'a, [[f64; NDF]]>, Error> {
    let model = structure.model;
    match &case.mass_source {
        None => Ok(Cow::Borrowed(&structure.masses)),
        Some(id) if model.same_mass_source(Some(id), None) => Ok(Cow::Borrowed(&structure.masses)),
        Some(id) => {
            let src = model.mass_source_by_id(Some(id)).ok_or_else(|| {
                Error::Invalid(format!(
                    "history case {}: unknown mass source {id}",
                    case.id
                ))
            })?;
            Ok(Cow::Owned(masses_of(structure, &src)))
        }
    }
}

/// Resources for one direct history case (S3r): starts from `base` (`structure.resources`),
/// overridden by any share exposed on the worker thread (`Resources::default().share()`), so an
/// explicitly fixed outer share never shadows the worker's share when cases run side by side.
fn case_resources(base: Resources, entries: usize) -> Resources {
    let mut resources = base;
    if let Some(share) = Resources::default().share() {
        resources.share = Setting::Value(Some(share));
    }
    resources.threads = Setting::Value(crate::run::history_together::history_threads(
        entries,
        resources.threads(),
    ));
    resources
}

/// Use the case's thread count for the effective matrix even outside a worker share.
fn factor_resources_for(case: Resources) -> Resources {
    Resources {
        threads: Setting::Value(case.threads()),
        share: case.share,
        factor_cap: case.factor_cap,
        order: case.order,
        ..Resources::default()
    }
}

/// Assembles the carried mass matrix `M` on the active equations (`0..map.n_eq`).
pub(crate) fn assemble_mass_matrix(
    structure: &Structure<'_>,
    masses: &[[f64; NDF]],
    resources: Resources,
    what: &str,
) -> Result<SymSparse, Error> {
    let map = &structure.map;
    let ties = &structure.ties;
    let mut at: HashMap<(usize, usize), f64> = HashMap::new();
    for (n, mn) in masses.iter().enumerate() {
        if mn.iter().all(|v| *v == 0.0) {
            continue;
        }
        let (carriers, mm) = ties.carry_mass(n, mn);
        let size = NDF * carriers.len();
        for a in 0..size {
            let Some(ea) = map.eq[carriers[a / NDF] * NDF + a % NDF] else {
                continue;
            };
            for b in 0..size {
                let Some(eb) = map.eq[carriers[b / NDF] * NDF + b % NDF] else {
                    continue;
                };
                let v = mm[a * size + b];
                if v != 0.0 {
                    *at.entry((ea, eb)).or_insert(0.0) += v;
                }
            }
        }
    }
    let mut entries: Vec<(usize, usize, f64)> =
        at.into_iter().map(|((a, b), v)| (a, b, v)).collect();
    entries.sort_by_key(|x| (x.0, x.1));
    let probe = SymMatrix::with_resources(map.pattern.clone(), resources);
    if entries.iter().any(|&(a, b, _)| !probe.contains(a, b)) {
        return Err(Error::Invalid(format!(
            "{what}: a mass couples equations the stiffness does not"
        )));
    }
    Ok(SymSparse {
        n: map.n_eq,
        entries,
    })
}

/// Only rigid bodies and fixed link directions read dependent damping forces.
fn needs_link_damping(structure: &Structure<'_>) -> bool {
    !structure.bodies.tree.is_empty() || !structure.fixed_order.is_empty()
}

fn link_damping_joints(structure: &Structure<'_>) -> Vec<bool> {
    if !needs_link_damping(structure) {
        return Vec::new();
    }
    let mut read = vec![false; structure.model.nodes.len()];
    for &(slave, _, parent) in &structure.bodies.tree {
        read[slave] = true;
        read[parent] = true;
    }
    for &(_, _, index) in &structure.fixed_order {
        for &(dof, _) in &structure.ties.taken[index].followers {
            read[dof / NDF] = true;
        }
    }
    read
}

/// Uncarried stiffness blocks touching dependent joints read by a link,
/// for adding stiffness-proportional damping forces `a1 * K_d * v` to link recovery `need`.
#[derive(Default)]
struct TiedStiffnessDamping {
    blocks: Vec<(Vec<usize>, Vec<f64>)>,
}

impl TiedStiffnessDamping {
    fn bytes(&self) -> usize {
        self.blocks.capacity() * std::mem::size_of::<(Vec<usize>, Vec<f64>)>()
            + self
                .blocks
                .iter()
                .map(|(nodes, k)| {
                    nodes.capacity() * std::mem::size_of::<usize>()
                        + k.capacity() * std::mem::size_of::<f64>()
                })
                .sum::<usize>()
    }

    fn add_forces(&self, own: &[bool], a1: f64, v_full: &[f64], out: &mut [f64]) {
        if a1 == 0.0 || self.blocks.is_empty() {
            return;
        }
        for (nodes, k) in &self.blocks {
            let m = nodes.len() * NDF;
            for a in 0..m {
                let dof_a = nodes[a / NDF] * NDF + a % NDF;
                if own[dof_a] {
                    continue;
                }
                let row = &k[a * m..(a + 1) * m];
                let mut sum = 0.0;
                for (b, &kab) in row.iter().enumerate() {
                    let vb = v_full[nodes[b / NDF] * NDF + b % NDF];
                    if vb != 0.0 {
                        sum += kab * vb;
                    }
                }
                out[dof_a] += a1 * sum;
            }
        }
    }
}

/// Builds the stiffness matrix `K_d` used in Rayleigh stiffness-proportional damping `a1 K_d`:
/// first-order elastic frames, shells and simplified walls (no geometric stiffness), edge ties,
/// wall corner springs, joint springs and user links. Hinge damping replaces flexural
/// blocks with the case's condensed short-segment or whole-member blocks.
#[cfg(test)]
pub(crate) fn damping_stiffness_matrix(
    structure: &Structure<'_>,
    first_order: Option<&FirstOrder>,
    damp_hinges: HingeDamping,
    resources: Resources,
    what: &str,
) -> (SymMatrix, Vec<String>) {
    let (kd, _, warnings) = damping_stiffness_matrix_with_tied(
        structure,
        first_order,
        None,
        damp_hinges,
        resources,
        what,
    )
    .expect("unstaged damping");
    (kd, warnings)
}

fn damping_stiffness_matrix_with_tied(
    structure: &Structure<'_>,
    first_order: Option<&FirstOrder>,
    stage: Option<(&StageView, StageBase<'_>)>,
    damp_hinges: HingeDamping,
    resources: Resources,
    what: &str,
) -> Result<(SymMatrix, TiedStiffnessDamping, Vec<String>), Error> {
    let model = structure.model;
    let ties = &structure.ties;
    let map = &structure.map;
    let read = link_damping_joints(structure);
    let needed = |nodes: &[usize]| {
        !read.is_empty()
            && nodes
                .iter()
                .any(|&n| read[n] && (0..NDF).any(|d| !ties.own[n * NDF + d]))
    };
    let mut tied_blocks: Vec<(Vec<usize>, Vec<f64>)> = Vec::new();
    let mut record_tied = |nodes: &[usize], k: &[f64]| {
        if needed(nodes) {
            tied_blocks.push((nodes.to_vec(), k.to_vec()));
        }
    };

    let mut base_blocks = Vec::new();
    if let Some((view, base)) = stage {
        for (i, el) in view.frames(base).iter().enumerate() {
            if view.part_present(view.frame_block_index(i)) {
                if let Some(k) = el.stiffness() {
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k.into_owned(), ties));
                }
            }
        }
        for (i, el) in view.shells(base).iter().enumerate() {
            if view.part_present(view.shell_block_index(i)) {
                if let Some(k) = el.stiffness() {
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k.into_owned(), ties));
                }
            }
        }
        for (i, el) in view.simplified_walls(base).iter().enumerate() {
            if view.part_present(view.swall_block_index(i)) {
                if let Some(k) = el.stiffness() {
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k.into_owned(), ties));
                }
            }
        }
        for (i, el) in view.simplified_slabs(base).iter().enumerate() {
            if view.part_present(view.sslab_block_index(i)) {
                if let Some(k) = el.stiffness() {
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k.into_owned(), ties));
                }
            }
        }
        for (i, el) in view.edge_ties(structure).iter().enumerate() {
            if view.part_present(view.edge_block_index(i)) {
                if let Some(k) = el.stiffness() {
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k.into_owned(), ties));
                }
            }
        }
        for (i, el) in view.wall_joints(structure).iter().enumerate() {
            if view.part_present(view.wall_block_index(i)) {
                if let Some(k) = el.stiffness() {
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k.into_owned(), ties));
                }
            }
        }
        for sh in view.springs.iter().filter(|s| s.present) {
            let flat = sh.k_rest.iter().flatten().copied().collect::<Vec<_>>();
            record_tied(&[sh.node], &flat);
            base_blocks.push(Block::carried(&[sh.node], flat, ties));
        }
    } else {
        match first_order {
            Some(fo) => {
                for blk in &fo.blocks {
                    base_blocks.push(Block {
                        nodes: blk.nodes.clone(),
                        k: blk.k.clone(),
                    });
                }
                if !read.is_empty() {
                    for el in &fo.frames {
                        if !needed(el.joints()) {
                            continue;
                        }
                        record_tied(el.joints(), &el.stiffness().expect("frame stiffness"));
                    }
                    for sh in &fo.shells {
                        if !needed(sh.joints()) {
                            continue;
                        }
                        record_tied(sh.joints(), &sh.stiffness().expect("shell stiffness"));
                    }
                    for sw in &fo.simplified_walls {
                        if !needed(sw.joints()) {
                            continue;
                        }
                        record_tied(
                            sw.joints(),
                            &sw.stiffness().expect("simplified wall stiffness"),
                        );
                    }
                    for ss in &fo.simplified_slabs {
                        if !needed(ss.joints()) {
                            continue;
                        }
                        record_tied(
                            ss.joints(),
                            &ss.stiffness().expect("simplified slab stiffness"),
                        );
                    }
                }
            }
            None => {
                for el in &structure.frames {
                    let k = el.stiffness().expect("frame stiffness").into_owned();
                    record_tied(el.joints(), &k);
                    base_blocks.push(Block::carried(el.joints(), k, ties));
                }
                for sh in &structure.shells {
                    let k = sh.stiffness().expect("shell stiffness").into_owned();
                    record_tied(sh.joints(), &k);
                    base_blocks.push(Block::carried(sh.joints(), k, ties));
                }
                for sw in &structure.simplified_walls {
                    let k = sw
                        .stiffness()
                        .expect("simplified wall stiffness")
                        .into_owned();
                    record_tied(sw.joints(), &k);
                    base_blocks.push(Block::carried(sw.joints(), k, ties));
                }
                for ss in &structure.simplified_slabs {
                    let k = ss
                        .stiffness()
                        .expect("simplified slab stiffness")
                        .into_owned();
                    record_tied(ss.joints(), &k);
                    base_blocks.push(Block::carried(ss.joints(), k, ties));
                }
            }
        }
        for el in &structure.edge_ties {
            if let Some(k) = el.stiffness() {
                let k = k.into_owned();
                record_tied(el.joints(), &k);
                base_blocks.push(Block::carried(el.joints(), k, ties));
            }
        }
        for el in &structure.wall_joints {
            if let Some(k) = el.stiffness() {
                let k = k.into_owned();
                record_tied(el.joints(), &k);
                base_blocks.push(Block::carried(el.joints(), k, ties));
            }
        }
        // Joint springs: exclude one-sided spring components from static K_d (they enter by current
        // contact state in nonlinear histories, matching gaps and hooks).
        let mut spring_blocks = Vec::new();
        crate::structure::blocks::append_blocks(
            &mut spring_blocks,
            crate::structure::element::Group::JointSprings(&structure.joint_springs),
            ties,
            resources,
        );
        let springs = &structure.joint_springs;
        let joint_laws = structure.laws.as_ref().filter(|l| !l.joints.is_empty());
        if let Some(laws) = joint_laws {
            let mut bi = 0usize;
            for n in 0..springs.spring.len() {
                if springs.spring[n].iter().any(|k| *k > 0.0) || springs.has_spread[n] {
                    if let Some((_, rest)) = laws.joints.iter().find(|(j, _)| *j == n) {
                        let flat: Vec<f64> = rest.iter().flatten().copied().collect();
                        record_tied(&[n], &flat);
                        base_blocks.push(Block::carried(&[n], flat, ties));
                    } else {
                        if let Some(k) = springs.at(n).stiffness() {
                            record_tied(&[n], &k);
                        }
                        base_blocks.push(Block {
                            nodes: spring_blocks[bi].nodes.clone(),
                            k: spring_blocks[bi].k.clone(),
                        });
                    }
                    bi += 1;
                }
            }
        } else {
            if !read.is_empty() {
                for n in 0..springs.spring.len() {
                    if (springs.spring[n].iter().any(|k| *k > 0.0) || springs.has_spread[n])
                        && (0..NDF).any(|d| !ties.own[n * NDF + d])
                    {
                        if let Some(k) = springs.at(n).stiffness() {
                            record_tied(&[n], &k);
                        }
                    }
                }
            }
            base_blocks.extend(spring_blocks);
        }
    }

    // Each condensed plane replaces one or more frame pieces. The mesh
    // subtracts their elastic blocks first, then adds the condensed block
    // across the outer joints. These joints can survive a removed frame.
    let mut pieces = HashMap::new();
    if let Some((view, _)) = stage.filter(|_| !model.hinge_damping_blocks.is_empty()) {
        for (i, f) in model.frames.iter().enumerate() {
            let present = Some(view.frame_present(i));
            pieces
                .entry(&f.nodes)
                .and_modify(|old| {
                    if *old != present {
                        *old = None
                    }
                })
                .or_insert(present);
        }
    }
    let mut region = None;
    for (ids, k) in damping::hinge_blocks(
        &model.hinge_damping_blocks,
        &model.member_damping_blocks,
        damp_hinges,
    ) {
        if stage.is_some() {
            let invalid = || {
                Error::Invalid(format!(
                    "{what}: cannot identify the staged hinge damping region from {} to {}",
                    ids[0], ids[1]
                ))
            };
            let subtract = k.iter().step_by(13).sum::<f64>() < 0.;
            let present = if subtract {
                let here = pieces.get(ids).copied().flatten().ok_or_else(invalid)?;
                if region
                    .replace(here)
                    .is_some_and(|previous| previous != here)
                {
                    return Err(invalid());
                }
                here
            } else {
                region.take().ok_or_else(invalid)?
            };
            if !present {
                continue;
            }
        }
        let nodes = ids.each_ref().map(|id| structure.node_index[id]);
        record_tied(&nodes, k);
        base_blocks.push(Block::carried(&nodes, k.clone(), ties));
    }
    let mut kd = SymMatrix::with_resources(map.pattern.clone(), resources);
    assemble(&base_blocks, map, &mut kd);
    let rest_diag = kd.diagonal();

    let mut warnings = Vec::new();
    let mut link_blocks = Vec::new();
    for (li, l) in structure.linear_links.iter().enumerate() {
        if !l.damped || stage.is_some_and(|(v, _)| !v.link_present(l.index)) {
            continue;
        }
        if let Some(fl) = structure.fiber_links.iter().find(|fl| fl.link == li) {
            let k = fl.stiffness();
            record_tied(&l.nodes, &k);
            link_blocks.push(Block::carried(&l.nodes, k, ties));
            continue;
        }
        let link = &model.links[l.index];
        let prop = link
            .property
            .as_ref()
            .and_then(|id| model.link_property(id));
        let mut k_mat = vec![0.0f64; 144];
        let mut any = false;
        for (d, name) in LINK_DIRECTIONS.iter().enumerate() {
            if l.fixed[d] {
                continue;
            }
            let k_dir = match prop.and_then(|p| p.nonlinear.get(*name)) {
                Some(nl) => match nl.law {
                    LawKind::Plastic => Backbone::new(nl.points.clone())
                        .map(|bb| bb.initial_slope(1))
                        .unwrap_or(0.0),
                    LawKind::Gap | LawKind::Hook => 0.0,
                    LawKind::Multilinear => {
                        let pts = &nl.points;
                        let inner = &pts[1..pts.len() - 1];
                        let s = inner.iter().take_while(|p| p[0] <= 0.0).count();
                        let (a, b) = (pts[s], pts[s + 1]);
                        (b[1] - a[1]) / (b[0] - a[0])
                    }
                },
                None => l.k[d],
            };
            if k_dir <= 0.0 {
                continue;
            }
            any = true;
            let row = &l.b[d];
            for a in 0..12 {
                for b in 0..12 {
                    k_mat[a * 12 + b] += k_dir * row[a] * row[b];
                }
            }
        }
        if !any {
            continue;
        }
        record_tied(&l.nodes, &k_mat);
        let blk = Block::carried(&l.nodes, k_mat, ties);
        let size = blk.size();
        let mut max_ratio = 0.0f64;
        for a in 0..size {
            if let Some(ea) = map.eq[blk.dof(a)] {
                let diag_link = blk.k[a * size + a];
                let diag_rest = rest_diag[ea];
                if diag_rest > 0.0 && diag_link > 100.0 * diag_rest {
                    max_ratio = max_ratio.max(diag_link / diag_rest);
                }
            }
        }
        if max_ratio > 100.0 {
            warnings.push(format!(
                    "Warning: {what}: link {} has initial damping stiffness {max_ratio:.0} times the rest of the \
                     structure on its equations (excessive stiffness-proportional damping)",
                    link.id
                ));
        }
        link_blocks.push(blk);
    }
    assemble(&link_blocks, map, &mut kd);
    Ok((
        kd,
        TiedStiffnessDamping {
            blocks: tied_blocks,
        },
        warnings,
    ))
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Scatters active equation values into full joint DOF array (`n_nodes * 6`) and places tied/follower DOFs.
pub(crate) fn scatter_displacements(
    structure: &Structure<'_>,
    u_eq: &[f64],
    n_nodes: usize,
) -> Vec<f64> {
    let mut u = vec![0.0f64; n_nodes * NDF];
    for (kk, eq) in structure.map.eq.iter().enumerate() {
        if let Some(e) = eq {
            u[kk] = u_eq[*e];
        }
    }
    structure.ties.place(&mut u);
    structure.followers.place(&mut u);
    u
}

/// Approximate payload, excluding compression, file headers and restart points.
/// A kind contributes two bounds regardless of the number of samples.
pub(super) fn log_folder_size(structure: &Structure<'_>, case: &HistoryCase) {
    structure.log.line(|| folder_size(structure, case));
}

/// Hand combination fields to the run before reducing the published bounds.
/// A parallel worker has an empty order and hands these on at release instead.
pub(super) fn take_direct_bounds(
    order: &mut combine::Order<'_>,
    case: &HistoryCase,
    max: &mut CaseResults,
    min: &mut CaseResults,
) -> Result<(), Error> {
    let combined = order.every_kind(&case.id);
    order.take_bounds(max, min)?;
    if combined {
        let selected = Kinds::envelopes(case);
        selected.retain(max);
        selected.retain(min);
    }
    Ok(())
}

/// Dispatches a direct-integration history case (`nonlinear: false` vs `nonlinear: true`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_direct_case(
    cases: &mut crate::cases::Cases<'_>,
    case: &HistoryCase,
    kinds: Kinds,
    modal: Option<&ModalResults>,
    woodbury_limit: usize,
    continued: Option<&ContinuedHistory>,
    runs: &Runs<'_>,
    stream: Option<(
        Box<dyn crate::run::history_together::HistoryCaseSink>,
        Option<crate::run::history_together::HistoryRestart>,
    )>,
    stop: &AtomicBool,
    deliver: &mut dyn FnMut(
        Box<dyn crate::run::history_together::HistoryCaseSink>,
        CaseResults,
        CaseResults,
    ) -> Result<(), Error>,
) -> Result<(), Error> {
    if case.is_nonlinear() {
        run_nonlinear_case(
            cases,
            case,
            kinds,
            modal,
            woodbury_limit,
            continued,
            runs,
            stream,
            stop,
            deliver,
        )
    } else {
        run_linear_case(
            cases,
            case,
            kinds,
            modal,
            woodbury_limit,
            stream,
            stop,
            deliver,
        )
    }
}

/// What a history continuing a nonlinear direct history needs to integrate that history again (C4b): the run's
/// modal cases, as `Cases::history` finds a case's modes, and the nonlinear static cases' ends handed on.
pub(crate) struct Runs<'r> {
    pub(crate) first: Option<&'r OtherModal>,
    pub(crate) others: &'r [OtherModal],
    pub(crate) continued: &'r HashMap<Id, ContinuedHistory>,
}

#[cfg(test)]
mod tests;
