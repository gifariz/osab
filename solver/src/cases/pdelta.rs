//! P-Delta from loads: the iterations for the frames' axial forces.

pub mod geometric;

use super::first_order::FirstOrder;
use super::stiffness::{Change, Factorized, Stiffness};
use crate::axes;
use crate::constraints::followers::Followers;
use crate::dof::{DofMap, NDF};
use crate::elements::{frame, LocalLoad, Props};
use crate::later::RunState;
use crate::loads::{case_loads, LoadContext, Loaded};
use crate::model::{LoadCase, PDeltaMethod};
use crate::nonlinear::{self, Control, Factors, Outcome, Response, State};
use crate::numerics::resources::Resources;
use crate::rigid::Ties;
use crate::sparse::{Factor, SymMatrix};
use crate::structure::blocks::{append_blocks, assemble, Block};
use crate::structure::element::Group;
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::stage::{BlockBase, StageView};
use crate::structure::Structure;
use crate::timing::Clock;
use crate::Error;

/// The P-Delta load at the carriers' DOFs: its joint loads alone, and less the members' fixed-end forces
/// (released members pass theirs on condensed), which the equations see; and the supported DOFs.
pub(crate) struct PDeltaLoad {
    /// The load less the members' fixed-end forces, at every DOF.
    ext: Vec<f64>,
    /// `ext` on the equations: the unbalance at no displacement.
    rhs: Vec<f64>,
    /// The joint loads alone on the equations (with the support reactions, the relative unbalance's measure).
    joint_free: Vec<f64>,
    /// The DOFs of the supports: carried by no other joint and without an equation.
    supported: Vec<usize>,
}

impl PDeltaLoad {
    pub(crate) fn new(elems: &[Elem], ties: &Ties, map: &DofMap, load: &Loaded) -> PDeltaLoad {
        let n_dofs = load.nodal.len();
        let mut joint = vec![0.0f64; n_dofs];
        let mut ext = vec![0.0f64; n_dofs];
        let carry = |v: &mut [f64], n: usize, f: &[f64], s: f64| {
            for (c, fc) in ties.carried(n, f) {
                for (d, x) in fc.iter().enumerate() {
                    v[c * NDF + d] += s * x;
                }
            }
        };
        for n in 0..n_dofs / NDF {
            let f = &load.nodal[n * NDF..n * NDF + NDF];
            if f.iter().any(|x| *x != 0.0) {
                carry(&mut joint, n, f, 1.0);
                carry(&mut ext, n, f, 1.0);
            }
        }
        for (el, fef) in elems.iter().zip(&load.fixed) {
            if fef.iter().all(|x| *x == 0.0) {
                continue;
            }
            let fef = if el.rel.contains(&true) && !frame::hinged_inside(&el.props, &el.rel) {
                frame::condense(&el.k_full, fef, &el.rel).1
            } else {
                *fef
            };
            let mut g = axes::vec12_to_global(&el.axes, &fef);
            if let Some(arms) = &el.arms {
                crate::arms::to_joints(&mut g, arms);
            }
            for s in 0..2 {
                carry(&mut ext, el.nodes[s], &g[s * NDF..s * NDF + NDF], -1.0);
            }
        }
        let mut rhs = vec![0.0f64; map.n_eq];
        let mut joint_free = vec![0.0f64; map.n_eq];
        for (kk, e) in map.eq.iter().enumerate() {
            if let Some(e) = e {
                rhs[*e] = ext[kk];
                joint_free[*e] = joint[kk];
            }
        }
        let supported: Vec<usize> = (0..n_dofs)
            .filter(|&kk| ties.own[kk] && map.eq[kk].is_none())
            .collect();
        PDeltaLoad {
            ext,
            rhs,
            joint_free,
            supported,
        }
    }
}

/// The structure under the P-Delta load with every frame's geometric stiffness of its mean axial force and
/// every shell's of its membrane forces: one trial at given displacements, and the stiffness K(P) there.
pub(crate) struct Geometric<'a> {
    elems: &'a [Elem],
    shells: &'a [ShellEl],
    simplified_walls: &'a [SimplifiedWallEl],
    simplified_slabs: &'a [SimplifiedSlabEl],
    /// Every element's block: the frames', the shells', the simplified walls', the simplified
    /// slabs', then the rest.
    blocks: &'a [Block],
    ties: &'a Ties,
    map: &'a DofMap,
    followers: &'a mut Followers,
    load: &'a Loaded,
    pd: PDeltaLoad,
    /// The resources a stiffness for a factorization is assembled with (those of the stiffness without P-Delta).
    resources: Resources,
    /// At the last trial: every joint DOF's displacement, each frame's mean axial force, and the frames' and
    /// shells' blocks with their geometric stiffness.
    u: Vec<f64>,
    axial: Vec<f64>,
    frames: Vec<Block>,
    /// The load level of the last trial.
    level: f64,
}

impl<'a> Geometric<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        elems: &'a [Elem],
        shells: &'a [ShellEl],
        simplified_walls: &'a [SimplifiedWallEl],
        simplified_slabs: &'a [SimplifiedSlabEl],
        blocks: &'a [Block],
        ties: &'a Ties,
        map: &'a DofMap,
        followers: &'a mut Followers,
        load: &'a Loaded,
        resources: Resources,
    ) -> Geometric<'a> {
        Geometric {
            pd: PDeltaLoad::new(elems, ties, map, load),
            elems,
            shells,
            simplified_walls,
            simplified_slabs,
            blocks,
            ties,
            map,
            followers,
            load,
            resources,
            u: Vec::new(),
            axial: vec![0.0f64; elems.len()],
            frames: Vec::new(),
            level: 1.0,
        }
    }

    /// The blocks other than the frames', shells', simplified walls' and simplified slabs'.
    fn rest(&self) -> &'a [Block] {
        &self.blocks[self.elems.len()
            + self.shells.len()
            + self.simplified_walls.len()
            + self.simplified_slabs.len()..]
    }
}

impl Response for Geometric<'_> {
    /// The P-Delta load on the equations: the unbalance at no displacement.
    fn load(&self) -> &[f64] {
        &self.pd.rhs
    }

    /// One trial at the equations' values `u_eq`: every joint's displacement, each frame's mean axial force,
    /// the blocks of K(P), the unbalance `r` = F - K(P) u on the equations; returns the relative unbalance.
    /// The load is `level` times the P-Delta load (P-Delta itself applies it whole).
    fn trial(&mut self, u_eq: &[f64], level: f64, r: &mut [f64]) -> f64 {
        use crate::pdelta::relative_unbalance;
        let (elems, ties, map, load) = (self.elems, self.ties, self.map, self.load);
        let n_dofs = load.nodal.len();
        // The last trial's blocks and displacements go first: one copy of the blocks in memory at a time.
        self.frames = Vec::new();
        self.u = Vec::new();
        let mut u = vec![0.0f64; n_dofs];
        for (kk, e) in map.eq.iter().enumerate() {
            if let Some(e) = e {
                u[kk] = u_eq[*e];
            }
        }
        ties.place(&mut u);
        self.followers.place(&mut u);
        // K(P) u at the carriers' DOFs: the frames and shells with their geometric stiffness, the other
        // blocks as they are.
        let frames = geometric_blocks(
            elems,
            self.shells,
            self.simplified_walls,
            self.simplified_slabs,
            ties,
            &u,
            &load.fixed,
            &load.elem_loads,
            &Default::default(),
            &mut self.axial,
        );
        let rest = self.rest();
        // The load at the level: the P-Delta load itself at level 1.
        let scaled = (level != 1.0).then(|| {
            let scale = |v: &[f64]| v.iter().map(|x| level * x).collect::<Vec<f64>>();
            (scale(&self.pd.ext), scale(&self.pd.joint_free))
        });
        let (ext, joint_free) = match &scaled {
            Some((ext, joint_free)) => (ext, joint_free),
            None => (&self.pd.ext, &self.pd.joint_free),
        };
        let mut ku = vec![0.0f64; n_dofs];
        for blk in frames.iter().chain(rest) {
            let size = blk.size();
            let ub: Vec<f64> = (0..size).map(|b| u[blk.dof(b)]).collect();
            for a in 0..size {
                ku[blk.dof(a)] += (0..size).map(|b| blk.k[a * size + b] * ub[b]).sum::<f64>();
            }
        }
        for (kk, e) in map.eq.iter().enumerate() {
            if let Some(e) = e {
                r[*e] = ext[kk] - ku[kk];
            }
        }
        // The support reactions' forces, their moments left out.
        let reactions: Vec<f64> = self
            .pd
            .supported
            .iter()
            .filter(|&&kk| kk % NDF < 3)
            .map(|&kk| ku[kk] - ext[kk])
            .collect();
        let last = relative_unbalance(r, joint_free, &reactions);
        self.u = u;
        self.frames = frames;
        self.level = level;
        last
    }

    /// K(P) at the last trial, assembled for a factorization: the frames and shells, then the rest.
    fn tangent(&mut self) -> SymMatrix {
        let mut s = SymMatrix::with_resources(self.map.pattern.clone(), self.resources);
        assemble(&self.frames, self.map, &mut s);
        assemble(self.rest(), self.map, &mut s);
        s
    }

    /// The displacements and the frames' axial forces at the last trial, and its level.
    fn state(&self) -> State {
        State {
            u: self.u.clone(),
            axial: self.axial.clone(),
            level: self.level,
        }
    }
}

/// A frame's mean axial force at the joint displacements `u`, with its fixed-end forces `fef` and member loads.
pub(crate) fn axial_at(el: &Elem, u: &[f64], fef: &[f64; 12], loads: &[LocalLoad]) -> f64 {
    let (end, _, _) = el.end_forces(u, fef, loads);
    crate::pdelta::mean_axial(&end, loads, el.props.l)
}

/// A frame's mean axial force from its already-gathered global end displacements `ug`.
pub(crate) fn axial_at_u(el: &Elem, ug: [f64; 12], fef: &[f64; 12], loads: &[LocalLoad]) -> f64 {
    let (end, _, _) = el.end_forces_at(ug, fef, loads);
    crate::pdelta::mean_axial(&end, loads, el.props.l)
}

/// [`geometric_blocks`] inside a construction stage: axial and membrane forces come from each
/// present element's elastic movement (`u - start - free`, respecting translated `origin`), while
/// absent elements get axial force 0 and an empty placeholder block.
#[allow(clippy::too_many_arguments)]
pub(crate) fn geometric_blocks_staged(
    stage: &StageView,
    base: BlockBase<'_>,
    elems: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    ties: &Ties,
    u: &[f64],
    fixed: &[[f64; 12]],
    elem_loads: &[Vec<LocalLoad>],
    fibers: &crate::structure::fibers::FiberLoads,
    axial: &mut [f64],
) -> Vec<Block> {
    let empty = || Block {
        nodes: Vec::new(),
        k: Vec::new(),
    };
    let mut blocks = Vec::with_capacity(
        elems.len() + shells.len() + simplified_walls.len() + simplified_slabs.len(),
    );
    for (i, el) in elems.iter().enumerate() {
        if !stage.frame_present(i) {
            axial[i] = 0.0;
            blocks.push(empty());
            continue;
        }
        let b = stage.frame_block_index(i);
        let ug: [f64; 12] = stage
            .element_u(b, &el.nodes, base.block(b), u)
            .try_into()
            .expect("two joints");
        let p = axial_at_u(el, ug, &fixed[i], &elem_loads[i]);
        axial[i] = p;
        let k = el.global_stiffness(&Props {
            pd: p,
            ..el.props.clone()
        });
        blocks.push(Block::carried(
            &el.nodes,
            k.iter().flatten().copied().collect(),
            ties,
        ));
    }
    for (i, sh) in shells.iter().enumerate() {
        let b = stage.shell_block_index(i);
        if !stage.part_present(b) {
            blocks.push(empty());
            continue;
        }
        let ug = stage.element_u(b, &sh.nodes, base.block(b), u);
        let k: Vec<f64> = sh
            .k_global
            .iter()
            .zip(sh.geometric_on(ug, fibers.get(&sh.area).map(Vec::as_slice)))
            .map(|(a, c)| a + c)
            .collect();
        blocks.push(Block::carried(&sh.nodes, k, ties));
    }
    for (i, sw) in simplified_walls.iter().enumerate() {
        let b = stage.swall_block_index(i);
        if !stage.part_present(b) {
            blocks.push(empty());
            continue;
        }
        let ug = stage.element_u(b, &sw.nodes, base.block(b), u);
        let k: Vec<f64> = sw
            .k_global
            .iter()
            .zip(sw.geometric_on(ug, fibers.get(&sw.area).map(Vec::as_slice)))
            .map(|(a, c)| a + c)
            .collect();
        blocks.push(Block::carried(&sw.nodes, k, ties));
    }
    for (i, ss) in simplified_slabs.iter().enumerate() {
        let b = stage.sslab_block_index(i);
        if !stage.part_present(b) {
            blocks.push(empty());
            continue;
        }
        let ug = stage.element_u(b, &ss.nodes, base.block(b), u);
        let k: Vec<f64> = ss
            .k_global
            .iter()
            .zip(ss.geometric_on(ug))
            .map(|(a, c)| a + c)
            .collect();
        blocks.push(Block::carried(&ss.nodes, k, ties));
    }
    blocks
}

/// [`with_geometry`] inside a construction stage: axial and membrane forces come from each present
/// element's elastic movement (`u - start - free`, respecting translated `origin`), leaving absent
/// elements at first order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn with_geometry_staged(
    stage: &StageView,
    base: BlockBase<'_>,
    fibers: &crate::structure::fibers::FiberLoads,
    elems: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    u: &[f64],
    fixed: &[[f64; 12]],
    elem_loads: &[Vec<LocalLoad>],
) -> (
    Vec<Elem>,
    Vec<ShellEl>,
    Vec<SimplifiedWallEl>,
    Vec<SimplifiedSlabEl>,
) {
    let frames = elems
        .iter()
        .enumerate()
        .map(|(i, el)| {
            let mut el = el.clone();
            if stage.frame_present(i) {
                let b = stage.frame_block_index(i);
                let ug: [f64; 12] = stage
                    .element_u(b, &el.nodes, base.block(b), u)
                    .try_into()
                    .expect("two joints");
                el.props.pd = axial_at_u(&el, ug, &fixed[i], &elem_loads[i]);
                el.stiffen();
            }
            el
        })
        .collect();
    let shells = shells
        .iter()
        .enumerate()
        .map(|(i, sh)| {
            let mut sh = sh.clone();
            let b = stage.shell_block_index(i);
            if stage.part_present(b) {
                let ug = stage.element_u(b, &sh.nodes, base.block(b), u);
                let kg = sh.geometric_on(ug, fibers.get(&sh.area).map(Vec::as_slice));
                for (a, c) in sh.k_global.iter_mut().zip(kg) {
                    *a += c;
                }
            }
            sh
        })
        .collect();
    let simplified_walls = simplified_walls
        .iter()
        .enumerate()
        .map(|(i, sw)| {
            let mut sw = sw.clone();
            let b = stage.swall_block_index(i);
            if stage.part_present(b) {
                let ug = stage.element_u(b, &sw.nodes, base.block(b), u);
                let kg = sw.geometric_on(ug, fibers.get(&sw.area).map(Vec::as_slice));
                for (a, c) in sw.k_global.iter_mut().zip(kg) {
                    *a += c;
                }
            }
            sw
        })
        .collect();
    let simplified_slabs = simplified_slabs
        .iter()
        .enumerate()
        .map(|(i, ss)| {
            let mut ss = ss.clone();
            let b = stage.sslab_block_index(i);
            if stage.part_present(b) {
                let ug = stage.element_u(b, &ss.nodes, base.block(b), u);
                let kg = ss.geometric_on(ug);
                for (a, c) in ss.k_global.iter_mut().zip(kg) {
                    *a += c;
                }
            }
            ss
        })
        .collect();
    (frames, shells, simplified_walls, simplified_slabs)
}

/// Each frame's mean axial force at `u` (in `axial`; its fixed-end forces and member loads `fixed`,
/// `elem_loads`), and the blocks of the frames with the geometric stiffness of those forces then of the shells
/// with that of their membrane forces at `u`, from the elements' first-order stiffness.
#[allow(clippy::too_many_arguments)]
pub(crate) fn geometric_blocks(
    elems: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    ties: &Ties,
    u: &[f64],
    fixed: &[[f64; 12]],
    elem_loads: &[Vec<LocalLoad>],
    fibers: &crate::structure::fibers::FiberLoads,
    axial: &mut [f64],
) -> Vec<Block> {
    for (i, el) in elems.iter().enumerate() {
        axial[i] = axial_at(el, u, &fixed[i], &elem_loads[i]);
    }
    let mut blocks: Vec<Block> = elems
        .iter()
        .zip(axial.iter())
        .map(|(el, &p)| {
            let k = el.global_stiffness(&Props {
                pd: p,
                ..el.props.clone()
            });
            Block::carried(&el.nodes, k.iter().flatten().copied().collect(), ties)
        })
        .collect();
    blocks.extend(shells.iter().map(|sh| {
        let k: Vec<f64> = sh
            .k_global
            .iter()
            .zip(sh.geometric_at(u, fibers.get(&sh.area).map(Vec::as_slice)))
            .map(|(a, b)| a + b)
            .collect();
        Block::carried(&sh.nodes, k, ties)
    }));
    blocks.extend(simplified_walls.iter().map(|sw| {
        let k: Vec<f64> = sw
            .k_global
            .iter()
            .zip(sw.geometric_at(u, fibers.get(&sw.area).map(Vec::as_slice)))
            .map(|(a, b)| a + b)
            .collect();
        Block::carried(&sw.nodes, k, ties)
    }));
    blocks.extend(simplified_slabs.iter().map(|ss| {
        let k: Vec<f64> = ss
            .k_global
            .iter()
            .zip(ss.geometric(u))
            .map(|(a, b)| a + b)
            .collect();
        Block::carried(&ss.nodes, k, ties)
    }));
    blocks
}

/// A nonlinear static case's frames, shells, simplified walls and simplified slabs with its own
/// P-Delta, for its results: copies of the first-order elements with the geometric stiffness of
/// their axial forces at `u` (as [`geometric_blocks`]) and of their membrane forces.
#[allow(clippy::too_many_arguments)]
pub(crate) fn with_geometry(
    fibers: &crate::structure::fibers::FiberLoads,
    elems: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    u: &[f64],
    fixed: &[[f64; 12]],
    elem_loads: &[Vec<LocalLoad>],
) -> (
    Vec<Elem>,
    Vec<ShellEl>,
    Vec<SimplifiedWallEl>,
    Vec<SimplifiedSlabEl>,
) {
    let frames = elems
        .iter()
        .enumerate()
        .map(|(i, el)| {
            let mut el = el.clone();
            el.props.pd = axial_at(&el, u, &fixed[i], &elem_loads[i]);
            el.stiffen();
            el
        })
        .collect();
    let shells = shells
        .iter()
        .map(|sh| {
            let mut sh = sh.clone();
            let kg = sh.geometric_at(u, fibers.get(&sh.area).map(Vec::as_slice));
            for (a, b) in sh.k_global.iter_mut().zip(kg) {
                *a += b;
            }
            sh
        })
        .collect();
    let simplified_walls = simplified_walls
        .iter()
        .map(|sw| {
            let mut sw = sw.clone();
            let kg = sw.geometric_at(u, fibers.get(&sw.area).map(Vec::as_slice));
            for (a, b) in sw.k_global.iter_mut().zip(kg) {
                *a += b;
            }
            sw
        })
        .collect();
    let simplified_slabs = simplified_slabs
        .iter()
        .map(|ss| {
            let mut ss = ss.clone();
            let kg = ss.geometric(u);
            for (a, b) in ss.k_global.iter_mut().zip(kg) {
                *a += b;
            }
            ss
        })
        .collect();
    (frames, shells, simplified_walls, simplified_slabs)
}

/// The P-Delta load's iterations (method `loads`): constant-stiffness iterations on `k0` (the stiffness
/// without P-Delta), each solving the unbalance F - K(P) u where every frame's stiffness has the
/// geometric stiffness of its mean axial force at the current u, until the relative unbalance is below
/// [`crate::pdelta::TOLERANCE`]: the unbalance's size over that of all the external joint forces (the
/// joint loads and the support reactions; see [`crate::pdelta::relative_unbalance`]). When they run out
/// or the unbalance grows ([`crate::pdelta::leave_constant_stiffness`]) the iterations start again from
/// no displacement as Newton steps: the first on `k0`, each later one on K(P) at the last iterate. The
/// loop is `nonlinear::solve` with [`crate::pdelta::POLICY`]; [`Geometric`] is the structure it solves.
/// Returns the state at the last iterate (each frame's mean axial force and the displacements).
#[allow(clippy::too_many_arguments)]
pub(crate) fn p_delta_axial(
    elems: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    blocks: &[Block],
    ties: &Ties,
    map: &DofMap,
    followers: &mut Followers,
    k0: &Factor,
    load: &Loaded,
    mend: bool,
    notes: &mut Vec<String>,
) -> Result<Option<State>, Error> {
    let mut geometric = Geometric::new(
        elems,
        shells,
        simplified_walls,
        simplified_slabs,
        blocks,
        ties,
        map,
        followers,
        load,
        k0.resources,
    );
    let mut factors = Factors::new(k0, mend);
    let outcome = nonlinear::solve(
        &mut geometric,
        &mut factors,
        Control::Load { steps: 1 },
        &crate::pdelta::POLICY,
    );
    Ok(match outcome {
        Outcome::Converged {
            iterations: it,
            unbalance: last,
            state,
        } => {
            notes.push(format!(
                "P-Delta from loads: {it} iteration(s), relative unbalance {last:.2e}"
            ));
            Some(state)
        }
        // Not converged: the best iterate's axial forces with a warning, or (none finite) no P-Delta at all.
        Outcome::NotConverged {
            iterations: it,
            last,
            best,
            ..
        } => match best {
            Some((b, state)) if b <= crate::pdelta::USABLE => {
                notes.push(format!("Warning: P-Delta from loads did not converge after {it} iteration(s) (relative unbalance {last:.2e}); the structure may buckle under the P-Delta load, or a part is held by almost nothing. Results use the P-Delta forces of the iteration with the lowest unbalance ({b:.2e}): check them"));
                Some(state)
            }
            _ => {
                notes.push(format!("Warning: P-Delta from loads failed after {it} iteration(s): no iteration came within {:.0}% of balance (the displacements grew without bound: a part held by almost nothing, or buckling). Results are without P-Delta", 100.0 * crate::pdelta::USABLE));
                None
            }
        },
    })
}

/// The loads of `case` on the structure (the P-Delta load, from the model's patterns).
fn loaded(
    structure: &Structure,
    inactive: &'static [usize],
    case: &LoadCase,
    notes: &mut Vec<String>,
) -> Result<Loaded, Error> {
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
        inactive,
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
    Ok(case_loads(&cx, case, None, notes)?.0)
}

// P-Delta (see `pdelta`): from here on the stiffness carries the geometric stiffness. From the mass:
// negative springs at the joints with mass. From loads: the P-Delta load's iterations on the
// stiffness just factorized give each frame its axial force, so its geometric stiffness; the frames
// and shells before it are kept in `first_order` for the nonlinear static cases (see `FirstOrder`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    structure: &mut Structure,
    stiffness: &mut Stiffness,
    system: &mut Factorized,
    n_nodes: usize,
    inactive: &'static [usize],
    mass_springs: &mut Vec<[f64; NDF]>,
    first_order: &mut Option<FirstOrder>,
    run_state: &mut RunState,
    notes: &mut Vec<String>,
    clock: &mut Clock,
) -> Result<(), Error> {
    let model = structure.model;
    if structure.pd_method != PDeltaMethod::None {
        if structure.pd_method == PDeltaMethod::Mass {
            *mass_springs = crate::pdelta::mass_springs(model, &structure.masses);
            append_blocks(
                &mut stiffness.blocks,
                Group::Added(mass_springs),
                &structure.ties,
                structure.resources,
            );
        } else {
            let load = model.p_delta_load().expect("the loads method has a load");
            let loaded = loaded(structure, inactive, &load, notes)?;
            let solved = p_delta_axial(
                &structure.frames,
                &structure.shells,
                &structure.simplified_walls,
                &structure.simplified_slabs,
                &stiffness.blocks,
                &structure.ties,
                &structure.map,
                &mut structure.followers,
                &system.factor,
                &loaded,
                system.mend,
                notes,
            )?;
            // None: P-Delta left out (it failed far from balance); the stiffness and its factor
            // stay as they are. The state kept for results worked out later is then zero axial
            // forces and zero displacements, which adds no geometric stiffness there either.
            let Some(state) = solved else {
                run_state.axial = vec![0.0; structure.frames.len()];
                run_state.u = vec![0.0; n_nodes * NDF];
                clock.lap("analysis: P-Delta");
                return Ok(());
            };
            run_state.axial = state.axial;
            run_state.u = state.u;
            *first_order = FirstOrder::keep(structure, Some(&stiffness.blocks));
            stiffness.refresh(
                structure,
                Change::Geometric {
                    axial: &run_state.axial,
                    u: &run_state.u,
                    assemble_blocks: true,
                },
            );
        }
        stiffness.factorize_indefinite(structure, system, notes)?;
        clock.lap("analysis: P-Delta");
    }
    Ok(())
}

#[cfg(test)]
mod chord_joint_to_joint_tests {
    use crate::model::Model;

    type CaseDisps = Vec<(String, Vec<(String, [f64; 6])>)>;

    fn run_with(raw: &str, gs: &str) -> CaseDisps {
        let mut m: serde_json::Value = serde_json::from_str(raw).unwrap();
        m["p_delta"]["geometric_stiffness"] = serde_json::json!(gs);
        let r = crate::analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
        r.cases
            .into_iter()
            .map(|c| {
                let disps = c
                    .displacements
                    .into_iter()
                    .map(|d| (d.node.0, d.values.as_array()))
                    .collect();
                (c.id.0, disps)
            })
            .collect()
    }

    #[test]
    fn b68_and_b69_without_rigid_zones_match_chord_only() {
        // Every column of b68 other than KO1 (the only one with rigid_zone > 0) gives the exact
        // same displacements under chord-joint-to-joint as under chord-only.
        let b68 = include_str!("../../../tests/benchmarks/b68_p_delta_columns/model.json");
        let r_co = run_with(b68, "chord-only");
        let r_j2j = run_with(b68, "chord-joint-to-joint");
        for ((cid_co, disps_co), (cid_j2j, disps_j2j)) in r_co.iter().zip(&r_j2j) {
            assert_eq!(cid_co, cid_j2j);
            for ((n_co, v_co), (n_j2j, v_j2j)) in disps_co.iter().zip(disps_j2j) {
                assert_eq!(n_co, n_j2j);
                if n_co.starts_with("KO1_") {
                    continue;
                }
                assert_eq!(v_co, v_j2j, "b68 {cid_co} {n_co}");
            }
        }
        // b69 uses mass P-Delta (springs at joints, no frame geometric stiffness), so every node
        // is identical between chord-only and chord-joint-to-joint.
        let b69 = include_str!("../../../tests/benchmarks/b69_p_delta_mass/model.json");
        let m_co = run_with(b69, "chord-only");
        let m_j2j = run_with(b69, "chord-joint-to-joint");
        for ((cid_co, disps_co), (cid_j2j, disps_j2j)) in m_co.iter().zip(&m_j2j) {
            assert_eq!(cid_co, cid_j2j);
            for ((n_co, v_co), (_, v_j2j)) in disps_co.iter().zip(disps_j2j) {
                assert_eq!(v_co, v_j2j, "b69 {cid_co} {n_co}");
            }
        }
    }
}
