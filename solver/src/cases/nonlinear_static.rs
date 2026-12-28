//! Nonlinear static cases: the response of the structure with its one-sided components
//!.
//!
//! The trial forces use the base blocks with law-bearing link directions omitted. Each link law contributes
//! its force directly, and each one-sided joint spring contributes its force less what the base gives it.
//! The tangent remakes the blocks of links and joints that carry components for the present set (open: 0,
//! engaged: k), so a direction held only by an open spring has a true zero there.
//!
//! The elastic one-sided laws make the problem linear once the set of engaged components is known, so a step
//! has converged when the set did not change in the solve and the unbalance is at round-off; the factor is
//! made again only when the set changed.
//!
//! With P-Delta from loads the run's blocks and factor carry the preset's geometric stiffness, which a nonlinear
//! static case does not use: its base is first order, the frames' and shells' blocks kept before
//! the preset (`cases::first_order`). The run's factor then solves only the first iteration; the next is on the
//! case's own tangent.
//!
//! A case with its own P-Delta (`nonlinear.geometry = "p-delta"`) gives its frames and shells, at each trial, the
//! geometric stiffness of its own axial and membrane forces there, in its forces and its tangent (P-Delta from
//! loads' geometric response, `cases::pdelta::geometric_blocks`, on the first-order elements). It is no longer
//! linear once the set is known: the factor is made again while the unbalance is above round-off and has stopped
//! falling on an older tangent.

use crate::dof::NDF;
use crate::elements::LocalLoad;
use crate::model::{Id, LoadCase, DOF_NAMES, LINK_DIRECTIONS};
use crate::nonlinear::{self, Control, Factors, Outcome, Policy, Response, State, Verdict};
use crate::numerics::resources::Resources;
use crate::sparse::{Factor, SymMatrix};
use crate::structure::blocks::{assemble, Block};
use crate::structure::frame_el::Elem;
use crate::structure::hysteresis::{Ahead, Memory};
use crate::structure::laws::{Kept, Law, Laws, Owner, Set};
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::stage::{StageBase, StageView};
use crate::structure::Structure;

/// Whether `case` is a nonlinear static case with its own P-Delta.
pub(crate) fn own_p_delta(case: &LoadCase) -> bool {
    case.nonlinear
        .as_ref()
        .is_some_and(|n| n.geometry == crate::model::Geometry::PDelta)
}

/// A case's own P-Delta: the first-order frames and shells its geometric stiffness is formed on, and its member
/// loads at level 1 (fixed-end forces and loads on the frames), from which each frame's axial force comes; a
/// continued case's also those it carries at every level (`carried`).
#[derive(Clone, Copy)]
pub(crate) struct OwnGeometry<'a> {
    pub(crate) frames: &'a [Elem],
    pub(crate) shells: &'a [ShellEl],
    pub(crate) simplified_walls: &'a [SimplifiedWallEl],
    pub(crate) simplified_slabs: &'a [SimplifiedSlabEl],
    pub(crate) fixed: &'a [[f64; 12]],
    pub(crate) elem_loads: &'a [Vec<LocalLoad>],
    pub(crate) carried: Option<MemberLoads<'a>>,
}

/// The frames' fixed-end forces and member loads of a case.
pub(crate) type MemberLoads<'a> = (&'a [[f64; 12]], &'a [Vec<LocalLoad>]);

/// A continued case's start: the end displacements of the case it continues (every joint DOF) and the load it
/// carries from it on the equations (at every level).
#[derive(Clone, Copy)]
pub(crate) struct Continued<'a> {
    pub(crate) u: &'a [f64],
    pub(crate) rhs: &'a [f64],
    /// Committed law state and any stress-free offsets at that end.
    pub(crate) kept: Option<&'a Kept>,
}

/// Member loads times `level`.
fn scaled_loads(loads: &[LocalLoad], level: f64) -> Vec<LocalLoad> {
    loads
        .iter()
        .map(|l| match *l {
            LocalLoad::Point { dir, p, at } => LocalLoad::Point {
                dir,
                p: level * p,
                at,
            },
            LocalLoad::Distributed {
                dir,
                w1,
                w2,
                from,
                to,
            } => LocalLoad::Distributed {
                dir,
                w1: level * w1,
                w2: level * w2,
                from,
                to,
            },
        })
        .collect()
}

/// Converged when the set did not change in the solve and the relative unbalance is at most this.
pub(crate) const ROUNDOFF: f64 = 1e-8;

/// The size (root of the sum of squares) of a vector on the equations.
pub(crate) fn size_of(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn never(_: &[f64]) -> bool {
    false
}

/// A nonlinear static case's iterations: Newton steps at once, no stall rule on the unbalance (it may rise
/// for a round as the set changes; the cycle test stops a set seen before instead); `tolerance` is only the
/// limit for accepting, with a warning, a step whose set will not settle or whose unbalance stops falling
/// above round-off; a failed step halved up to six times; at most 40 factorizations per case.
pub(crate) const POLICY: Policy = Policy {
    tolerance: 1e-4,
    constant: 0,
    newton: 60,
    leave_constant: never,
    newton_stalled: never,
    halvings: 6,
    factorizations: 40,
};

/// The structure under a nonlinear static case's load with its one-sided components.
pub(crate) struct Static<'a> {
    structure: &'a Structure<'a>,
    /// The base blocks, as the run assembled them (P-Delta's mass springs in, and its preset's geometric
    /// stiffness, unless `own` replaces the frames' and shells').
    blocks: &'a [Block],
    /// The frames' and shells' first-order blocks, with P-Delta from loads.
    own: Option<&'a [Block]>,
    /// Stage view for a staged construction case (None for all unstaged cases).
    stage: Option<(&'a StageView, StageBase<'a>)>,
    /// Carried geometric blocks from a staged source when the continuing case has no P-Delta of its own.
    stage_geo: Option<&'a [Block]>,
    /// Stage right-hand side with idle equations zeroed (empty when unstaged).
    stage_rhs: Vec<f64>,
    /// Stage carried force on equations when computed by [`Static::prepare_stage`].
    stage_carried: Vec<f64>,
    /// The case's own P-Delta, and at the last trial each frame's axial force and the frames' and shells'
    /// blocks with its geometric stiffness (in place of theirs in the base).
    geometry: Option<OwnGeometry<'a>>,
    /// Large-displacement frame state (`"geometry": "large"`), None for all other cases.
    large: Option<crate::cases::large::LargeState<'a>>,
    axial: Vec<f64>,
    factor_axial: Vec<f64>,
    geo: Vec<Block>,
    laws: Option<&'a Laws>,
    /// The case's load on the equations at level 1, and a continued case's carried load (at every level).
    rhs: &'a [f64],
    carried: Option<&'a [f64]>,
    resources: Resources,
    /// The base blocks made again for the tangent (those of the links and joints with components).
    remade: Vec<bool>,
    /// By base block index, the law links' blocks for trial forces, with U1 omitted.
    trial_links: Vec<(usize, Option<Block>)>,
    /// The DOFs of the supports (the reactions' size counts in the unbalance's measure).
    supported: Vec<usize>,
    /// The equations mended in the base factor and the tiny stiffness the mending put there: springs of the
    /// structure in this case as in the linear cases (the run warns of them), in its forces and tangents.
    base_mended: Vec<(usize, f64)>,
    /// Start displacement of each equation in `base_mended` for a staged case (`k (u - u_start)`).
    mended_start: Vec<f64>,
    /// At the last trial: every joint DOF's displacement, its level, the set (each component's segment).
    u: Vec<f64>,
    level: f64,
    set: Set,
    /// The set whose tangent the factor in use is (the base: when the base is a set's tangent).
    base_set: Option<Set>,
    factor_set: Option<Set>,
    /// Whether the factor in use is of the case's own matrix (the run's factor is not with `own` or its own
    /// P-Delta), and whether it was made at the trial before this one.
    exact: bool,
    fresh: bool,
    /// The relative unbalance before the last trial, and the sets the attempt has met.
    prev: f64,
    /// The size of the unbalance at the last trial, and of the load it is judged against where the total load
    /// is nothing: the case's load, in a stage the largest load in place so far.
    unbalance: f64,
    reference: f64,
    time_step: bool,
    seen: Vec<Set>,
    /// Factorizations made.
    pub(crate) factorizations: usize,
    /// Why the last attempt failed.
    pub(crate) stop: Option<String>,
    /// A step accepted above round-off: its relative unbalance.
    pub(crate) accepted: Option<f64>,
    /// The case's own balance target (`nonlinear.tolerance`), if it gives one.
    tolerance: Option<f64>,
    /// The laws with memory (by component; empty without them): the committed memory, and at the last trial
    /// each one's memory, deformation, force and slope (a slope also set with a set for its tangent).
    kept: Kept,
    trial_memory: Vec<Option<Memory>>,
    trial_d: Vec<f64>,
    forces: Vec<f64>,
    slopes: Vec<f64>,
}

impl<'a> Static<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        structure: &'a Structure<'a>,
        blocks: &'a [Block],
        own: Option<&'a [Block]>,
        geometry: Option<OwnGeometry<'a>>,
        rhs: &'a [f64],
        carried: Option<&'a [f64]>,
        resources: Resources,
        mended: &[usize],
    ) -> Static<'a> {
        let laws = structure.laws.as_ref();
        let n_dofs = structure.model.nodes.len() * NDF;
        // Which base block belongs to which link and joint: the assembly order (frames, shells, edge ties,
        // frame-to-wall joints, the links with a spring, the joints with a spring, then any added ones).
        let mut remade = vec![false; blocks.len()];
        let mut trial_links = Vec::new();
        if let Some(laws) = laws {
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
                        let rest = l
                            .stiffness_in(laws.free_directions(li))
                            .map(|k| Block::carried(&l.nodes, k, &structure.ties));
                        trial_links.push((b, rest));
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
        let supported: Vec<usize> = (0..n_dofs)
            .filter(|&kk| kk % NDF < 3 && structure.ties.own[kk] && structure.map.eq[kk].is_none())
            .collect();
        let base_set = laws.map_or(Some(Vec::new()), |l| l.base_set());
        // Each mended equation's own diagonal in the base (a unit stiffness's share when it has none).
        let base_mended = mended
            .iter()
            .map(|&eq| {
                let mut d = 0.0f64;
                for blk in base_blocks(blocks, own) {
                    let size = blk.size();
                    for a in (0..size).filter(|&a| structure.map.eq[blk.dof(a)] == Some(eq)) {
                        for b in (0..size).filter(|&b| structure.map.eq[blk.dof(b)] == Some(eq)) {
                            d += blk.k[a * size + b];
                        }
                    }
                }
                let own = if d.abs() > 0.0 && d.is_finite() {
                    d.abs()
                } else {
                    1.0
                };
                (eq, crate::sparse::MEND * own)
            })
            .collect();
        Static {
            structure,
            blocks,
            own,
            stage: None,
            stage_geo: None,
            stage_rhs: Vec::new(),
            stage_carried: Vec::new(),
            geometry,
            large: None,
            axial: vec![0.0; geometry.map_or(0, |g| g.frames.len())],
            factor_axial: Vec::new(),
            geo: Vec::new(),
            laws,
            rhs,
            carried,
            resources,
            remade,
            trial_links,
            supported,
            base_mended,
            mended_start: Vec::new(),
            u: Vec::new(),
            level: 0.0,
            set: Vec::new(),
            factor_set: base_set.clone(),
            base_set,
            exact: own.is_none() && geometry.is_none(),
            fresh: false,
            prev: f64::INFINITY,
            unbalance: f64::INFINITY,
            reference: size_of(rhs),
            time_step: false,
            seen: Vec::new(),
            factorizations: 0,
            stop: None,
            accepted: None,
            tolerance: None,
            kept: laws.map_or_else(Kept::default, |l| l.fresh()),
            trial_memory: Vec::new(),
            trial_d: Vec::new(),
            forces: Vec::new(),
            slopes: Vec::new(),
        }
        .sized()
    }

    /// Trial storage in component order.
    fn sized(mut self) -> Self {
        let n = self.kept.memory.len();
        self.trial_memory = self.kept.memory.clone();
        self.trial_d = self.kept.d.clone();
        self.forces = self
            .kept
            .memory
            .iter()
            .map(|m| m.as_ref().map_or(0.0, |m| m.force))
            .collect();
        self.slopes = vec![0.0; n];
        self
    }

    /// The case starts from the memory `kept` (a continued case: the memory at the end of the case it
    /// continues).
    pub(crate) fn with_memory(mut self, kept: Option<&Kept>) -> Self {
        if let Some(k) = kept.filter(|_| self.laws.is_some()) {
            self.kept = k.clone();
            self = self.sized();
        }
        self
    }

    /// The case's own balance target (`nonlinear.tolerance`): a step is accepted once its relative
    /// unbalance is at or below it, and never above it. None: today's rule (balance to [`ROUNDOFF`], the
    /// policy's tolerance the limit for accepting a step that will not settle).
    pub(crate) fn with_tolerance(mut self, tolerance: Option<f64>) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// Evaluates forces and tangents on `stage` (with `mended` equations from the stage's own factor,
    /// measuring their tiny holding springs from `u_start` so level 0 is in exact balance).
    pub(crate) fn with_stage(
        mut self,
        stage: &'a StageView,
        base: StageBase<'a>,
        mended: &[usize],
        u_start: &[f64],
    ) -> Self {
        self.stage = Some((stage, base));
        self.stage_rhs = self
            .rhs
            .iter()
            .enumerate()
            .map(|(e, &v)| if stage.idle[e] { 0.0 } else { v })
            .collect();
        self.exact = self.geometry.is_none() || self.time_step;
        self.set_stage_mended(mended, u_start);
        self
    }

    /// Installs carried geometric blocks from a staged source when this case has no P-Delta of its own.
    pub(crate) fn with_stage_geo(mut self, geo: &'a [Block]) -> Self {
        self.stage_geo = Some(geo);
        self
    }

    fn set_stage_mended(&mut self, mended: &[usize], u_start: &[f64]) {
        let Some((stage, base)) = self.stage else {
            return;
        };
        let structure = self.structure;
        self.base_mended = mended
            .iter()
            .map(|&eq| {
                let mut d = 0.0f64;
                for blk in stage.blocks(base.block_base()).flatten() {
                    let size = blk.size();
                    for a in (0..size).filter(|&a| structure.map.eq[blk.dof(a)] == Some(eq)) {
                        for b in (0..size).filter(|&b| structure.map.eq[blk.dof(b)] == Some(eq)) {
                            d += blk.k[a * size + b];
                        }
                    }
                }
                let own = if d.abs() > 0.0 && d.is_finite() {
                    d.abs()
                } else {
                    1.0
                };
                (eq, crate::sparse::MEND * own)
            })
            .collect();
        self.mended_start = mended
            .iter()
            .map(|&eq| u_start.get(eq).copied().unwrap_or(0.0))
            .collect();
    }

    /// Evaluates the stage's carried internal forces at `start_u` (level 0) using the exact same
    /// force function as [`Static::trial`], sets the stage's carried/rhs vectors, and returns the
    /// component set and slopes at the stage's start.
    pub(crate) fn prepare_stage(&mut self, start_u: &[f64], p_new: &[f64]) -> (Set, Vec<f64>) {
        let (stage, _) = self.stage.expect("staged Static");
        if let Some(laws) = self.laws {
            self.factor_set = laws.base_set_in(Some(&stage.components));
        }
        let (ku0, _) = self.evaluate_internal_forces(start_u, 0.0);
        let n_eq = self.structure.map.n_eq;
        let mut carried = vec![0.0; n_eq];
        let mut rhs = vec![0.0; n_eq];
        for (kk, eq) in self.structure.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                if !stage.idle[eq] {
                    carried[eq] = ku0[kk];
                    rhs[eq] = p_new[eq] - ku0[kk];
                }
            }
        }
        self.stage_carried = carried;
        self.stage_rhs = rhs;
        (self.set.clone(), self.slopes.clone())
    }

    /// Assembles the stage's tangent at the last evaluated set/slopes (without base mending or
    /// incrementing `self.factorizations`).
    pub(crate) fn stage_tangent(&self) -> SymMatrix {
        self.stage_tangent_for(&self.set, &self.slopes)
    }

    /// Assembles the stage's tangent at an explicit component `set` and `slopes` (without base
    /// mending or incrementing `self.factorizations`).
    pub(crate) fn stage_tangent_for(&self, set: &[u32], slopes: &[f64]) -> SymMatrix {
        let structure = self.structure;
        let (stage, _) = self.stage.expect("staged Static");
        let mut s = self.linear_tangent();
        if let Some(laws) = self.laws {
            let blocks = laws.blocks_staged(
                Some(stage),
                &structure.elements(),
                &structure.ties,
                set,
                slopes,
            );
            let active = stage.active_map(&structure.map);
            assemble(&blocks, &active, &mut s);
        }
        s
    }

    /// The set of equations carried by the factor at the end of a time step.
    pub(crate) fn stage_factor_set(&self) -> Option<Set> {
        self.factor_set.clone()
    }

    /// Installs the stage's base factor metadata (`base_set` per S2-B and any mended equations).
    pub(crate) fn set_stage_factor(
        &mut self,
        base_set: Option<Set>,
        mended: &[usize],
        u_start: &[f64],
    ) {
        self.base_set = base_set.clone();
        self.factor_set = base_set;
        self.factor_axial = self.axial.clone();
        self.set_stage_mended(mended, u_start);
    }

    /// The balance a step is accepted at, and the most a step that will not settle is accepted at (with a
    /// warning): [`ROUNDOFF`] and the policy's tolerance, or the case's own tolerance for both.
    pub(crate) fn targets(&self, fallback: f64) -> (f64, f64) {
        self.tolerance.map_or((ROUNDOFF, fallback), |t| (t, t))
    }

    /// In balance where the total load is nothing (a structure unloaded again): the loads, forces and reactions
    /// are round-off there and a ratio to them says nothing, so the unbalance is judged against the reference
    /// load.
    fn balanced_at_no_load(&self, target: f64) -> bool {
        self.unbalance <= target * self.reference
    }

    /// The load the unbalance is judged against where the total load is nothing.
    pub(crate) fn reference(&self) -> f64 {
        self.reference
    }

    pub(crate) fn in_time_step(mut self, active: bool) -> Self {
        self.time_step = active;
        self
    }

    pub(crate) fn with_reference(mut self, reference: f64) -> Self {
        self.reference = reference;
        self
    }

    /// Whether the case has laws with memory.
    pub(crate) fn has_memory(&self) -> bool {
        self.laws.is_some_and(|l| l.memory)
    }

    /// Sets the case's large-displacement frame state (`"geometry": "large"`).
    pub(crate) fn with_large(mut self, large: crate::cases::large::LargeState<'a>) -> Self {
        self.large = Some(large);
        self
    }

    /// Whether this case uses large displacements (`"geometry": "large"`).
    pub(crate) fn is_large(&self) -> bool {
        self.large.is_some()
    }

    /// Committed joint rotation matrices (empty when not a large-displacement case).
    pub(crate) fn large_rotations(&self) -> Vec<crate::geometry::turns::Mat3> {
        self.large
            .as_ref()
            .map_or_else(Vec::new, |l| l.committed_rotations().to_vec())
    }

    /// Inner-solve statistics for a large-displacement case.
    pub(crate) fn large_inner_stats(&self) -> crate::cases::large::InnerStats {
        self.large
            .as_ref()
            .map_or_default(crate::cases::large::LargeState::inner_stats)
    }

    /// Solves `(S + D) x = v` in place for a large-displacement case.
    pub(crate) fn solve_large_eq(&mut self, factors: &Factors, v: &mut [f64]) {
        let structure = self.structure;
        self.large
            .as_mut()
            .expect("large-displacement case")
            .solve_eq(structure, factors, v);
    }

    /// Readable label for an equation index (`joint J UX`), for stability stop messages.
    pub(crate) fn eq_label(&self, eq: usize) -> String {
        let (node, dof) = self.structure.map.locate(eq);
        format!(
            "joint {} {}",
            self.structure.model.nodes[node].id,
            DOF_NAMES[dof].to_ascii_uppercase()
        )
    }

    /// The last trial's memory committed: the step it is at is accepted (every accepted step and every
    /// event). Without laws with memory nothing.
    pub(crate) fn commit(&mut self) {
        if let Some(large) = &mut self.large {
            large.commit();
        }
        for i in 0..self.kept.memory.len() {
            if !self.component_present(i) {
                continue;
            }
            if self.kept.memory[i].is_some() {
                self.kept.memory[i] = self.trial_memory[i].clone();
            }
            self.kept.d[i] = self.trial_d[i];
        }
    }

    /// Whether component `i` is present (always true when unstaged).
    pub(crate) fn component_present(&self, i: usize) -> bool {
        self.stage.is_none_or(|(view, _)| view.components[i])
    }

    /// Component `i`'s own deformation (law argument) at `u`, respecting stage start, free and origin.
    pub(crate) fn component_own(&self, i: usize, u: &[f64]) -> f64 {
        let c = &self.laws.expect("laws").components[i];
        match self.stage {
            Some((view, _)) => view.component_own(i, c, u, self.kept.free[i]),
            None => c.deformations(u, self.kept.free[i]).own,
        }
    }

    /// Component set and slopes at `u`, respecting stage presence and deformations.
    pub(crate) fn set_at(&self, u: &[f64]) -> (Set, Vec<f64>) {
        match self.laws {
            Some(l) => match self.stage {
                Some((view, base)) => {
                    let eval = view.eval(self.structure, base, u);
                    l.set_at_staged(Some(&eval), u, Some(&self.kept))
                }
                None => l.set_at(u, Some(&self.kept)),
            },
            None => (Vec::new(), Vec::new()),
        }
    }

    /// Preserve stress-free offsets even for a case with no hysteretic laws.
    fn end_memory(&self) -> Option<Kept> {
        (self.has_memory() || self.kept.free.iter().any(|&x| x != 0.0)).then(|| self.kept.clone())
    }

    /// The committed memory.
    pub(crate) fn kept(&self) -> &Kept {
        &self.kept
    }

    /// What results show of the laws with memory at the committed memory (by component; empty without such
    /// laws).
    pub(crate) fn kept_states(&self) -> Vec<Option<crate::structure::laws::ComponentState>> {
        match self.laws.filter(|l| l.memory) {
            Some(laws) => {
                laws.states_in(&self.kept, self.stage.map(|(v, _)| v.components.as_slice()))
            }
            None => Vec::new(),
        }
    }

    /// The laws with memory's branches and slopes at the last trial (by component).
    pub(crate) fn trial_branches(&self) -> (&[u32], &[f64]) {
        (&self.set, &self.slopes)
    }

    /// The piece component `i` (a law with memory) starts on from its committed memory moving in `dir`.
    pub(crate) fn ahead(&self, i: usize, dir: i8) -> Ahead {
        let laws = self.laws.expect("a law with memory");
        let Law::Memory(h) = &laws.components[i].law else {
            unreachable!("a law with memory")
        };
        let m = self.kept.memory[i].as_ref().expect("its memory");
        h.ahead(m, self.kept.d[i], dir)
    }

    /// Component `i`'s committed memory's last direction.
    pub(crate) fn last_direction(&self, i: usize) -> i8 {
        self.kept.memory[i]
            .as_ref()
            .map_or(1, |m| m.last_direction())
    }

    /// The run log (for the progress lines of a case solved step by step).
    pub(crate) fn log(&self) -> &crate::log::RunLog {
        &self.structure.log
    }

    /// A readable label for component `i` (e.g. `"link ~hinge1 (R3)"`) for stop messages.
    pub(crate) fn component_label(&self, i: usize) -> String {
        let Some(laws) = self.laws else {
            return format!("component {i}");
        };
        let c = &laws.components[i];
        match c.owner {
            Owner::Link(li) => {
                let link = &self.structure.model.links[self.structure.linear_links[li].index];
                format!("link {} ({})", link.id, LINK_DIRECTIONS[c.direction])
            }
            Owner::FiberLink(li) => {
                let link = &self.structure.model.links[self.structure.linear_links[li].index];
                format!("hinge {} fiber {}", link.id, c.direction + 1)
            }
            Owner::Fiber(a) => format!(
                "wall {} fiber {}",
                self.structure.model.areas[a].id,
                c.direction + 1
            ),
            Owner::Joint(n, _) => format!("joint {}", self.structure.model.nodes[n].id),
        }
    }

    fn evaluate_internal_forces(&mut self, u: &[f64], level: f64) -> (Vec<f64>, f64) {
        let structure = self.structure;
        let n_dofs = structure.model.nodes.len() * NDF;
        if let Some(large) = &mut self.large {
            large.evaluate(&structure.ties, u, level);
        }
        // Its own P-Delta: the frames' and shells' blocks with the geometric stiffness at u, the member loads
        // at the level.
        if let Some(g) = self.geometry {
            self.geo = Vec::new();
            let total = g.carried.map(|(cf, cl)| {
                let fixed: Vec<[f64; 12]> = cf
                    .iter()
                    .zip(g.fixed)
                    .map(|(c, f)| std::array::from_fn(|a| c[a] + level * f[a]))
                    .collect();
                let loads: Vec<Vec<LocalLoad>> = cl
                    .iter()
                    .zip(g.elem_loads)
                    .map(|(c, l)| c.iter().cloned().chain(scaled_loads(l, level)).collect())
                    .collect();
                (fixed, loads)
            });
            let scaled = (level != 1.0 && total.is_none()).then(|| {
                let fixed: Vec<[f64; 12]> = g.fixed.iter().map(|f| f.map(|x| level * x)).collect();
                let loads: Vec<Vec<LocalLoad>> = g
                    .elem_loads
                    .iter()
                    .map(|l| scaled_loads(l, level))
                    .collect();
                (fixed, loads)
            });
            let (fixed, loads) = match (&total, &scaled) {
                (Some((f, l)), _) | (None, Some((f, l))) => (&f[..], &l[..]),
                (None, None) => (g.fixed, g.elem_loads),
            };
            let fibers = self
                .laws
                .map(|l| {
                    let present = self.stage.map(|(v, _)| v.components.as_slice());
                    l.fiber_loads_in(present, |i, c| {
                        let Law::Memory(h) = &c.law else {
                            unreachable!()
                        };
                        let own = match self.stage {
                            Some((view, _)) => view.component_own(i, c, u, self.kept.free[i]),
                            None => c.deformations(u, self.kept.free[i]).own,
                        };
                        h.respond(
                            self.kept.memory[i].as_ref().expect("fiber memory"),
                            self.kept.d[i],
                            own,
                        )
                        .force
                    })
                })
                .unwrap_or_default();
            self.geo = match self.stage {
                Some((stage, base)) => crate::cases::pdelta::geometric_blocks_staged(
                    stage,
                    base.block_base(),
                    g.frames,
                    g.shells,
                    g.simplified_walls,
                    g.simplified_slabs,
                    &structure.ties,
                    u,
                    fixed,
                    loads,
                    &fibers,
                    &mut self.axial,
                ),
                None => crate::cases::pdelta::geometric_blocks(
                    g.frames,
                    g.shells,
                    g.simplified_walls,
                    g.simplified_slabs,
                    &structure.ties,
                    u,
                    fixed,
                    loads,
                    &fibers,
                    &mut self.axial,
                ),
            };
        }
        let mut ku = self.linear_force(u);
        // The components: their set and contributions at their joints, in their order, then carried.
        let mut forces = 0.0f64;
        self.set.clear();
        if let Some(laws) = self.laws {
            let mut correction = vec![0.0f64; n_dofs];
            let trials = match self.stage {
                Some((stage, base)) => {
                    let eval = stage.eval(structure, base, u);
                    laws.evaluate_staged(
                        Some(&eval),
                        u,
                        &self.kept,
                        self.factor_set.as_deref(),
                        self.resources,
                    )
                }
                None => laws.evaluate(u, &self.kept, self.factor_set.as_deref(), self.resources),
            };
            for (i, (c, t)) in laws.components.iter().zip(trials).enumerate() {
                let d = t.deformation;
                let f = t.force;
                self.set.push(t.branch);
                self.trial_d[i] = d;
                if let Some(memory) = t.memory {
                    self.slopes[i] = t.tangent;
                    self.forces[i] = f;
                    self.trial_memory[i] = Some(memory);
                }
                forces += f * f;
                let contribution = match c.owner {
                    Owner::Link(_) | Owner::FiberLink(_) => f,
                    Owner::Joint(_, _) | Owner::Fiber(_) => f - c.k_lin * t.total,
                };
                if contribution != 0.0 {
                    for &(dof, coef) in &c.b {
                        correction[dof] += contribution * coef;
                    }
                }
            }
            for n in 0..n_dofs / NDF {
                let f = &correction[n * NDF..n * NDF + NDF];
                if f.iter().all(|x| *x == 0.0) {
                    continue;
                }
                for (cn, fc) in structure.ties.carried(n, f) {
                    for (d, x) in fc.iter().enumerate() {
                        ku[cn * NDF + d] += x;
                    }
                }
            }
        }
        (ku, forces)
    }

    /// The joints and directions of mended equations, for the lift-off warning.
    fn lift_off(&self, mended: &[usize]) -> String {
        let model = self.structure.model;
        let mut named: Vec<String> = Vec::new();
        for &eq in mended {
            let (n, d) = self.structure.map.locate(eq);
            let name = format!(
                "joint {} in {}",
                model.nodes[n].id,
                DOF_NAMES[d].to_uppercase()
            );
            if !named.contains(&name) {
                named.push(name);
            }
        }
        let more = named.len().saturating_sub(5);
        named.truncate(5);
        format!(
            "nothing holds {}{}: lift-off",
            named.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        )
    }
}

impl Response for Static<'_> {
    fn load(&self) -> &[f64] {
        if self.stage.is_some() {
            &self.stage_rhs
        } else {
            self.rhs
        }
    }

    /// The unbalance at `u_eq` and `level`: the load less the internal forces. The relative unbalance is
    /// measured against the loads, the components' forces and the support reactions together (never
    /// converged when that is zero and the unbalance is not).
    fn trial(&mut self, u_eq: &[f64], level: f64, r: &mut [f64]) -> f64 {
        let structure = self.structure;
        let map = &structure.map;
        let u = self.joint_displacements(u_eq);
        let (ku, forces) = self.evaluate_internal_forces(&u, level);
        let carried = if !self.stage_carried.is_empty() {
            Some(self.stage_carried.as_slice())
        } else {
            self.carried
        };
        let rhs = if self.stage.is_some() {
            self.stage_rhs.as_slice()
        } else {
            self.rhs
        };
        let mut loads = 0.0f64;
        for (kk, e) in map.eq.iter().enumerate() {
            if let Some(e) = e {
                if self.stage.is_some_and(|(v, _)| v.idle[*e]) {
                    r[*e] = 0.0;
                    continue;
                }
                let p = match carried {
                    Some(c) => c[*e] + level * rhs[*e],
                    None => level * rhs[*e],
                };
                loads += p * p;
                r[*e] = p - ku[kk];
            }
        }
        for (idx, &(e, k)) in self.base_mended.iter().enumerate() {
            let du = match self.mended_start.get(idx) {
                Some(&u0) => u_eq[e] - u0,
                None => u_eq[e],
            };
            r[e] -= k * du;
        }
        let reactions: f64 = self.supported.iter().map(|&kk| ku[kk] * ku[kk]).sum();
        let mut size = (loads + forces + reactions).sqrt();
        // With no external load a free shrinkage step has only round-off
        // reactions. Its starting imbalance is the useful scale.
        if self.time_step && size.is_finite() && loads == 0. {
            size = size.max(self.reference)
        }
        let rr = size_of(r);
        self.unbalance = rr;
        self.u = u;
        self.level = level;
        if !(size.is_finite() && rr.is_finite()) {
            f64::INFINITY
        } else if size > 0.0 {
            rr / size
        } else if rr == 0.0 {
            0.0
        } else {
            f64::INFINITY
        }
    }

    /// The base blocks, those of the links and joints with components made again for the last trial's set.
    fn tangent(&mut self) -> SymMatrix {
        if let Some(large) = &mut self.large {
            large.build_tangent(&self.structure.ties);
        }
        let structure = self.structure;
        let mut s = self.linear_tangent();
        if let Some(laws) = self.laws {
            let blocks = match self.stage {
                Some((stage, _)) => laws.blocks_staged(
                    Some(stage),
                    &structure.elements(),
                    &structure.ties,
                    &self.set,
                    &self.slopes,
                ),
                None => laws.blocks(
                    &structure.elements(),
                    &structure.ties,
                    &self.set,
                    &self.slopes,
                ),
            };
            if let Some((stage, _)) = self.stage {
                let active = stage.active_map(&structure.map);
                assemble(&blocks, &active, &mut s);
            } else {
                assemble(&blocks, &structure.map, &mut s);
            }
        }
        for &(e, k) in &self.base_mended {
            s.add(e, e, k);
        }
        self.factor_set = Some(self.set.clone());
        self.factor_axial = self.axial.clone();
        self.exact = true;
        self.fresh = true;
        self.factorizations += 1;
        s
    }

    fn state(&self) -> State {
        State {
            u: self.u.clone(),
            axial: self.axial.clone(),
            level: self.level,
        }
    }

    /// Converged: the set did not change in this solve and the unbalance is at round-off. The same set and
    /// a falling unbalance: solve again on the same factor (digits lost). The same set on a mended factor
    /// and the unbalance not falling: a mechanism under load (lift-off), failed; without mending, accepted
    /// at the policy's tolerance. A changed set: a new tangent, unless the set was met before in this
    /// attempt (a cycle: accepted at the tolerance, else failed). With the case's own tolerance (C3): converged
    /// once the unbalance is at or below it, whatever the set; that tolerance also takes the policy's place.
    fn verdict(&mut self, last: f64, policy: &Policy, mended: &[usize]) -> Verdict {
        let prev = std::mem::replace(&mut self.prev, last);
        let (mut target, fallback) = self.targets(policy.tolerance);
        // Reusing an earlier factor leaves a small residual in every step.
        // Keep the accumulated displacement accurate even for eccentric members.
        if self.time_step && self.tolerance.is_none() {
            target = target.min(1e-11)
        }
        if !last.is_finite() {
            self.stop = Some("the displacements grew without bound".into());
            return Verdict::Failed;
        }
        if self.tolerance.is_some() && last <= target {
            return Verdict::Converged;
        }
        if self.factor_set.as_ref() == Some(&self.set) {
            if last <= target {
                return Verdict::Converged;
            }
            // The run's factor, not of the case's matrix: on with the case's own tangent.
            if !self.exact {
                return Verdict::Continue { refactor: true };
            }
            if last < prev {
                self.fresh = false;
                // A stage with its own P-Delta: on the tangent of the axial forces at this trial while the
                // unbalance falls (on the start's tangent it would fall slowly and end right at the target).
                let anew = self.stage.is_some()
                    && self.geometry.is_some()
                    && if self.time_step {
                        last > 0.1 * prev
                    } else {
                        self.axial != self.factor_axial
                    };
                return Verdict::Continue { refactor: anew };
            }
            // A time step asks for less than round-off leaves beside stiff parts: what a stage takes as
            // balanced is enough once the unbalance falls no more.
            if self.time_step && self.tolerance.is_none() && last <= ROUNDOFF {
                return Verdict::Converged;
            }
            // Its own P-Delta, the factor of an older trial's geometric stiffness: one at this trial's.
            if self.geometry.is_some() && !self.fresh {
                return Verdict::Continue { refactor: true };
            }
            // Equations mended anew in this case's tangent (the base's own are springs of the structure).
            let new: Vec<usize> = mended
                .iter()
                .copied()
                .filter(|e| !self.base_mended.iter().any(|(b, _)| b == e))
                .collect();
            if !new.is_empty() {
                self.stop = Some(self.lift_off(&new));
                return Verdict::Failed;
            }
            if self.balanced_at_no_load(target) {
                return Verdict::Converged;
            }
            if last <= fallback {
                self.accepted = Some(last);
                return Verdict::Converged;
            }
            self.stop = Some(format!(
                "the unbalance stays at {last:.2e} with the same parts open and closed"
            ));
            return Verdict::Failed;
        }
        if self.seen.contains(&self.set) {
            if self.balanced_at_no_load(target) {
                return Verdict::Converged;
            }
            if last <= fallback {
                self.accepted = Some(last);
                return Verdict::Converged;
            }
            self.stop = Some("the open and closed parts change back and forth".into());
            return Verdict::Failed;
        }
        self.seen.push(self.set.clone());
        Verdict::Continue { refactor: true }
    }

    fn begin_attempt(&mut self, start: f64) {
        self.prev = start;
        self.seen.clear();
        self.factor_set = self.base_set.clone();
        self.exact = self.time_step
            || ((self.own.is_none() || self.stage.is_some()) && self.geometry.is_none());
        self.fresh = false;
        self.stop = None;
    }
}

impl Static<'_> {
    /// The tangent for the set `set` (a law with memory on its slope in `slopes`; a linear case on a nonlinear
    /// static case's end tangent, a step's tangent).
    pub(crate) fn tangent_for(&mut self, set: Set, slopes: &[f64]) -> SymMatrix {
        self.set = set;
        if !slopes.is_empty() {
            self.slopes = slopes.to_vec();
        }
        self.tangent()
    }

    /// Every joint DOF's displacement from the equations' values (ties and followers placed).
    pub(crate) fn joint_displacements(&self, u_eq: &[f64]) -> Vec<f64> {
        let structure = self.structure;
        let mut u = vec![0.0f64; structure.model.nodes.len() * NDF];
        for (kk, e) in structure.map.eq.iter().enumerate() {
            if let Some(e) = e {
                u[kk] = u_eq[*e];
            }
        }
        structure.ties.place(&mut u);
        structure.followers.place(&mut u);
        u
    }

    /// Sum in structure order. Remove the law directions from each link before
    /// multiplying so their forces come only from the component trials.
    fn linear_force(&self, u: &[f64]) -> Vec<f64> {
        let mut ku = vec![0.0f64; u.len()];
        if let Some((stage, base)) = self.stage {
            let geo = if self.geometry.is_some() {
                Some(self.geo.as_slice())
            } else {
                self.stage_geo
            };
            stage.forces_with_geo(base.block_base(), geo, &self.trial_links, u, &mut ku);
            return ku;
        }
        let mut trial_links = self.trial_links.iter().peekable();
        let skip_frames = self.large.as_ref().map_or(0, |l| l.frame_count());
        for (i, base) in self.base().enumerate() {
            if i < skip_frames {
                continue;
            }
            let blk = match trial_links.next_if(|(index, _)| *index == i) {
                Some((_, Some(rest))) => rest,
                Some((_, None)) => continue,
                None => base,
            };
            let size = blk.size();
            let ub: Vec<f64> = (0..size).map(|b| u[blk.dof(b)]).collect();
            for a in 0..size {
                ku[blk.dof(a)] += (0..size).map(|b| blk.k[a * size + b] * ub[b]).sum::<f64>();
            }
        }
        if let Some(large) = &self.large {
            large.add_frame_forces(&self.structure.ties, &mut ku);
        }
        ku
    }

    /// Components supply their remade blocks after the base assembly.
    fn linear_tangent(&self) -> SymMatrix {
        if let Some((stage, base)) = self.stage {
            let geo = if self.geometry.is_some() {
                Some(self.geo.as_slice())
            } else {
                self.stage_geo
            };
            return stage.assemble_tangent_with_geo(
                self.structure,
                base.block_base(),
                geo,
                &self.remade,
                self.resources,
            );
        }
        let structure = self.structure;
        let mut s = SymMatrix::with_resources(structure.map.pattern.clone(), self.resources);
        for (blk, &remade) in self.base().zip(&self.remade) {
            if !remade {
                assemble(std::slice::from_ref(blk), &structure.map, &mut s);
            }
        }
        s
    }

    /// The case's base blocks at the last trial: the run's, the frames' and shells' replaced by those with the
    /// case's own geometric stiffness, or by the first-order ones.
    fn base(&self) -> impl Iterator<Item = &Block> {
        if let Some(large) = &self.large {
            base_blocks(self.blocks, Some(large.blocks()))
        } else {
            match self.geometry {
                Some(_) => base_blocks(self.blocks, Some(&self.geo)),
                None => base_blocks(self.blocks, self.own),
            }
        }
    }
}

/// A case's base blocks: the run's, the frames' and shells' (the first of them) replaced by `own` when given.
fn base_blocks<'b>(
    blocks: &'b [Block],
    own: Option<&'b [Block]>,
) -> impl Iterator<Item = &'b Block> {
    let own = own.unwrap_or(&[]);
    own.iter().chain(&blocks[own.len()..])
}

/// A nonlinear static case solved: every joint DOF's displacement and the load level reached (1: the whole
/// load; under displacement control the level at the end); a case with steps also its saved steps (the start
/// first, the end last) and why it stopped before its end.
pub(crate) struct Solved {
    pub(crate) u: Vec<f64>,
    pub(crate) level: f64,
    pub(crate) steps: Vec<crate::cases::steps::Reached>,
    pub(crate) stopped: Option<String>,
    /// With laws with memory: the memory at the end (handed to the cases that continue it or take its
    /// stiffness) and what results show of them there (by component); else None and empty.
    pub(crate) kept: Option<Kept>,
    pub(crate) components: Vec<Option<crate::structure::laws::ComponentState>>,
}

/// A staged end handed to [`solve_case_staged`]: the view has `origin` = the end's total
/// displacements, so the solve starts at `u = 0` (movement since the end).
pub(crate) struct StageContinue<'a> {
    pub(crate) view: &'a StageView,
    pub(crate) base: StageBase<'a>,
    pub(crate) stage_geo: Option<&'a [Block]>,
    pub(crate) carried_rhs: &'a [f64],
    pub(crate) kept: Option<&'a Kept>,
    pub(crate) base_set: Option<Set>,
    pub(crate) reference: f64,
}

/// Solves nonlinear static case `id` continuing a staged end (`sc`). The unknown `u` is movement
/// since the staged end (`sc.view.origin = Some(end.u)`), starting at `u = 0`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_case_staged(
    structure: &Structure,
    blocks: &[Block],
    geometry: Option<OwnGeometry>,
    sc: StageContinue<'_>,
    base: &Factor,
    mend: bool,
    mended: &[usize],
    id: &Id,
    rhs: &[f64],
    notes: &mut Vec<String>,
) -> Solved {
    let nl = structure
        .model
        .load_cases
        .iter()
        .find(|c| &c.id == id)
        .and_then(|c| c.nonlinear.as_ref());
    let zeros_eq = vec![0.0; structure.map.n_eq];
    let mut response = Static::new(
        structure,
        blocks,
        sc.base.own,
        geometry,
        rhs,
        Some(sc.carried_rhs),
        base.resources,
        &[],
    )
    .with_memory(sc.kept)
    .with_tolerance(nl.and_then(|n| n.tolerance))
    .with_reference(sc.reference.max(size_of(rhs)))
    .with_stage(sc.view, sc.base, mended, &zeros_eq);
    if let Some(gb) = sc.stage_geo {
        response = response.with_stage_geo(gb);
    }
    response.set_stage_factor(sc.base_set, mended, &zeros_eq);
    let mut factors = Factors::new(base, mend).with_base_mended(mended.to_vec());
    let stepwise = structure
        .laws
        .as_ref()
        .is_some_and(|l| l.multilinear || l.memory);
    if let Some(nl) = nl.filter(|nl| nl.has_steps() || stepwise) {
        return by_steps(
            structure,
            &mut response,
            &mut factors,
            nl,
            None,
            id,
            rhs,
            notes,
        );
    }
    finish_one_step(structure, &mut response, &mut factors, None, id, notes)
}

/// Solves nonlinear static case `id` from no displacement under `rhs` (its load on the equations), the first
/// solve on the base factor `base` (`mended`: its mended equations; `mend`: the model's "continue when
/// unstable"); `own`: the frames' and shells' first-order blocks when the run's carry P-Delta from loads;
/// `geometry`: the case's own P-Delta; `continued`: a continued case's start (its first solve on the tangent
/// there). A case that does not reach its whole load keeps its last converged state (level 0, its start or no
/// displacement, if none) with a warning in `notes`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_case(
    structure: &Structure,
    blocks: &[Block],
    own: Option<&[Block]>,
    geometry: Option<OwnGeometry>,
    continued: Option<Continued>,
    base: &Factor,
    mend: bool,
    mended: &[usize],
    id: &Id,
    rhs: &[f64],
    notes: &mut Vec<String>,
) -> Solved {
    let nl = structure
        .model
        .load_cases
        .iter()
        .find(|c| &c.id == id)
        .and_then(|c| c.nonlinear.as_ref());
    let mut response = Static::new(
        structure,
        blocks,
        own,
        geometry,
        rhs,
        continued.map(|c| c.rhs),
        base.resources,
        mended,
    )
    .with_memory(continued.and_then(|c| c.kept))
    .with_tolerance(nl.and_then(|n| n.tolerance));
    let mut factors = Factors::new(base, mend).with_base_mended(mended.to_vec());
    // Multilinear laws and laws with memory: step by step, event to event.
    let stepwise = structure
        .laws
        .as_ref()
        .is_some_and(|l| l.multilinear || l.memory);
    if let Some(nl) = nl.filter(|nl| nl.has_steps() || stepwise) {
        return by_steps(
            structure,
            &mut response,
            &mut factors,
            nl,
            continued,
            id,
            rhs,
            notes,
        );
    }
    finish_one_step(structure, &mut response, &mut factors, continued, id, notes)
}

fn finish_one_step(
    structure: &Structure,
    response: &mut Static,
    factors: &mut Factors,
    continued: Option<Continued>,
    id: &Id,
    notes: &mut Vec<String>,
) -> Solved {
    let start = continued.map(|c| {
        let mut u_eq = vec![0.0f64; structure.map.n_eq];
        for (kk, e) in structure.map.eq.iter().enumerate() {
            if let Some(e) = e {
                u_eq[*e] = c.u[kk];
            }
        }
        nonlinear::Start { u_eq }
    });
    let outcome = nonlinear::solve_from(
        response,
        factors,
        Control::Load { steps: 1 },
        &POLICY,
        start,
    );
    let made = response.factorizations;
    structure
        .log
        .factor_record(structure, &format!("case {id}"), factors.record());
    match outcome {
        Outcome::Converged {
            iterations,
            unbalance,
            state,
        } => {
            notes.push(match response.accepted {
                None => format!(
                    "Nonlinear static case {id}: {iterations} iteration(s), {made} factorization(s), \
                     relative unbalance {unbalance:.2e}"
                ),
                Some(a) => format!(
                    "Warning: nonlinear static case {id}: accepted at a relative unbalance of {a:.2e} after \
                     {iterations} iteration(s) and {made} factorization(s), the open and closed parts not \
                     settled or digits lost"
                ),
            });
            Solved {
                u: state.u,
                level: state.level,
                steps: Vec::new(),
                stopped: None,
                kept: response.end_memory(),
                components: Vec::new(),
            }
        }
        Outcome::NotConverged {
            iterations,
            last,
            reached,
            ..
        } => {
            let why = response
                .stop
                .take()
                .unwrap_or_else(|| format!("no balance found (relative unbalance {last:.2e})"));
            match reached {
                Some(state) => {
                    notes.push(format!(
                        "Warning: nonlinear static case {id} stopped at {:.4} of its load after {iterations} \
                         iteration(s) and {made} factorization(s): {why}. Its results are at that level",
                        state.level
                    ));
                    Solved {
                        u: state.u,
                        level: state.level,
                        steps: Vec::new(),
                        stopped: None,
                        kept: response.end_memory(),
                        components: Vec::new(),
                    }
                }
                None => {
                    notes.push(format!(
                        "Warning: nonlinear static case {id} did not converge after {iterations} iteration(s) \
                         and {made} factorization(s): {why}. Its results are those of no load (level 0)"
                    ));
                    Solved {
                        u: continued.map_or_else(
                            || vec![0.0; structure.model.nodes.len() * NDF],
                            |c| c.u.to_vec(),
                        ),
                        level: 0.0,
                        steps: Vec::new(),
                        stopped: None,
                        kept: response.end_memory(),
                        components: Vec::new(),
                    }
                }
            }
        }
    }
}

/// A case solved step by step, event to event (`cases::steps`): with displacement control or saved steps, or
/// with a multilinear law.
#[allow(clippy::too_many_arguments)]
pub(crate) fn by_steps(
    structure: &Structure,
    response: &mut Static,
    factors: &mut Factors,
    nl: &crate::model::NonlinearCase,
    continued: Option<Continued>,
    id: &Id,
    rhs: &[f64],
    notes: &mut Vec<String>,
) -> Solved {
    use crate::cases::steps::{solve_steps, Driver, Plan, StepIterations};
    use crate::model::monitors::{JointDof, Measure};
    let dof = |d: JointDof| d as usize;
    let at = |joint: &Id, d: JointDof| structure.node_index[joint] * NDF + dof(d);
    let saving = nl.saving();
    let mut fiber_edge = None;
    let monitored: Vec<(usize, f64)> = match &nl.control {
        None => Vec::new(),
        Some(c) => match (&c.joint, c.dof, &c.monitor) {
            (Some(j), Some(d), _) => vec![(at(j, d), 1.0)],
            (_, _, Some(m)) => {
                let monitor = structure
                    .model
                    .monitors
                    .iter()
                    .find(|x| &x.id == m)
                    .expect("checked");
                match monitor.measure() {
                    Ok(Measure::Joint(j, d)) => vec![(at(j, d), 1.0)],
                    Ok(Measure::Fiber(w, m)) => {
                        let [first, other] = structure.fiber_edges(w, m.steel());
                        fiber_edge = Some(super::steps::FiberEdge {
                            other,
                            compression: m.compression(),
                        });
                        first
                    }
                    Ok(Measure::Terms(terms)) => terms
                        .iter()
                        .map(|t| (at(&t.joint, t.dof), t.factor))
                        .collect(),
                    _ => unreachable!("checked: a displacement monitor"),
                }
            }
            _ => unreachable!("checked: a joint or a monitor"),
        },
    };
    let driver = match nl.control.as_ref().map(|c| c.kind) {
        None => Driver::Load,
        Some(crate::model::ControlKind::Displacement) => Driver::Displacement,
        Some(crate::model::ControlKind::Conjugate) => {
            // sum(P u) / sum|P| over the reference load's translational components.
            let mut c: Vec<f64> = (0..rhs.len())
                .map(|e| {
                    if structure.map.locate(e).1 < 3 {
                        rhs[e]
                    } else {
                        0.0
                    }
                })
                .collect();
            let sum: f64 = c.iter().map(|x| x.abs()).sum();
            for x in &mut c {
                *x /= sum;
            }
            Driver::Conjugate(c)
        }
    };
    let plan = Plan {
        driver,
        fiber_edge,
        monitored,
        target: nl.control.as_ref().map(|c| c.target),
        min_steps: saving.as_ref().map_or(1, |s| s.min_steps),
        max_steps: saving.as_ref().map_or(1, |s| s.max_steps),
        positive_only: saving.as_ref().is_some_and(|s| s.positive_only),
        events: !response.is_large() && nl.events_on(structure.model),
        most_steps: nl.most_steps(),
        iterations: StepIterations::from_model(nl.iterations.as_ref()),
        case: format!("case {id}"),
    };
    let start = continued.map(|c| {
        let mut u_eq = vec![0.0f64; structure.map.n_eq];
        for (kk, e) in structure.map.eq.iter().enumerate() {
            if let Some(e) = e {
                u_eq[*e] = c.u[kk];
            }
        }
        u_eq
    });
    let path = solve_steps(response, factors, structure.laws.as_ref(), &plan, start);
    if let Some(why) = &path.stopped {
        structure.log.progress(|| {
            format!(
                "case {id}: stopped after {} step(s) and {} null step(s): {why}",
                path.steps, path.nulls
            )
        });
    }
    structure
        .log
        .factor_record(structure, &format!("case {id}"), factors.record());
    let end = path.saved.last().expect("the start is saved").clone();
    let stalled = if path.stalls > 0 {
        format!(", stalled {}", path.stalls)
    } else {
        String::new()
    };
    let counts = format!(
        "{} step(s), {} null step(s){stalled}, {} factorization(s)",
        path.steps, path.nulls, path.factorizations
    );
    match &path.stopped {
        None => notes.push(match path.accepted {
            None => format!("Nonlinear static case {id}: {counts}"),
            Some(a) => format!(
                "Warning: nonlinear static case {id}: {counts}, steps accepted at a relative unbalance up to \
                 {a:.2e}"
            ),
        }),
        Some(why) => notes.push(format!(
            "Warning: nonlinear static case {id} stopped at load level {:.4} after {counts}: {why}. Its results \
             are those of the last step it reached",
            end.level
        )),
    }
    if saving.is_some() && path.replaced {
        let (step, level) = path.peak;
        let kept = if path.saved.iter().any(|s| s.path_step == step) {
            "That step is saved."
        } else if plan.positive_only && plan.max_steps > 1 {
            "The positive_only setting skipped that step."
        } else {
            "There was no room to save that step as well as the end."
        };
        notes.push(format!(
            "Nonlinear static case {id}: {} steps taken, {} saved plus the start. The largest load level in magnitude was {level:.6e} at step {step} of the path. {kept} The maximum and minimum cover only the saved steps. Raise save.max_steps to keep more steps.",
            path.steps, path.saved.len() - 1
        ));
    }
    if saving.is_some() {
        for mo in &structure.model.monitors {
            if mo.is_kinematic() {
                notes.push(format!(
                    "Nonlinear static case {id}: monitor {} omitted (joint velocity and acceleration monitors are only recorded on direct-integration history cases)",
                    mo.id
                ));
            }
        }
    }
    Solved {
        u: end.u,
        level: end.level,
        components: end.components.clone(),
        steps: if saving.is_some() {
            path.saved
        } else {
            Vec::new()
        },
        stopped: path.stopped,
        kept: response.end_memory(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::later::RunState;
    use crate::loads::{case_loads, LoadContext};
    use crate::model::Model;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    /// The progress lines of a case solved step by step: with the run log's progress on, one line
    /// per accepted step and per null step, written while the case runs (before the case's own line in
    /// the log); none with progress off; the results the same to the last byte.
    #[test]
    fn progress_lines_count_the_steps_of_a_static_case() {
        // A plastic link pushed past its yield (0.01) to 0.032 under displacement control, 10 steps.
        let model = Model::from_json(
            &serde_json::json!({
                "version": 5,
                "materials": [], "sections": [], "frames": [],
                "nodes": [{"id": "A"}, {"id": "B", "x": 1}],
                "supports": [{"node": "A", "fix": "fixed"},
                             {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
                "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "PL"}],
                "link_properties": [{"id": "PL", "stiffness": {"U1": 2000}, "nonlinear": {"U1": {
                    "law": "plastic", "hysteresis": "kinematic",
                    "points": [[-0.04, -50], [-0.01, -20], [0, 0], [0.01, 20], [0.04, 50]]}}}],
                "load_patterns": [{"id": "P", "node_loads": [{"node": "B", "fx": 1}]}],
                "load_cases": [{"id": "PUSH", "loads": [{"pattern": "P"}], "nonlinear": {
                    "control": {"type": "displacement", "joint": "B", "dof": "UX", "target": 0.032},
                    "save": {"min_steps": 10}}}]
            })
            .to_string(),
        )
        .unwrap();
        let run = |progress: bool| {
            let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
            let sink = lines.clone();
            let log = crate::log::RunLog::new(Box::new(move |l: &str| {
                sink.lock().unwrap().push(l.to_string());
            }));
            let mut options = crate::RunOptions::from_setters();
            options.log = if progress { log.with_progress() } else { log };
            let mut cases = Vec::new();
            let mut results = crate::analyze_with(&model, &options, &mut |c| {
                cases.push(c);
                Ok(())
            })
            .unwrap();
            results.cases = cases;
            let json = serde_json::to_string(&results).unwrap();
            let lines = lines.lock().unwrap().clone();
            (results, json, lines)
        };
        let (results, json, lines) = run(true);
        let note = results
            .notes
            .iter()
            .find(|n| n.starts_with("Nonlinear static case PUSH: "))
            .expect("the case's note");
        let number = |tag: &str| -> usize {
            let at = note.find(tag).unwrap();
            note[..at]
                .rsplit(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap()
                .parse()
                .unwrap()
        };
        let (steps, nulls) = (number(" step(s)"), number(" null step(s)"));
        let accepted: Vec<usize> = (0..lines.len())
            .filter(|&k| lines[k].starts_with("case PUSH: step ") && lines[k].contains(" accepted"))
            .collect();
        let null = lines
            .iter()
            .filter(|l| l.starts_with("case PUSH: step ") && l.contains(" null,"))
            .count();
        println!("{note}\n{}", lines.join("\n"));
        assert!(steps >= 10, "{note}");
        assert_eq!(accepted.len(), steps);
        assert_eq!(null, nulls);
        let case_line = lines
            .iter()
            .position(|l| l.contains("case PUSH (nonlinear static)"))
            .expect("the case's line in the log");
        assert!(accepted.iter().all(|&k| k < case_line));
        assert!(
            lines[accepted[0]].contains("monitored ") && lines[accepted[0]].contains("unbalance "),
            "{}",
            lines[accepted[0]]
        );

        let (_, quiet, quiet_lines) = run(false);
        assert!(!quiet_lines
            .iter()
            .any(|l| l.starts_with("case PUSH: step ")));
        assert_eq!(json, quiet);
    }

    /// A static case's own tolerance (C3, `nonlinear.tolerance`): a step is accepted once its relative
    /// unbalance is at or below it. On a cantilever with its own P-Delta (solved at once) and on a plastic
    /// link pushed with events off (step by step, each step corrected by Newton steps): missing, today's
    /// numbers (balance to round-off, the same counts as before C3); 1e-3, fewer iterations and an
    /// unbalance between round-off and 1e-3; 1e-12, at or below it.
    #[test]
    fn a_static_case_balances_to_its_own_tolerance() {
        let run = |model: serde_json::Value| -> String {
            let model = Model::from_json(&model.to_string()).unwrap();
            let results = crate::analyze(&model).unwrap();
            results
                .notes
                .iter()
                .find(|n| n.contains("onlinear static case G"))
                .expect("the case's note")
                .clone()
        };
        let number = |note: &str, tag: &str| -> f64 {
            let at = note.find(tag).unwrap_or_else(|| panic!("{tag} in {note}"));
            note[at + tag.len()..]
                .split([',', ' '])
                .next()
                .unwrap()
                .parse()
                .unwrap()
        };
        let count = |note: &str, tag: &str| -> usize {
            let at = note.find(tag).unwrap_or_else(|| panic!("{tag} in {note}"));
            note[..at]
                .rsplit(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap()
                .parse()
                .unwrap()
        };
        let column = |tolerance: Option<f64>| {
            let mut nl = serde_json::json!({"geometry": "p-delta"});
            if let Some(t) = tolerance {
                nl["tolerance"] = serde_json::json!(t);
            }
            serde_json::json!({
                "version": 5,
                "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
                "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
                "nodes": [{"id": "b1"}, {"id": "b2", "x": 6.0}, {"id": "t1", "z": 4.0},
                          {"id": "t2", "x": 6.0, "z": 4.0}],
                "frames": [
                    {"id": "c1", "type": "frame", "nodes": ["b1", "t1"], "material": "C", "section": "S"},
                    {"id": "c2", "type": "frame", "nodes": ["b2", "t2"], "material": "C", "section": "S"},
                    {"id": "bm", "type": "frame", "nodes": ["t1", "t2"], "material": "C", "section": "S"}
                ],
                "supports": [{"node": "b1", "fix": "fixed"}, {"node": "b2", "fix": "fixed"}],
                "load_patterns": [{"id": "P", "node_loads": [
                    {"node": "t1", "fx": 20.0, "fz": -250.0}, {"node": "t2", "fz": -250.0}]}],
                "load_cases": [{"id": "G", "loads": [{"pattern": "P"}], "nonlinear": nl}]
            })
        };
        // Missing: the note of the base before C3, to the character.
        let today = run(column(None));
        assert_eq!(
            today,
            "Nonlinear static case G: 4 iteration(s), 1 factorization(s), relative unbalance 5.71e-11"
        );
        let today_iterations = count(&today, " iteration(s)");
        assert!(number(&today, "relative unbalance ") <= ROUNDOFF, "{today}");
        let loose = run(column(Some(1e-3)));
        let unbalance = number(&loose, "relative unbalance ");
        assert!(unbalance <= 1e-3 && unbalance > ROUNDOFF, "{loose}");
        assert!(
            count(&loose, " iteration(s)") < today_iterations,
            "{loose} against {today}"
        );
        let tight = run(column(Some(1e-12)));
        assert!(number(&tight, "relative unbalance ") <= 1e-12, "{tight}");
        assert!(!tight.starts_with("Warning"), "{tight}");

        // Step by step: a multilinear link pushed past its first knot under displacement control, events off.
        let link = |tolerance: Option<f64>| {
            let mut nl = serde_json::json!({
                "control": {"type": "displacement", "joint": "B", "dof": "UX", "target": 0.032},
                "save": {"min_steps": 4}, "events": "off"
            });
            if let Some(t) = tolerance {
                nl["tolerance"] = serde_json::json!(t);
            }
            serde_json::json!({
                "version": 5,
                "materials": [], "sections": [], "frames": [],
                "nodes": [{"id": "A"}, {"id": "B", "x": 1}],
                "supports": [{"node": "A", "fix": "fixed"},
                             {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
                "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "PL"}],
                "link_properties": [{"id": "PL", "stiffness": {"U1": 2000}, "nonlinear": {"U1": {
                    "law": "multilinear",
                    "points": [[-0.04, -50], [-0.01, -20], [0, 0], [0.01, 20], [0.02, 26], [0.04, 30]]}}}],
                "load_patterns": [{"id": "P", "node_loads": [{"node": "B", "fx": 1}]}],
                "load_cases": [{"id": "G", "loads": [{"pattern": "P"}], "nonlinear": nl}]
            })
        };
        let today = run(link(None));
        assert_eq!(
            today,
            "Nonlinear static case G: 4 step(s), 0 null step(s), 5 factorization(s)"
        );
        let loose = run(link(Some(0.2)));
        assert!(!loose.starts_with("Warning"), "{loose}");
        assert!(
            count(&loose, " factorization(s)") < count(&today, " factorization(s)"),
            "{loose} against {today}"
        );
    }

    /// Two joints on a beam, each on a compression-only spring and a gap to an anchor (its effective stiffness
    /// not the engaged one, so the base is no set's tangent); a load that closes both gaps.
    fn model() -> Model {
        Model::from_json(
            &serde_json::json!({
                "version": 2,
                "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
                "nodes": [{"id": "A", "z": 3}, {"id": "C", "x": 4, "z": 3}, {"id": "B"}, {"id": "D", "x": 4}],
                "frames": [{"id": "F", "type": "frame", "nodes": ["A", "C"], "material": "S", "section": "R"}],
                "supports": [
                    {"node": "A", "fix": ["ux", "uy", "rx", "rz"]},
                    {"node": "C", "fix": ["uy", "rx", "rz"]},
                    {"node": "B", "fix": "fixed"}, {"node": "D", "fix": "fixed"}
                ],
                "springs": [
                    {"node": "A", "uz": 400, "one_sided": {"uz": "compression"}},
                    {"node": "C", "uz": 900, "one_sided": {"uz": "compression"}}
                ],
                "links": [
                    {"id": "LA", "type": "linear", "nodes": ["B", "A"], "property": "G"},
                    {"id": "LC", "type": "linear", "nodes": ["D", "C"], "property": "G"}
                ],
                "link_properties": [{"id": "G", "stiffness": {"U1": 100},
                    "nonlinear": {"U1": {"law": "gap", "stiffness": 5000, "opening": 0.004}}}],
                "load_patterns": [{"id": "P", "node_loads": [{"node": "C", "fz": -30, "fx": 2}, {"node": "A", "my": -25}]}],
                "load_cases": [{"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}}]
            })
            .to_string(),
        )
        .unwrap()
    }

    /// The case solved in `steps` load steps: every joint DOF's displacement.
    fn solved(steps: usize) -> Vec<f64> {
        let (prepared, mut notes) = crate::prepare::prepare(&model()).unwrap();
        let mut clock = Clock::new();
        let mut setup =
            Setup::build(&prepared, &mut notes, &mut clock, &Default::default(), None).unwrap();
        let system = setup
            .stiffness
            .factorize(
                &mut setup.structure,
                &mut RunState::default(),
                &mut notes,
                &mut clock,
            )
            .unwrap();
        let structure = &setup.structure;
        let model = structure.model;
        let cx = LoadContext {
            model,
            elems: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: setup.inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
            periods: &[],
            modes: None,
        };
        let (_, rhs) = case_loads(&cx, &model.load_cases[0], None, &mut Vec::new()).unwrap();
        let mut response = Static::new(
            structure,
            &setup.stiffness.blocks,
            None,
            None,
            &rhs,
            None,
            system.factor.resources,
            &[],
        );
        let mut factors = Factors::new(&system.factor, system.mend);
        match nonlinear::solve(
            &mut response,
            &mut factors,
            Control::Load { steps },
            &POLICY,
        ) {
            Outcome::Converged { state, .. } => state.u,
            Outcome::NotConverged { last, .. } => panic!("{steps} steps: {last:e}"),
        }
    }

    #[test]
    fn the_end_does_not_depend_on_the_steps() {
        let one = solved(1);
        let size = one.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        // Both gaps closed.
        let (a, c) = (one[2], one[NDF + 2]);
        assert!(a < -0.004 && c < -0.004, "{a} {c}");
        for steps in [3, 10] {
            let u = solved(steps);
            for (x, y) in u.iter().zip(&one) {
                assert!((x - y).abs() <= 1e-9 * size, "{steps} steps: {x} {y}");
            }
        }
    }

    fn run_step_case(
        model: &Model,
        case_index: usize,
    ) -> (crate::cases::steps::Path, crate::nonlinear::FactorRecord) {
        use crate::cases::steps::{solve_steps, Driver, Plan, StepIterations};
        let (prepared, mut notes) = crate::prepare::prepare(model).unwrap();
        let mut clock = Clock::new();
        let mut setup =
            Setup::build(&prepared, &mut notes, &mut clock, &Default::default(), None).unwrap();
        let system = setup
            .stiffness
            .factorize(
                &mut setup.structure,
                &mut RunState::default(),
                &mut notes,
                &mut clock,
            )
            .unwrap();
        let structure = &setup.structure;
        let m = structure.model;
        let case = &m.load_cases[case_index];
        let nl = case.nonlinear.as_ref().expect("nonlinear case");
        let cx = LoadContext {
            model: m,
            elems: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: setup.inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(m, &structure.groups, g, p),
            periods: &[],
            modes: None,
        };
        let (loaded, rhs) = case_loads(&cx, case, None, &mut Vec::new()).unwrap();
        let geometry = (nl.geometry == crate::model::Geometry::PDelta).then_some(OwnGeometry {
            frames: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            fixed: &loaded.fixed,
            elem_loads: &loaded.elem_loads,
            carried: None,
        });
        let mut response = Static::new(
            structure,
            &setup.stiffness.blocks,
            None,
            geometry,
            &rhs,
            None,
            system.factor.resources,
            &[],
        );
        let mut factors = Factors::new(&system.factor, system.mend);
        let saving = nl.saving();
        let plan = Plan {
            driver: Driver::Load,
            fiber_edge: None,
            monitored: Vec::new(),
            target: None,
            min_steps: saving.as_ref().map_or(1, |s| s.min_steps),
            max_steps: saving.as_ref().map_or(1, |s| s.max_steps),
            positive_only: saving.as_ref().is_some_and(|s| s.positive_only),
            events: nl.events_on(structure.model),
            most_steps: nl.most_steps(),
            iterations: StepIterations::from_model(nl.iterations.as_ref()),
            case: "case".into(),
        };
        let path = solve_steps(
            &mut response,
            &mut factors,
            structure.laws.as_ref(),
            &plan,
            None,
        );
        let record = factors.record().clone();
        (path, record)
    }

    /// A fiber wall with a soft tension branch (1/258 of its compression stiffness) under pure
    /// gravity compression with P-Delta and `events: "off"` must switch to the compression tangent
    /// before its first predictor move: zero null steps and zero negative pivots.
    #[test]
    fn gravity_on_fiber_wall_events_off_has_no_null_steps_or_negative_pivots() {
        let model = Model::from_json(
            &serde_json::json!({
                "version": 5,
                "sections": [],
                "materials": [
                    {
                        "id": "C",
                        "E": 25811000.0,
                        "nu": 0.167,
                        "type": "concrete",
                        "fc": 24000.0,
                        "nonlinear": {
                            "hysteresis": "concrete",
                            "energy_factor": 0.0,
                            "points": [
                                [-0.005, -2640.0],
                                [-0.004, -2640.0],
                                [-0.002, -26400.0],
                                [-0.0019, -26400.0],
                                [-0.00079, -20400.0],
                                [0.0, 0.0],
                                [0.001, 100.0],
                                [0.002, 100.0]
                            ]
                        }
                    },
                    {
                        "id": "S",
                        "E": 200000000.0,
                        "nu": 0.0,
                        "type": "steel",
                        "fy": 525000.0,
                        "nonlinear": {
                            "hysteresis": "kinematic",
                            "points": [
                                [-0.05, -55000.0],
                                [-0.0034, -55000.0],
                                [-0.0032, -550000.0],
                                [-0.003, -550000.0],
                                [-0.002625, -525000.0],
                                [0.0, 0.0],
                                [0.002625, 525000.0],
                                [0.05, 650000.0]
                            ]
                        }
                    }
                ],
                "area_sections": [{
                    "id": "W",
                    "type": "shell-thin",
                    "material": "C",
                    "thickness": 0.25,
                    "wall_reinforcement": {
                        "vertical": 0.004,
                        "concrete": "C",
                        "steel": "S",
                        "bars_out_of_concrete": false,
                        "fibers": {"concrete": 6, "steel": 6}
                    }
                }],
                "nodes": [
                    {"id": "1"},
                    {"id": "2", "x": 2.0},
                    {"id": "3", "x": 2.0, "z": 3.0},
                    {"id": "4", "z": 3.0}
                ],
                "areas": [{"id": "A1", "section": "W", "nodes": ["1", "2", "3", "4"]}],
                "supports": [
                    {"node": "1", "fix": "fixed"},
                    {"node": "2", "fix": "fixed"}
                ],
                "load_patterns": [{
                    "id": "G",
                    "node_loads": [
                        {"node": "3", "fz": -1500.0},
                        {"node": "4", "fz": -1500.0}
                    ]
                }],
                "load_cases": [{
                    "id": "Grav",
                    "loads": [{"pattern": "G"}],
                    "nonlinear": {
                        "geometry": "p-delta",
                        "events": "off",
                        "save": {"min_steps": 10}
                    }
                }]
            })
            .to_string(),
        )
        .unwrap();

        let (path, record) = run_step_case(&model, 0);
        assert!(path.stopped.is_none(), "stopped: {:?}", path.stopped);
        assert_eq!(path.nulls, 0, "expected no null steps");
        assert_eq!(
            record.with_negative, 0,
            "expected no negative pivots, got {} (most {:?})",
            record.with_negative, record.most_negative
        );
        let end = path.saved.last().unwrap();
        assert!((end.level - 1.0).abs() < 1e-12);
        // True strain is purely elastic in compression (~-2.25e-4, well above -7.9e-4).
        let uz = end.u[2 * NDF + 2];
        let eps = uz / 3.0;
        let k_c = (20400.0 / 0.00079) * (2.0 * 0.25);
        let k_s = 200e6 * (0.004 * 2.0 * 0.25);
        let expected_eps = -3000.0 / (k_c + k_s - 3000.0);
        assert!(
            (eps - expected_eps).abs() < 1e-5 * expected_eps.abs(),
            "eps={eps:.6e}, expected={expected_eps:.6e}"
        );
    }

    /// With `events: "off"`, when the predictor crosses a yield knot mid-step, the first Newton
    /// correction must factorize the trial's post-yield tangent (not the stale step-start tangent),
    /// converging in one correction (three factorizations total: start + correction + post-commit).
    #[test]
    fn events_off_uses_trial_tangent_on_first_correction() {
        let model = Model::from_json(
            &serde_json::json!({
                "version": 5,
                "materials": [],
                "sections": [],
                "nodes": [{"id": "1"}, {"id": "2", "x": 1.0}],
                "supports": [
                    {"node": "1", "fix": "fixed"},
                    {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                ],
                "link_properties": [{
                    "id": "P",
                    "stiffness": {"U1": 1000.0},
                    "nonlinear": {
                        "U1": {
                            "law": "plastic",
                            "hysteresis": "kinematic",
                            "points": [[-1.0, -19.0], [-0.01, -10.0], [0.0, 0.0], [0.01, 10.0], [1.0, 19.0]]
                        }
                    }
                }],
                "links": [{"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "P"}],
                "load_patterns": [{"id": "F", "node_loads": [{"node": "2", "fx": 15.0}]}],
                "load_cases": [{
                    "id": "Push",
                    "loads": [{"pattern": "F"}],
                    "nonlinear": {
                        "events": "off",
                        "save": {"min_steps": 1}
                    }
                }]
            })
            .to_string(),
        )
        .unwrap();

        let (path, record) = run_step_case(&model, 0);
        assert!(path.stopped.is_none(), "stopped: {:?}", path.stopped);
        assert_eq!(path.nulls, 0);
        assert_eq!(record.with_negative, 0);
        // 1 factorization at start (elastic slope 1000) + 1 in `correct` it=0 (post-yield slope ~9.09,
        // which lands on the exact bilinear solution in one Newton step) + 1 post-commit refresh.
        // Without updating `next.set`/`next.slopes` before `correct`, `correct` it=0 re-factorizes
        // the stale elastic slope 1000 and wastes an extra factorization.
        assert_eq!(
            path.factorizations, 3,
            "stale tangent in correct it=0 would waste an extra factorization"
        );
        let end = path.saved.last().unwrap();
        let ux = end.u[NDF];
        // Force = 10 + (9 / 0.99) * (u - 0.01) = 15 => u = 0.01 + 5 * 0.99 / 9 = 0.56
        assert!((ux - 0.56).abs() < 1e-10, "ux={ux}");
    }

    /// After a null step under own P-Delta, re-factorizing `at` must restore `response`'s
    /// geometric stiffness to `at` rather than reusing the discarded failed trial's axial loads.
    #[test]
    fn null_step_restores_own_pdelta_geometry_before_refactor() {
        // Fixed-free column (nodes 1-2, ux/ry free): L = 10 m, EI = 1000 => P_cr ~= 24.67 kN.
        // Independent node 3 on a plastic link (elastic slope 800 up to 8 kN, flat slope 0 beyond):
        // level 1.0 predicts u_3 = 12/800 = 0.015 (on the zero-slope plateau), so `correct` runs
        // two iterations (with P = -30 kN > P_cr, giving 2 indefinite factorizations) before
        // failing with a null step. Halving to level 0.5 gives P = -15 kN (< P_cr) and fx = 6 kN
        // (< 8 kN), which converges. Without restoring `trial(&at.u, 0.0)` before `null_restore`,
        // the restored tangent at level 0 still carries P = -30 kN (> P_cr) and adds a 3rd
        // indefinite factorization (and sends the 0 -> 0.5 predictor in the wrong direction).
        let model = Model::from_json(
            &serde_json::json!({
                "version": 5,
                "materials": [{"id": "M", "E": 1.0e6, "nu": 0.3}],
                "sections": [{"id": "C", "A": 1.0, "I22": 1.0e-3, "I33": 1.0e-3, "J": 1.0e-3}],
                "nodes": [
                    {"id": "1"},
                    {"id": "2", "z": 10.0},
                    {"id": "3", "x": 1.0}
                ],
                "frames": [{"id": "F1", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "C"}],
                "link_properties": [{
                    "id": "Cap",
                    "stiffness": {"U1": 800.0},
                    "nonlinear": {
                        "U1": {
                            "law": "plastic",
                            "hysteresis": "kinematic",
                            "points": [[-0.02, -8.0], [-0.01, -8.0], [0.0, 0.0], [0.01, 8.0], [0.02, 8.0]]
                        }
                    }
                }],
                "links": [{"id": "L1", "type": "linear", "nodes": ["1", "3"], "property": "Cap"}],
                "supports": [
                    {"node": "1", "fix": "fixed"},
                    {"node": "2", "fix": ["uy", "rx", "rz"]},
                    {"node": "3", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                ],
                "load_patterns": [{
                    "id": "P",
                    "node_loads": [
                        {"node": "2", "fz": -30.0, "fx": 1.0},
                        {"node": "3", "fx": 12.0}
                    ]
                }],
                "load_cases": [{
                    "id": "Buckle",
                    "loads": [{"pattern": "P"}],
                    "nonlinear": {
                        "geometry": "p-delta",
                        "events": "off",
                        "save": {"min_steps": 1},
                        "max_steps": 1
                    }
                }]
            })
            .to_string(),
        )
        .unwrap();

        let (path, record) = run_step_case(&model, 0);
        assert_eq!(path.steps, 1, "should commit the halved step at level 0.5");
        assert_eq!(
            path.nulls, 1,
            "level 1.0 (fx=12 > cap=8) must trigger one null step"
        );
        let reached = path.saved.last().unwrap();
        assert!(
            (reached.level - 0.5).abs() < 1e-12,
            "level={}",
            reached.level
        );
        assert!(reached.u[NDF] > 0.0, "column tip ux should follow +fx");
        assert_eq!(path.stalls, 1, "level 1.0 must stall before halving");
        assert_eq!(
            record.with_negative, 5,
            "level 1.0 takes 1 lowering + 4 stalled iterations (5 negative-pivot factorizations); null_restore at level 0 must not carry stale P-Delta from the failed trial (would add a 6th)"
        );
    }

    /// Part C2: the stall rule and `newton` cap in static steps without events; static cases with
    /// events on remain unchanged.
    #[test]
    fn static_stall_rule_and_newton_cap_in_steps() {
        // Load-controlled link whose peak force is 10 kN (at d = 0.01) followed by a flat plateau
        // (tiny positive slope 1e-6 so factorization stays nonsingular while unbalance stays stuck):
        // applying P = 20 kN with 1 step (`events: "off"`) cannot balance at level 1.0, so the
        // step stalls, halves to 0.5 (P = 10 kN), and finishes at level 0.5.
        let build = |events: &str, iterations: Option<serde_json::Value>| {
            let mut nl = serde_json::json!({
                "events": events,
                "save": {"min_steps": 1},
                "max_steps": 1
            });
            if let Some(it) = iterations {
                nl["iterations"] = it;
            }
            Model::from_json(
                &serde_json::json!({
                    "version": 5,
                    "materials": [], "sections": [], "frames": [],
                    "nodes": [{"id": "1"}, {"id": "2", "x": 1.0}],
                    "supports": [
                        {"node": "1", "fix": "fixed"},
                        {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                    ],
                    "link_properties": [{
                        "id": "CAP",
                        "stiffness": {"U1": 1000.0},
                        "nonlinear": {
                            "U1": {
                                "law": "multilinear",
                                "points": [[-0.02, -10.0], [-0.01, -10.0], [0.0, 0.0], [0.01, 10.0], [0.02, 10.0]]
                            }
                        }
                    }],
                    "links": [{"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "CAP"}],
                    "load_patterns": [{"id": "P", "node_loads": [{"node": "2", "fx": 20.0}]}],
                    "load_cases": [{"id": "LC", "loads": [{"pattern": "P"}], "nonlinear": nl}]
                })
                .to_string(),
            )
            .unwrap()
        };

        // Default stall = 4: stalls once at level 1.0 after 4 iterations without a new lowest,
        // halves to 0.5, and reaches level 0.5.
        let (path_def, _) = run_step_case(&build("off", None), 0);
        assert_eq!(path_def.nulls, 1);
        assert_eq!(path_def.stalls, 1);
        assert_eq!(path_def.iterations, 4);

        // Smaller stall = 2 gives up after 2 iterations instead of 4.
        let (path_s2, _) = run_step_case(&build("off", Some(serde_json::json!({"stall": 2}))), 0);
        assert_eq!(path_s2.nulls, 1);
        assert_eq!(path_s2.stalls, 1);
        assert_eq!(path_s2.iterations, 2);

        // `newton: 3` with `stall: 4` hits the Newton cap (3 iterations) without counting as a stall.
        let (path_n3, _) = run_step_case(
            &build("off", Some(serde_json::json!({"newton": 3, "stall": 4}))),
            0,
        );
        assert_eq!(path_n3.nulls, 1);
        assert_eq!(path_n3.stalls, 0);
        assert_eq!(path_n3.iterations, 3);

        // Summary note through `analyze` includes `, stalled 1` when a step stalled.
        let res = crate::analyze(&build("off", None)).unwrap();
        assert!(
            res.notes
                .iter()
                .any(|n| n.contains("1 null step(s), stalled 1,")),
            "{:?}",
            res.notes
        );

        // With events on, the event-to-event loop is unchanged (no stall count, stops at peak).
        let (path_ev, _) = run_step_case(&build("on", None), 0);
        assert_eq!(path_ev.stalls, 0);
    }

    /// Part C2: constant-stiffness iterations (`iterations.constant`) in a nonlinear static pushover
    /// with `events: "off"` reach the same balance and saved steps with fewer factorizations.
    #[test]
    fn static_constant_stiffness_iterations_cut_factorizations() {
        // Two-story chain of softening multilinear links with a parallel elastic brace pushed
        // under displacement control with `events: "off"`, crossing multiple knots per step.
        let build = |iterations: Option<serde_json::Value>| {
            let mut nl = serde_json::json!({
                "events": "off",
                "control": {"type": "displacement", "joint": "3", "dof": "UX", "target": 0.08},
                "save": {"min_steps": 5, "max_steps": 60}
            });
            if let Some(it) = iterations {
                nl["iterations"] = it;
            }
            Model::from_json(
                &serde_json::json!({
                    "version": 5,
                    "materials": [], "sections": [], "frames": [],
                    "nodes": [{"id": "1"}, {"id": "2", "x": 1.0}, {"id": "3", "x": 2.0}],
                    "supports": [
                        {"node": "1", "fix": "fixed"},
                        {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                        {"node": "3", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                    ],
                    "link_properties": [
                        {
                            "id": "SOFT1",
                            "stiffness": {"U1": 2000.0},
                            "nonlinear": {
                                "U1": {
                                    "law": "multilinear",
                                    "points": [
                                        [-0.10, -25.0], [-0.04, -22.0], [-0.02, -18.0], [-0.01, -13.0], [-0.004, -8.0],
                                        [0.0, 0.0],
                                        [0.004, 8.0], [0.01, 13.0], [0.02, 18.0], [0.04, 22.0], [0.10, 25.0]
                                    ]
                                }
                            }
                        },
                        {
                            "id": "SOFT2",
                            "stiffness": {"U1": 1500.0},
                            "nonlinear": {
                                "U1": {
                                    "law": "multilinear",
                                    "points": [
                                        [-0.10, -21.0], [-0.035, -18.0], [-0.018, -14.0], [-0.008, -9.0], [-0.003, -4.5],
                                        [0.0, 0.0],
                                        [0.003, 4.5], [0.008, 9.0], [0.018, 14.0], [0.035, 18.0], [0.10, 21.0]
                                    ]
                                }
                            }
                        },
                        {
                            "id": "BRACE",
                            "stiffness": {"U1": 200.0}
                        }
                    ],
                    "links": [
                        {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "SOFT1"},
                        {"id": "L2", "type": "linear", "nodes": ["2", "3"], "property": "SOFT2"},
                        {"id": "L3", "type": "linear", "nodes": ["1", "3"], "property": "BRACE"}
                    ],
                    "load_patterns": [{"id": "P", "node_loads": [{"node": "2", "fx": 0.4}, {"node": "3", "fx": 1.0}]}],
                    "load_cases": [{"id": "PUSH", "loads": [{"pattern": "P"}], "nonlinear": nl}]
                })
                .to_string(),
            )
            .unwrap()
        };

        let fact_count = |notes: &[String]| -> usize {
            let line = notes
                .iter()
                .find(|n| n.contains("static case PUSH:"))
                .unwrap_or_else(|| panic!("missing note: {notes:?}"));
            let before = line
                .split(" factorization(s)")
                .next()
                .expect("factorization(s)");
            before
                .split_whitespace()
                .last()
                .expect("count")
                .parse::<usize>()
                .expect("usize")
        };
        let newton_only = crate::analyze(&build(None)).unwrap();
        let with_const = crate::analyze(&build(Some(
            serde_json::json!({"constant": 10, "newton": 40, "stall": 4}),
        )))
        .unwrap();
        let f_newton = fact_count(&newton_only.notes);
        let f_const = fact_count(&with_const.notes);
        let steps_n: Vec<_> = newton_only
            .cases
            .iter()
            .filter(|c| c.id.0 == "PUSH")
            .collect();
        let steps_c: Vec<_> = with_const
            .cases
            .iter()
            .filter(|c| c.id.0 == "PUSH")
            .collect();
        assert_eq!(steps_n.len(), steps_c.len());
        assert!(steps_n.len() >= 6, "steps={}", steps_n.len());
        assert!(
            f_const < f_newton,
            "expected fewer factorizations: const={f_const} vs newton={f_newton}"
        );
        for (a, b) in steps_n.iter().zip(&steps_c) {
            let rx_a: f64 = a.reactions.iter().map(|r| r.values.fx).sum();
            let rx_b: f64 = b.reactions.iter().map(|r| r.values.fx).sum();
            assert!(
                (rx_a - rx_b).abs() <= 1e-4 * rx_a.abs().max(1.0),
                "base shear {rx_a} vs {rx_b}"
            );
            let ux_a = a.displacements[2].values.ux;
            let ux_b = b.displacements[2].values.ux;
            assert!((ux_a - ux_b).abs() <= 1e-8, "ux {ux_a} vs {ux_b}");
        }
    }

    #[test]
    fn staged_static_response_holds_idle_equations_and_solves_from_start() {
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "S1", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "nodes": [
                {"id": "B", "x": 0, "y": 0, "z": 0},
                {"id": "M", "x": 0, "y": 0, "z": 3},
                {"id": "T", "x": 0, "y": 0, "z": 7}
            ],
            "supports": [{"node": "B", "fix": "fixed"}],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["B", "M"], "material": "M", "section": "S1"},
                {"id": "C2", "type": "frame", "nodes": ["M", "T"], "material": "M", "section": "S1"}
            ],
            "groups": [
                {"id": "G1", "frames": ["C1"]},
                {"id": "G2", "frames": ["C2"]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stages": [
                        {"name": "L1", "add": [{"group": "G1"}]},
                        {"name": "L2", "add": [{"group": "G2"}]},
                        {"name": "L3", "remove": [{"group": "G2"}]}
                    ]
                }
            }]
        }"#;
        let m = Model::from_json(json).unwrap();
        let (s, blocks) = Structure::build(
            &m,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        let base = crate::structure::stage::StageBase {
            frames: &s.frames,
            shells: &s.shells,
            simplified_walls: &s.simplified_walls,
            simplified_slabs: &s.simplified_slabs,
            blocks: &blocks,
            own: None,
        };
        let stages = m.load_cases[0].stages();
        let v1 = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &vec![0.0; m.nodes.len() * NDF])
            .unwrap();

        // Put a huge load on every equation (including TOP's idle ones): TOP must stay bit-for-bit 0.0.
        let rhs = vec![1.0e5; s.map.n_eq];
        let k1 = v1.assemble_tangent(&s, base.block_base(), &[], Resources::default());
        let (factor, _) = k1.factorize().unwrap();
        let mut resp = Static::new(
            &s,
            &blocks,
            None,
            None,
            &rhs,
            None,
            Resources::default(),
            &[],
        )
        .with_stage(&v1, base, &[], &[]);
        // `tangent_for` must also assemble the stage's blocks.
        let k1_for = resp.tangent_for(Vec::new(), &[]);
        for d in 0..NDF {
            let eq = s.map.eq[2 * NDF + d].unwrap();
            let p = k1_for.position(eq, eq).unwrap();
            assert_eq!(k1_for.values()[p], 1.0);
        }
        let mut factors = Factors::new(&factor, false);
        let u1 = match nonlinear::solve_from(
            &mut resp,
            &mut factors,
            Control::Load { steps: 1 },
            &POLICY,
            None,
        ) {
            Outcome::Converged { state, .. } => state.u,
            _ => panic!("stage 1 solve must converge"),
        };
        for d in 0..NDF {
            assert_eq!(u1[2 * NDF + d].to_bits(), 0.0f64.to_bits());
        }
        assert_ne!(u1[NDF], 0.0);

        // Add C2, move TOP to non-zero, then remove C2: TOP's idle equations keep their exact
        // stage-2 bits under any load, while `shown` reports exact 0.0.
        let v2 = v1.next(&s, base, &stages[1], &u1).unwrap();
        let mut u2 = u1.clone();
        for d in 0..NDF {
            u2[2 * NDF + d] = -0.012345 * (d as f64 + 1.0);
        }
        let v3 = v2.next(&s, base, &stages[2], &u2).unwrap();
        let u2_eq: Vec<f64> = (0..s.map.n_eq)
            .map(|e| {
                let (n, d) = s.map.locate(e);
                u2[n * NDF + d]
            })
            .collect();
        let k3 = v3.assemble_tangent(&s, base.block_base(), &[], Resources::default());
        let (f3, _) = k3.factorize().unwrap();
        let mut resp3 = Static::new(
            &s,
            &blocks,
            None,
            None,
            &rhs,
            None,
            Resources::default(),
            &[],
        )
        .with_stage(&v3, base, &[], &u2_eq);
        let mut factors3 = Factors::new(&f3, false);
        let u3 = match nonlinear::solve_from(
            &mut resp3,
            &mut factors3,
            Control::Load { steps: 1 },
            &POLICY,
            Some(nonlinear::Start { u_eq: u2_eq }),
        ) {
            Outcome::Converged { state, .. } => state.u,
            _ => panic!("stage 3 solve must converge"),
        };
        let shown3 = v3.shown(&u3);
        for d in 0..NDF {
            assert_eq!(u3[2 * NDF + d].to_bits(), u2[2 * NDF + d].to_bits());
            assert_eq!(shown3[2 * NDF + d].to_bits(), 0.0f64.to_bits());
        }
    }

    #[test]
    fn staged_mended_holding_spring_is_zero_at_stage_start() {
        use crate::nonlinear::Response;
        use crate::structure::stage::StageBase;
        let json = r#"{
            "version": 5,
            "materials": [{"id": "C", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "COL", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "nodes": [
                {"id": "1", "x": 0, "y": 0, "z": 0},
                {"id": "2", "x": 0, "y": 0, "z": 4}
            ],
            "supports": [
                {"node": "1", "fix": ["ux", "uy", "uz", "rx", "rz"]},
                {"node": "2", "fix": ["uy", "rx", "rz"]}
            ],
            "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "COL"}],
            "groups": [{"id": "G1", "frames": ["C1"]}],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {"stages": [{"name": "S1", "add": [{"group": "G1"}]}]}
            }]
        }"#;
        let m = Model::from_json(json).unwrap();
        let (s, blocks) = Structure::build(
            &m,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        let base = StageBase {
            frames: &s.frames,
            shells: &s.shells,
            simplified_walls: &s.simplified_walls,
            simplified_slabs: &s.simplified_slabs,
            blocks: &blocks,
            own: None,
        };
        let v1 = StageView::empty(&s, base)
            .next(
                &s,
                base,
                &m.load_cases[0].stages()[0],
                &vec![0.0; m.nodes.len() * NDF],
            )
            .unwrap();
        let k = v1.assemble_tangent(&s, base.block_base(), &[], Resources::default());
        let (_, _, mended) = k.factorize_mended();
        assert!(!mended.is_empty());
        let mended_eqs: Vec<usize> = mended.iter().map(|x| x.equation).collect();

        // Start from a non-zero prior displacement u_start: at level 0 with carried = K u_start,
        // the mended holding spring must contribute exact 0.0 so the residual is exact 0.0.
        let mut u_full = vec![0.0; m.nodes.len() * NDF];
        u_full[NDF] = 5.0e-4;
        u_full[4] = 1.25e-4;
        u_full[NDF + 4] = 1.25e-4;
        let mut u_eq = vec![0.0; s.map.n_eq];
        let mut carried_full = vec![0.0; m.nodes.len() * NDF];
        v1.forces(base.block_base(), &u_full, &mut carried_full);
        let mut carried = vec![0.0; s.map.n_eq];
        for (kk, eq) in s.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                u_eq[eq] = u_full[kk];
                carried[eq] = carried_full[kk];
            }
        }
        let rhs = vec![0.0; s.map.n_eq];
        let mut resp = Static::new(
            &s,
            &blocks,
            None,
            None,
            &rhs,
            Some(&carried),
            Resources::default(),
            &mended_eqs,
        )
        .with_stage(&v1, base, &mended_eqs, &u_eq);
        let mut r = vec![0.0; s.map.n_eq];
        let unbal = resp.trial(&u_eq, 0.0, &mut r);
        assert_eq!(unbal, 0.0);
        assert!(
            r.iter().all(|&x| x == 0.0),
            "nonzero residual at level 0: {r:?}"
        );
    }
}
