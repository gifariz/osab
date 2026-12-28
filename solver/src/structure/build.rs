//! Sets up the elements, restraints and equations of a prepared model.

use std::collections::{HashMap, HashSet};

use crate::constraints::followers::Followers;
use crate::diaphragm::{Level, MotionPlan};
use crate::dof::{DofMap, NDF};
use crate::links::LinearLink;
use crate::loads::rhs::carried_forces;
use crate::loads::{case_loads, LoadContext, LOADED_FREE};
use crate::model::{coords, Id, ModalType, Model, PDeltaMethod, DOF_NAMES};
use crate::numerics::resources::Resources;
use crate::rigid::{Bodies, Ties};
use crate::timing::Clock;
use crate::Error;

use super::blocks::{carried_blocks, carried_element, Block};
use super::element::Elements;
use super::floors::Floors;
use super::frame_el::{frame_element, Elem};
use super::hidden::{edge_ties, wall_joints, EdgeTie, WallJoint};
use super::laws::Laws;
use super::numbering;
use super::plating::plate_at;
use super::restraints::{diagonals, own_part, Restraints, ZERO_STIFFNESS};
use super::shell_el::{shell_element, ShellEl};
use super::simplified_slab_el::{simplified_slab_element, SimplifiedSlabEl};
use super::simplified_wall_el::{simplified_wall_element, SimplifiedWallEl};
use super::springs::JointSprings;
use super::{with_added_notes, Structure};

/// The elements, ties and carried blocks of a model, made before its automatic restraints and its masses: the
/// part of the set-up a reanalysis keeps between solves (see [`ReusedStructure`]).
///
/// Each field but `blocks` is a field of [`Structure`] (two under another name); `blocks` is returned beside
/// the structure by `Structure::build_reusing` and given back to `ReusedStructure::save` on its own. The fields
/// are listed in three places that must stay alike: `InitialBuild::new`, the destructure in
/// `Structure::build_reusing` and `ReusedStructure::save`. A new field of `Structure` carried here is added in
/// all three.
struct InitialBuild {
    /// Each frame's end length offsets (given or automatic ones).
    offsets: Vec<[f64; 2]>,
    /// One element per frame, in the model's order.
    frames: Vec<Elem>,
    /// Shell elements (all areas when `wall_element` is `shell`, floors only when `simplified`).
    shells: Vec<ShellEl>,
    /// Simplified wall elements (wall areas when `wall_element` is `simplified`; empty otherwise).
    simplified_walls: Vec<SimplifiedWallEl>,
    /// Simplified slab elements (floor areas when `slab_element` is `simplified`; empty otherwise).
    simplified_slabs: Vec<SimplifiedSlabEl>,
    /// Joints tied to an area's edge (`Structure::edge_ties`).
    edges: Vec<EdgeTie>,
    /// Rotational springs at the wall corners frames meet (`Structure::wall_joints`).
    wall_springs: Vec<WallJoint>,
    /// The rigid bodies: joints joined by rigid links, each following its master.
    bodies: Bodies,
    /// The ties: rigid bodies, rigid diaphragms and the linear links' fixed directions.
    ties: Ties,
    /// The linear links.
    linear_links: Vec<LinearLink>,
    /// (link, direction, index into `ties.taken`) of each fixed direction's equation, in the order taken.
    fixed_order: Vec<(usize, usize, usize)>,
    /// The springs at each joint, in global axes.
    joint_springs: JointSprings,
    /// Each element's stiffness carried onto the joints that hold its equations, in the assembly order of
    /// `carried_blocks`: the frames first, then the shells, then the other elements.
    blocks: Vec<Block>,
}

impl InitialBuild {
    fn new(
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        resources: Resources,
        notes: &mut Vec<String>,
    ) -> Result<(Self, Restraints), Error> {
        let n_nodes = model.nodes.len();
        // End length offsets (given or automatic ones); their rigid part acts in bending and shear.
        let offsets = model.end_offsets();
        let frames: Vec<Elem> = model
            .frames
            .iter()
            .zip(&offsets)
            .map(|(e, off)| frame_element(model, e, off, node_index))
            .collect();

        // Areas: shells, simplified walls (wall areas when `wall_element` is `simplified`), and
        // simplified slabs (floor areas when `slab_element` is `simplified`).
        let simp_wall = model.wall_element == crate::model::WallElement::Simplified;
        let simp_slab = model.slab_element == crate::model::SlabElement::Simplified;
        let (shells, simplified_walls, simplified_slabs) = if simp_wall || simp_slab {
            let slope = model.wall_slope();
            let mut shell_idx = Vec::new();
            let mut wall_idx = Vec::new();
            let mut slab_idx = Vec::new();
            for (i, a) in model.areas.iter().enumerate() {
                let pts: Vec<[f64; 3]> = a
                    .nodes
                    .iter()
                    .map(|id| coords(&model.nodes[node_index[id]]))
                    .collect();
                if crate::area::is_wall_area(&pts, slope) {
                    if simp_wall {
                        wall_idx.push(i);
                    } else {
                        shell_idx.push(i);
                    }
                } else if simp_slab {
                    slab_idx.push(i);
                } else {
                    shell_idx.push(i);
                }
            }
            let shells = resources.map(&shell_idx, |&i| {
                shell_element(model, i, &model.areas[i], node_index)
            });
            let simplified_walls = resources.map(&wall_idx, |&i| {
                simplified_wall_element(model, i, &model.areas[i], node_index)
            });
            let simplified_slabs = resources.map(&slab_idx, |&i| {
                simplified_slab_element(model, i, &model.areas[i], node_index)
            });
            (shells, simplified_walls, simplified_slabs)
        } else {
            let idx: Vec<usize> = (0..model.areas.len()).collect();
            let shells = resources.map(&idx, |&i| {
                shell_element(model, i, &model.areas[i], node_index)
            });
            (shells, Vec::new(), Vec::new())
        };
        let edges = edge_ties(model, node_index);
        if !edges.is_empty() {
            notes.push(format!(
                "Edge constraints tie {} joints to area edges",
                edges.len()
            ));
        }
        let wall_springs = wall_joints(model, &frames, &shells, &simplified_walls, &edges);
        for spring in &wall_springs {
            let a = &model.areas[spring.area];
            if model
                .area_section(&a.section)
                .is_some_and(|s| model.area_has_fiber_wall(a, s))
            {
                let node = &model.nodes[spring.nodes[0]].id;
                for frame in &model.frames {
                    if frame.nodes.contains(node)
                        && frame.nodes.iter().filter(|n| a.nodes.contains(n)).count() == 1
                    {
                        notes.push(format!(
                            "Fiber wall {}: frame {} meets joint {node} at a corner spring",
                            a.id, frame.id
                        ));
                    }
                }
            }
        }
        notes.extend(model.wall_thickness_mismatch_notes());
        if !wall_springs.is_empty() {
            notes.push(format!(
                "Frame-to-wall joints: {} rotational springs",
                wall_springs.len()
            ));
        }
        // Rigid links: slave joints follow their body's master (see `rigid`). Rigid diaphragms: per story,
        // joints follow a master in UX, UY and RZ (see `diaphragm`); a plane grid has none of those DOFs.
        let bodies = Bodies::new(model)?;
        let mut levels = crate::diaphragm::levels(model)?;
        if !levels.is_empty() {
            if model.dimension.no_lateral() {
                notes.push(format!(
                    "Diaphragms do nothing in {} (UX, UY and RZ are held)",
                    model.dimension.name()
                ));
                levels.clear();
            } else {
                notes.push(format!(
                    "Rigid diaphragms: {} constraints ({} joints)",
                    levels.len(),
                    levels.iter().map(|l| l.joints.len()).sum::<usize>()
                ));
            }
        }
        let mut ties = Ties::new(n_nodes, &bodies, &levels, |n| coords(&model.nodes[n]));
        // Linear links: fixed directions are constraints added to the ties (on restrained DOFs and the DOFs
        // a plane model leaves out, a constraint holds by itself); springs are stiffness blocks below.
        let linear_links = crate::links::linear_links(model, node_index);
        // (link, direction, index into `ties.taken`) of each fixed direction's equation, in the order taken.
        let mut fixed_order: Vec<(usize, usize, usize)> = Vec::new();
        {
            let mut held = vec![false; n_nodes * NDF];
            for s in &model.supports {
                for (d, r) in s.restraints()?.iter().enumerate() {
                    held[node_index[&s.node] * NDF + d] |= *r;
                }
            }
            for n in 0..n_nodes {
                for &d in model.dimension.inactive() {
                    held[n * NDF + d] = true;
                }
            }
            let mut redundant = 0;
            for (li, l) in linear_links.iter().enumerate() {
                // The rotations at end i come first as the dependent DOF; that decides only how the masses
                // are passed on (`Ties::carry_mass`), except for a link fixed in all six directions: a rigid
                // body, its masses carried in full. So are those at a member's hinge, where both ends are the
                // same point: without the coupling a hinged beam would change the masses of a rigid diaphragm.
                let i = l.nodes[0] * NDF;
                let lump = l.fixed != [true; 6] && !model.links[l.index].id.0.starts_with("~hinge");
                for (d, eq) in l.constraints() {
                    match ties.constrain(&eq, &[i + 3, i + 4, i + 5], lump, |k| held[k]) {
                        Some(_) => fixed_order.push((li, d, ties.taken.len() - 1)),
                        None => redundant += 1,
                    }
                }
            }
            if !linear_links.is_empty() {
                notes.push(format!(
                    "Linear links: {} ({} fixed directions{})",
                    linear_links.len(),
                    linear_links
                        .iter()
                        .map(|l| l.fixed.iter().filter(|f| **f).count())
                        .sum::<usize>(),
                    if redundant > 0 {
                        format!(", {redundant} already held by restraints or other ties")
                    } else {
                        String::new()
                    }
                ));
            }
        }

        // A rigid diaphragm's mass-only joints (floor corners disconnected or in another diaphragm): their
        // lateral mass follows the master as if they were tied.
        if !model.dimension.no_lateral() {
            ties.tie_masses(&crate::diaphragm::groups(model)?, |n| {
                coords(&model.nodes[n])
            });
        }

        let restraints = Restraints::given(model, node_index, &ties)?;
        let joint_springs = JointSprings::new(
            model,
            node_index,
            &frames,
            &shells,
            &simplified_walls,
            &simplified_slabs,
            &restraints.user_restrained,
            notes,
        );
        let elements = Elements {
            frames: &frames,
            shells: &shells,
            simplified_walls: &simplified_walls,
            simplified_slabs: &simplified_slabs,
            edges: &edges,
            walls: &wall_springs,
            links: &linear_links,
            springs: &joint_springs,
        };
        let blocks = carried_blocks(&elements, &ties, resources);
        Ok((
            Self {
                offsets,
                frames,
                shells,
                simplified_walls,
                simplified_slabs,
                edges,
                wall_springs,
                bodies,
                ties,
                linear_links,
                fixed_order,
                joint_springs,
                blocks,
            },
            restraints,
        ))
    }

    /// Makes a kept build fit for the next solve of `model`: the frames and shells whose stiffness may differ
    /// from a fresh build's are made again, with their blocks. Those are the elements whose modifiers changed,
    /// the shells the last solve plated (plating adds a plate stiffness in place, and each solve decides its own
    /// plating), and every frame and shell when the last solve added geometric stiffness to them in place
    /// (P-Delta from loads). The other elements, the ties and the other blocks are kept as they are.
    ///
    /// It relies on the block order `carried_blocks` makes: frame `i`'s block is `blocks[i]`, shell `i`'s is
    /// `blocks[frames.len() + i]`.
    fn refresh(
        &mut self,
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        resources: Resources,
        cache: &ReusedStructure,
    ) {
        let ties = &self.ties;
        // The frames: each changed one made again, one after another.
        for (i, el) in self.frames.iter_mut().enumerate() {
            if cache.had_geometric_stiffness || cache.changed_frames.contains(&i) {
                *el = frame_element(model, &model.frames[i], &self.offsets[i], node_index);
                self.blocks[i] = carried_element(el, ties);
            }
        }
        // The shells: each shell paired with its block (the blocks after the frames' are the shells', in the
        // same order) and the pairs to make again picked with their area index; then made again, the list cut
        // into pieces for several threads when it is long (one row per pair). Each pair is made on its own,
        // so the result does not depend on the threads.
        let n_frames = self.frames.len();
        let n_shells = self.shells.len();
        let (shell_blocks, rest_blocks) = self.blocks[n_frames..].split_at_mut(n_shells);
        let mut changed: Vec<_> = self
            .shells
            .iter_mut()
            .zip(shell_blocks)
            .filter(|(shell, _)| {
                cache.had_geometric_stiffness
                    || shell.plated
                    || cache.changed_areas.contains(&shell.area)
            })
            .collect();
        resources.rows(&mut changed, 1, |_, changed| {
            for (shell, block) in changed {
                let ai = shell.area;
                **shell = shell_element(model, ai, &model.areas[ai], node_index);
                **block = carried_element(*shell, ties);
            }
        });
        let n_walls = self.simplified_walls.len();
        let (wall_blocks, rest_blocks) = rest_blocks.split_at_mut(n_walls);
        let mut changed_walls: Vec<_> = self
            .simplified_walls
            .iter_mut()
            .zip(wall_blocks)
            .filter(|(wall, _)| {
                cache.had_geometric_stiffness || cache.changed_areas.contains(&wall.area)
            })
            .collect();
        resources.rows(&mut changed_walls, 1, |_, changed_walls| {
            for (wall, block) in changed_walls {
                let ai = wall.area;
                **wall = simplified_wall_element(model, ai, &model.areas[ai], node_index);
                **block = carried_element(*wall, ties);
            }
        });
        let n_slabs = self.simplified_slabs.len();
        let mut changed_slabs: Vec<_> = self
            .simplified_slabs
            .iter_mut()
            .zip(&mut rest_blocks[..n_slabs])
            .filter(|(slab, _)| {
                cache.had_geometric_stiffness || cache.changed_areas.contains(&slab.area)
            })
            .collect();
        resources.rows(&mut changed_slabs, 1, |_, changed_slabs| {
            for (slab, block) in changed_slabs {
                let ai = slab.area;
                **slab = simplified_slab_element(model, ai, &model.areas[ai], node_index);
                **block = carried_element(*slab, ties);
            }
        });
    }
}

/// The diaphragm groups and the masses of a model: the second part of the set-up a reanalysis keeps between
/// solves (see [`ReusedStructure`]). Like [`InitialBuild`]'s, its fields are listed in `MassBuild::new`, the
/// destructure in `Structure::build_reusing` and `ReusedStructure::save`.
struct MassBuild {
    groups: Vec<Level>,
    masses: Vec<[f64; NDF]>,
    cm_plan: MotionPlan,
    attached: Vec<bool>,
    floors: Floors,
}

impl MassBuild {
    fn new(
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        shells: &[ShellEl],
        simplified_walls: &[SimplifiedWallEl],
        simplified_slabs: &[SimplifiedSlabEl],
        pd_method: PDeltaMethod,
        notes: &mut Vec<String>,
    ) -> Result<Self, Error> {
        let n_nodes = model.nodes.len();
        // Lumped joint masses (the mass source): for the modal case, the diaphragms' centres of mass, user
        // wind loads at them and P-Delta from the mass.
        let groups = crate::diaphragm::groups(model)?;
        let skipped = crate::diaphragm::skipped_wind_rows(model, &groups);
        if !skipped.is_empty() {
            notes.push(format!(
                "Warning: user wind loads skipped, the diaphragm has no joints at that story: {}",
                skipped.join("; ")
            ));
        }
        let [overwrites, widths] = crate::loads::left_over_rows(model);
        if !overwrites.is_empty() {
            notes.push(format!(
                "Warning: eccentricity overwrites left out, the model has no such story or diaphragm: {}",
                overwrites.join("; ")
            ));
        }
        if !widths.is_empty() {
            notes.push(format!(
                "Warning: exposure widths left out, the model has no such story or diaphragm (a floor without a width \
                 in the pattern gets no wind from it): {}",
                widths.join("; ")
            ));
        }
        let seismic = model.load_cases.iter().any(|c| !c.seismic_loads.is_empty());
        let masses = if model.has_modal()
            || !model.history_cases.is_empty()
            || !groups.is_empty()
            || pd_method == PDeltaMethod::Mass
            || seismic
        {
            let mut by_area: Vec<(u8, usize)> = vec![(0, 0); model.areas.len()];
            for (i, sh) in shells.iter().enumerate() {
                by_area[sh.area] = (0, i);
            }
            for (i, sw) in simplified_walls.iter().enumerate() {
                by_area[sw.area] = (1, i);
            }
            for (i, ss) in simplified_slabs.iter().enumerate() {
                by_area[ss.area] = (2, i);
            }
            let corners = |ai: usize, qz: f64| -> Vec<f64> {
                let (kind, idx) = by_area[ai];
                match kind {
                    1 => simplified_walls[idx]
                        .wall
                        .area_load([0.0, 0.0, qz])
                        .iter()
                        .map(|f| f[2])
                        .collect(),
                    2 => simplified_slabs[idx]
                        .slab
                        .area_load([0.0, 0.0, qz])
                        .iter()
                        .map(|f| f[2])
                        .collect(),
                    _ => shells[idx]
                        .shell
                        .area_load([0.0, 0.0, qz])
                        .iter()
                        .map(|f| f[2])
                        .collect(),
                }
            };
            crate::mass::lumped(model, &corners)
        } else {
            Vec::new()
        };
        // Each diaphragm's centre of mass per story and the joint whose motion is carried there.
        let cm_plan = crate::diaphragm::MotionPlan::new(model, &groups, &masses);
        // Joints with something attached (user wind loads tied to the nearest joint use only those).
        let mut attached = vec![false; n_nodes];
        for id in model
            .frames
            .iter()
            .flat_map(|f| f.nodes.iter())
            .chain(model.areas.iter().flat_map(|a| a.nodes.iter()))
            .chain(model.links.iter().flat_map(|l| l.nodes.iter()))
            .chain(model.supports.iter().map(|s| &s.node))
            .chain(model.springs.iter().map(|s| &s.node))
        {
            attached[node_index[id]] = true;
        }

        // The floor element of a semi-rigid level under a point (see `Floors`).
        let floors = Floors::new(shells, simplified_slabs, &groups);
        Ok(Self {
            groups,
            masses,
            cm_plan,
            attached,
            floors,
        })
    }
}

/// The parts of the structure unaffected by a bending modifier, with its carried blocks, kept by a reanalysis
/// from one solve for the next (empty before the first solve and after a change that needs the full set-up).
#[derive(Default)]
pub(crate) struct ReusedStructure {
    /// The last solve's elements, ties and blocks (none before the first solve, and while a solve has them).
    initial: Option<InitialBuild>,
    /// The last solve's diaphragm groups and masses (none before the first solve, and while a solve has them).
    mass: Option<MassBuild>,
    /// The notes making `initial` added, added again by each solve that reuses it (see `with_added_notes`).
    initial_notes: Vec<String>,
    /// The notes making `mass` added, added again by each solve that reuses it (see `with_added_notes`).
    mass_notes: Vec<String>,
    /// The number of blocks before the solve added any (the P-Delta mass springs, appended after them):
    /// `save` cuts the blocks back to it.
    n_blocks: usize,
    /// The last solve had P-Delta from loads, which adds geometric stiffness to every frame and shell (and
    /// their blocks) in place: all of them are made again before the next solve.
    had_geometric_stiffness: bool,
    /// The frames whose modifiers changed since the last solve (by their index in the model).
    pub(crate) changed_frames: HashSet<usize>,
    /// The areas whose modifiers changed since the last solve (by their index in the model).
    pub(crate) changed_areas: HashSet<usize>,
}

impl ReusedStructure {
    /// The elements, ties and blocks for this solve, with the restraints given in the model: the kept ones
    /// made fit for it (see `InitialBuild::refresh`), or new ones on the first solve.
    fn initial(
        &mut self,
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        resources: Resources,
        notes: &mut Vec<String>,
    ) -> Result<(InitialBuild, Restraints), Error> {
        if let Some(mut initial) = self.initial.take() {
            initial.refresh(model, node_index, resources, self);
            let restraints = Restraints::given(model, node_index, &initial.ties)?;
            notes.extend(self.initial_notes.iter().cloned());
            return Ok((initial, restraints));
        }
        let (initial, added) = with_added_notes(notes, |notes| {
            InitialBuild::new(model, node_index, resources, notes)
        });
        let initial = initial?;
        self.initial_notes = added;
        Ok(initial)
    }

    /// The diaphragm groups and masses for this solve: the kept ones as they are (bending modifiers do not
    /// change them), or new ones on the first solve.
    #[allow(clippy::too_many_arguments)]
    fn mass(
        &mut self,
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        shells: &[ShellEl],
        simplified_walls: &[SimplifiedWallEl],
        simplified_slabs: &[SimplifiedSlabEl],
        pd_method: PDeltaMethod,
        notes: &mut Vec<String>,
    ) -> Result<MassBuild, Error> {
        if let Some(mass) = self.mass.take() {
            notes.extend(self.mass_notes.iter().cloned());
            return Ok(mass);
        }
        let (mass, added) = with_added_notes(notes, |notes| {
            MassBuild::new(
                model,
                node_index,
                shells,
                simplified_walls,
                simplified_slabs,
                pd_method,
                notes,
            )
        });
        let mass = mass?;
        self.mass_notes = added;
        Ok(mass)
    }

    /// Keeps a solved structure and its blocks for the next solve.
    pub(crate) fn save(&mut self, structure: Structure<'_>, mut blocks: Vec<Block>) {
        // Remove added mass springs and mark the geometric stiffness to be rebuilt before reuse.
        blocks.truncate(self.n_blocks);
        self.had_geometric_stiffness = structure.pd_method == PDeltaMethod::Loads;
        self.initial = Some(InitialBuild {
            offsets: structure.offsets,
            frames: structure.frames,
            shells: structure.shells,
            simplified_walls: structure.simplified_walls,
            simplified_slabs: structure.simplified_slabs,
            edges: structure.edge_ties,
            wall_springs: structure.wall_joints,
            bodies: structure.bodies,
            ties: structure.ties,
            linear_links: structure.linear_links,
            fixed_order: structure.fixed_order,
            joint_springs: structure.joint_springs,
            blocks,
        });
        self.mass = Some(MassBuild {
            groups: structure.groups,
            masses: structure.masses,
            cm_plan: structure.cm_plan,
            attached: structure.attached,
            floors: structure.floors,
        });
        self.changed_frames.clear();
        self.changed_areas.clear();
    }
}

impl<'m> Structure<'m> {
    /// Builds the structure of `model`, adding the notes the set-up makes to `notes`.
    pub(crate) fn build(
        model: &'m Model,
        options: &crate::RunOptions,
        notes: &mut Vec<String>,
        clock: &mut Clock,
    ) -> Result<(Structure<'m>, Vec<Block>), Error> {
        Self::build_reusing(model, options, notes, clock, None)
    }

    /// [`Structure::build`], with the parts a reanalysis keeps between solves: `reuse` is `None` for an
    /// ordinary run (everything built here), or the reanalysis's kept parts, which this solve takes and uses
    /// (or builds and records on its first solve); `ReusedStructure::save` keeps them again after the solve.
    pub(crate) fn build_reusing(
        model: &'m Model,
        options: &crate::RunOptions,
        notes: &mut Vec<String>,
        clock: &mut Clock,
        mut reuse: Option<&mut ReusedStructure>,
    ) -> Result<(Structure<'m>, Vec<Block>), Error> {
        let resources = options.resources;
        let n_nodes = model.nodes.len();
        let node_index: HashMap<&Id, usize> = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (&n.id, i))
            .collect();

        let (initial, mut restraints) = match reuse.as_deref_mut() {
            Some(cache) => cache.initial(model, &node_index, resources, notes)?,
            None => InitialBuild::new(model, &node_index, resources, notes)?,
        };
        let InitialBuild {
            offsets,
            frames,
            mut shells,
            simplified_walls,
            simplified_slabs,
            edges,
            wall_springs,
            bodies,
            ties,
            linear_links,
            fixed_order,
            joint_springs,
            mut blocks,
        } = initial;
        let elements = Elements {
            frames: &frames,
            shells: &shells,
            simplified_walls: &simplified_walls,
            simplified_slabs: &simplified_slabs,
            edges: &edges,
            walls: &wall_springs,
            links: &linear_links,
            springs: &joint_springs,
        };
        // The block count before this solve adds any (see `ReusedStructure::n_blocks`).
        if let Some(cache) = reuse.as_deref_mut() {
            cache.n_blocks = blocks.len();
        }
        clock.lap("analysis: element stiffness, ties");
        let fiber_links: Vec<super::fibers::FiberLink> = linear_links
            .iter()
            .enumerate()
            .filter_map(|(li, l)| super::fibers::FiberLink::new(model, li, l))
            .collect();
        // With a nonlinear static case, the laws' engaged stiffness counts in the diagonals the automatic
        // restraints are judged by (a DOF only a gap holds is not restrained) and joins the joints it
        // couples in the equations' pattern.
        let laws = (model.load_cases.iter().any(|c| c.nonlinear.is_some())
            || model
                .history_cases
                .iter()
                .any(|c| c.is_nonlinear() || c.is_fast()))
        .then(|| {
            Laws::new(
                model,
                &node_index,
                &elements,
                &fiber_links,
                &restraints.user_restrained,
            )
        })
        .flatten();
        let engaged = laws
            .as_ref()
            .map(|l| l.engaged_blocks(&ties))
            .unwrap_or_default();
        let (mut diag, largest_part) = diagonals(&blocks, n_nodes);
        if !engaged.is_empty() {
            for (a, b) in diag.iter_mut().zip(diagonals(&engaged, n_nodes).0) {
                *a += b;
            }
        }
        let own_part = own_part(n_nodes, &elements);
        restraints.automatic(model, &diag, largest_part, own_part, &ties, notes);
        let mut followers = Followers::new(&shells, &restraints.auto_restrained);
        clock.lap("analysis: restraints");
        let inactive = model.dimension.inactive();
        let pd_method = model
            .p_delta
            .as_ref()
            .map_or(PDeltaMethod::None, |p| p.method);
        let MassBuild {
            groups,
            masses,
            cm_plan,
            attached,
            floors,
        } = match reuse {
            Some(cache) => cache.mass(
                model,
                &node_index,
                &shells,
                &simplified_walls,
                &simplified_slabs,
                pd_method,
                notes,
            )?,
            None => MassBuild::new(
                model,
                &node_index,
                &shells,
                &simplified_walls,
                &simplified_slabs,
                pd_method,
                notes,
            )?,
        };
        let floor = |g: &crate::diaphragm::Level, p: (f64, f64)| floors.at(model, &groups, g, p);
        let element_index: HashMap<&Id, usize> = model
            .frames
            .iter()
            .enumerate()
            .map(|(i, e)| (&e.id, i))
            .collect();
        let area_index: HashMap<&Id, usize> = model
            .areas
            .iter()
            .enumerate()
            .map(|(i, a)| (&a.id, i))
            .collect();
        clock.lap("analysis: masses");

        // An automatic restraint holds a DOF only if no load reaches it in any case: a loaded DOF that almost
        // nothing holds (members released at both ends, Membrane floors) keeps its equation and is solved as it
        // stands, instead of being a hidden support or refusing the run.
        let mut loaded_free: Vec<(usize, Id, f64)> = Vec::new();
        if restraints.auto_restrained.contains(&true) {
            let none = vec![true; n_nodes * NDF];
            let no_map = DofMap::new(n_nodes, &none, &[]);
            let not_restrained = vec![false; n_nodes * NDF];
            let placeholder_periods: Vec<(f64, [f64; 6])> = vec![(1.0, [1.0; 6]); 3];
            let cx = LoadContext {
                model,
                elems: &frames,
                shells: &shells,
                simplified_walls: &simplified_walls,
                simplified_slabs: &simplified_slabs,
                node_index: &node_index,
                element_index: &element_index,
                area_index: &area_index,
                inactive,
                ties: &ties,
                map: &no_map,
                auto_restrained: &not_restrained,
                groups: &groups,
                masses: &masses,
                attached: &attached,
                floor: &floor,
                // Which directions a load reaches does not depend on the period's value: a placeholder lets a
                // seismic case that takes its period from the modes be made here too.
                periods: &placeholder_periods,
                modes: None,
            };
            let mut worst: HashMap<usize, (Id, f64)> = HashMap::new();
            let p_delta_load = model.p_delta_load();
            // A Ritz case's starting load patterns too: their loads are made like a load case's.
            let ritz_starts = model
                .modal_cases()
                .iter()
                .filter(|mc| mc.kind == ModalType::Ritz)
                .flat_map(|mc| mc.starts.iter().filter_map(|st| st.loads.as_deref()));
            let staged = model
                .stage_loads()
                .map(|a| {
                    let mut c = a.loads.clone();
                    c.node_loads.extend_from_slice(&a.joints);
                    c.self_weight = a.self_weight;
                    c
                })
                .collect::<Vec<_>>();
            for case in model
                .load_cases
                .iter()
                .chain(&staged)
                .chain(p_delta_load.iter())
                .chain(ritz_starts)
            {
                // A case that cannot be made at all is reported at its turn.
                let Ok((loaded, _)) = case_loads(&cx, case, None, &mut Vec::new()) else {
                    continue;
                };
                let f = carried_forces(&frames, &ties, &loaded, n_nodes).total;
                let largest = f.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                for (k, v) in f.iter().enumerate() {
                    if restraints.auto_restrained[k] && v.abs() > LOADED_FREE * largest {
                        let w = worst.entry(k).or_insert((case.id.clone(), 0.0));
                        if v.abs() > w.1.abs() {
                            *w = (case.id.clone(), *v);
                        }
                    }
                }
            }
            for (&k, (case, v)) in &worst {
                restraints.restrained[k] = false;
                restraints.auto_restrained[k] = false;
                loaded_free.push((k, case.clone(), *v));
            }
            if !loaded_free.is_empty() {
                loaded_free.sort_by_key(|x| x.0);
                // The Membrane elements at such a joint give it their vanishing plate stiffness (the share an
                // edge tie keeps, `edge::MEMBRANE_BENDING` of a Shell-Thin element's), so that it moves as far as
                // that stiffness lets it, not as far as a tiny stiffness put in.
                let at_joint: std::collections::HashSet<usize> =
                    loaded_free.iter().map(|x| x.0 / NDF).collect();
                plate_at(&at_joint, &mut shells, &mut blocks, frames.len(), &ties);
                followers = Followers::new(&shells, &restraints.auto_restrained);
                let listed: Vec<String> = loaded_free
                    .iter()
                    .take(20)
                    .map(|(k, case, v)| {
                        format!(
                            "{} {} ({case}: {v:.4})",
                            model.nodes[k / NDF].id,
                            DOF_NAMES[k % NDF].to_uppercase()
                        )
                    })
                    .collect();
                let more = loaded_free.len().saturating_sub(20);
                notes.push(format!(
                    "Warning: {} joint direction(s) carry load but are held by almost nothing there (members \
                     released at both ends, Membrane floors); they are solved as they stand, and their \
                     displacements are not real deflections: {}{}. Hold them (a column, a member without \
                     releases, a floor that bends) or move the load",
                    loaded_free.len(),
                    listed.join(", "),
                    if more > 0 { format!(" and {more} more") } else { String::new() }
                ));
            }
        }

        // A joint's rotations can have a free direction that no single global axis shows: every member released
        // for moment there, one keeping its torsion about a skewed axis, so RX and RY each get some stiffness and
        // their mix none. Where Membrane elements meet such a joint, they give it their vanishing plate stiffness
        // (as at a loaded joint), which is what holds it; elsewhere the factorization
        // finds the direction and the unstable-structure rule applies.
        {
            let membrane: Vec<bool> = {
                let mut at = vec![false; n_nodes];
                for sh in &shells {
                    if sh.shell.membrane_plate_global().is_some() {
                        for &n in &sh.nodes {
                            at[n] = true;
                        }
                    }
                }
                at
            };
            let mut rot: HashMap<usize, [f64; 9]> = HashMap::new();
            for blk in &blocks {
                let size = blk.size();
                for a in 0..size {
                    let da = blk.dof(a);
                    let (na, ra) = (da / NDF, da % NDF);
                    if ra < 3 || !membrane[na] {
                        continue;
                    }
                    for b in 0..size {
                        let db = blk.dof(b);
                        if db / NDF == na && db % NDF >= 3 {
                            rot.entry(na).or_insert([0.0; 9])[(ra - 3) * 3 + db % NDF - 3] +=
                                blk.k[a * size + b];
                        }
                    }
                }
            }
            let mut free_turn: std::collections::HashSet<usize> = std::collections::HashSet::new();
            for (&n, k) in &rot {
                let own: Vec<usize> = (0..3)
                    .filter(|&r| {
                        ties.own[n * NDF + 3 + r] && !restraints.restrained[n * NDF + 3 + r]
                    })
                    .collect();
                if own.len() < 2 {
                    continue;
                }
                let m = own.len();
                let sub: Vec<f64> = own
                    .iter()
                    .flat_map(|&r| own.iter().map(move |&c| k[r * 3 + c]))
                    .collect();
                let scale = restraints.own_scale(n * NDF + 3);
                let (values, _) = crate::eigen::jacobi(&sub, m);
                let lowest = values.iter().cloned().fold(f64::INFINITY, f64::min);
                if scale > 0.0 && lowest <= ZERO_STIFFNESS * scale {
                    free_turn.insert(n);
                }
            }
            if !free_turn.is_empty() {
                plate_at(&free_turn, &mut shells, &mut blocks, frames.len(), &ties);
                followers = Followers::new(&shells, &restraints.auto_restrained);
                let mut ids: Vec<String> = free_turn
                    .iter()
                    .map(|&n| model.nodes[n].id.to_string())
                    .collect();
                ids.sort();
                let more = ids.len().saturating_sub(20);
                ids.truncate(20);
                notes.push(format!(
                    "Joints where every member is released for moment and only Membrane floors hold a rotation: \
                     held by the floors' vanishing plate stiffness: {}{}",
                    ids.join(", "),
                    if more > 0 { format!(" and {more} more") } else { String::new() }
                ));
            }
        }

        // The exterior damping block spans the internal hinge nodes.
        let mut engaged = engaged;
        for (ids, k) in &model.hinge_damping_blocks {
            let nodes = ids.each_ref().map(|id| node_index[id]);
            engaged.push(Block::carried(&nodes, k.clone(), &ties));
        }
        let map = numbering::number(
            model,
            &restraints.restrained,
            &ties,
            &blocks,
            &engaged,
            options,
            clock,
        );
        Ok((
            Structure {
                model,
                resources,
                log: options.log.clone(),
                node_index,
                offsets,
                frames,
                shells,
                simplified_walls,
                simplified_slabs,
                edge_ties: edges,
                wall_joints: wall_springs,
                bodies,
                ties,
                linear_links,
                fiber_links,
                fixed_order,
                restraints,
                joint_springs,
                laws,
                followers,
                pd_method,
                groups,
                masses,
                cm_plan,
                attached,
                floors,
                element_index,
                area_index,
                loaded_free,
                map,
                // Filled by the run's set-up (`crate::recovery::stations`).
                stations: Vec::new(),
            },
            blocks,
        ))
    }
}
