//! Results worked out from the displacements: a case's element forces, then each kind of results from
//! them (primary results, frames, shells, stories, piers and spandrels), at the run and later alike.

pub(crate) mod balance;
pub(crate) mod frames;
pub(crate) mod links;
pub(crate) mod piers;
pub(crate) mod primary;
pub(crate) mod shells;
pub mod stories;

use crate::axes;
use crate::dof::NDF;
use crate::elements::{LocalLoad, Side};
use crate::loads::{Loaded, Resultant};
use crate::model::{coords, ComboType, Id, PDeltaMethod};
use crate::piers::Cuts;
use crate::results::{CaseResults, ElementResults};
use crate::story::Stories;
use crate::structure::element::{Element, ElementRef, Group, Order};
use crate::structure::{with_added_notes, Structure};
use crate::timing;

/// One case's element forces: each element's K u at its joints (global axes), computed once and shared
/// by the kinds of results below.
#[derive(Default)]
struct Forces {
    /// Each frame's results without stations (in its element axes), and its end forces at its joints.
    frames: Vec<(ElementResults, [f64; 12])>,
    shells: Vec<Vec<f64>>,
    springs: Vec<Vec<f64>>,
    edges: Vec<Vec<f64>>,
    /// Each linear link's spring forces at its two joints (global).
    links: Vec<Vec<f64>>,
}

impl Forces {
    /// Visit the element forces already worked out for this case. Pier cuts end before the links.
    fn each(
        &self,
        structure: &Structure,
        links: bool,
        mut visit: impl FnMut(ElementRef<'_>, &[usize], &[f64]),
    ) {
        structure.each(
            Order::Sums,
            &[],
            |group| match group {
                Group::JointSprings(_) | Group::Added(_) => false,
                Group::Links(_) => links,
                _ => true,
            },
            |el| {
                let (nodes, force) = match el {
                    ElementRef::Frame(i, e) => {
                        (e.joints(), self.frames.get(i).map(|(_, f)| &f[..]))
                    }
                    ElementRef::Shell(i, e) => (e.joints(), self.shells.get(i).map(Vec::as_slice)),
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
            },
        );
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
        // element forces (frames at `layout` when given, else at equally spaced stations and both sides of
        // their point loads), reactions, the equilibrium check, the base reactions and the story results.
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

/// What the recovery of a case's results needs besides the structure.
pub(crate) struct Recover<'a> {
    pub(crate) structure: &'a Structure<'a>,
    /// The kinds of results the run works out (see `crate::later::set_at_run`); `primary` always.
    pub(crate) at_run: &'a [crate::later::Kind],
    /// P-Delta from the mass: the negative springs at the joints with mass.
    mass_springs: &'a [[f64; NDF]],
    /// P-Delta from loads: the frames' end forces carry the P-Delta moment.
    pd_frames: bool,
    pub(crate) plan: RecoveryPlan,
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
            at_run,
            mass_springs,
            pd_frames: structure.pd_method == PDeltaMethod::Loads,
            plan,
        }
    }

    /// A case's element forces from its displacements `u`, its frames' fixed-end forces and their loads.
    fn element_forces(
        &self,
        u: &[f64],
        fixed: &[[f64; 12]],
        mut elem_loads: Vec<Vec<LocalLoad>>,
    ) -> Forces {
        let structure = self.structure;
        let model = structure.model;
        let _time = timing::Span::new("recovery: element forces");
        fn forces<E>(els: &[E], u: &[f64]) -> Vec<Vec<f64>>
        where
            E: for<'a> Element<Input<'a> = (), Forces = Vec<f64>>,
        {
            els.iter().map(|e| e.joint_forces(u, ())).collect()
        }
        let mut f = Forces::default();
        structure
            .elements()
            .groups(Order::Sums, &[], |group| match group {
                Group::Frames(frames) => {
                    f.frames = frames
                        .iter()
                        .zip(fixed)
                        .zip(model.frames.iter().zip(std::mem::take(&mut elem_loads)))
                        .enumerate()
                        .map(|(i, ((el, fef), (src, loads)))| {
                            let (end, ul, hinges) = el.joint_forces(u, (fef, &loads));
                            let mut end_global = axes::vec12_to_global(&el.axes, &end);
                            if let Some(arms) = &el.arms {
                                crate::arms::to_joints(&mut end_global, arms);
                            }
                            let er = ElementResults {
                                element: src.id.clone(),
                                nodes: src.nodes.clone(),
                                length: el.props.l,
                                offsets: structure.offsets[i],
                                axes: el.axes,
                                stations: Vec::new(),
                                end_forces: end,
                                loads,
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
                        })
                        .collect();
                }
                Group::Shells(els) => f.shells = forces(els, u),
                Group::WallJoints(els) => f.springs = forces(els, u),
                Group::EdgeTies(els) => f.edges = forces(els, u),
                Group::Links(els) => f.links = forces(els, u),
                Group::JointSprings(_) | Group::Added(_) => {}
            });
        f
    }

    /// One case's results from its joint displacements `u` (ties and followers placed) and its loads:
    /// every kind, in turn.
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
        layout: Option<&[Vec<(f64, Side)>]>,
        stories_too: bool,
    ) -> CaseResults {
        let structure = self.structure;
        let model = structure.model;
        let make = |k: crate::later::Kind| self.at_run.contains(&k);
        let _recovery_time = timing::Span::new("recovery (total)");
        use crate::later::Kind;
        let f = self.element_forces(&u, &fixed, elem_loads);
        let mut case = self.primary(id, combination, &f, &u, &nodal, &applied_member);
        if make(Kind::Frames) {
            case.frames = self.frame_results(&f, layout);
        }
        if make(Kind::Shells) {
            case.shells = self.shell_results(&u);
        }
        if make(Kind::Stories) || stories_too {
            (case.joint_drifts, case.story_drifts, case.story_forces) =
                self.story_results(&f, &u, &shell_loads);
            case.diaphragm_cm = structure.cm_plan.motion(model, &u);
        }
        if make(Kind::Piers) {
            (case.pier_forces, case.spandrel_forces) = self.pier_results(&f, &shell_loads);
        }
        case
    }

    /// One kind of a case's results from its loads `l` and its joint displacements `u` (results worked out
    /// later): that kind's fields, the others empty.
    pub(crate) fn kind(&self, l: Loaded, u: &[f64], kind: crate::later::Kind) -> CaseResults {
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
        let f = self.element_forces(u, &fixed, elem_loads);
        if kind == Kind::Primary {
            return self.primary(id, combination, &f, u, &nodal, &applied_member);
        }
        let mut c = CaseResults::empty(id, combination);
        match kind {
            Kind::Primary => {}
            Kind::Frames => c.frames = self.frame_results(&f, None),
            Kind::Shells => c.shells = self.shell_results(u),
            Kind::Stories => {
                (c.joint_drifts, c.story_drifts, c.story_forces) =
                    self.story_results(&f, u, &shell_loads);
                c.diaphragm_cm = structure.cm_plan.motion(model, u);
            }
            Kind::Piers => (c.pier_forces, c.spandrel_forces) = self.pier_results(&f, &shell_loads),
        }
        c
    }
}
