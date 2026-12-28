//! A stage's view of the structure: which elements, springs and joints are present, where each
//! starts, its stress-free deformation after a section change, and which equations are idle.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use crate::dof::{DofMap, NDF};
use crate::elements::edge::MEMBRANE_BENDING;
use crate::model::{Id, Model, Stage};
use crate::numerics::resources::Resources;
use crate::sparse::SymMatrix;
use crate::structure::blocks::{assemble, carried_element, Block};
use crate::structure::element::gather;
use crate::structure::frame_el::{frame_element, Elem};
use crate::structure::hidden::{edge_tie_for, wall_joints_for, EdgeTie, WallJoint};
use crate::structure::laws::{
    Component, Deformation, Kept, Law, Laws, Owner, StageEval, StageMask,
};
use crate::structure::restraints::{diagonals_of, own_scale_of, ZERO_STIFFNESS};
use crate::structure::shell_el::{shell_element, ShellEl};
use crate::structure::simplified_slab_el::{simplified_slab_element, SimplifiedSlabEl};
use crate::structure::simplified_wall_el::{simplified_wall_element, SimplifiedWallEl};
use crate::structure::springs::{each_spread, Spring};
use crate::structure::Structure;
use crate::Error;

/// Borrowed view of the structure's carried blocks, with optional first-order replacement for the
/// leading element blocks (when the run's blocks hold a P-Delta load preset).
#[derive(Clone, Copy)]
pub(crate) struct BlockBase<'a> {
    pub(crate) blocks: &'a [Block],
    pub(crate) own: Option<&'a [Block]>,
}

impl<'a> BlockBase<'a> {
    /// Borrows block `b` from the first-order override when given, else from the run's blocks.
    pub(crate) fn block(&self, b: usize) -> &'a Block {
        if let Some(own) = self.own {
            if b < own.len() {
                return &own[b];
            }
        }
        &self.blocks[b]
    }
}

/// The first-order elements and carried blocks a staged case starts from (without any preset
/// P-Delta geometric stiffness on the frames and shells).
#[derive(Clone, Copy)]
pub(crate) struct StageBase<'a> {
    pub(crate) frames: &'a [Elem],
    pub(crate) shells: &'a [ShellEl],
    pub(crate) simplified_walls: &'a [SimplifiedWallEl],
    pub(crate) simplified_slabs: &'a [SimplifiedSlabEl],
    pub(crate) blocks: &'a [Block],
    pub(crate) own: Option<&'a [Block]>,
}

impl<'a> StageBase<'a> {
    pub(crate) fn block_base(&self) -> BlockBase<'a> {
        BlockBase {
            blocks: self.blocks,
            own: self.own,
        }
    }

    /// Borrows block `b` from the first-order override when given, else from the run's blocks.
    pub(crate) fn block(&self, b: usize) -> &'a Block {
        self.block_base().block(b)
    }
}

/// Which area element list holds an area and where its stiffness block sits in the structure's order.
#[derive(Clone, Copy)]
enum AreaSlot {
    Shell(usize, usize),
    SimplifiedWall(usize, usize),
    SimplifiedSlab(usize, usize),
}

/// Static block layout of one structure, shared by every stage of a case.
struct StageLayout {
    n_frames: usize,
    shell_offset: usize,
    swall_offset: usize,
    sslab_offset: usize,
    edge_offset: usize,
    wall_offset: usize,
    link_offset: usize,
    joint_spring_offset: usize,
    n_blocks: usize,
    /// Per `model.areas` index: its element kind, index in that list, and block index.
    area_slot: Vec<AreaSlot>,
    /// Per `structure.edge_ties` index: the index of its host area in `model.areas`.
    edge_area: Vec<usize>,
    /// In original block order, so a change only visits its own ties and corners.
    area_edges: Vec<Vec<usize>>,
    area_corners: Vec<Vec<usize>>,
    /// Linear links that have a stiffness block, in assembly order: `(linear_link_idx, model_link_idx)`.
    spring_links: Vec<(usize, usize)>,
    /// Per `structure.linear_links` index: its block index if it has a spring block.
    linear_link_block: Vec<Option<usize>>,
    /// Joints that have a spring block, in assembly order: node index.
    spring_joints: Vec<usize>,
    /// Per node index: its slot in `spring_joints` / `joint_share_ranges` if it has a spring block.
    joint_spring_slot: Vec<Option<usize>>,
    /// Per joint spring block (parallel to `spring_joints`): its range in `StageView::springs`.
    joint_share_ranges: Vec<Range<usize>>,
    /// Map from model link id to its index in `model.links`.
    link_index: HashMap<Id, usize>,
    /// Unique area indices that carry `Owner::Fiber(area)` components.
    fiber_areas: Vec<usize>,
    /// Per `model.areas` index: its slot in `fiber_areas`.
    area_fiber_slot: Vec<Option<usize>>,
    /// Linear link indices that carry nonlinear components (`laws.links`).
    law_links: Vec<usize>,
    /// Per `structure.linear_links` index: its slot in `law_links`.
    link_law_slot: Vec<Option<usize>>,
    /// Per component index: its direct index in `StageView::springs` when `Owner::Joint`.
    component_share: Vec<Option<usize>>,
}

/// Equivalent loads for the curve between the ends. Never applied to the structure.
#[derive(Clone, Default)]
pub(crate) struct FreeCurve {
    pub fixed: [f64; 12],
    pub loads: Vec<crate::elements::LocalLoad>,
}

/// Time-dependent free motion need not be compatible with the carrier constraints.
#[derive(Clone)]
pub(crate) struct TimeFree {
    /// Half the work at the actual joints, before carrying to a rigid master.
    pub(crate) energy: f64,
    pub curve: Option<Box<FreeCurve>>,
    pub(crate) own: Vec<f64>,
    pub(crate) force: Vec<f64>,
}

/// Per-block displacement offsets for a part present in a stage.
#[derive(Clone, Default)]
pub(crate) struct PartState {
    pub(crate) time: Option<Box<TimeFree>>,
    /// Block carrier DOFs when the part entered (`None` means all zero).
    pub(crate) start: Option<Vec<f64>>,
    /// Block carrier DOFs of stress-free deformation since entering (`None` means all zero).
    pub(crate) free: Option<Vec<f64>>,
    /// Element's own joint DOFs when it entered, kept only when those joints differ from the block's
    /// carrier nodes (e.g. a tied joint).
    pub(crate) own_start: Option<Vec<f64>>,
    /// Element's own joint DOFs of stress-free deformation, kept only when own joints differ from
    /// carrier nodes.
    pub(crate) own_free: Option<Vec<f64>>,
}

/// One source's spring stiffness lumped at a joint (point spring, a frame's line spring, or an
/// area's area spring), counted from the stage that source entered.
#[derive(Clone)]
pub(crate) struct SpringShare {
    pub(crate) node: usize,
    pub(crate) source: Spring,
    /// 6 x 6 stiffness at `node`'s own DOFs, global axes.
    pub(crate) k: [[f64; NDF]; NDF],
    /// 6 x 6 stiffness at `node`'s own DOFs without its one-sided component directions.
    pub(crate) k_rest: [[f64; NDF]; NDF],
    /// Carried stiffness block of this single share on `node`'s carriers.
    pub(crate) block: Block,
    /// Whether this share is present in this stage.
    pub(crate) present: bool,
    /// `node`'s own DOFs when this share entered (`None` means all zero or absent).
    pub(crate) start: Option<[f64; NDF]>,
    /// Carrier DOFs of `block` when this share entered (`None` means all zero or absent).
    pub(crate) start_carried: Option<Vec<f64>>,
}

/// A stage's view of the structure.
#[derive(Clone)]
pub(crate) struct StageView {
    layout: Arc<StageLayout>,
    /// When solving in translated coordinates, the total displacement at local zero.
    pub(crate) origin: Option<Vec<f64>>,
    /// One entry per block of the structure in assembly order: `None` when absent.
    pub(crate) parts: Vec<Option<PartState>>,
    /// All spring shares of all spring-bearing joints, grouped by joint spring block.
    pub(crate) springs: Vec<SpringShare>,
    /// Per joint spring block: its assembled carried block of present shares (`None` when no share
    /// at that joint is present).
    joint_spring_blocks: Vec<Option<Block>>,
    /// Per joint: `None` when not built yet (or removed), or its zero displacement `a` when it came in.
    pub(crate) joints: Vec<Option<[f64; NDF]>>,
    /// Per equation: true when its stage diagonal is at most `ZERO_STIFFNESS` times its joint's scale.
    pub(crate) idle: Vec<bool>,
    /// Per `Laws::components` entry: whether the component is present in this stage.
    pub(crate) components: Vec<bool>,
    /// Per `Laws::components` entry: `row · u` at the moment the component entered (0 when absent).
    pub(crate) component_starts: Vec<f64>,
    /// Per `structure.linear_links` entry: end joint DOFs when the link entered (`None` when absent
    /// or all zero). Covers links without a linear stiffness block too (e.g. gap with k_lin = 0).
    link_starts: Vec<Option<[f64; 12]>>,
    /// Primary object presence (drawn/meshed model indices).
    frame_present: Vec<bool>,
    area_present: Vec<bool>,
    link_present: Vec<bool>,
    /// Elements remade after a section change (`None` until a section of that kind changes).
    pub(crate) frames: Option<Vec<Elem>>,
    pub(crate) shells: Option<Vec<ShellEl>>,
    pub(crate) simplified_walls: Option<Vec<SimplifiedWallEl>>,
    pub(crate) simplified_slabs: Option<Vec<SimplifiedSlabEl>>,
    pub(crate) edge_ties: Option<Vec<EdgeTie>>,
    pub(crate) wall_joints: Option<Vec<WallJoint>>,
    /// Carried blocks of elements whose section changed (keyed by block index).
    pub(crate) changed_blocks: HashMap<usize, Block>,
    /// Current section id of frames whose section changed (kept across remove and re-add).
    changed_frame_sections: HashMap<usize, Id>,
    /// Current section id of areas whose section changed (kept across remove and re-add).
    pub(crate) changed_area_sections: HashMap<usize, Id>,
}

impl Structure<'_> {
    /// Whether the area with this index is a wall, in which time-dependent concrete ages, creeps and shrinks.
    pub(crate) fn timed_wall(&self, area: usize) -> bool {
        let m = self.model;
        m.timed_wall(&m.areas[area], |id| {
            self.node_index.get(id).map(|&i| &m.nodes[i])
        })
    }
}

impl StageView {
    /// Initial view before stage 1: nothing is built, every equation is idle.
    pub(crate) fn empty(structure: &Structure, base: StageBase<'_>) -> StageView {
        let model = structure.model;
        let n_frames = base.frames.len();
        let n_shells = base.shells.len();
        let n_swalls = base.simplified_walls.len();
        let n_sslabs = base.simplified_slabs.len();
        let n_edges = structure.edge_ties.len();
        let n_walls = structure.wall_joints.len();

        let shell_offset = n_frames;
        let swall_offset = shell_offset + n_shells;
        let sslab_offset = swall_offset + n_swalls;
        let edge_offset = sslab_offset + n_sslabs;
        let wall_offset = edge_offset + n_edges;
        let link_offset = wall_offset + n_walls;

        let mut area_slot = vec![AreaSlot::Shell(0, 0); model.areas.len()];
        for (i, sh) in base.shells.iter().enumerate() {
            area_slot[sh.area] = AreaSlot::Shell(i, shell_offset + i);
        }
        for (i, sw) in base.simplified_walls.iter().enumerate() {
            area_slot[sw.area] = AreaSlot::SimplifiedWall(i, swall_offset + i);
        }
        for (i, ss) in base.simplified_slabs.iter().enumerate() {
            area_slot[ss.area] = AreaSlot::SimplifiedSlab(i, sslab_offset + i);
        }

        let edge_area: Vec<usize> = model
            .edge_constraints
            .iter()
            .map(|ec| structure.area_index[&ec.area])
            .collect();

        let mut area_edges = vec![Vec::new(); model.areas.len()];
        for (ei, &ai) in edge_area.iter().enumerate() {
            area_edges[ai].push(ei);
        }
        let mut area_corners = vec![Vec::new(); model.areas.len()];
        for (wi, joint) in structure.wall_joints.iter().enumerate() {
            area_corners[joint.area].push(wi);
        }

        let spring_links: Vec<(usize, usize)> = structure
            .linear_links
            .iter()
            .enumerate()
            .filter(|(_, l)| (0..6).any(|d| !l.fixed[d] && l.k[d] > 0.0))
            .map(|(li, l)| (li, l.index))
            .collect();
        let mut linear_link_block = vec![None; structure.linear_links.len()];
        for (k, &(li, _)) in spring_links.iter().enumerate() {
            linear_link_block[li] = Some(link_offset + k);
        }
        let joint_spring_offset = link_offset + spring_links.len();

        let js = &structure.joint_springs;
        let spring_joints: Vec<usize> = (0..js.spring.len())
            .filter(|&n| js.spring[n].iter().any(|k| *k > 0.0) || js.has_spread[n])
            .collect();
        let mut joint_spring_slot = vec![None; model.nodes.len()];
        for (j, &n) in spring_joints.iter().enumerate() {
            joint_spring_slot[n] = Some(j);
        }
        let n_blocks = joint_spring_offset + spring_joints.len();
        debug_assert!(
            n_blocks <= base.blocks.len(),
            "stage layout exceeds structure blocks"
        );

        // Collect spread shares grouped by (joint, source) in `each_spread` order: total `k` and
        // `k_rest` (without one-sided non-rotational positive shares, matching `Laws::new`).
        type JointMat = [[f64; NDF]; NDF];
        let mut by_joint: Vec<Vec<(Spring, JointMat, JointMat)>> =
            vec![Vec::new(); model.nodes.len()];
        each_spread(
            model,
            base.frames,
            base.shells,
            base.simplified_walls,
            base.simplified_slabs,
            |n, k, e, rot, sided, source, _| {
                if k == 0.0 {
                    return;
                }
                let law_share = sided.is_some() && !rot && k > 0.0;
                let list = &mut by_joint[n];
                let entry = match list.iter_mut().find(|(s, _, _)| *s == source) {
                    Some((_, mat, rest)) => (mat, rest),
                    None => {
                        list.push((source, [[0.0; NDF]; NDF], [[0.0; NDF]; NDF]));
                        let last = list.last_mut().expect("pushed");
                        (&mut last.1, &mut last.2)
                    }
                };
                let o = if rot { 3 } else { 0 };
                for r in 0..3 {
                    for c in 0..3 {
                        let v = k * e[r] * e[c];
                        entry.0[o + r][o + c] += v;
                        if !law_share {
                            entry.1[o + r][o + c] += v;
                        }
                    }
                }
            },
        );

        // Build `springs` grouped by joint spring block: spread shares first (in `each_spread` order),
        // then the point spring last, matching `JointSpring::stiffness`.
        let mut springs = Vec::new();
        let mut joint_share_ranges = Vec::with_capacity(spring_joints.len());
        for &n in &spring_joints {
            let start_idx = springs.len();
            for (source, mat, k_rest) in std::mem::take(&mut by_joint[n]) {
                let flat: Vec<f64> = mat.iter().flatten().copied().collect();
                let block = Block::carried(&[n], flat, &structure.ties);
                springs.push(SpringShare {
                    node: n,
                    source,
                    k: mat,
                    k_rest,
                    block,
                    present: false,
                    start: None,
                    start_carried: None,
                });
            }
            if js.spring[n].iter().any(|k| *k > 0.0) {
                let mut mat = [[0.0; NDF]; NDF];
                for d in 0..NDF {
                    mat[d][d] = js.spring[n][d];
                }
                let mut k_rest = mat;
                if let Some(laws) = structure.laws.as_ref() {
                    for c in &laws.components {
                        if c.owner == Owner::Joint(n, Spring::Point) {
                            k_rest[c.direction][c.direction] = 0.0;
                        }
                    }
                }
                let flat: Vec<f64> = mat.iter().flatten().copied().collect();
                let block = Block::carried(&[n], flat, &structure.ties);
                springs.push(SpringShare {
                    node: n,
                    source: Spring::Point,
                    k: mat,
                    k_rest,
                    block,
                    present: false,
                    start: None,
                    start_carried: None,
                });
            }
            joint_share_ranges.push(start_idx..springs.len());
        }

        let link_index: HashMap<Id, usize> = model
            .links
            .iter()
            .enumerate()
            .map(|(i, l)| (l.id.clone(), i))
            .collect();

        let mut fiber_areas = Vec::new();
        let mut area_fiber_slot = vec![None; model.areas.len()];
        let mut law_links = Vec::new();
        let mut link_law_slot = vec![None; structure.linear_links.len()];
        let mut component_share = Vec::new();
        if let Some(laws) = structure.laws.as_ref() {
            for (slot, &li) in laws.links.iter().enumerate() {
                law_links.push(li);
                link_law_slot[li] = Some(slot);
            }
            component_share.resize(laws.components.len(), None);
            for (i, c) in laws.components.iter().enumerate() {
                match c.owner {
                    Owner::Fiber(area) => {
                        if area_fiber_slot[area].is_none() {
                            area_fiber_slot[area] = Some(fiber_areas.len());
                            fiber_areas.push(area);
                        }
                    }
                    Owner::Joint(node, source) => {
                        if let Some(slot) = joint_spring_slot[node] {
                            let range = joint_share_ranges[slot].clone();
                            component_share[i] =
                                range.clone().find(|&idx| springs[idx].source == source);
                        }
                    }
                    _ => {}
                }
            }
        }

        let layout = Arc::new(StageLayout {
            n_frames,
            shell_offset,
            swall_offset,
            sslab_offset,
            edge_offset,
            wall_offset,
            link_offset,
            joint_spring_offset,
            n_blocks,
            area_slot,
            edge_area,
            area_edges,
            area_corners,
            spring_links,
            linear_link_block,
            spring_joints,
            joint_spring_slot,
            joint_share_ranges,
            link_index,
            fiber_areas,
            area_fiber_slot,
            law_links,
            link_law_slot,
            component_share,
        });

        let n_components = structure.laws.as_ref().map_or(0, |l| l.components.len());
        StageView {
            origin: None,
            parts: vec![None; n_blocks],
            joint_spring_blocks: vec![None; layout.spring_joints.len()],
            springs,
            joints: vec![None; model.nodes.len()],
            idle: vec![true; structure.map.n_eq],
            components: vec![false; n_components],
            component_starts: vec![0.0; n_components],
            link_starts: vec![None; structure.linear_links.len()],
            frame_present: vec![false; n_frames],
            area_present: vec![false; model.areas.len()],
            link_present: vec![false; model.links.len()],
            frames: None,
            shells: None,
            simplified_walls: None,
            simplified_slabs: None,
            edge_ties: None,
            wall_joints: None,
            changed_blocks: HashMap::new(),
            changed_frame_sections: HashMap::new(),
            changed_area_sections: HashMap::new(),
            layout,
        }
    }

    /// View with every object that has a section present at zero displacement (start = 0, free = 0,
    /// every joint at zero 0), used when a staged case continues an unstaged nonlinear static case.
    pub(crate) fn all_present(
        structure: &Structure,
        base: StageBase<'_>,
    ) -> Result<StageView, Error> {
        let model = structure.model;
        let empty = StageView::empty(structure, base);
        let all_parts = crate::model::PartList {
            frames: model
                .frames
                .iter()
                .filter(|f| !f.is_null())
                .map(|f| f.id.clone())
                .collect(),
            areas: model
                .areas
                .iter()
                .filter(|a| !a.is_null() && !a.opening)
                .map(|a| a.id.clone())
                .collect(),
            links: model
                .links
                .iter()
                .filter(|l| !l.id.0.starts_with("~tie"))
                .map(|l| l.id.clone())
                .collect(),
            nodes: model.nodes.iter().map(|n| n.id.clone()).collect(),
        };
        let stage = Stage {
            name: None,
            days: 0.0,
            add: vec![crate::model::StageAdd {
                group: Id::from("All"),
                age: 0.0,
                other: Default::default(),
            }],
            remove: Vec::new(),
            change: Vec::new(),
            loads: Vec::new(),
            parts: Some(crate::model::StageParts {
                add: vec![all_parts],
                ..Default::default()
            }),
            other: Default::default(),
        };
        let zeros = vec![0.0; model.nodes.len() * NDF];
        let mut view = empty.next(structure, base, &stage, &zeros)?;
        // Also ensure any joint with a point spring and no connected element is present at zero 0.
        let mut extra_joint = false;
        for (j, &n) in view.layout.spring_joints.iter().enumerate() {
            if view.joints[n].is_none()
                && structure.joint_springs.spring[n].iter().any(|&k| k > 0.0)
            {
                view.joints[n] = Some([0.0; NDF]);
                extra_joint = true;
                let range = view.layout.joint_share_ranges[j].clone();
                let mut flat = vec![0.0; NDF * NDF];
                for share in &mut view.springs[range] {
                    if share.source == Spring::Point {
                        share.present = true;
                    }
                    if share.present {
                        for r in 0..NDF {
                            for c in 0..NDF {
                                flat[r * NDF + c] += share.k[r][c];
                            }
                        }
                    }
                }
                view.joint_spring_blocks[j] = Some(Block::carried(&[n], flat, &structure.ties));
                view.parts[view.layout.joint_spring_offset + j] = Some(PartState::default());
            }
        }
        if extra_joint {
            if let Some(laws) = structure.laws.as_ref() {
                for (i, c) in laws.components.iter().enumerate() {
                    if let Owner::Joint(n, Spring::Point) = c.owner {
                        if view.joints[n].is_some() {
                            view.components[i] = true;
                        }
                    }
                }
            }
            view.idle = view.compute_idle(structure, base);
        }
        Ok(view)
    }

    /// Advances the view by one stage (remove, change, add) at `u` (every joint DOF at the end of
    /// the stage before, ties placed).
    pub(crate) fn next(
        &self,
        structure: &Structure,
        base: StageBase<'_>,
        stage: &Stage,
        u: &[f64],
    ) -> Result<StageView, Error> {
        let model = structure.model;
        let layout = &self.layout;
        let stage_parts = stage.resolve(model).map_err(Error::Invalid)?;

        let mut frame_present = self.frame_present.clone();
        let mut area_present = self.area_present.clone();
        let mut link_present = self.link_present.clone();

        // 1. Remove.
        for list in &stage_parts.remove {
            for id in &list.frames {
                if let Some(&fi) = structure.element_index.get(id) {
                    frame_present[fi] = false;
                }
            }
            for id in &list.areas {
                if let Some(&ai) = structure.area_index.get(id) {
                    area_present[ai] = false;
                }
            }
            for id in &list.links {
                if let Some(&li) = layout.link_index.get(id) {
                    link_present[li] = false;
                }
            }
        }

        // 2. Change section: rebuild only the changed elements on copies with the new section.
        let mut frames = self.frames.clone();
        let mut shells = self.shells.clone();
        let mut simplified_walls = self.simplified_walls.clone();
        let mut simplified_slabs = self.simplified_slabs.clone();
        let mut edge_ties = self.edge_ties.clone();
        let mut wall_joints = self.wall_joints.clone();
        let mut changed_blocks = self.changed_blocks.clone();
        let mut changed_frame_sections = self.changed_frame_sections.clone();
        let mut changed_area_sections = self.changed_area_sections.clone();
        let mut changed_frames = HashSet::new();
        let mut changed_areas = HashSet::new();

        for (ch, list) in stage.change.iter().zip(&stage_parts.change) {
            for id in &list.frames {
                let fi = structure.element_index[id];
                let mut f = model.frames[fi].clone();
                f.section = ch.section.clone();
                let el = frame_element(model, &f, &structure.offsets[fi], &structure.node_index);
                let blk = carried_element(&el, &structure.ties);
                let dst = frames.get_or_insert_with(|| base.frames.to_vec());
                dst[fi] = el;
                changed_blocks.insert(fi, blk);
                changed_frame_sections.insert(fi, ch.section.clone());
                changed_frames.insert(fi);
            }
            for id in &list.areas {
                let ai = structure.area_index[id];
                let mut a = model.areas[ai].clone();
                a.section = ch.section.clone();
                match layout.area_slot[ai] {
                    AreaSlot::Shell(si, b) => {
                        let was_plated = shells
                            .as_deref()
                            .unwrap_or(base.shells)
                            .get(si)
                            .is_some_and(|sh| sh.plated);
                        let mut sh = shell_element(model, ai, &a, &structure.node_index);
                        if was_plated {
                            if let Some(k) = sh.shell.membrane_plate_global() {
                                for (x, y) in sh.k_global.iter_mut().zip(k) {
                                    *x += MEMBRANE_BENDING * y;
                                }
                                sh.plated = true;
                            }
                        }
                        let blk = carried_element(&sh, &structure.ties);
                        let dst = shells.get_or_insert_with(|| base.shells.to_vec());
                        dst[si] = sh;
                        changed_blocks.insert(b, blk);
                    }
                    AreaSlot::SimplifiedWall(wi, b) => {
                        let sw = simplified_wall_element(model, ai, &a, &structure.node_index);
                        let blk = carried_element(&sw, &structure.ties);
                        let dst =
                            simplified_walls.get_or_insert_with(|| base.simplified_walls.to_vec());
                        dst[wi] = sw;
                        changed_blocks.insert(b, blk);
                    }
                    AreaSlot::SimplifiedSlab(si, b) => {
                        let ss = simplified_slab_element(model, ai, &a, &structure.node_index);
                        let blk = carried_element(&ss, &structure.ties);
                        let dst =
                            simplified_slabs.get_or_insert_with(|| base.simplified_slabs.to_vec());
                        dst[si] = ss;
                        changed_blocks.insert(b, blk);
                    }
                }
                for &ei in &layout.area_edges[ai] {
                    let et = edge_tie_for(
                        model,
                        &model.edge_constraints[ei],
                        &a,
                        &structure.node_index,
                    );
                    let blk = carried_element(&et, &structure.ties);
                    let dst = edge_ties.get_or_insert_with(|| structure.edge_ties.clone());
                    dst[ei] = et;
                    changed_blocks.insert(layout.edge_offset + ei, blk);
                }
                let wall_indices = &layout.area_corners[ai];
                if !wall_indices.is_empty() {
                    let nodes: &[usize] = match layout.area_slot[ai] {
                        AreaSlot::Shell(si, _) => {
                            &shells.as_deref().unwrap_or(base.shells)[si].nodes
                        }
                        AreaSlot::SimplifiedWall(wi, _) => {
                            &simplified_walls.as_deref().unwrap_or(base.simplified_walls)[wi].nodes
                        }
                        AreaSlot::SimplifiedSlab(si, _) => {
                            &simplified_slabs.as_deref().unwrap_or(base.simplified_slabs)[si].nodes
                        }
                    };
                    let framed = |node| {
                        wall_indices
                            .iter()
                            .any(|&wi| structure.wall_joints[wi].nodes[0] == node)
                    };
                    let rebuilt = wall_joints_for(model, ai, &a, nodes, framed);
                    debug_assert_eq!(rebuilt.len(), wall_indices.len());
                    let dst = wall_joints.get_or_insert_with(|| structure.wall_joints.clone());
                    for (&wi, wj) in wall_indices.iter().zip(rebuilt) {
                        debug_assert_eq!(wj.nodes, structure.wall_joints[wi].nodes);
                        let blk = carried_element(&wj, &structure.ties);
                        dst[wi] = wj;
                        changed_blocks.insert(layout.wall_offset + wi, blk);
                    }
                }
                changed_area_sections.insert(ai, ch.section.clone());
                changed_areas.insert(ai);
            }
        }

        // 3. Add.
        for list in &stage_parts.add {
            for id in &list.frames {
                if let Some(&fi) = structure.element_index.get(id) {
                    frame_present[fi] = true;
                }
            }
            for id in &list.areas {
                if let Some(&ai) = structure.area_index.get(id) {
                    area_present[ai] = true;
                }
            }
            for id in &list.links {
                if let Some(&li) = layout.link_index.get(id) {
                    link_present[li] = true;
                }
            }
        }

        let cur_frames = frames.as_deref().unwrap_or(base.frames);
        let cur_shells = shells.as_deref().unwrap_or(base.shells);
        let cur_swalls = simplified_walls.as_deref().unwrap_or(base.simplified_walls);
        let cur_sslabs = simplified_slabs.as_deref().unwrap_or(base.simplified_slabs);

        // 4. Joints present: any joint touched by a present frame, area, or link.
        // Mesh-made tie links are never in `parts`, so they bring no joint.
        let n_nodes = model.nodes.len();
        let mut joint_present = vec![false; n_nodes];
        let mut non_area_at = vec![false; n_nodes];
        let mut area_count = vec![0usize; n_nodes];
        for (fi, &on) in frame_present.iter().enumerate() {
            if on {
                for &n in &cur_frames[fi].nodes {
                    joint_present[n] = true;
                    non_area_at[n] = true;
                }
            }
        }
        for (ai, &on) in area_present.iter().enumerate() {
            if on {
                let nodes: &[usize] = match layout.area_slot[ai] {
                    AreaSlot::Shell(si, _) => &cur_shells[si].nodes,
                    AreaSlot::SimplifiedWall(wi, _) => &cur_swalls[wi].nodes,
                    AreaSlot::SimplifiedSlab(si, _) => &cur_sslabs[si].nodes,
                };
                for &n in nodes {
                    joint_present[n] = true;
                    area_count[n] += 1;
                }
            }
        }
        for (li, &on) in link_present.iter().enumerate() {
            if on {
                for id in &model.links[li].nodes {
                    let n = structure.node_index[id];
                    joint_present[n] = true;
                    non_area_at[n] = true;
                }
            }
        }

        let mut joints = vec![None; n_nodes];
        for n in 0..n_nodes {
            if joint_present[n] {
                joints[n] = self.joints[n].or_else(|| Some(node_slice(u, n)));
            }
        }

        // 5. Edge ties: present with their area when another present element meets the tied joint.
        let mut edge_present = vec![false; structure.edge_ties.len()];
        for (ei, et) in structure.edge_ties.iter().enumerate() {
            let ai = layout.edge_area[ei];
            if !area_present[ai] {
                continue;
            }
            let tied = et.nodes[2];
            let host_has_tied = match layout.area_slot[ai] {
                AreaSlot::Shell(si, _) => cur_shells[si].nodes.contains(&tied),
                AreaSlot::SimplifiedWall(wi, _) => cur_swalls[wi].nodes.contains(&tied),
                AreaSlot::SimplifiedSlab(si, _) => cur_sslabs[si].nodes.contains(&tied),
            };
            if non_area_at[tied] || area_count[tied] > usize::from(host_has_tied) {
                edge_present[ei] = true;
            }
        }

        // 6. Corner springs (wall joints): present with their area when a present frame or edge tie
        // meets the framed corner joint (`wj.nodes[0]`).
        let mut framed = vec![false; n_nodes];
        for (fi, &on) in frame_present.iter().enumerate() {
            if on {
                framed[cur_frames[fi].nodes[0]] = true;
                framed[cur_frames[fi].nodes[1]] = true;
            }
        }
        for (ei, &on) in edge_present.iter().enumerate() {
            if on {
                for &n in &structure.edge_ties[ei].nodes {
                    framed[n] = true;
                }
            }
        }
        let mut wall_present = vec![false; structure.wall_joints.len()];
        for (wi, wj) in structure.wall_joints.iter().enumerate() {
            wall_present[wi] = area_present[wj.area] && framed[wj.nodes[0]];
        }

        // 7. Update block `PartState`s for frames, areas, edge ties, wall joints and spring links.
        let mut parts = vec![None; layout.n_blocks];
        let block_of =
            |b: usize| -> &Block { changed_blocks.get(&b).unwrap_or_else(|| base.block(b)) };

        for (fi, &on) in frame_present.iter().enumerate() {
            parts[fi] = update_part(
                self.parts[fi].as_ref(),
                on,
                changed_frames.contains(&fi),
                block_of(fi),
                &cur_frames[fi].nodes,
                u,
            );
        }
        for (si, sh) in cur_shells.iter().enumerate() {
            let b = layout.shell_offset + si;
            parts[b] = update_part(
                self.parts[b].as_ref(),
                area_present[sh.area],
                changed_areas.contains(&sh.area),
                block_of(b),
                &sh.nodes,
                u,
            );
        }
        for (wi, sw) in cur_swalls.iter().enumerate() {
            let b = layout.swall_offset + wi;
            parts[b] = update_part(
                self.parts[b].as_ref(),
                area_present[sw.area],
                changed_areas.contains(&sw.area),
                block_of(b),
                &sw.nodes,
                u,
            );
        }
        for (si, ss) in cur_sslabs.iter().enumerate() {
            let b = layout.sslab_offset + si;
            parts[b] = update_part(
                self.parts[b].as_ref(),
                area_present[ss.area],
                changed_areas.contains(&ss.area),
                block_of(b),
                &ss.nodes,
                u,
            );
        }
        for (ei, et) in structure.edge_ties.iter().enumerate() {
            let b = layout.edge_offset + ei;
            parts[b] = update_part(
                self.parts[b].as_ref(),
                edge_present[ei],
                changed_areas.contains(&layout.edge_area[ei]),
                block_of(b),
                &et.nodes,
                u,
            );
        }
        for (wi, wj) in structure.wall_joints.iter().enumerate() {
            let b = layout.wall_offset + wi;
            parts[b] = update_part(
                self.parts[b].as_ref(),
                wall_present[wi],
                changed_areas.contains(&wj.area),
                block_of(b),
                &wj.nodes,
                u,
            );
        }
        for (k, &(li, model_li)) in layout.spring_links.iter().enumerate() {
            let b = layout.link_offset + k;
            parts[b] = update_part(
                self.parts[b].as_ref(),
                link_present[model_li],
                false,
                block_of(b),
                &structure.linear_links[li].nodes,
                u,
            );
        }

        // 8. Joint spring shares and combined joint spring blocks.
        let mut springs = self.springs.clone();
        for share in &mut springs {
            let now = match share.source {
                Spring::Point => joint_present[share.node],
                Spring::Line(fi) => frame_present[fi],
                Spring::Area(ai) => area_present[ai],
            };
            if !now {
                share.present = false;
                share.start = None;
                share.start_carried = None;
            } else if !share.present {
                share.present = true;
                let s = node_slice(u, share.node);
                share.start = s.iter().any(|&v| v != 0.0).then_some(s);
                share.start_carried = non_zero_block(&share.block, u);
            }
        }
        let mut joint_spring_blocks = Vec::with_capacity(layout.spring_joints.len());
        for (j, &n) in layout.spring_joints.iter().enumerate() {
            let range = layout.joint_share_ranges[j].clone();
            let shares = &springs[range];
            if shares.iter().any(|s| s.present) {
                let mut flat = vec![0.0; NDF * NDF];
                for share in shares.iter().filter(|s| s.present) {
                    for r in 0..NDF {
                        for c in 0..NDF {
                            flat[r * NDF + c] += share.k[r][c];
                        }
                    }
                }
                joint_spring_blocks.push(Some(Block::carried(&[n], flat, &structure.ties)));
                parts[layout.joint_spring_offset + j] = Some(PartState::default());
            } else {
                joint_spring_blocks.push(None);
                parts[layout.joint_spring_offset + j] = None;
            }
        }

        // 8b. Linear link end starts (for links with or without a linear stiffness block).
        let mut link_starts = self.link_starts.clone();
        for (li, l) in structure.linear_links.iter().enumerate() {
            if !link_present[l.index] {
                link_starts[li] = None;
            } else if !self.link_present[l.index] {
                let s = l.ends(u);
                link_starts[li] = s.iter().any(|&v| v != 0.0).then_some(s);
            }
        }

        // 8c. Nonlinear components: presence by owner/source, start = row · u when coming in.
        let (components, component_starts) = if let Some(laws) = structure.laws.as_ref() {
            let mut comp = vec![false; laws.components.len()];
            let mut starts = self.component_starts.clone();
            for (i, c) in laws.components.iter().enumerate() {
                let now = match c.owner {
                    Owner::Link(li) | Owner::FiberLink(li) => {
                        link_present[structure.linear_links[li].index]
                    }
                    Owner::Fiber(area) => area_present[area],
                    Owner::Joint(n, Spring::Point) => joint_present[n],
                    Owner::Joint(_, Spring::Line(fi)) => frame_present[fi],
                    Owner::Joint(_, Spring::Area(ai)) => area_present[ai],
                };
                comp[i] = now;
                if !now {
                    starts[i] = 0.0;
                } else if !self.components[i] {
                    starts[i] = c.deformation(u);
                }
            }
            (comp, starts)
        } else {
            (Vec::new(), Vec::new())
        };

        let mut next = StageView {
            origin: None,
            layout: Arc::clone(layout),
            parts,
            springs,
            joint_spring_blocks,
            joints,
            idle: vec![false; structure.map.n_eq],
            components,
            component_starts,
            link_starts,
            frame_present,
            area_present,
            link_present,
            frames,
            shells,
            simplified_walls,
            simplified_slabs,
            edge_ties,
            wall_joints,
            changed_blocks,
            changed_frame_sections,
            changed_area_sections,
        };

        // 9. Idle equations from the stage's carried blocks, engaged components, and uncarried
        // element diagonals.
        next.idle = next.compute_idle(structure, base);
        Ok(next)
    }

    /// A copy of this view that keeps who is present and the changed elements, with every start,
    /// free deformation, joint zero and origin cleared: used for incremental linear, modal and
    /// buckling cases on the stage's end tangent.
    pub(crate) fn increment(&self) -> StageView {
        let mut out = self.clone();
        out.origin = None;
        for part in &mut out.parts {
            if part.is_some() {
                *part = Some(PartState::default());
            }
        }
        for share in &mut out.springs {
            share.start = None;
            share.start_carried = None;
        }
        for j in &mut out.joints {
            if j.is_some() {
                *j = Some([0.0; NDF]);
            }
        }
        out.component_starts.fill(0.0);
        out.link_starts.fill(None);
        out
    }

    /// A clone of `model` reflecting the state at this view's end (for weight and mass only, never
    /// for stiffness): absent frames and areas have empty sections (null, weighing nothing),
    /// changed ones carry their new section, and joint masses at absent joints are removed.
    pub(crate) fn model_at_end(&self, model: &Model) -> Model {
        let mut m = model.clone();
        for (fi, f) in m.frames.iter_mut().enumerate() {
            if !self.frame_present(fi) {
                f.section = Id::default();
            } else if let Some(sec) = self.changed_frame_sections.get(&fi) {
                f.section = sec.clone();
            }
        }
        for (ai, a) in m.areas.iter_mut().enumerate() {
            if !self.area_present(ai) {
                a.section = Id::default();
            } else if let Some(sec) = self.changed_area_sections.get(&ai) {
                a.section = sec.clone();
            }
        }
        let node_index: HashMap<&Id, usize> = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (&n.id, i))
            .collect();
        m.masses.retain(|jm| {
            node_index
                .get(&jm.node)
                .is_some_and(|&n| self.joint_present(n))
        });
        m
    }

    /// Resets `kept` (`free`, `d`, and `memory`) for components that entered or left between
    /// `prev` and `self`, leaving staying components untouched.
    pub(crate) fn update_kept(&self, prev: &StageView, laws: &Laws, kept: &mut Kept) {
        for (i, c) in laws.components.iter().enumerate() {
            if !self.components[i] || !prev.components[i] {
                kept.free[i] = 0.0;
                kept.d[i] = 0.0;
                if let Law::Memory(h) = &c.law {
                    kept.memory[i] = Some(h.fresh());
                }
            }
        }
    }

    /// Computes which equations are idle in this stage: diagonal from the stage's carried blocks
    /// and engaged stiffness of present components at most `ZERO_STIFFNESS` times the joint's own
    /// scale from the stage's elements and present components.
    fn compute_idle(&self, structure: &Structure, base: StageBase<'_>) -> Vec<bool> {
        let n_nodes = structure.model.nodes.len();
        let engaged = structure
            .laws
            .as_ref()
            .map(|l| l.engaged_blocks_in(&structure.ties, Some(&self.components)))
            .unwrap_or_default();
        let (diag, largest_part) = diagonals_of(
            self.blocks(base.block_base()).flatten().chain(&engaged),
            n_nodes,
        );
        let own = self.stage_own_part(structure, base);
        let mut idle = vec![false; structure.map.n_eq];
        for (k, eq) in structure.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                let scale = own_scale_of(&largest_part, &own, k);
                idle[eq] = diag[k] <= ZERO_STIFFNESS * scale;
            }
        }
        idle
    }

    /// Largest diagonal one present element or spring gives each DOF at its own joints, before carrying.
    fn stage_own_part(&self, structure: &Structure, base: StageBase<'_>) -> Vec<f64> {
        let n_nodes = structure.model.nodes.len();
        let mut own = vec![0.0f64; n_nodes * NDF];
        let mut record = |nodes: &[usize], k: &[f64]| {
            let size = NDF * nodes.len();
            for a in 0..size {
                let dof = nodes[a / NDF] * NDF + a % NDF;
                own[dof] = own[dof].max(k[a * size + a].abs());
            }
        };
        for (fi, el) in self.frames(base).iter().enumerate() {
            if self.parts[fi].is_some() {
                record(&el.nodes, el.k_global.as_flattened());
            }
        }
        for (si, sh) in self.shells(base).iter().enumerate() {
            if self.parts[self.layout.shell_offset + si].is_some() {
                record(&sh.nodes, &sh.k_global);
            }
        }
        for (wi, sw) in self.simplified_walls(base).iter().enumerate() {
            if self.parts[self.layout.swall_offset + wi].is_some() {
                record(&sw.nodes, &sw.k_global);
            }
        }
        for (si, ss) in self.simplified_slabs(base).iter().enumerate() {
            if self.parts[self.layout.sslab_offset + si].is_some() {
                record(&ss.nodes, &ss.k_global);
            }
        }
        for (ei, et) in self.edge_ties(structure).iter().enumerate() {
            if self.parts[self.layout.edge_offset + ei].is_some() {
                record(&et.nodes, &et.k);
            }
        }
        for (wi, wj) in self.wall_joints(structure).iter().enumerate() {
            if self.parts[self.layout.wall_offset + wi].is_some() {
                record(&wj.nodes, &wj.k);
            }
        }
        for (k, &(li, _)) in self.layout.spring_links.iter().enumerate() {
            if self.parts[self.layout.link_offset + k].is_some() {
                let l = &structure.linear_links[li];
                let k = l.stiffness().expect("a link with springs");
                for a in 0..12 {
                    let dof = l.nodes[a / NDF] * NDF + a % NDF;
                    own[dof] = own[dof].max(k[a * 12 + a].abs());
                }
            }
        }
        for (j, &n) in self.layout.spring_joints.iter().enumerate() {
            if self.parts[self.layout.joint_spring_offset + j].is_none() {
                continue;
            }
            let shares = &self.springs[self.layout.joint_share_ranges[j].clone()];
            for r in 0..NDF {
                let v: f64 = shares.iter().filter(|s| s.present).map(|s| s.k[r][r]).sum();
                own[n * NDF + r] = own[n * NDF + r].max(v.abs());
            }
        }
        if let Some(laws) = structure.laws.as_ref() {
            for (i, c) in laws.components.iter().enumerate() {
                if !self.components[i] {
                    continue;
                }
                let k = c.law.stiffness();
                if k == 0.0 {
                    continue;
                }
                for &(dof, coef) in &c.b {
                    own[dof] = own[dof].max((k * coef * coef).abs());
                }
            }
        }
        own
    }

    // Evaluate total u - start - free. Subtract the datums before adding the
    // stage movement so a stiff tie retains even a small movement after activation.
    fn relative(&self, u: &[f64], k: usize, start: f64, free: f64) -> f64 {
        match &self.origin {
            Some(origin) => (origin[k] - start - free) + u[k],
            None => u[k] - start - free,
        }
    }

    /// Shown joint displacements: `u - a` where the joint is present, exact `0.0` where absent.
    pub(crate) fn shown(&self, u: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; u.len()];
        for (n, zero) in self.joints.iter().enumerate() {
            if let Some(a) = zero {
                for d in 0..NDF {
                    out[n * NDF + d] = self.relative(u, n * NDF + d, a[d], 0.0);
                }
            }
        }
        out
    }

    /// One entry for every block of the structure, in assembly order: `None` where absent. Never
    /// shortens the list; borrows unchanged blocks from `base`.
    pub(crate) fn blocks<'a>(
        &'a self,
        base: BlockBase<'a>,
    ) -> impl Iterator<Item = Option<&'a Block>> + 'a {
        let j_off = self.layout.joint_spring_offset;
        (0..self.layout.n_blocks).map(move |b| {
            self.parts[b].as_ref()?;
            if b >= j_off {
                return self.joint_spring_blocks[b - j_off].as_ref();
            }
            Some(self.changed_blocks.get(&b).unwrap_or_else(|| base.block(b)))
        })
    }

    /// What block `block_index` is given in the stage's forces: `(u - start) - free` at `blk`'s
    /// own carrier DOFs. Time deformation is separate and acts by its carried force.
    pub(crate) fn block_u(&self, block_index: usize, blk: &Block, u: &[f64]) -> Vec<f64> {
        let size = blk.size();
        let part = self.parts[block_index].as_ref();
        let start = part.and_then(|p| p.start.as_deref());
        let free = part.and_then(|p| p.free.as_deref());
        (0..size)
            .map(|b| {
                self.relative(
                    u,
                    blk.dof(b),
                    start.map_or(0., |s| s[b]),
                    free.map_or(0., |f| f[b]),
                )
            })
            .collect()
    }

    /// Block carrier movement since the part entered (`u - start`, without subtracting `free`),
    /// respecting translated `origin`.
    pub(crate) fn block_since_start(&self, block_index: usize, blk: &Block, u: &[f64]) -> Vec<f64> {
        let size = blk.size();
        let start = self.parts[block_index]
            .as_ref()
            .and_then(|p| p.start.as_deref());
        (0..size)
            .map(|b| self.relative(u, blk.dof(b), start.map_or(0., |s| s[b]), 0.))
            .collect()
    }

    /// Excludes time deformation, which cannot in general be represented on carriers.
    /// Stress-free deformation `free` on block `block_index`'s carrier DOFs (`None` when zero).
    pub(crate) fn block_free(&self, block_index: usize) -> Option<&[f64]> {
        self.parts[block_index]
            .as_ref()
            .and_then(|p| p.free.as_deref())
    }

    /// What an element is given at its own joints (for recovery): uses `own_start`/`own_free` when
    /// the element's joints differ from its block's carrier nodes, else `start`/`free`.
    pub(crate) fn element_u(
        &self,
        block_index: usize,
        own_joints: &[usize],
        blk: &Block,
        u: &[f64],
    ) -> Vec<f64> {
        let Some(part) = self.parts[block_index].as_ref() else {
            return vec![0.; own_joints.len() * NDF];
        };
        let (start, free) = if own_joints != blk.nodes.as_slice() {
            (part.own_start.as_deref(), part.own_free.as_deref())
        } else {
            (part.start.as_deref(), part.free.as_deref())
        };
        (0..own_joints.len() * NDF)
            .map(|i| {
                let k = own_joints[i / NDF] * NDF + i % NDF;
                let v = self.relative(u, k, start.map_or(0., |s| s[i]), free.map_or(0., |f| f[i]));
                part.time.as_ref().map_or(v, |t| v - t.own[i])
            })
            .collect()
    }

    /// Element movement at its own joints since it entered (`u - start`, without subtracting `free`),
    /// respecting translated `origin`. Used for P-Delta (`K(P) * (u - start) - K(0) * free`).
    pub(crate) fn element_since_start(
        &self,
        block_index: usize,
        own_joints: &[usize],
        blk: &Block,
        u: &[f64],
    ) -> Vec<f64> {
        let Some(part) = self.parts[block_index].as_ref() else {
            return vec![0.; own_joints.len() * NDF];
        };
        let start = if own_joints != blk.nodes.as_slice() {
            part.own_start.as_deref()
        } else {
            part.start.as_deref()
        };
        (0..own_joints.len() * NDF)
            .map(|i| {
                let k = own_joints[i / NDF] * NDF + i % NDF;
                self.relative(u, k, start.map_or(0., |s| s[i]), 0.)
            })
            .collect()
    }

    /// Element stress-free deformation `free` at its own joints (`None` when absent or zero).
    pub(crate) fn element_free(
        &self,
        block_index: usize,
        own_joints: &[usize],
        blk: &Block,
    ) -> Option<Vec<f64>> {
        let part = self.parts[block_index].as_ref()?;
        let free = if own_joints != blk.nodes.as_slice() {
            &part.own_free
        } else {
            &part.free
        };
        let Some(t) = &part.time else {
            return free.clone();
        };
        let mut all = t.own.clone();
        if let Some(free) = free {
            for (x, y) in all.iter_mut().zip(free) {
                *x += y
            }
        }
        Some(all)
    }

    fn subtract_time(&self, b: usize, block: &Block, out: &mut [f64]) {
        if let Some(t) = self.parts[b].as_ref().and_then(|p| p.time.as_ref()) {
            for (i, f) in t.force.iter().enumerate() {
                out[block.dof(i)] -= f
            }
        }
    }

    pub(crate) fn frame_section(&self, b: usize) -> Option<&Id> {
        self.changed_frame_sections.get(&b)
    }
    pub(crate) fn frame_block<'a>(&'a self, b: usize, base: StageBase<'a>) -> &'a Block {
        self.changed_blocks.get(&b).unwrap_or_else(|| base.block(b))
    }

    /// Replace from the original E28 matrices, without updating the stage inventory.
    pub(crate) fn scale_frame(
        &mut self,
        b: usize,
        base: StageBase<'_>,
        reference: Option<&(Elem, Block)>,
        ratio: f64,
    ) {
        let (el, k) = reference.map_or_else(|| (&base.frames[b], base.block(b)), |(e, k)| (e, k));
        self.frames.get_or_insert_with(|| base.frames.to_vec())[b] = el.scaled(ratio);
        let mut block = k.clone();
        for x in &mut block.k {
            *x *= ratio
        }
        self.changed_blocks.insert(b, block);
    }

    /// Carry K times the free motion, including moments about rigid masters.
    pub(crate) fn set_time(
        &mut self,
        s: &Structure,
        base: StageBase<'_>,
        b: usize,
        own: [f64; 12],
    ) {
        let el = &self.frames(base)[b];
        let time = Self::time_force(
            s,
            self.block(b, base.block_base()),
            own.to_vec(),
            &el.nodes,
            el.k_global.as_flattened(),
        );
        self.parts[b].as_mut().unwrap().time = Some(time);
    }
    pub(crate) fn time_force(
        s: &Structure,
        block: &Block,
        own: Vec<f64>,
        nodes: &[usize],
        k: &[f64],
    ) -> Box<TimeFree> {
        let mut energy = 0.;
        let mut force = vec![0.; block.size()];
        for (end, &node) in nodes.iter().enumerate() {
            let f: [f64; 6] = std::array::from_fn(|i| {
                let start = (end * NDF + i) * own.len();
                k[start..start + own.len()]
                    .iter()
                    .zip(&own)
                    .map(|(k, v)| k * v)
                    .sum()
            });
            for (i, x) in f.iter().enumerate() {
                energy += 0.5 * own[end * NDF + i] * x
            }
            for (n, carried) in s.ties.carried(node, &f) {
                let j = block
                    .nodes
                    .iter()
                    .position(|&x| x == n)
                    .expect("carrier in block");
                for (i, v) in carried.iter().enumerate() {
                    force[j * NDF + i] += v
                }
            }
        }
        Box::new(TimeFree {
            energy,
            curve: None,
            own,
            force,
        })
    }

    /// Rest stiffness (6 x 6, without one-sided components) of the present spring shares at `node`.
    /// Returns `None` when no spring share at `node` is present in this stage.
    pub(crate) fn joint_rest_stiffness(&self, node: usize) -> Option<[[f64; NDF]; NDF]> {
        let slot = self.layout.joint_spring_slot[node]?;
        let shares = &self.springs[self.layout.joint_share_ranges[slot].clone()];
        let mut any = false;
        let mut m = [[0.0; NDF]; NDF];
        for share in shares.iter().filter(|s| s.present) {
            any = true;
            for r in 0..NDF {
                for c in 0..NDF {
                    m[r][c] += share.k_rest[r][c];
                }
            }
        }
        any.then_some(m)
    }

    fn block<'a>(&'a self, b: usize, base: BlockBase<'a>) -> &'a Block {
        self.changed_blocks.get(&b).unwrap_or_else(|| base.block(b))
    }

    /// End joint displacements of linear link `li` since it entered (`u - start`, respecting
    /// translated `origin`). Works whether or not the link has a linear stiffness block.
    pub(crate) fn link_u(&self, li: usize, nodes: &[usize; 2], u: &[f64]) -> [f64; 12] {
        let start = self.link_starts[li];
        std::array::from_fn(|a| {
            let k = nodes[a / NDF] * NDF + a % NDF;
            self.relative(u, k, start.map_or(0.0, |s| s[a]), 0.0)
        })
    }

    /// Joint displacements of area `area`'s spring share at `node` since that area entered (`u - start`,
    /// respecting translated `origin`). `None` if no present share matches.
    pub(crate) fn area_spring_u(&self, node: usize, area: usize, u: &[f64]) -> Option<[f64; NDF]> {
        let slot = self.layout.joint_spring_slot[node]?;
        let share = self.springs[self.layout.joint_share_ranges[slot].clone()]
            .iter()
            .find(|s| s.present && s.source == Spring::Area(area))?;
        Some(self.share_u(share, u))
    }

    /// Component `i`'s own deformation (law argument):
    /// `(row · origin - start) - free + row · u` when translated, else `(row · u - start) - free`.
    pub(crate) fn component_own(&self, i: usize, c: &Component, u: &[f64], free: f64) -> f64 {
        let start = self.component_starts[i];
        match &self.origin {
            Some(origin) => (c.deformation(origin) - start) - free + c.deformation(u),
            None => (c.deformation(u) - start) - free,
        }
    }

    /// Pre-gathers element and spring-share displacements once at `u` for evaluating all
    /// components in this stage without repeating element gathers per fiber or share.
    pub(crate) fn eval<'a>(
        &'a self,
        structure: &'a Structure<'a>,
        base: StageBase<'a>,
        u: &'a [f64],
    ) -> StageDeformations<'a> {
        let layout = &self.layout;
        let fiber_u = layout
            .fiber_areas
            .iter()
            .map(|&area| {
                if !self.area_present[area] {
                    return None;
                }
                let (b, nodes): (usize, &[usize]) = match layout.area_slot[area] {
                    AreaSlot::Shell(si, b) => (b, &self.shells(base)[si].nodes),
                    AreaSlot::SimplifiedWall(wi, b) => (b, &self.simplified_walls(base)[wi].nodes),
                    AreaSlot::SimplifiedSlab(si, b) => (b, &self.simplified_slabs(base)[si].nodes),
                };
                let blk = self.block(b, base.block_base());
                Some((nodes, self.element_u(b, nodes, blk, u)))
            })
            .collect();
        let link_u = layout
            .law_links
            .iter()
            .map(|&li| {
                let l = &structure.linear_links[li];
                self.link_present[l.index].then(|| (&l.nodes, self.link_u(li, &l.nodes, u)))
            })
            .collect();
        let share_u = self
            .springs
            .iter()
            .map(|share| share.present.then(|| self.share_u(share, u)))
            .collect();
        StageDeformations {
            view: self,
            u,
            fiber_u,
            link_u,
            share_u,
        }
    }

    /// What a joint spring share is given at its own joint DOFs (`u - start`).
    pub(crate) fn share_u(&self, share: &SpringShare, u: &[f64]) -> [f64; NDF] {
        let n = share.node;
        std::array::from_fn(|d| {
            self.relative(
                u,
                n * NDF + d,
                share.start.as_ref().map_or(0., |s| s[d]),
                0.,
            )
        })
    }

    /// What a joint spring share is given at its carried block's DOFs (`u - start_carried`).
    pub(crate) fn share_block_u(&self, share: &SpringShare, u: &[f64]) -> Vec<f64> {
        let blk = &share.block;
        let size = blk.size();
        let start = share.start_carried.as_deref();
        (0..size)
            .map(|b| self.relative(u, blk.dof(b), start.map_or(0., |s| s[b]), 0.))
            .collect()
    }

    /// Adds the stage's linear internal forces `sum k (u - start - free)` into `out` (length
    /// `n_nodes * NDF`), in the structure's block order.
    #[cfg(test)]
    pub(crate) fn forces(&self, base: BlockBase<'_>, u: &[f64], out: &mut [f64]) {
        self.forces_with_geo(base, None, &[], u, out);
    }

    /// Adds the stage's linear internal forces into `out` (length `n_nodes * NDF`), allowing
    /// `trial_links` to replace or omit a link's block and replacing the first `geo.len()` blocks
    /// (frames, shells, simplified walls, simplified slabs) with `K(P) * (u - start) - K(0) * free`
    /// when `geo` is `Some`.
    pub(crate) fn forces_with_geo(
        &self,
        base: BlockBase<'_>,
        geo: Option<&[Block]>,
        trial_links: &[(usize, Option<Block>)],
        u: &[f64],
        out: &mut [f64],
    ) {
        let j_off = self.layout.joint_spring_offset;
        let mut trial_links = trial_links.iter().peekable();
        for (i, blk) in self.blocks(base).enumerate() {
            let link_override = trial_links.next_if(|(index, _)| *index == i);
            let Some(base_blk) = blk else {
                continue;
            };
            if let Some(geo) = geo.filter(|g| i < g.len()) {
                let kp = &geo[i];
                let size = kp.size();
                let u_since = self.block_since_start(i, kp, u);
                for a in 0..size {
                    out[kp.dof(a)] += (0..size)
                        .map(|b| kp.k[a * size + b] * u_since[b])
                        .sum::<f64>();
                }
                if let Some(free) = self.block_free(i) {
                    let size0 = base_blk.size();
                    for a in 0..size0 {
                        out[base_blk.dof(a)] -= (0..size0)
                            .map(|b| base_blk.k[a * size0 + b] * free[b])
                            .sum::<f64>();
                    }
                }
                self.subtract_time(i, base_blk, out);
                continue;
            }
            if i >= j_off {
                let shares = &self.springs[self.layout.joint_share_ranges[i - j_off].clone()];
                if shares
                    .iter()
                    .filter(|s| s.present)
                    .all(|s| s.start_carried.is_none())
                {
                    let size = base_blk.size();
                    let ub = self.block_u(i, base_blk, u);
                    for a in 0..size {
                        out[base_blk.dof(a)] += (0..size)
                            .map(|b| base_blk.k[a * size + b] * ub[b])
                            .sum::<f64>();
                    }
                } else {
                    for share in shares.iter().filter(|s| s.present) {
                        let blk = &share.block;
                        let size = blk.size();
                        let ub = self.share_block_u(share, u);
                        for a in 0..size {
                            out[blk.dof(a)] +=
                                (0..size).map(|b| blk.k[a * size + b] * ub[b]).sum::<f64>();
                        }
                    }
                }
                continue;
            }
            let blk = match link_override {
                Some((_, Some(rest))) => rest,
                Some((_, None)) => continue,
                None => base_blk,
            };
            let size = blk.size();
            let ub = self.block_u(i, blk, u);
            for a in 0..size {
                out[blk.dof(a)] += (0..size).map(|b| blk.k[a * size + b] * ub[b]).sum::<f64>();
            }
            self.subtract_time(i, base_blk, out);
        }
    }

    /// A copy of `map` with every idle DOF mapped to `None`, so `assemble` omits all row and
    /// column entries of idle equations.
    pub(crate) fn active_map(&self, map: &DofMap) -> DofMap {
        let eq = map
            .eq
            .iter()
            .map(|&e| e.filter(|&eq| !self.idle[eq]))
            .collect();
        DofMap {
            eq,
            n_eq: map.n_eq,
            pattern: Arc::clone(&map.pattern),
        }
    }

    /// Assembles the stage's linear tangent: present blocks not in `remade` assembled on the
    /// active equations, and 1.0 placed on each idle equation's diagonal.
    #[cfg(test)]
    pub(crate) fn assemble_tangent(
        &self,
        structure: &Structure,
        base: BlockBase<'_>,
        remade: &[bool],
        resources: Resources,
    ) -> SymMatrix {
        self.assemble_tangent_with_geo(structure, base, None, remade, resources)
    }

    /// Like [`StageView::assemble_tangent`], assembling `K(P)` from `geo` for the first
    /// `geo.len()` present blocks when `geo` is `Some`.
    pub(crate) fn assemble_tangent_with_geo(
        &self,
        structure: &Structure,
        base: BlockBase<'_>,
        geo: Option<&[Block]>,
        remade: &[bool],
        resources: Resources,
    ) -> SymMatrix {
        let mut s = SymMatrix::with_resources(structure.map.pattern.clone(), resources);
        let active = self.active_map(&structure.map);
        for (i, blk) in self.blocks(base).enumerate() {
            let skip = remade.get(i).copied().unwrap_or(false);
            if !skip {
                if let Some(blk) = blk {
                    let chosen = geo.filter(|g| i < g.len()).map_or(blk, |g| &g[i]);
                    assemble(std::slice::from_ref(chosen), &active, &mut s);
                }
            }
        }
        for (eq, &is_idle) in self.idle.iter().enumerate() {
            if is_idle {
                s.add(eq, eq, 1.0);
            }
        }
        s
    }

    pub(crate) fn frames<'a>(&'a self, base: StageBase<'a>) -> &'a [Elem] {
        self.frames.as_deref().unwrap_or(base.frames)
    }

    pub(crate) fn shells<'a>(&'a self, base: StageBase<'a>) -> &'a [ShellEl] {
        self.shells.as_deref().unwrap_or(base.shells)
    }

    pub(crate) fn simplified_walls<'a>(&'a self, base: StageBase<'a>) -> &'a [SimplifiedWallEl] {
        self.simplified_walls
            .as_deref()
            .unwrap_or(base.simplified_walls)
    }

    pub(crate) fn simplified_slabs<'a>(&'a self, base: StageBase<'a>) -> &'a [SimplifiedSlabEl] {
        self.simplified_slabs
            .as_deref()
            .unwrap_or(base.simplified_slabs)
    }

    pub(crate) fn edge_ties<'a>(&'a self, structure: &'a Structure<'a>) -> &'a [EdgeTie] {
        self.edge_ties.as_deref().unwrap_or(&structure.edge_ties)
    }

    pub(crate) fn wall_joints<'a>(&'a self, structure: &'a Structure<'a>) -> &'a [WallJoint] {
        self.wall_joints
            .as_deref()
            .unwrap_or(&structure.wall_joints)
    }

    pub(crate) fn frame_present(&self, i: usize) -> bool {
        self.frame_present[i]
    }

    pub(crate) fn area_present(&self, ai: usize) -> bool {
        self.area_present[ai]
    }

    pub(crate) fn link_present(&self, li: usize) -> bool {
        self.link_present[li]
    }

    pub(crate) fn joint_present(&self, node: usize) -> bool {
        self.joints[node].is_some()
    }

    pub(crate) fn spring_offset(&self) -> usize {
        self.layout.joint_spring_offset
    }

    pub(crate) fn part_present(&self, block_index: usize) -> bool {
        self.parts[block_index].is_some()
    }

    pub(crate) fn frame_block_index(&self, fi: usize) -> usize {
        debug_assert!(fi < self.layout.n_frames);
        fi
    }

    pub(crate) fn shell_block_index(&self, si: usize) -> usize {
        self.layout.shell_offset + si
    }

    pub(crate) fn swall_block_index(&self, wi: usize) -> usize {
        self.layout.swall_offset + wi
    }

    pub(crate) fn sslab_block_index(&self, si: usize) -> usize {
        self.layout.sslab_offset + si
    }

    pub(crate) fn edge_block_index(&self, ei: usize) -> usize {
        self.layout.edge_offset + ei
    }

    pub(crate) fn wall_block_index(&self, wi: usize) -> usize {
        self.layout.wall_offset + wi
    }

    pub(crate) fn link_block_index(&self, li: usize) -> Option<usize> {
        self.layout.linear_link_block[li]
    }

    pub(crate) fn link_index(&self, id: &Id) -> Option<usize> {
        self.layout.link_index.get(id).copied()
    }

    /// Restoring spring force `+sum k_s (u_n - start_s)` at joint `node` (negate for reaction).
    pub(crate) fn joint_spring_force(&self, node: usize, u: &[f64]) -> [f64; NDF] {
        let Some(slot) = self.layout.joint_spring_slot[node] else {
            return [0.0; NDF];
        };
        let mut f = [0.0; NDF];
        for share in self.springs[self.layout.joint_share_ranges[slot].clone()]
            .iter()
            .filter(|s| s.present)
        {
            let su = self.share_u(share, u);
            for (d, fd) in f.iter_mut().enumerate() {
                *fd += (0..NDF).map(|c| share.k[d][c] * su[c]).sum::<f64>();
            }
        }
        f
    }

    /// Row sums `sum |k_s[d][c] (u_n[c] - start_s[c])|` over present spring shares at joint `node`.
    pub(crate) fn joint_spring_abs(&self, node: usize, u: &[f64]) -> [f64; NDF] {
        let Some(slot) = self.layout.joint_spring_slot[node] else {
            return [0.0; NDF];
        };
        let mut s = [0.0; NDF];
        for share in self.springs[self.layout.joint_share_ranges[slot].clone()]
            .iter()
            .filter(|sh| sh.present)
        {
            let su = self.share_u(share, u);
            for (d, sd) in s.iter_mut().enumerate() {
                *sd += (0..NDF).map(|c| (share.k[d][c] * su[c]).abs()).sum::<f64>();
            }
        }
        s
    }
}

impl StageMask for StageView {
    fn component_present(&self, i: usize) -> bool {
        self.components[i]
    }

    fn link_present(&self, model_link_index: usize) -> bool {
        self.link_present[model_link_index]
    }

    fn joint_rest_stiffness(&self, node: usize) -> Option<[[f64; NDF]; NDF]> {
        StageView::joint_rest_stiffness(self, node)
    }
}

/// Pre-gathered element and spring-share displacements for one displacement vector `u` in a stage.
pub(crate) struct StageDeformations<'a> {
    view: &'a StageView,
    u: &'a [f64],
    fiber_u: Vec<Option<(&'a [usize], Vec<f64>)>>,
    link_u: Vec<Option<(&'a [usize; 2], [f64; 12])>>,
    share_u: Vec<Option<[f64; NDF]>>,
}

impl StageMask for StageDeformations<'_> {
    fn component_present(&self, i: usize) -> bool {
        self.view.components[i]
    }

    fn link_present(&self, model_link_index: usize) -> bool {
        self.view.link_present[model_link_index]
    }

    fn joint_rest_stiffness(&self, node: usize) -> Option<[[f64; NDF]; NDF]> {
        self.view.joint_rest_stiffness(node)
    }
}

impl StageEval for StageDeformations<'_> {
    fn component_deformations(&self, i: usize, c: &Component, free: f64) -> Deformation {
        let own = self.view.component_own(i, c, self.u, free);
        let total = match c.owner {
            Owner::Link(li) | Owner::FiberLink(li) => {
                let slot = self.view.layout.link_law_slot[li].expect("law link slot");
                let (nodes, ue) = self.link_u[slot].as_ref().expect("present link");
                row_dot_element(&c.b, *nodes, ue)
            }
            Owner::Fiber(area) => {
                let slot = self.view.layout.area_fiber_slot[area].expect("fiber area slot");
                let (nodes, ue) = self.fiber_u[slot].as_ref().expect("present fiber area");
                row_dot_element(&c.b, nodes, ue)
            }
            Owner::Joint(_, _) => {
                let idx = self.view.layout.component_share[i].expect("spring share");
                let su = self.share_u[idx].expect("present spring share");
                c.b.iter().map(|&(dof, coef)| coef * su[dof % NDF]).sum()
            }
        };
        Deformation { total, own }
    }
}

fn row_dot_element(b: &[(usize, f64)], nodes: &[usize], ue: &[f64]) -> f64 {
    b.iter()
        .map(|&(dof, coef)| {
            let n = dof / NDF;
            let local = nodes.iter().position(|&jn| jn == n).expect("element node");
            coef * ue[local * NDF + dof % NDF]
        })
        .sum()
}

fn node_slice(u: &[f64], n: usize) -> [f64; NDF] {
    std::array::from_fn(|d| u[n * NDF + d])
}

fn gather_block(blk: &Block, u: &[f64]) -> Vec<f64> {
    let size = blk.size();
    (0..size).map(|b| u[blk.dof(b)]).collect()
}

fn non_zero_block(blk: &Block, u: &[f64]) -> Option<Vec<f64>> {
    let v = gather_block(blk, u);
    v.iter().any(|&x| x != 0.0).then_some(v)
}

fn non_zero_joints(joints: &[usize], u: &[f64]) -> Option<Vec<f64>> {
    let v = gather(joints, u);
    v.iter().any(|&x| x != 0.0).then_some(v)
}

fn non_zero_diff(mut cur: Vec<f64>, start: Option<&[f64]>) -> Option<Vec<f64>> {
    if let Some(s) = start {
        for (v, &x) in cur.iter_mut().zip(s) {
            *v -= x;
        }
    }
    cur.iter().any(|&x| x != 0.0).then_some(cur)
}

fn update_part(
    prev: Option<&PartState>,
    now: bool,
    changed: bool,
    blk: &Block,
    own_joints: &[usize],
    u: &[f64],
) -> Option<PartState> {
    if !now {
        return None;
    }
    let differs = own_joints != blk.nodes.as_slice();
    match prev {
        None => Some(PartState {
            start: non_zero_block(blk, u),
            free: None,
            own_start: differs.then(|| non_zero_joints(own_joints, u)).flatten(),
            own_free: None,
            time: None,
        }),
        Some(old) if !changed => Some(old.clone()),
        Some(old) => Some(PartState {
            start: old.start.clone(),
            free: non_zero_diff(gather_block(blk, u), old.start.as_deref()),
            own_start: old.own_start.clone(),
            time: None,
            own_free: differs
                .then(|| non_zero_diff(gather(own_joints, u), old.own_start.as_deref()))
                .flatten(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;

    fn build(json: &str) -> (Model, Vec<Block>) {
        let m = Model::from_json(json).unwrap();
        let (_, blocks) = Structure::build(
            &m,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        (m, blocks)
    }

    fn base_of<'a>(s: &'a Structure<'a>, blocks: &'a [Block]) -> StageBase<'a> {
        StageBase {
            frames: &s.frames,
            shells: &s.shells,
            simplified_walls: &s.simplified_walls,
            simplified_slabs: &s.simplified_slabs,
            blocks,
            own: None,
        }
    }

    fn mat_vec(k: &SymMatrix, x: &[f64]) -> Vec<f64> {
        let n = x.len();
        let mut y = vec![0.0; n];
        for i in 0..n {
            for j in i..n {
                if let Some(p) = k.position(i, j) {
                    let v = k.values()[p];
                    y[i] += v * x[j];
                    if i != j {
                        y[j] += v * x[i];
                    }
                }
            }
        }
        y
    }

    #[test]
    fn forces_match_tangent_times_move_and_section_change_is_stress_free() {
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [
                {"id": "S1", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003},
                {"id": "S2", "A": 0.32, "I22": 0.008, "I33": 0.008, "J": 0.009}
            ],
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
                        {"name": "L2", "change": [{"group": "G1", "section": "S2"}], "add": [{"group": "G2"}]}
                    ]
                }
            }]
        }"#;
        let (m, _) = build(json);
        let (s, blocks) = Structure::build(
            &m,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();

        let v0 = StageView::empty(&s, base);
        let u0 = vec![0.0; m.nodes.len() * NDF];
        let v1 = v0.next(&s, base, &stages[0], &u0).unwrap();
        assert!(v1.frame_present(0) && !v1.frame_present(1));

        // Displace MID after stage 1, then advance to stage 2 (changes C1, adds C2).
        let mut u1 = vec![0.0; m.nodes.len() * NDF];
        u1[NDF] = 1.2e-3;
        u1[NDF + 2] = -3.4e-4;
        u1[NDF + 4] = 5.0e-4;
        let v2 = v1.next(&s, base, &stages[1], &u1).unwrap();
        assert!(v2.frame_present(0) && v2.frame_present(1));

        // Right at u1, C1 (changed section) and C2 (newly added) are both stress-free: exact 0.0.
        let mut f_at_u1 = vec![0.0; u1.len()];
        v2.forces(base.block_base(), &u1, &mut f_at_u1);
        assert!(f_at_u1.iter().all(|&x| x == 0.0), "{f_at_u1:?}");

        // Move every equation by a non-trivial increment and compare F(u1 + du) - F(u1) to K * du.
        let k2 = v2.assemble_tangent(&s, base.block_base(), &[], Resources::default());
        let du_eq: Vec<f64> = (0..s.map.n_eq).map(|e| ((e + 1) as f64) * 1.0e-4).collect();
        let mut u2 = u1.clone();
        for (kk, eq) in s.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                u2[kk] += du_eq[eq];
            }
        }
        let mut f_at_u2 = vec![0.0; u2.len()];
        v2.forces(base.block_base(), &u2, &mut f_at_u2);
        let kdu = mat_vec(&k2, &du_eq);
        let scale = kdu.iter().map(|x| x.abs()).fold(0.0, f64::max);
        assert!(scale > 0.0);
        for (kk, eq) in s.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                let df = f_at_u2[kk] - f_at_u1[kk];
                assert!(
                    (df - kdu[eq]).abs() <= 1e-12 * scale,
                    "eq {eq}: df={df} kdu={}",
                    kdu[eq]
                );
            }
        }
    }

    #[test]
    fn idle_equations_have_unit_diagonal_and_zero_coupling() {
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
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();

        let v0 = StageView::empty(&s, base);
        let u0 = vec![0.0; m.nodes.len() * NDF];
        let v1 = v0.next(&s, base, &stages[0], &u0).unwrap();

        // TOP's equations are all idle; MID's are all active.
        for d in 0..NDF {
            assert!(!v1.idle[s.map.eq[NDF + d].unwrap()]);
            assert!(v1.idle[s.map.eq[2 * NDF + d].unwrap()]);
        }
        let k1 = v1.assemble_tangent(&s, base.block_base(), &[], Resources::default());
        for d in 0..NDF {
            let eq = s.map.eq[2 * NDF + d].unwrap();
            let p = k1.position(eq, eq).unwrap();
            assert_eq!(k1.values()[p], 1.0);
        }
        let (factor, _) = k1.factorize().unwrap();
        let mut rhs = vec![1.0e5; s.map.n_eq];
        for (eq, &is_idle) in v1.idle.iter().enumerate() {
            if is_idle {
                rhs[eq] = 0.0;
            }
        }
        factor.solve(&mut rhs);
        for d in 0..NDF {
            assert_eq!(
                rhs[s.map.eq[2 * NDF + d].unwrap()].to_bits(),
                0.0f64.to_bits()
            );
        }
    }

    #[test]
    fn late_element_at_start_gives_zero_force_including_tied_joints() {
        // Three columns with their tops tied by one rigid diaphragm; column 3 added in stage 2.
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "C", "A": 0.16, "I22": 0.002133, "I33": 0.002133, "J": 0.0036}],
            "nodes": [
                {"id": "B1", "x": 0, "y": 0, "z": 0},
                {"id": "B2", "x": 5, "y": 0, "z": 0},
                {"id": "B3", "x": 0, "y": 4, "z": 0},
                {"id": "J1", "x": 0, "y": 0, "z": 3, "diaphragm": "D1"},
                {"id": "J2", "x": 5, "y": 0, "z": 3, "diaphragm": "D1"},
                {"id": "J3", "x": 0, "y": 4, "z": 3, "diaphragm": "D1"}
            ],
            "supports": [
                {"node": "B1", "fix": "fixed"},
                {"node": "B2", "fix": "fixed"},
                {"node": "B3", "fix": "fixed"}
            ],
            "diaphragms": [{"id": "D1", "type": "rigid"}],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["B1", "J1"], "material": "M", "section": "C"},
                {"id": "C2", "type": "frame", "nodes": ["B2", "J2"], "material": "M", "section": "C"},
                {"id": "C3", "type": "frame", "nodes": ["B3", "J3"], "material": "M", "section": "C"}
            ],
            "groups": [
                {"id": "EARLY", "frames": ["C1", "C2"]},
                {"id": "LATE", "frames": ["C3"]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stages": [
                        {"name": "L1", "add": [{"group": "EARLY"}]},
                        {"name": "L2", "add": [{"group": "LATE"}]}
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
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();

        let v1 = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &vec![0.0; m.nodes.len() * NDF])
            .unwrap();
        // Give the diaphragm master a lateral and twisting move, then place ties so J3 moves too.
        let mut u_eq = vec![0.0; s.map.n_eq];
        let j1 = s.node_index[&Id::from("J1")];
        let j3 = s.node_index[&Id::from("J3")];
        for (d, val) in [(0, 1.5e-3), (1, 0.7e-3), (5, -2.0e-4)] {
            if let Some(eq) = s.map.eq[j1 * NDF + d] {
                u_eq[eq] = val;
            }
        }
        let mut u1 = vec![0.0; m.nodes.len() * NDF];
        for (kk, eq) in s.map.eq.iter().enumerate() {
            if let Some(eq) = *eq {
                u1[kk] = u_eq[eq];
            }
        }
        s.ties.place(&mut u1);
        assert_ne!(u1[j3 * NDF], 0.0, "tied slave J3 moved with the diaphragm");

        let mut f1 = vec![0.0; u1.len()];
        v1.forces(base.block_base(), &u1, &mut f1);

        let v2 = v1.next(&s, base, &stages[1], &u1).unwrap();
        let mut f2 = vec![0.0; u1.len()];
        v2.forces(base.block_base(), &u1, &mut f2);

        // Adding C3 at u1 adds exactly 0.0 to the forces, and C3's own/block displacements are 0.0.
        assert_eq!(f1, f2);
        let b3 = v2.frame_block_index(2);
        let blk3 = base.block(b3);
        assert_ne!(blk3.nodes.as_slice(), s.frames[2].nodes.as_slice());
        assert!(v2.block_u(b3, blk3, &u1).iter().all(|&x| x == 0.0));
        assert!(v2
            .element_u(b3, &s.frames[2].nodes, blk3, &u1)
            .iter()
            .all(|&x| x == 0.0));
        let shown = v2.shown(&u1);
        for d in 0..NDF {
            assert_eq!(shown[j3 * NDF + d], 0.0);
        }
    }

    #[test]
    fn time_free_in_a_rigid_floor() {
        let json = r#"{
"version":5,"materials":[{"id":"M","E":24e6,"nu":0.25}],
"sections":[{"id":"S","A":0.16,"I22":0.002,"I33":0.002,"J":0.003},{"id":"T","A":0.32,"I22":0.008,"I33":0.008,"J":0.009}],
"nodes":[{"id":"A","x":0,"y":0,"z":3,"diaphragm":"D"},{"id":"B","x":5,"y":0,"z":3,"diaphragm":"D"},{"id":"C","x":0,"y":4,"z":3,"diaphragm":"D"}],
"diaphragms":[{"id":"D","type":"rigid"}],
"supports":[{"node":"A","fix":"fixed"}],
"frames":[{"id":"F","type":"frame","nodes":["A","B"],"material":"M","section":"S"},{"id":"G","type":"frame","nodes":["A","C"],"material":"M","section":"S"}],
"groups":[{"id":"P","frames":["F","G"]}],
"load_cases":[{"id":"BUILD","nonlinear":{"stages":[{"add":[{"group":"P"}]},{"days":1},{"change":[{"group":"P","section":"T"}]},{"remove":[{"group":"P"}]},{"add":[{"group":"P"}]}]}}]}"#;
        let (m, _) = build(json);
        let (s, blocks) = Structure::build(
            &m,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();
        let u = vec![0.; m.nodes.len() * NDF];
        let mut view = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &u)
            .unwrap();
        let e = &s.frames[0];
        let own = e.own_motion(&[0.005, 0., 0., 0., 0., 0.]);
        view.set_time(&s, base, 0, own);
        let elastic = view.element_u(0, &e.nodes, base.block(0), &u);
        assert_eq!(elastic[6], -0.005);
        assert_eq!(view.element_free(0, &e.nodes, base.block(0)).unwrap(), own);
        let (ends, _, _) = e.end_forces_at(elastic.try_into().unwrap(), &[0.; 12], &[]);
        let ea = 24e6 * 0.16;
        assert!((ends[0] - ea * 1e-3).abs() < 1e-10 && (ends[6] + ea * 1e-3).abs() < 1e-10);
        assert!(s.ties.parts[e.nodes[1]].is_some());
        for geo in [None, Some(blocks.as_slice())] {
            let mut out = u.clone();
            view.forces_with_geo(base.block_base(), geo, &[], &u, &mut out);
            assert!(out.iter().all(|v| v.abs() < 1e-10));
        }
        // A vertical movement remains on the slave and produces a bending reaction.
        let mut v = own;
        v[8] = 0.001;
        view.set_time(&s, base, 0, v);
        for geo in [None, Some(blocks.as_slice())] {
            let mut out = u.clone();
            view.forces_with_geo(base.block_base(), geo, &[], &u, &mut out);
            assert!((out[e.nodes[1] * NDF + 2] + e.k_global[8][8] * 0.001).abs() < 1e-10)
        }
        let has = |v: &StageView| v.parts[0].as_ref().is_some_and(|p| p.time.is_some());
        let next = view.next(&s, base, &stages[1], &u).unwrap();
        assert!(has(&next) && !has(&next.increment()));
        assert!(!has(&next.next(&s, base, &stages[2], &u).unwrap()));
        let gone = next.next(&s, base, &stages[3], &u).unwrap();
        assert!(gone.parts[0].is_none());
        assert!(!has(&gone.next(&s, base, &stages[4], &u).unwrap()));
        let mut arm = s.frames[1].scaled(0.75);
        assert_eq!(arm.props.e, 18e6);
        arm.arms = Some([[0.1, -0.2, 0.4], [0.2, 0.4, -0.2]]);
        let d = [0.1, -0.2, 0.3, -0.4, 0.5, -0.6];
        for (a, b) in arm.deformations(arm.own_motion(&d)).iter().zip(d) {
            assert!((a - b).abs() < 1e-15)
        }
    }

    #[test]
    fn spring_shares_count_from_their_own_stages() {
        // Two frames meeting at joint M, each carrying a line spring, plus a point spring at M.
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "B", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "line_spring_props": [
                {"id": "LS1", "u2": 1000.0},
                {"id": "LS2", "u2": 3000.0}
            ],
            "nodes": [
                {"id": "A", "x": 0, "y": 0, "z": 0},
                {"id": "M", "x": 2, "y": 0, "z": 0},
                {"id": "C", "x": 4, "y": 0, "z": 0}
            ],
            "supports": [
                {"node": "A", "fix": "fixed"},
                {"node": "C", "fix": "fixed"}
            ],
            "springs": [{"node": "M", "uz": 500.0}],
            "frames": [
                {"id": "F1", "type": "frame", "nodes": ["A", "M"], "material": "M", "section": "B", "line_spring": "LS1"},
                {"id": "F2", "type": "frame", "nodes": ["M", "C"], "material": "M", "section": "B", "line_spring": "LS2"}
            ],
            "groups": [
                {"id": "G1", "frames": ["F1"]},
                {"id": "G2", "frames": ["F2"]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stages": [
                        {"name": "L1", "add": [{"group": "G1"}]},
                        {"name": "L2", "add": [{"group": "G2"}]}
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
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();
        let mid = s.node_index[&Id::from("M")];

        let v1 = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &vec![0.0; m.nodes.len() * NDF])
            .unwrap();
        // Move M by uz = -0.01 in stage 1.
        let mut u1 = vec![0.0; m.nodes.len() * NDF];
        u1[mid * NDF + 2] = -0.01;
        let v2 = v1.next(&s, base, &stages[1], &u1).unwrap();

        // Check each share at M at u2 = -0.03:
        // point spring: k = 500, start = 0 -> force = 500 * (-0.03) = -15
        // F1 line spring: k = 1000 * 1 = 1000, start = 0 -> force = 1000 * (-0.03) = -30
        // F2 line spring: k = 3000 * 1 = 3000, start = -0.01 -> force = 3000 * (-0.02) = -60
        // Total spring UZ force at M = -105.
        let mut u2 = vec![0.0; m.nodes.len() * NDF];
        u2[mid * NDF + 2] = -0.03;
        let mut spring_uz = 0.0;
        for share in v2.springs.iter().filter(|sh| sh.node == mid && sh.present) {
            let su = v2.share_u(share, &u2);
            spring_uz += share.k[2][2] * su[2];
        }
        assert!((spring_uz - (-105.0)).abs() <= 1e-12, "got {spring_uz}");

        // Compare full forces(u2) against frame forces + expected spring force.
        let mut f_all = vec![0.0; u2.len()];
        v2.forces(base.block_base(), &u2, &mut f_all);
        let f1_frame: f64 = (0..12)
            .map(|b| s.frames[0].k_global[8][b] * v2.block_u(0, base.block(0), &u2)[b])
            .sum();
        let f2_frame: f64 = (0..12)
            .map(|b| s.frames[1].k_global[2][b] * v2.block_u(1, base.block(1), &u2)[b])
            .sum();
        let expected_uz = f1_frame + f2_frame + spring_uz;
        assert!(
            (f_all[mid * NDF + 2] - expected_uz).abs() <= 1e-12 * expected_uz.abs().max(1.0),
            "got {}, expected {expected_uz}",
            f_all[mid * NDF + 2]
        );
    }

    #[test]
    fn mesh_tie_links_bring_no_joint_and_are_no_block() {
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "S1", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "nodes": [
                {"id": "B", "x": 0, "y": 0, "z": 0},
                {"id": "M", "x": 0, "y": 0, "z": 3},
                {"id": "T", "x": 0, "y": 0, "z": 3.0001}
            ],
            "supports": [{"node": "B", "fix": "fixed"}],
            "frames": [{"id": "C1", "type": "frame", "nodes": ["B", "M"], "material": "M", "section": "S1"}],
            "links": [{"id": "~tie1", "type": "rigid", "nodes": ["M", "T"]}],
            "groups": [{"id": "G1", "frames": ["C1"]}],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {"stages": [{"name": "L1", "add": [{"group": "G1"}]}]}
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
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();
        let v1 = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &vec![0.0; m.nodes.len() * NDF])
            .unwrap();
        assert!(!v1.link_present(0));
        assert!(v1.joints[s.node_index[&Id::from("M")]].is_some());
        assert!(v1.joints[s.node_index[&Id::from("T")]].is_none());
        assert_eq!(v1.blocks(base.block_base()).count(), blocks.len());
    }

    #[test]
    fn edge_tie_and_corner_spring_follow_area_and_frame() {
        // Beam B1 tied to the top edge of wall W1.
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "B", "A": 0.12, "I22": 0.0009, "I33": 0.0016, "J": 0.0012}],
            "area_sections": [{"id": "W", "type": "shell-thin", "material": "M", "thickness": 0.25}],
            "nodes": [
                {"id": "BB", "x": -3, "y": 0, "z": 3},
                {"id": "WM", "x": 0, "y": 0, "z": 3},
                {"id": "W1", "x": 0, "y": -2, "z": 0},
                {"id": "W2", "x": 0, "y": 2, "z": 0},
                {"id": "W3", "x": 0, "y": 2, "z": 3},
                {"id": "W4", "x": 0, "y": -2, "z": 3}
            ],
            "supports": [
                {"node": "BB", "fix": "fixed"},
                {"node": "W1", "fix": "fixed"},
                {"node": "W2", "fix": "fixed"}
            ],
            "frames": [{"id": "B1", "type": "frame", "nodes": ["BB", "WM"], "material": "M", "section": "B"}],
            "areas": [{"id": "W1", "nodes": ["W1", "W2", "W3", "W4"], "section": "W"}],
            "edge_constraints": [{"area": "W1", "edge": ["W3", "W4"], "node": "WM"}],
            "groups": [
                {"id": "ARM", "frames": ["B1"]},
                {"id": "WALL", "areas": ["W1"]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stages": [
                        {"name": "S1", "add": [{"group": "ARM"}]},
                        {"name": "S2", "add": [{"group": "WALL"}]}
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
        assert_eq!(s.edge_ties.len(), 1);
        assert!(!s.wall_joints.is_empty());
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();

        let v1 = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &vec![0.0; m.nodes.len() * NDF])
            .unwrap();
        assert!(!v1.area_present(0));
        assert!(v1.parts[v1.layout.edge_offset].is_none());
        assert!(v1.parts[v1.layout.wall_offset].is_none());

        // Move WM downward in stage 1, then add wall W1 in stage 2.
        let wm = s.node_index[&Id::from("WM")];
        let mut u1 = vec![0.0; m.nodes.len() * NDF];
        u1[wm * NDF + 2] = -0.002375;
        let mut f1 = vec![0.0; u1.len()];
        v1.forces(base.block_base(), &u1, &mut f1);

        let v2 = v1.next(&s, base, &stages[1], &u1).unwrap();
        assert!(v2.area_present(0));
        assert!(v2.parts[v2.layout.edge_offset].is_some());
        assert!(v2.parts[v2.layout.wall_offset].is_some());

        // Adding W1, its edge tie and its corner springs at u1 adds exact 0.0 force.
        let mut f2 = vec![0.0; u1.len()];
        v2.forces(base.block_base(), &u1, &mut f2);
        assert_eq!(f1, f2);
    }

    #[test]
    fn changed_wall_rebuilds_edge_tie_and_corner_spring_with_zero_force_at_change() {
        let json = r#"{
            "version": 5,
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "B", "A": 0.12, "I22": 0.0009, "I33": 0.0016, "J": 0.0012}],
            "area_sections": [
                {"id": "W25", "type": "shell-thin", "material": "M", "thickness": 0.25},
                {"id": "W50", "type": "shell-thin", "material": "M", "thickness": 0.50}
            ],
            "nodes": [
                {"id": "BB", "x": -3, "y": 0, "z": 3},
                {"id": "WM", "x": 0, "y": 0, "z": 3},
                {"id": "CE", "x": 3, "y": 2, "z": 3},
                {"id": "W1", "x": 0, "y": -2, "z": 0},
                {"id": "W2", "x": 0, "y": 2, "z": 0},
                {"id": "W3", "x": 0, "y": 2, "z": 3},
                {"id": "W4", "x": 0, "y": -2, "z": 3}
            ],
            "supports": [
                {"node": "BB", "fix": "fixed"},
                {"node": "CE", "fix": "pinned"},
                {"node": "W1", "fix": "fixed"},
                {"node": "W2", "fix": "fixed"}
            ],
            "frames": [
                {"id": "BM", "type": "frame", "nodes": ["BB", "WM"], "material": "M", "section": "B"},
                {"id": "BC", "type": "frame", "nodes": ["W3", "CE"], "material": "M", "section": "B"}
            ],
            "areas": [{"id": "W1", "nodes": ["W1", "W2", "W3", "W4"], "section": "W25"}],
            "edge_constraints": [{"area": "W1", "edge": ["W3", "W4"], "node": "WM"}],
            "groups": [
                {"id": "ALL", "frames": ["BM", "BC"], "areas": ["W1"]},
                {"id": "WALL", "areas": ["W1"]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stages": [
                        {"name": "S1", "add": [{"group": "ALL"}]},
                        {"name": "S2", "change": [{"group": "WALL", "section": "W50"}]}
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
        assert_eq!(s.edge_ties.len(), 1);
        assert!(!s.wall_joints.is_empty());
        let base = base_of(&s, &blocks);
        let stages = m.load_cases[0].stages();

        let v1 = StageView::empty(&s, base)
            .next(&s, base, &stages[0], &vec![0.0; m.nodes.len() * NDF])
            .unwrap();
        let mut u1 = vec![0.0; m.nodes.len() * NDF];
        for (i, x) in u1.iter_mut().enumerate() {
            *x = 1e-4 * ((i % 7) as f64 - 3.0);
        }
        let v2 = v1.next(&s, base, &stages[1], &u1).unwrap();

        // Edge tie and corner springs were rebuilt with the thicker section.
        let new_et = &v2.edge_ties(&s)[0];
        let old_et = &s.edge_ties[0];
        assert!(new_et
            .k
            .iter()
            .zip(&old_et.k)
            .any(|(a, b)| (a - b).abs() > 1.0));
        let new_wj = &v2.wall_joints(&s)[0];
        let old_wj = &s.wall_joints[0];
        assert!(new_wj
            .k
            .iter()
            .zip(&old_wj.k)
            .any(|(a, b)| (a - b).abs() > 1.0));

        // At u1, the changed wall, its edge tie and every corner spring contribute exact 0.0.
        let check_zero = |b: usize| {
            let blk = v2.changed_blocks.get(&b).expect("rebuilt block");
            let ub = v2.block_u(b, blk, &u1);
            assert!(ub.iter().all(|&v| v == 0.0), "block {b} nonzero ub: {ub:?}");
        };
        check_zero(v2.shell_block_index(0));
        check_zero(v2.edge_block_index(0));
        for wi in 0..s.wall_joints.len() {
            check_zero(v2.wall_block_index(wi));
        }
    }

    fn stage_add_remove(add: &[&str], remove: &[&str]) -> Stage {
        use crate::model::{StageAdd, StageGroup};
        Stage {
            name: None,
            days: 0.0,
            add: add
                .iter()
                .map(|g| StageAdd {
                    group: (*g).into(),
                    age: 0.0,
                    other: Default::default(),
                })
                .collect(),
            remove: remove
                .iter()
                .map(|g| StageGroup {
                    group: (*g).into(),
                    other: Default::default(),
                })
                .collect(),
            change: Vec::new(),
            loads: Vec::new(),
            parts: None,
            other: Default::default(),
        }
    }

    #[test]
    fn components_presence_forces_blocks_and_idle_for_all_kinds() {
        // Model containing:
        // - fiber wall W1 (Owner::Fiber)
        // - hinged frame piece F1 + ~hinge1 plastic link (Owner::Link, Memory)
        // - gap link KG (stiffness 0 in linear, 160_000 in gap -> tests idle with open gap!)
        // - hook link KH (stiffness 10_000 in linear, 50_000 in hook, opening 0.002)
        // - multilinear link KM (points [-0.01,-20],[0,0],[0.01,30])
        // - one-sided point spring (UZ compression) + line spring (U2 compression) + area spring (U3 compression)
        //   plus two-sided shares at joint J_SPR.
        let json = r#"{
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [
                {"id": "C", "E": 24e6, "nu": 0.0, "type": "concrete", "fc": 30000,
                 "nonlinear": {"hysteresis": "concrete", "points": [[-0.004, -30000], [-0.002, -30000], [0, 0], [0.001, 3000]]}},
                {"id": "ST", "E": 200e6, "nu": 0.3, "type": "steel", "fy": 400000,
                 "nonlinear": {"hysteresis": "kinematic", "points": [[-0.01, -400000], [-0.002, -400000], [0, 0], [0.002, 400000], [0.01, 400000]]}}
            ],
            "sections": [{"id": "B", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "area_sections": [
                {"id": "WSEC", "type": "shell-thin", "material": "C", "thickness": 0.2,
                 "wall_reinforcement": {"vertical": 0.01, "concrete": "C", "steel": "ST", "fibers": {"concrete": 2, "steel": 2}}},
                {"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2}
            ],
            "line_spring_props": [
                {"id": "LS", "u2": 2000.0, "u3": 500.0, "one_sided": {"u2": "compression"}}
            ],
            "area_spring_props": [
                {"id": "AS", "u1": 100.0, "u3": 4000.0, "one_sided": {"u3": "compression"}}
            ],
            "link_properties": [
                {"id": "PGAP", "nonlinear": {"U1": {"law": "gap", "stiffness": 160000.0, "opening": 0.001}}},
                {"id": "PHOOK", "stiffness": {"U1": 10000.0, "U2": 3000.0},
                 "nonlinear": {"U1": {"law": "hook", "stiffness": 50000.0, "opening": 0.002}}},
                {"id": "PMULTI", "stiffness": {"U1": 1000.0},
                 "nonlinear": {"U1": {"law": "multilinear", "points": [[-0.01, -20.0], [0.0, 0.0], [0.01, 30.0]]}}},
                {"id": "PHINGE", "fixed": ["U1", "U2", "U3", "R1", "R2"], "stiffness": {"R3": 20000.0},
                 "nonlinear": {"R3": {"law": "plastic", "hysteresis": "kinematic", "points": [[-0.02, -200.0], [-0.01, -200.0], [0.0, 0.0], [0.01, 200.0], [0.02, 200.0]]}}}
            ],
            "nodes": [
                {"id": "W1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "W2", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "W3", "x": 2.0, "y": 0.0, "z": 3.0},
                {"id": "W4", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "G1", "x": 10.0, "y": 0.0, "z": 0.0},
                {"id": "G2", "x": 11.0, "y": 0.0, "z": 0.0},
                {"id": "H1", "x": 10.0, "y": 5.0, "z": 0.0},
                {"id": "H2", "x": 11.0, "y": 5.0, "z": 0.0},
                {"id": "M1", "x": 10.0, "y": 10.0, "z": 0.0},
                {"id": "M2", "x": 11.0, "y": 10.0, "z": 0.0},
                {"id": "F1", "x": 0.0, "y": 10.0, "z": 0.0},
                {"id": "F2", "x": 0.0, "y": 10.0, "z": 0.0},
                {"id": "F3", "x": 4.0, "y": 10.0, "z": 0.0},
                {"id": "S1", "x": 20.0, "y": 0.0, "z": 0.0},
                {"id": "S2", "x": 22.0, "y": 0.0, "z": 0.0},
                {"id": "S3", "x": 22.0, "y": 2.0, "z": 0.0},
                {"id": "S4", "x": 20.0, "y": 2.0, "z": 0.0}
            ],
            "supports": [
                {"node": "W1", "fix": "fixed"},
                {"node": "W2", "fix": "fixed"},
                {"node": "G1", "fix": "fixed"},
                {"node": "G2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                {"node": "H1", "fix": "fixed"},
                {"node": "H2", "fix": ["uz", "rx", "ry", "rz"]},
                {"node": "M1", "fix": "fixed"},
                {"node": "M2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                {"node": "F1", "fix": "fixed"},
                {"node": "F3", "fix": "pinned"},
                {"node": "S2", "fix": "fixed"},
                {"node": "S3", "fix": "fixed"},
                {"node": "S4", "fix": "fixed"}
            ],
            "springs": [
                {"node": "S1", "ux": 700.0, "uz": 9000.0, "one_sided": {"uz": "compression"}}
            ],
            "frames": [
                {"id": "FRM", "type": "frame", "nodes": ["F2", "F3"], "material": "C", "section": "B"},
                {"id": "BM_SPR", "type": "frame", "nodes": ["S1", "S2"], "material": "C", "section": "B", "line_spring": "LS"}
            ],
            "areas": [
                {"id": "WALL", "nodes": ["W1", "W2", "W3", "W4"], "section": "WSEC"},
                {"id": "MAT", "nodes": ["S1", "S2", "S3", "S4"], "section": "SLAB", "area_spring": "AS"}
            ],
            "links": [
                {"id": "KG", "type": "linear", "nodes": ["G1", "G2"], "property": "PGAP"},
                {"id": "KH", "type": "linear", "nodes": ["H1", "H2"], "property": "PHOOK"},
                {"id": "KM", "type": "linear", "nodes": ["M1", "M2"], "property": "PMULTI"},
                {"id": "~hinge1", "type": "linear", "nodes": ["F1", "F2"], "property": "PHINGE", "direction": [1, 0, 0]}
            ],
            "groups": [
                {"id": "G_WALL", "areas": ["WALL"]},
                {"id": "G_GAP", "links": ["KG"]},
                {"id": "G_HOOK", "links": ["KH"]},
                {"id": "G_MULTI", "links": ["KM"]},
                {"id": "G_HINGE", "frames": ["FRM"], "links": ["~hinge1"]},
                {"id": "G_LINE", "frames": ["BM_SPR"]},
                {"id": "G_AREA", "areas": ["MAT"]}
            ],
            "load_cases": [{"id": "NL", "nonlinear": {}}]
        }"#;
        let m = Model::from_json(json).unwrap();
        let (s, blocks) = Structure::build(
            &m,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        let laws = s.laws.as_ref().expect("laws built");
        let base = base_of(&s, &blocks);
        let n_dofs = m.nodes.len() * NDF;
        let zero = vec![0.0; n_dofs];
        let v0 = StageView::empty(&s, base);
        assert!(v0.components.iter().all(|&p| !p));

        // Stage 1: add ONLY the gap link KG and the line-spring frame BM_SPR (which brings joint S1 and its point spring).
        let v1 = v0
            .next(
                &s,
                base,
                &stage_add_remove(&["G_GAP", "G_LINE"], &[]),
                &zero,
            )
            .unwrap();
        // G2 UX is held ONLY by the open gap KG -> MUST NOT be idle!
        let g2_ux_eq = s.map.eq[s.node_index[&Id::from("G2")] * NDF].expect("G2 UX eq");
        assert!(
            !v1.idle[g2_ux_eq],
            "joint held by open gap must not be idle"
        );
        // H2 UX (KH absent) MUST be idle!
        let h2_ux_eq = s.map.eq[s.node_index[&Id::from("H2")] * NDF].expect("H2 UX eq");
        assert!(v1.idle[h2_ux_eq], "absent hook joint must be idle");

        // Verify component presence flags by owner.
        let s1_node = s.node_index[&Id::from("S1")];
        let s2_node = s.node_index[&Id::from("S2")];
        let mut idx_gap = None;
        let mut idx_hook = None;
        let mut idx_multi = None;
        let mut idx_hinge = None;
        let mut idx_pt = None;
        let mut idx_line = None;
        let mut idx_area_spr = None;
        let mut idx_fibers = Vec::new();
        for (i, c) in laws.components.iter().enumerate() {
            match c.owner {
                Owner::Link(li) => match m.links[s.linear_links[li].index].id.0.as_str() {
                    "KG" => idx_gap = Some(i),
                    "KH" => idx_hook = Some(i),
                    "KM" => idx_multi = Some(i),
                    "~hinge1" => idx_hinge = Some(i),
                    _ => {}
                },
                Owner::Joint(n, Spring::Point) if n == s1_node => idx_pt = Some(i),
                Owner::Joint(n, Spring::Line(_)) if n == s1_node => idx_line = Some(i),
                Owner::Joint(n, Spring::Area(_)) if n == s1_node => idx_area_spr = Some(i),
                Owner::Fiber(_) => idx_fibers.push(i),
                _ => {}
            }
        }
        let (ig, ih, im, ihg, ipt, iln, ias) = (
            idx_gap.unwrap(),
            idx_hook.unwrap(),
            idx_multi.unwrap(),
            idx_hinge.unwrap(),
            idx_pt.unwrap(),
            idx_line.unwrap(),
            idx_area_spr.unwrap(),
        );
        assert!(v1.components[ig]);
        assert!(!v1.components[ih]);
        assert!(!v1.components[im]);
        assert!(!v1.components[ihg]);
        assert!(v1.components[ipt]);
        assert!(v1.components[iln]);
        assert!(!v1.components[ias]);
        assert!(idx_fibers.iter().all(|&i| !v1.components[i]));

        // Check Laws::blocks_staged in v1:
        // - Absent links KH, KM, ~hinge1 give NO block at all (not even KH's linear U2 spring!).
        // - Joint S1 gets rest stiffness from Point (UX=700) + Line (U3=500 * L/2 = 500) ONLY,
        //   NOT Area (U1=100 * A/4 = 100)!
        let mut kept = laws.fresh();
        let eval1_zero = v1.eval(&s, base, &zero);
        let (set1, slopes1) = laws.set_at_staged(Some(&eval1_zero), &zero, Some(&kept));
        assert_eq!(set1[ih], 0);
        assert_eq!(set1[im], 0);
        assert_eq!(set1[ihg], 0);
        let blks1 = laws.blocks_staged(Some(&v1), &s.elements(), &s.ties, &set1, &slopes1);
        // Only KG (1 link) + S1 and S2 (BM_SPR's two ends) = 3 blocks (no KH, KM, ~hinge1, S3, S4, or WALL panel).
        assert_eq!(blks1.len(), 3);
        let g1_node = s.node_index[&Id::from("G1")];
        let g2_node = s.node_index[&Id::from("G2")];
        assert_eq!(blks1[0].nodes, vec![g1_node, g2_node]);
        assert_eq!(blks1[1].nodes, vec![s1_node]);
        assert_eq!(blks1[2].nodes, vec![s2_node]);
        let s1_rest = v1.joint_rest_stiffness(s1_node).expect("S1 rest");
        // Point UX = 700, Point UZ = 0 (one-sided); Line on BM_SPR (length 2, along +X, local 3 = +Y or +Z):
        // check total rest diagonal sum: Point UX (700) + Line U3 (500 * 1 = 500), NO Area U1 (100 * 1 = 100).
        let trace_rest: f64 = (0..6).map(|d| s1_rest[d][d]).sum();
        assert!(
            (trace_rest - 1200.0).abs() < 1e-10,
            "S1 rest trace {trace_rest}"
        );

        // Absent components yield zero force/tangent/branch and states_in returns None for absent memory components.
        let mut u1 = vec![0.0; n_dofs];
        u1[s.node_index[&Id::from("G2")] * NDF] = -0.002; // gap closes by 0.001 -> -160 kN
        u1[s.node_index[&Id::from("H2")] * NDF] = 0.01; // hook absent -> must be 0
        u1[s.node_index[&Id::from("W3")] * NDF + 2] = -0.003; // wall absent -> must be 0
        u1[s.node_index[&Id::from("W4")] * NDF + 2] = -0.003;
        u1[s.node_index[&Id::from("F2")] * NDF + 5] = 0.005; // hinge absent -> must be 0
        u1[s1_node * NDF + 2] = -0.001; // S1 UZ = -0.001 (compresses point spring: -9 kN)
        let eval1 = v1.eval(&s, base, &u1);
        let trials1 = laws.evaluate_staged(
            Some(&eval1),
            &u1,
            &kept,
            None,
            crate::numerics::resources::Resources::default(),
        );
        assert!((trials1[ig].force - (-160.0)).abs() < 1e-11);
        assert_eq!(trials1[ih].force, 0.0);
        assert_eq!(trials1[ih].tangent, 0.0);
        assert_eq!(trials1[ihg].force, 0.0);
        assert!(trials1[ihg].memory.is_none());
        assert!((trials1[ipt].force - (-9.0)).abs() < 1e-11);
        assert_eq!(trials1[ias].force, 0.0);
        assert!(idx_fibers.iter().all(|&i| trials1[i].force == 0.0));
        let st1 = laws.states_in(&kept, Some(&v1.components));
        assert!(st1[ihg].is_none());
        assert!(idx_fibers.iter().all(|&i| st1[i].is_none()));

        // Stage 2: add WALL, HOOK, MULTI, HINGE, AREA at u1, and REMOVE GAP!
        let v2 = v1
            .next(
                &s,
                base,
                &stage_add_remove(
                    &["G_WALL", "G_HOOK", "G_MULTI", "G_HINGE", "G_AREA"],
                    &["G_GAP"],
                ),
                &u1,
            )
            .unwrap();
        v2.update_kept(&v1, laws, &mut kept);
        assert!(!v2.components[ig]);
        assert!(v2.idle[g2_ux_eq], "removed gap leaves G2 UX idle");
        assert!(v2.components[ih] && v2.components[im] && v2.components[ihg] && v2.components[ias]);
        assert!(idx_fibers.iter().all(|&i| v2.components[i]));

        // At u1 (entry point): every newly added component has own == 0 and force == 0!
        let eval2_start = v2.eval(&s, base, &u1);
        let trials2_at_start = laws.evaluate_staged(
            Some(&eval2_start),
            &u1,
            &kept,
            None,
            crate::numerics::resources::Resources::default(),
        );
        assert_eq!(trials2_at_start[ig].force, 0.0);
        assert!(trials2_at_start[ih].deformation.abs() < 1e-15);
        assert_eq!(trials2_at_start[ih].force, 0.0);
        assert!(trials2_at_start[ihg].deformation.abs() < 1e-15);
        assert!(trials2_at_start[ihg].force.abs() < 1e-12);
        assert!(trials2_at_start[ias].deformation.abs() < 1e-15);
        assert_eq!(trials2_at_start[ias].force, 0.0);
        // Point spring stayed from S1 (start = 0), so at u1 its force is STILL -9 kN!
        assert!((trials2_at_start[ipt].force - (-9.0)).abs() < 1e-11);
        for &i in &idx_fibers {
            assert!(trials2_at_start[i].deformation.abs() < 1e-15);
            assert!(trials2_at_start[i].force.abs() < 1e-12);
        }

        // Now move u2 = u1 + du, and check BOTH translated and non-translated coordinates!
        // Also test independent component `free` on a fiber: `total` stays at wall's movement, `own` subtracts `free`.
        let mut du = vec![0.0; n_dofs];
        du[s.node_index[&Id::from("H2")] * NDF] = 0.005; // hook opens by 0.005 > 0.002 -> 50_000 * 0.003 = 150 kN
        du[s.node_index[&Id::from("W3")] * NDF + 2] = -0.0015; // wall shortens by 0.0015 (eps = -5e-4)
        du[s.node_index[&Id::from("W4")] * NDF + 2] = -0.0015;
        du[s1_node * NDF + 2] = -0.002; // S1 UZ total -0.003; point spring -27 kN; area spring (from -0.001) -0.002 * 4000 = -8 kN
        let u2: Vec<f64> = u1.iter().zip(&du).map(|(a, b)| a + b).collect();
        kept.free[idx_fibers[0]] = -0.0015; // matches wall's own move -> fiber 0 own == 0, total == -0.0015!
        let eval2 = v2.eval(&s, base, &u2);
        let t2 = laws.evaluate_staged(
            Some(&eval2),
            &u2,
            &kept,
            None,
            crate::numerics::resources::Resources::default(),
        );
        assert!((t2[ih].force - 150.0).abs() < 1e-10);
        assert!((t2[ipt].force - (-27.0)).abs() < 1e-10);
        assert!((t2[ias].force - (-8.0)).abs() < 1e-10);
        assert!((t2[idx_fibers[0]].total - (-0.0015)).abs() < 1e-14);
        assert!(t2[idx_fibers[0]].deformation.abs() < 1e-14);
        assert!(t2[idx_fibers[0]].force.abs() < 1e-12);

        // Translated coordinates (`origin = Some(u1)`, passing `du`) must agree to 1e-14!
        let mut v2_tr = v2;
        v2_tr.origin = Some(u1.clone());
        let eval2_tr = v2_tr.eval(&s, base, &du);
        let t2_tr = laws.evaluate_staged(
            Some(&eval2_tr),
            &du,
            &kept,
            None,
            crate::numerics::resources::Resources::default(),
        );
        for (a, b) in t2.iter().zip(&t2_tr) {
            assert!((a.total - b.total).abs() < 1e-14);
            assert!((a.deformation - b.deformation).abs() < 1e-14);
            assert!((a.force - b.force).abs() < 1e-11);
        }
    }
}
