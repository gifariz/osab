//! Results worked out from the displacements: a case's element forces, then each kind of results from
//! them (primary results, frames, shells, stories, piers and spandrels), at the run and later alike.

pub(crate) mod balance;
pub(crate) mod frames;
pub(crate) mod history;
pub(crate) mod laws;
pub(crate) mod link_extra;
pub(crate) mod links;
pub(crate) mod piers;
pub(crate) mod primary;
pub(crate) mod shells;
pub(crate) mod stations;
pub mod stories;

use crate::axes;
use crate::dof::NDF;
use crate::elements::LocalLoad;
use crate::loads::{Loaded, Resultant};
use crate::model::{coords, ComboType, Id, PDeltaMethod};
use crate::numerics::resources::Resources;
use crate::piers::Cuts;
use crate::results::{CaseResults, ElementResults};
use crate::story::Stories;
use crate::structure::element::{Element, ElementRef, Elements, Group, Order};
use crate::structure::frame_el::Elem;
use crate::structure::hidden::{EdgeTie, WallJoint};
use crate::structure::laws::{ComponentState, Corrections, LinkU1};
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::stage::{BlockBase, StageBase, StageView};
use crate::structure::{with_added_notes, Structure};
use crate::timing;

/// One case's element forces: each element's K u at its joints (global axes), computed once and shared
/// by the kinds of results below.
#[derive(Default)]
struct Forces {
    /// Each frame's results without stations (in its element axes), and its end forces at its joints.
    frames: Vec<(ElementResults, [f64; 12])>,
    shells: Vec<Vec<f64>>,
    simplified_walls: Vec<Vec<f64>>,
    simplified_slabs: Vec<Vec<f64>>,
    springs: Vec<Vec<f64>>,
    edges: Vec<Vec<f64>>,
    /// Each linear link's spring forces at its two joints (global).
    links: Vec<Vec<f64>>,
}

impl Forces {
    /// Visit the element forces already worked out for this case, one at a time, in the order the sums over
    /// elements take them. Pier cuts end before the links.
    fn each<'a>(
        &'a self,
        elements: Elements<'a>,
        links: bool,
        mut visit: impl FnMut(ElementRef<'a>, &'a [usize], &'a [f64]),
    ) {
        elements.groups(Order::Sums, &[], |group| {
            let include = match group {
                Group::JointSprings(_) | Group::Added(_) => false,
                Group::Links(_) => links,
                _ => true,
            };
            if !include {
                return;
            }
            group.each(|el| {
                let (nodes, force) = match el {
                    ElementRef::Frame(i, e) => {
                        (e.joints(), self.frames.get(i).map(|(_, f)| &f[..]))
                    }
                    ElementRef::Shell(i, e) => (e.joints(), self.shells.get(i).map(Vec::as_slice)),
                    ElementRef::SimplifiedWall(i, e) => {
                        (e.joints(), self.simplified_walls.get(i).map(Vec::as_slice))
                    }
                    ElementRef::SimplifiedSlab(i, e) => {
                        (e.joints(), self.simplified_slabs.get(i).map(Vec::as_slice))
                    }
                    ElementRef::WallJoint(i, e) => {
                        (e.joints(), self.springs.get(i).map(Vec::as_slice))
                    }
                    ElementRef::EdgeTie(i, e) => (e.joints(), self.edges.get(i).map(Vec::as_slice)),
                    ElementRef::Link(i, e) => (e.joints(), self.links.get(i).map(Vec::as_slice)),
                    ElementRef::JointSpring(_) | ElementRef::Added(_) => return,
                };
                if let Some(force) = force {
                    visit(el, nodes, force);
                }
            });
        });
    }

    /// `work` of every element [`Forces::each`] visits, each handed to `take` in that order: on one thread straight
    /// from [`Forces::each`] (no list made), else on the run's threads a block at a time
    /// ([`Resources::map_blocks`]). The same sums in the same order either way.
    fn map_each<'a, R: Send>(
        &'a self,
        resources: &Resources,
        elements: Elements<'a>,
        links: bool,
        work: impl Fn(&(ElementRef<'a>, &'a [usize], &'a [f64])) -> R + Sync,
        mut take: impl FnMut(R),
    ) {
        if resources.threads() == 1 {
            self.each(elements, links, |el, ids, fe| take(work(&(el, ids, fe))));
        } else {
            let list = self.list(elements, links);
            resources.map_blocks(&list, crate::parallel::BLOCK, work, take);
        }
    }

    /// The elements [`Forces::each`] visits, in its order, each with its joints and its forces at them: for
    /// work on the run's threads.
    fn list<'a>(
        &'a self,
        elements: Elements<'a>,
        links: bool,
    ) -> Vec<(ElementRef<'a>, &'a [usize], &'a [f64])> {
        let mut out = Vec::new();
        self.each(elements, links, |el, nodes, force| {
            out.push((el, nodes, force))
        });
        out
    }
}

/// The geometry used for recovery, made once per run: the story and pier cuts, the centre of the equilibrium
/// check's sums. Changing bending modifiers leaves it valid, so a reanalysis keeps it between solves.
pub(crate) struct RecoveryPlan {
    /// The story cuts for the story results (none without at least two levels: the base and one story).
    stories: Option<Stories>,
    /// The pier and spandrel cuts.
    pub(crate) piers: Option<Cuts>,
    /// The area each edge constraint belongs to (by its index in the model).
    edge_area: Vec<usize>,
    /// The point the equilibrium check's sums are taken about.
    centre: [f64; 3],
    /// The notes making the plan added (finding the piers and spandrels), kept for a reanalysis to add again
    /// on each solve that reuses the plan (see `with_added_notes`); empty when the plan is not kept.
    notes: Vec<String>,
}

impl RecoveryPlan {
    fn new(structure: &Structure<'_>, notes: &mut Vec<String>) -> Self {
        let model = structure.model;
        // One case's results from its joint displacements `u` (ties and followers placed) and its loads:
        // element forces (frames at their output stations), reactions, the equilibrium check, the base reactions and the story results.
        let stories = crate::story::Stories::new(model);
        // Piers and spandrels: their cuts, and the area each edge constraint belongs to.
        let walls = match &model.wall_sections {
            Some(w) => std::borrow::Cow::Borrowed(w),
            None => std::borrow::Cow::Owned(crate::piers::sections(model, notes)),
        };
        let piers = crate::piers::Cuts::new(model, &walls);
        let edge_area: Vec<usize> = model
            .edge_constraints
            .iter()
            .map(|ec| structure.area_index[&ec.area])
            .collect();

        // The equilibrium check's sums are taken about the middle of the joints that can carry a load or a
        // reaction (`balance`).
        let centre = balance::centre(
            model
                .nodes
                .iter()
                .enumerate()
                .filter(|(i, n)| structure.attached[*i] || n.diaphragm.is_some())
                .map(|(_, n)| coords(n)),
        );
        Self {
            stories,
            piers,
            edge_area,
            centre,
            notes: Vec::new(),
        }
    }
}

/// A recovery plan owned, or lent to a recovery with other frames and shells ([`Recover::with_elements`]).
pub(crate) enum Held<'a> {
    Own(Box<RecoveryPlan>),
    Lent(&'a RecoveryPlan),
}

impl std::ops::Deref for Held<'_> {
    type Target = RecoveryPlan;
    fn deref(&self) -> &RecoveryPlan {
        match self {
            Held::Own(plan) => plan,
            Held::Lent(plan) => plan,
        }
    }
}

/// What the recovery of a case's results needs besides the structure.
pub(crate) struct Recover<'a> {
    pub(crate) structure: &'a Structure<'a>,
    /// Resource share used by recovery loops (defaults to `structure.resources`; overridden per
    /// case by [`Recover::with_resources`] when direct histories run side by side).
    pub(crate) resources: Resources,
    /// The frames and shells the results are worked out with: the structure's, or a nonlinear static case's
    /// own ([`Recover::with_elements`]).
    frames: &'a [Elem],
    shells: &'a [ShellEl],
    simplified_walls: &'a [SimplifiedWallEl],
    simplified_slabs: &'a [SimplifiedSlabEl],
    edges: &'a [EdgeTie],
    walls: &'a [WallJoint],
    /// The kinds of results the run works out (see `crate::later::set_at_run`); `primary` always.
    pub(crate) at_run: &'a [crate::later::Kind],
    /// P-Delta from the mass: the negative springs at the joints with mass.
    mass_springs: &'a [[f64; NDF]],
    /// P-Delta from loads: the frames' end forces carry the P-Delta moment.
    pd_frames: bool,
    /// A linear case on a nonlinear static case's end tangent: the laws' set there, each component on its
    /// stiffness in it (a law with memory on its slope in the second list).
    frozen: Option<(&'a [u32], &'a [f64])>,
    /// A nonlinear static case with laws with memory: what results show of them (by component) at the state
    /// recovered, their forces among it.
    memory: Option<&'a [Option<ComponentState>]>,
    free: &'a [f64],
    /// Dynamic forces at dependent DOFs, before carrying them to the independent joints.
    inertia: &'a [f64],
    /// Modal and stiffness damping forces at dependent DOFs, for links' forces only.
    link_damping: &'a [f64],
    /// The dynamic part of the residual on the free equations, for a Newmark sample.
    motion: Option<&'a [f64]>,
    /// Stage view for recovering a staged construction case (None for all unstaged cases).
    stage: Option<(&'a StageView, StageBase<'a>)>,
    /// Large displacements: per-frame corotational states (None for all other cases).
    large: Option<&'a [crate::elements::turned::FrameState]>,
    pub(crate) plan: Held<'a>,
}

impl<'a> Recover<'a> {
    /// The recovery of `structure`'s cases (adds the notes of finding the piers and spandrels to `notes`).
    pub(crate) fn new(
        structure: &'a Structure<'a>,
        at_run: &'a [crate::later::Kind],
        mass_springs: &'a [[f64; NDF]],
        notes: &mut Vec<String>,
    ) -> Recover<'a> {
        Self::reusing(structure, at_run, mass_springs, notes, None)
    }

    /// [`Recover::new`], with a recovery plan a reanalysis keeps between solves. `reuse` has three meanings:
    /// - `None`: nothing is kept (an ordinary run); the plan is made here and its notes are not recorded.
    /// - `Some` of an empty slot: the reanalysis's first solve (or the first after its plan was dropped); the
    ///   plan is made here and records the notes it adds.
    /// - `Some` of a filled slot: the plan is taken out of the slot and its recorded notes are added again.
    ///
    /// Either way a given slot is left empty; the caller puts the plan back after the cases (see
    /// `run::solve_setup`).
    pub(crate) fn reusing(
        structure: &'a Structure<'a>,
        at_run: &'a [crate::later::Kind],
        mass_springs: &'a [[f64; NDF]],
        notes: &mut Vec<String>,
        reuse: Option<&mut Option<RecoveryPlan>>,
    ) -> Recover<'a> {
        let plan = match reuse {
            Some(slot) => match slot.take() {
                Some(plan) => {
                    notes.extend(plan.notes.iter().cloned());
                    plan
                }
                None => {
                    let (mut plan, added) =
                        with_added_notes(notes, |notes| RecoveryPlan::new(structure, notes));
                    plan.notes = added;
                    plan
                }
            },
            None => RecoveryPlan::new(structure, notes),
        };
        Recover {
            structure,
            resources: structure.resources,
            frames: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            edges: &structure.edge_ties,
            walls: &structure.wall_joints,
            at_run,
            mass_springs,
            pd_frames: structure.pd_method == PDeltaMethod::Loads,
            frozen: None,
            memory: None,
            free: &[],
            inertia: &[],
            link_damping: &[],
            motion: None,
            stage: None,
            large: None,
            plan: Held::Own(Box::new(plan)),
        }
    }

    /// This recovery with other frames and shells (one per frame and area, as the structure's): a nonlinear
    /// static case's own, first order (`pd_frames` false) or with its own geometric stiffness (true).
    pub(crate) fn with_elements<'b>(
        &'b self,
        frames: &'b [Elem],
        shells: &'b [ShellEl],
        simplified_walls: &'b [SimplifiedWallEl],
        simplified_slabs: &'b [SimplifiedSlabEl],
        pd_frames: bool,
    ) -> Recover<'b> {
        debug_assert!(
            frames.len() == self.frames.len()
                && shells.len() == self.shells.len()
                && simplified_walls.len() == self.simplified_walls.len()
                && simplified_slabs.len() == self.simplified_slabs.len(),
            "one element per frame and area"
        );
        Recover {
            structure: self.structure,
            resources: self.resources,
            frames,
            shells,
            simplified_walls,
            simplified_slabs,
            edges: self.edges,
            walls: self.walls,
            at_run: self.at_run,
            mass_springs: self.mass_springs,
            pd_frames,
            frozen: self.frozen,
            memory: self.memory,
            free: self.free,
            inertia: self.inertia,
            link_damping: self.link_damping,
            motion: self.motion,
            stage: self.stage,
            large: self.large,
            plan: Held::Lent(&self.plan),
        }
    }

    /// This recovery making every kind, whatever the run makes (a case with steps' maximum and minimum are
    /// made while it runs and never again).
    pub(crate) fn every_kind(&self) -> Recover<'_> {
        Recover {
            structure: self.structure,
            resources: self.resources,
            frames: self.frames,
            shells: self.shells,
            simplified_walls: self.simplified_walls,
            simplified_slabs: self.simplified_slabs,
            edges: self.edges,
            walls: self.walls,
            at_run: &crate::later::Kind::ALL,
            mass_springs: self.mass_springs,
            pd_frames: self.pd_frames,
            frozen: self.frozen,
            memory: self.memory,
            free: self.free,
            inertia: self.inertia,
            link_damping: self.link_damping,
            motion: self.motion,
            stage: self.stage,
            large: self.large,
            plan: Held::Lent(&self.plan),
        }
    }

    /// This recovery using `resources` (the case's own thread and memory share, S3r).
    pub(crate) fn with_resources(&self, resources: Resources) -> Recover<'_> {
        Recover {
            structure: self.structure,
            resources,
            frames: self.frames,
            shells: self.shells,
            simplified_walls: self.simplified_walls,
            simplified_slabs: self.simplified_slabs,
            edges: self.edges,
            walls: self.walls,
            at_run: self.at_run,
            mass_springs: self.mass_springs,
            pd_frames: self.pd_frames,
            frozen: self.frozen,
            memory: self.memory,
            free: self.free,
            inertia: self.inertia,
            link_damping: self.link_damping,
            motion: self.motion,
            stage: self.stage,
            large: self.large,
            plan: Held::Lent(&self.plan),
        }
    }

    /// The kinds of `case` the run does not make taken out (`stories_too`: the story kind kept), as
    /// [`Recover::case`] makes it with the run's kinds.
    pub(crate) fn keep_run_kinds(&self, case: &mut CaseResults, stories_too: bool) {
        use crate::later::Kind;
        let make = |k: Kind| self.at_run.contains(&k);
        if !make(Kind::Frames) {
            case.frames.clear();
        }
        if !make(Kind::Shells) {
            case.shells.clear();
        }
        if !(make(Kind::Stories) || stories_too) {
            case.joint_drifts.clear();
            case.story_drifts.clear();
            case.story_forces.clear();
            case.diaphragm_cm.clear();
        }
        if !make(Kind::Piers) {
            case.pier_forces.clear();
            case.spandrel_forces.clear();
        }
    }

    /// This recovery on a staged construction view: uses the stage's first-order (or section-changed)
    /// elements, subtracts each element's start and free deformation, and reports shown displacements.
    pub(crate) fn with_stage<'b>(
        &'b self,
        stage: &'b StageView,
        base: StageBase<'b>,
    ) -> Recover<'b> {
        Recover {
            structure: self.structure,
            resources: self.resources,
            frames: stage.frames(base),
            shells: stage.shells(base),
            simplified_walls: stage.simplified_walls(base),
            simplified_slabs: stage.simplified_slabs(base),
            edges: stage.edge_ties(self.structure),
            walls: stage.wall_joints(self.structure),
            at_run: self.at_run,
            mass_springs: self.mass_springs,
            pd_frames: false,
            frozen: self.frozen,
            memory: self.memory,
            free: self.free,
            inertia: self.inertia,
            link_damping: self.link_damping,
            motion: self.motion,
            stage: Some((stage, base)),
            large: None,
            plan: Held::Lent(&self.plan),
        }
    }

    /// This recovery for a nonlinear static case with large displacements: each frame's turned
    /// kinematics (`FrameState`).
    pub(crate) fn with_large<'b>(
        &'b self,
        large: &'b [crate::elements::turned::FrameState],
    ) -> Recover<'b> {
        Recover {
            structure: self.structure,
            resources: self.resources,
            frames: self.frames,
            shells: self.shells,
            simplified_walls: self.simplified_walls,
            simplified_slabs: self.simplified_slabs,
            edges: self.edges,
            walls: self.walls,
            at_run: self.at_run,
            mass_springs: self.mass_springs,
            pd_frames: self.pd_frames,
            frozen: self.frozen,
            memory: self.memory,
            free: self.free,
            inertia: self.inertia,
            link_damping: self.link_damping,
            motion: self.motion,
            stage: self.stage,
            large: Some(large),
            plan: Held::Lent(&self.plan),
        }
    }

    /// This recovery for a linear case on a nonlinear static case's end tangent: the laws' components on
    /// their stiffness in the set `engaged` there.
    pub(crate) fn frozen(self, engaged: &'a [u32], slopes: &'a [f64]) -> Recover<'a> {
        Recover {
            frozen: Some((engaged, slopes)),
            ..self
        }
    }

    /// This recovery for a state of a nonlinear static case with laws with memory: their states there (by
    /// component), never worked out again from the displacements.
    pub(crate) fn with_components<'b>(
        &'b self,
        states: &'b [Option<ComponentState>],
        free: &'b [f64],
    ) -> Recover<'b> {
        Recover {
            structure: self.structure,
            resources: self.resources,
            frames: self.frames,
            shells: self.shells,
            simplified_walls: self.simplified_walls,
            simplified_slabs: self.simplified_slabs,
            edges: self.edges,
            walls: self.walls,
            at_run: self.at_run,
            mass_springs: self.mass_springs,
            pd_frames: self.pd_frames,
            frozen: self.frozen,
            memory: (!states.is_empty()).then_some(states),
            free,
            inertia: self.inertia,
            link_damping: self.link_damping,
            motion: self.motion,
            stage: self.stage,
            large: self.large,
            plan: Held::Lent(&self.plan),
        }
    }

    /// A tied mass acts at its own joint. A mass directly on a restraint does not load a link.
    pub(crate) fn tied_mass(
        &self,
        masses: &[[f64; NDF]],
        acceleration: impl Fn(usize) -> f64,
    ) -> Vec<f64> {
        masses
            .iter()
            .flatten()
            .enumerate()
            .map(|(k, &m)| {
                if m != 0.0 && !self.structure.ties.own[k] {
                    m * acceleration(k)
                } else {
                    0.0
                }
            })
            .collect()
    }

    pub(crate) fn with_inertia<'b>(&'b self, inertia: &'b [f64]) -> Recover<'b> {
        Recover {
            inertia,
            ..self.with_resources(self.resources)
        }
    }

    pub(crate) fn with_link_damping(self, link_damping: &'a [f64]) -> Self {
        Self {
            link_damping,
            ..self
        }
    }

    pub(crate) fn with_motion(self, motion: Option<&'a [f64]>) -> Self {
        Self { motion, ..self }
    }

    pub(crate) fn checks_motion(&self) -> bool {
        self.motion.is_some()
    }

    /// The recovery plan, given back after the cases (an own plan; a lent one is its owner's).
    pub(crate) fn into_plan(self) -> Option<RecoveryPlan> {
        match self.plan {
            Held::Own(plan) => Some(*plan),
            Held::Lent(_) => None,
        }
    }

    /// The element lists the results are worked out with: the structure's, the frames and shells this
    /// recovery's.
    fn elements(&self) -> Elements<'_> {
        Elements {
            frames: self.frames,
            shells: self.shells,
            simplified_walls: self.simplified_walls,
            simplified_slabs: self.simplified_slabs,
            edges: self.edges,
            walls: self.walls,
            ..self.structure.elements()
        }
    }

    /// A case's element forces from its displacements `u`, its frames' fixed-end forces and their loads; a
    /// nonlinear static case's law links with their laws' forces (`corrections`).
    fn element_forces(
        &self,
        u: &[f64],
        fixed: &[[f64; 12]],
        mut elem_loads: Vec<Vec<LocalLoad>>,
        corrections: Option<&Corrections>,
    ) -> Forces {
        let structure = self.structure;
        let model = structure.model;
        let resources = &self.resources;
        let offsets = &structure.offsets;
        let _time = timing::Span::new("recovery: element forces");
        // Each element's forces alone, on the run's threads, kept in the elements' order.
        fn forces<E>(
            resources: &Resources,
            els: &[E],
            first: Option<&[E]>,
            u: &[f64],
            stage: Option<(&StageView, BlockBase<'_>)>,
            block_of: impl Fn(&StageView, usize) -> usize + Sync,
        ) -> Vec<Vec<f64>>
        where
            E: for<'a> Element<Input<'a> = (), Forces = Vec<f64>> + Sync,
        {
            match stage {
                None => {
                    resources.map_in_blocks(els, crate::parallel::BLOCK, |e| e.joint_forces(u, ()))
                }
                Some((view, base)) => {
                    let at: Vec<usize> = (0..els.len()).collect();
                    resources.map_in_blocks(&at, crate::parallel::BLOCK, |&idx| {
                        let e = &els[idx];
                        let b = block_of(view, idx);
                        if !view.part_present(b) {
                            return vec![0.0; NDF * e.joints().len()];
                        }
                        if let Some(els0) = first {
                            let blk = base.block(b);
                            let ug_since = view.element_since_start(b, e.joints(), blk, u);
                            let mut fe = e.forces_at(&ug_since, ());
                            if let Some(ug_free) = view.element_free(b, e.joints(), blk) {
                                let fe0 = els0[idx].forces_at(&ug_free, ());
                                for (a, c) in fe.iter_mut().zip(fe0) {
                                    *a -= c;
                                }
                            }
                            return fe;
                        }
                        let ug = view.element_u(b, e.joints(), base.block(b), u);
                        e.forces_at(&ug, ())
                    })
                }
            }
        }
        let stage = self.stage.map(|(v, b)| (v, b.block_base()));
        let stage_full = self.stage;
        let pd_frames = self.pd_frames;
        let large = self.large;
        let mut f = Forces::default();
        self.elements()
            .groups(Order::Sums, &[], |group| match group {
                Group::Frames(frames) => {
                    let n = frames
                        .len()
                        .min(fixed.len())
                        .min(model.frames.len())
                        .min(elem_loads.len());
                    let at: Vec<usize> = (0..n).collect();
                    let loads = &elem_loads;
                    let first_frames = stage_full.map(|(v, b)| v.frames(b));
                    f.frames = resources.map_in_blocks(&at, crate::parallel::BLOCK, |&i| {
                        let (el, src) = (&frames[i], &model.frames[i]);
                        if let Some((view, base)) = stage {
                            if !view.frame_present(i) {
                                let er = ElementResults {
                                    element: src.id.clone(),
                                    nodes: src.nodes.clone(),
                                    length: el.props.l,
                                    offsets: offsets[i],
                                    axes: el.axes,
                                    stations: Vec::new(),
                                    end_forces: [0.0; 12],
                                    loads: Vec::new(),
                                    end_displacements: [0.0; 12],
                                    hinges: Default::default(),
                                    enveloped: false,
                                    pieces: Vec::new(),
                                    pdelta: None,
                                };
                                return (er, [0.0; 12]);
                            }
                            let b = view.frame_block_index(i);
                            let blk = base.block(b);
                            let (end, ul, hinges, pdelta) = if pd_frames {
                                let ug_since: [f64; 12] = view
                                    .element_since_start(b, &el.nodes, blk, u)
                                    .try_into()
                                    .expect("two joints");
                                let (mut end, ul_since, hinges) =
                                    el.end_forces_at(ug_since, &fixed[i], &loads[i]);
                                let mut ul = ul_since;
                                if let Some(free_j) = view.element_free(b, &el.nodes, blk) {
                                    let el0 = &first_frames.expect("stage first-order frames")[i];
                                    let ug_free: [f64; 12] = free_j.try_into().expect("two joints");
                                    let (end0, ul_free, _) =
                                        el0.end_forces_at(ug_free, &[0.0; 12], &[]);
                                    for a in 0..12 {
                                        end[a] -= end0[a];
                                        ul[a] -= ul_free[a];
                                    }
                                }
                                let pdelta = (el.props.pd != 0.0).then(|| {
                                    Box::new(crate::results::PDeltaShape {
                                        props: el.props.clone(),
                                        ul: ul_since,
                                        hinges,
                                        turn: 0.0,
                                    })
                                });
                                (end, ul, hinges, pdelta)
                            } else {
                                let ug = view.element_u(b, &el.nodes, blk, u);
                                let (end, ul, hinges) = el.forces_at(&ug, (&fixed[i], &loads[i]));
                                (end, ul, hinges, None)
                            };
                            let mut end_global = axes::vec12_to_global(&el.axes, &end);
                            if let Some(arms) = &el.arms {
                                crate::arms::to_joints(&mut end_global, arms);
                            }
                            let er = ElementResults {
                                element: src.id.clone(),
                                nodes: src.nodes.clone(),
                                length: el.props.l,
                                offsets: offsets[i],
                                axes: el.axes,
                                stations: Vec::new(),
                                end_forces: end,
                                loads: Vec::new(),
                                end_displacements: ul,
                                hinges,
                                enveloped: false,
                                pieces: Vec::new(),
                                pdelta,
                            };
                            return (er, end_global);
                        }
                        let (end, ul, hinges) = if let Some(states) = large {
                            let ug_deform = crate::elements::turned::deform_joint_u(
                                &states[i],
                                el.arms.as_ref(),
                            );
                            el.end_forces_at(ug_deform, &fixed[i], &loads[i])
                        } else {
                            el.joint_forces(u, (&fixed[i], &loads[i]))
                        };
                        let mut end_global = axes::vec12_to_global(&el.axes, &end);
                        if let Some(arms) = &el.arms {
                            crate::arms::to_joints(&mut end_global, arms);
                        }
                        let er = ElementResults {
                            element: src.id.clone(),
                            nodes: src.nodes.clone(),
                            length: el.props.l,
                            offsets: offsets[i],
                            axes: if large.is_some() {
                                structure.frames[i].axes
                            } else {
                                el.axes
                            },
                            stations: Vec::new(),
                            end_forces: end,
                            // Moved in below, in order.
                            loads: Vec::new(),
                            end_displacements: ul,
                            hinges,
                            enveloped: false,
                            pieces: Vec::new(),
                            pdelta: (el.props.pd != 0.0).then(|| {
                                Box::new(crate::results::PDeltaShape {
                                    props: el.props.clone(),
                                    ul,
                                    hinges,
                                    turn: 0.0,
                                })
                            }),
                        };
                        (er, end_global)
                    });
                    for (i, ((er, _), loads)) in f
                        .frames
                        .iter_mut()
                        .zip(std::mem::take(&mut elem_loads))
                        .enumerate()
                    {
                        if stage.is_none_or(|(v, _)| v.frame_present(i)) {
                            er.loads = loads;
                        }
                    }
                }
                Group::Shells(els) => {
                    let first = pd_frames
                        .then(|| stage_full.map(|(v, b)| v.shells(b)))
                        .flatten();
                    f.shells = forces(
                        resources,
                        els,
                        first,
                        u,
                        stage,
                        StageView::shell_block_index,
                    );
                }
                Group::SimplifiedWalls(els) => {
                    let first = pd_frames
                        .then(|| stage_full.map(|(v, b)| v.simplified_walls(b)))
                        .flatten();
                    f.simplified_walls = forces(
                        resources,
                        els,
                        first,
                        u,
                        stage,
                        StageView::swall_block_index,
                    );
                }
                Group::SimplifiedSlabs(els) => {
                    let first = pd_frames
                        .then(|| stage_full.map(|(v, b)| v.simplified_slabs(b)))
                        .flatten();
                    f.simplified_slabs = forces(
                        resources,
                        els,
                        first,
                        u,
                        stage,
                        StageView::sslab_block_index,
                    );
                }
                Group::WallJoints(els) => {
                    f.springs = forces(resources, els, None, u, stage, StageView::wall_block_index);
                }
                Group::EdgeTies(els) => {
                    f.edges = forces(resources, els, None, u, stage, StageView::edge_block_index);
                }
                Group::Links(els) => {
                    // Each link's law forces or frozen corrections, matched in order as before.
                    let mut by_law = corrections.iter().flat_map(|c| &c.links).peekable();
                    let with: Vec<_> = els
                        .iter()
                        .enumerate()
                        .map(|(li, link)| {
                            let mut own = Vec::new();
                            while let Some(x) = by_law.next_if(|(i, _, _)| *i == li) {
                                own.push((x.1, &x.2));
                            }
                            (li, link, own)
                        })
                        .collect();
                    debug_assert!(by_law.next().is_none(), "law forces out of link order");
                    f.links = resources.map_in_blocks(
                        &with,
                        crate::parallel::BLOCK,
                        |(li, link, own)| {
                            if let Some((view, base)) = stage {
                                if !view.link_present(link.index) {
                                    return vec![0.0; 12];
                                }
                                let ue: [f64; 12] = match view.link_block_index(*li) {
                                    Some(b) => view
                                        .element_u(b, &link.nodes, base.block(b), u)
                                        .try_into()
                                        .expect("two joints"),
                                    None => view.link_u(*li, &link.nodes, u),
                                };
                                let mut law = [None; 6];
                                let mut extras = Vec::new();
                                for &(d, x) in own {
                                    match x {
                                        LinkU1::Law(force) => law[d] = Some(*force),
                                        LinkU1::FrozenCorrection(extra) => extras.push((d, *extra)),
                                    }
                                }
                                let mut end = link.end_forces_at(&ue, &law);
                                for (d, extra) in extras {
                                    for (x, b) in end.iter_mut().zip(link.b[d]) {
                                        *x += extra * b;
                                    }
                                }
                                return end;
                            }
                            let mut law = [None; 6];
                            let mut extras = Vec::new();
                            for &(d, x) in own {
                                match x {
                                    LinkU1::Law(force) => law[d] = Some(*force),
                                    LinkU1::FrozenCorrection(extra) => extras.push((d, *extra)),
                                }
                            }
                            let mut end = link.end_forces_with(u, &law);
                            for (d, extra) in extras {
                                for (x, b) in end.iter_mut().zip(link.b[d]) {
                                    *x += extra * b;
                                }
                            }
                            end
                        },
                    );
                }
                Group::JointSprings(_) | Group::Added(_) => {}
            });
        if let Some(c) = corrections.filter(|c| !c.fibers.is_empty()) {
            for (el, end) in self.shells.iter().zip(&mut f.shells) {
                if let Some(w) = &el.fibers {
                    w.correct(end, &c.fibers[&el.area], el.arm.as_deref());
                }
            }
            for (el, end) in self.simplified_walls.iter().zip(&mut f.simplified_walls) {
                if let Some(w) = &el.fibers {
                    w.correct(end, &c.fibers[&el.area], el.arm.as_deref());
                }
            }
        }
        f
    }

    /// Recovery forces for a nonlinear static case or a linear case on a frozen end tangent, at `u`.
    fn corrections(&self, u: &[f64], nonlinear: bool) -> Option<Corrections> {
        nonlinear
            .then(|| {
                self.structure.laws.as_ref().map(|l| match self.frozen {
                    Some((set, slopes)) => match self.stage {
                        Some((view, base)) => {
                            let eval = view.eval(self.structure, base, u);
                            l.corrections_frozen_staged(&eval, u, set, slopes)
                        }
                        None => l.corrections_frozen(u, set, slopes),
                    },
                    None => {
                        let forces: Vec<f64> = self
                            .memory
                            .unwrap_or(&[])
                            .iter()
                            .map(|s| s.map_or(0.0, |s| s.force))
                            .collect();
                        match self.stage {
                            Some((view, base)) => {
                                let eval = view.eval(self.structure, base, u);
                                l.corrections_staged(&eval, u, &forces, self.free)
                            }
                            None => l.corrections(u, &forces, self.free),
                        }
                    }
                })
            })
            .flatten()
    }

    /// One case's results from its joint displacements `u` (ties and followers placed) and its loads:
    /// every kind, in turn; a nonlinear static case's links and springs by their laws.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn case(
        &self,
        id: Id,
        combination: Option<ComboType>,
        u: Vec<f64>,
        nodal: Vec<f64>,
        fixed: Vec<[f64; 12]>,
        elem_loads: Vec<Vec<LocalLoad>>,
        shell_loads: Vec<Vec<f64>>,
        applied_member: Vec<Resultant>,
        stories_too: bool,
        nonlinear: bool,
    ) -> CaseResults {
        let structure = self.structure;
        let model = structure.model;
        let make = |k: crate::later::Kind| self.at_run.contains(&k);
        let _recovery_time = timing::Span::new("recovery (total)");
        use crate::later::Kind;
        let corrections = self.corrections(&u, nonlinear);
        let f = self.element_forces(&u, &fixed, elem_loads, corrections.as_ref());
        let mut case = self.primary(
            id,
            combination,
            &f,
            &u,
            &nodal,
            &applied_member,
            corrections.as_ref(),
        );
        if make(Kind::Frames) {
            case.frames = self.frame_results(&f);
        }
        if make(Kind::Shells) {
            case.shells = self.shell_results(&u);
        }
        if make(Kind::Stories) || stories_too {
            let shown = self.stage.map(|(v, _)| v.shown(&u));
            let disp_u = shown.as_deref().unwrap_or(&u);
            (case.joint_drifts, case.story_drifts, case.story_forces) =
                self.story_results(&f, disp_u, &shell_loads);
            case.diaphragm_cm = structure.cm_plan.motion(model, disp_u);
        }
        if make(Kind::Piers) {
            (case.pier_forces, case.spandrel_forces) = self.pier_results(&f, &shell_loads);
        }
        case
    }

    /// One kind of a case's results from its loads `l` and its joint displacements `u` (results worked out
    /// later): that kind's fields, the others empty; a nonlinear static case's by its laws.
    pub(crate) fn kind(
        &self,
        l: Loaded,
        u: &[f64],
        kind: crate::later::Kind,
        nonlinear: bool,
    ) -> CaseResults {
        use crate::later::Kind;
        let structure = self.structure;
        let model = structure.model;
        let Loaded {
            id,
            combination,
            nodal,
            elem_loads,
            applied_member,
            fixed,
            shell_loads,
            lateral: _,
            wind_response: _,
        } = l;
        let corrections = self.corrections(u, nonlinear);
        let f = self.element_forces(u, &fixed, elem_loads, corrections.as_ref());
        if kind == Kind::Primary {
            return self.primary(
                id,
                combination,
                &f,
                u,
                &nodal,
                &applied_member,
                corrections.as_ref(),
            );
        }
        let mut c = CaseResults::empty(id, combination);
        match kind {
            Kind::Primary => {}
            Kind::Frames => c.frames = self.frame_results(&f),
            Kind::Shells => c.shells = self.shell_results(u),
            Kind::Stories => {
                let shown = self.stage.map(|(v, _)| v.shown(u));
                let disp_u = shown.as_deref().unwrap_or(u);
                (c.joint_drifts, c.story_drifts, c.story_forces) =
                    self.story_results(&f, disp_u, &shell_loads);
                c.diaphragm_cm = structure.cm_plan.motion(model, disp_u);
            }
            Kind::Piers => (c.pier_forces, c.spandrel_forces) = self.pier_results(&f, &shell_loads),
        }
        c
    }
}
