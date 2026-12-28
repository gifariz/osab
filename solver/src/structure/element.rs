//! The `Element` trait and the visit of every element in a fixed order.
//!
//! Assembly, the size of each DOF's own stiffness and the recovery of forces all walk the elements
//! through `Structure::each` (or `Elements::groups`), kind by kind, in one of two orders (`Order`).
//! The order decides the order of the floating-point sums: a new kind keeps the order of the existing
//! kinds unchanged, so today's results stay identical bit for bit. A group hands over its whole typed
//! slice, so a phase can map the shells in parallel or zip the frames with their fixed-end forces.
//! docs/EXTENDING.md, section 2, lists every place a new kind of element touches.

use std::borrow::Cow;

use super::frame_el::Elem;
use super::hidden::{EdgeTie, WallJoint};
use super::shell_el::ShellEl;
use super::simplified_slab_el::SimplifiedSlabEl;
use super::simplified_wall_el::SimplifiedWallEl;
use super::springs::JointSprings;
use super::Structure;
use crate::dof::NDF;
use crate::elements::{frame::Hinges, LocalLoad};
use crate::links::LinearLink;
use crate::model::Model;

/// One element of the structure, as assembly and recovery see it.
///
/// An implementer provides its joints, its stiffness over those joints and its forces from the
/// joints' displacements. The matrix is on the element's own joints, in global axes: the caller
/// carries it over to the rigid-body and diaphragm masters afterwards (`blocks::Block::carried`).
/// Each kind returns its forces in the form recovery uses, including a frame's local end
/// displacements and hinge state. The trait is private to the crate, so it can change with the
/// solver.
pub(crate) trait Element {
    /// What the forces need besides the displacements (a frame: its fixed-end forces and loads).
    type Input<'a>;
    /// The forces in the form recovery keeps them.
    type Forces;

    /// The element's joints (indices into the model's joints), in the order of the matrix's rows.
    fn joints(&self) -> &[usize];
    /// The stiffness in global axes, row-major, 6n x 6n for n joints; `None` when it adds none.
    /// Borrowed where the element keeps it, so assembly does not copy it.
    fn stiffness(&self) -> Option<Cow<'_, [f64]>>;
    /// The forces from `u`, the displacements of every joint of the structure (6 per joint).
    fn joint_forces(&self, u: &[f64], input: Self::Input<'_>) -> Self::Forces {
        self.forces_at(&gather(self.joints(), u), input)
    }
    /// Forces from displacements already gathered in local joint order, global axes.
    fn forces_at(&self, u: &[f64], input: Self::Input<'_>) -> Self::Forces;
    /// The element's name in messages; `index` is its place in its own list of the model.
    fn name(&self, _model: &Model, _index: usize) -> String {
        LINK_OR_SPRING.to_string()
    }
}

/// Joint displacements in the order of an element's stiffness rows.
pub(crate) fn gather(joints: &[usize], u: &[f64]) -> Vec<f64> {
    joints
        .iter()
        .flat_map(|&n| &u[n * NDF..(n + 1) * NDF])
        .copied()
        .collect()
}

fn k_u(k: &[f64], local_u: &[f64]) -> Vec<f64> {
    let size = local_u.len();
    (0..size)
        .map(|a| (0..size).map(|b| k[a * size + b] * local_u[b]).sum::<f64>())
        .collect()
}

impl Element for Elem {
    type Input<'a> = (&'a [f64; 12], &'a [LocalLoad]);
    type Forces = ([f64; 12], [f64; 12], Hinges);
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        Some(Cow::Borrowed(self.k_global.as_flattened()))
    }
    fn forces_at(&self, u: &[f64], (fixed, loads): Self::Input<'_>) -> Self::Forces {
        self.end_forces_at(u.try_into().expect("two joints"), fixed, loads)
    }
    fn name(&self, model: &Model, index: usize) -> String {
        format!("frame {}", model.frames[index].id)
    }
}

impl Element for ShellEl {
    type Input<'a> = ();
    type Forces = Vec<f64>;
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        Some(Cow::Borrowed(&self.k_global))
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Vec<f64> {
        k_u(&self.k_global, u)
    }
    fn name(&self, model: &Model, _index: usize) -> String {
        format!("area {}", model.areas[self.area].id)
    }
}

impl Element for SimplifiedWallEl {
    type Input<'a> = ();
    type Forces = Vec<f64>;
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        Some(Cow::Borrowed(&self.k_global))
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Vec<f64> {
        k_u(&self.k_global, u)
    }
    fn name(&self, model: &Model, _index: usize) -> String {
        format!("area {}", model.areas[self.area].id)
    }
}

impl Element for SimplifiedSlabEl {
    type Input<'a> = ();
    type Forces = Vec<f64>;
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        Some(Cow::Borrowed(&self.k_global))
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Vec<f64> {
        k_u(&self.k_global, u)
    }
    fn name(&self, model: &Model, _index: usize) -> String {
        format!("area {}", model.areas[self.area].id)
    }
}

impl Element for EdgeTie {
    type Input<'a> = ();
    type Forces = Vec<f64>;
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        Some(Cow::Borrowed(&self.k))
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Vec<f64> {
        k_u(&self.k, u)
    }
    fn name(&self, model: &Model, index: usize) -> String {
        let constraint = &model.edge_constraints[index];
        format!(
            "the tie of joint {} to an edge of area {}",
            constraint.node, constraint.area
        )
    }
}

impl Element for WallJoint {
    type Input<'a> = ();
    type Forces = Vec<f64>;
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        Some(Cow::Borrowed(&self.k))
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Vec<f64> {
        k_u(&self.k, u)
    }
    fn name(&self, model: &Model, _: usize) -> String {
        format!(
            "the frame-to-wall joint of area {}",
            model.areas[self.area].id
        )
    }
}

/// The name of an element without one of its own (links and springs).
const LINK_OR_SPRING: &str = "a link or a spring";

impl Element for LinearLink {
    type Input<'a> = ();
    type Forces = Vec<f64>;
    fn joints(&self) -> &[usize] {
        &self.nodes
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        self.stiffness().map(Cow::Owned)
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Vec<f64> {
        self.end_forces_at(u.try_into().expect("two joints"), &[None; 6])
    }
}

/// The springs at one joint, as an element: its own springs and the line and area springs lumped there.
#[derive(Clone, Copy)]
pub(crate) struct JointSpring<'a> {
    /// The joint.
    node: usize,
    /// The springs of every joint.
    springs: &'a JointSprings,
}

impl JointSprings {
    /// The springs at joint `node`, as an element.
    pub(crate) fn at(&self, node: usize) -> JointSpring<'_> {
        JointSpring {
            node,
            springs: self,
        }
    }
}

impl Element for JointSpring<'_> {
    type Input<'a> = ();
    type Forces = [f64; NDF];
    fn joints(&self) -> &[usize] {
        std::slice::from_ref(&self.node)
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        let n = self.node;
        let springs = self.springs;
        let mut flat = vec![0.0; NDF * NDF];
        for row in 0..NDF {
            for col in 0..NDF {
                flat[row * NDF + col] = springs.spread[n][row][col];
            }
            flat[row * NDF + row] += springs.spring[n][row];
        }
        Some(Cow::Owned(flat))
    }
    /// Force the spring applies to the structure.
    fn joint_forces(&self, u: &[f64], input: Self::Input<'_>) -> Self::Forces {
        self.forces_at(&u[self.node * NDF..(self.node + 1) * NDF], input)
    }
    fn forces_at(&self, u: &[f64], (): ()) -> Self::Forces {
        let n = self.node;
        let mut f = [0.0; 6];
        for d in 0..NDF {
            f[d] = -self.springs.spring[n][d] * u[d]
                - (0..NDF)
                    .map(|c| self.springs.spread[n][d][c] * u[c])
                    .sum::<f64>();
        }
        f
    }
}

/// One diagonal spring added by P-Delta from mass.
#[derive(Clone, Copy)]
pub(crate) struct Added<'a> {
    /// The joint.
    pub(crate) node: usize,
    /// The added diagonal stiffness of every joint, 6 per joint.
    pub(crate) mass_springs: &'a [[f64; NDF]],
}

impl Element for Added<'_> {
    type Input<'a> = usize;
    type Forces = f64;
    fn joints(&self) -> &[usize] {
        std::slice::from_ref(&self.node)
    }
    fn stiffness(&self) -> Option<Cow<'_, [f64]>> {
        let n = self.node;
        let mass_springs = self.mass_springs;
        let mut flat = vec![0.0; NDF * NDF];
        for d in 0..NDF {
            flat[d * NDF + d] = mass_springs[n][d];
        }
        Some(Cow::Owned(flat))
    }
    /// The force in direction `d`, read as the joint reaction is accumulated.
    fn joint_forces(&self, u: &[f64], input: Self::Input<'_>) -> Self::Forces {
        self.forces_at(&u[self.node * NDF..(self.node + 1) * NDF], input)
    }
    fn forces_at(&self, u: &[f64], d: usize) -> f64 {
        self.mass_springs[self.node][d] * u[d]
    }
}

/// The two orders of the element kinds. They differ only in where the edge ties and the
/// frame-to-wall joints come; each is kept as it is so the sums stay identical bit for bit.
#[derive(Clone, Copy)]
pub(crate) enum Order {
    /// The order of the stiffness blocks: frames, shells, edge ties, frame-to-wall joints, links,
    /// joint springs, added springs.
    Assembly,
    /// The order of the force sums in recovery: as `Assembly` with the frame-to-wall joints before
    /// the edge ties.
    Sums,
}

/// One element of any kind; a list element carries its index in its own list.
#[derive(Clone, Copy)]
pub(crate) enum ElementRef<'a> {
    Frame(usize, &'a Elem),
    Shell(usize, &'a ShellEl),
    SimplifiedWall(usize, &'a SimplifiedWallEl),
    SimplifiedSlab(usize, &'a SimplifiedSlabEl),
    EdgeTie(usize, &'a EdgeTie),
    WallJoint(usize, &'a WallJoint),
    Link(usize, &'a LinearLink),
    JointSpring(JointSpring<'a>),
    Added(Added<'a>),
}

/// An element's joints and its stiffness over them.
type JointMatrix<'a> = (&'a [usize], Cow<'a, [f64]>);

impl ElementRef<'_> {
    /// The element's joints and stiffness, or `None` when it adds no stiffness.
    pub(crate) fn matrix(&self) -> Option<JointMatrix<'_>> {
        fn matrix<E: Element>(el: &E) -> Option<JointMatrix<'_>> {
            let k = el.stiffness()?;
            Some((el.joints(), k))
        }
        match self {
            Self::Frame(_, el) => matrix(*el),
            Self::Shell(_, el) => matrix(*el),
            Self::SimplifiedWall(_, el) => matrix(*el),
            Self::SimplifiedSlab(_, el) => matrix(*el),
            Self::EdgeTie(_, el) => matrix(*el),
            Self::WallJoint(_, el) => matrix(*el),
            Self::Link(_, el) => matrix(*el),
            Self::JointSpring(el) => matrix(el),
            Self::Added(el) => matrix(el),
        }
    }
}

/// All the elements of one kind, as one slice (the joint springs and the added springs: every joint,
/// of which `Group::each` visits only those with a spring).
#[derive(Clone, Copy)]
pub(crate) enum Group<'a> {
    Frames(&'a [Elem]),
    Shells(&'a [ShellEl]),
    SimplifiedWalls(&'a [SimplifiedWallEl]),
    SimplifiedSlabs(&'a [SimplifiedSlabEl]),
    EdgeTies(&'a [EdgeTie]),
    WallJoints(&'a [WallJoint]),
    Links(&'a [LinearLink]),
    JointSprings(&'a JointSprings),
    Added(&'a [[f64; NDF]]),
}

impl<'a> Group<'a> {
    /// Visit the group's elements in their list's order.
    pub(crate) fn each(self, mut visit: impl FnMut(ElementRef<'a>)) {
        match self {
            Self::Frames(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::Frame(i, el));
                }
            }
            Self::Shells(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::Shell(i, el));
                }
            }
            Self::SimplifiedWalls(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::SimplifiedWall(i, el));
                }
            }
            Self::SimplifiedSlabs(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::SimplifiedSlab(i, el));
                }
            }
            Self::EdgeTies(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::EdgeTie(i, el));
                }
            }
            Self::WallJoints(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::WallJoint(i, el));
                }
            }
            Self::Links(els) => {
                for (i, el) in els.iter().enumerate() {
                    visit(ElementRef::Link(i, el));
                }
            }
            Self::JointSprings(springs) => {
                for n in (0..springs.spring.len()).filter(|&n| {
                    springs.spring[n].iter().any(|k| *k > 0.0) || springs.has_spread[n]
                }) {
                    visit(ElementRef::JointSpring(springs.at(n)));
                }
            }
            Self::Added(mass_springs) => {
                for n in
                    (0..mass_springs.len()).filter(|&n| mass_springs[n].iter().any(|k| *k != 0.0))
                {
                    visit(ElementRef::Added(Added {
                        node: n,
                        mass_springs,
                    }));
                }
            }
        }
    }
}

/// The structure's element lists, borrowed (`Structure::elements`).
pub(crate) struct Elements<'a> {
    /// One element per frame.
    pub(crate) frames: &'a [Elem],
    /// Shell elements (all areas when `wall_element` is `shell`, floors only when `simplified`).
    pub(crate) shells: &'a [ShellEl],
    /// Simplified wall elements (wall areas when `wall_element` is `simplified`; empty otherwise).
    pub(crate) simplified_walls: &'a [SimplifiedWallEl],
    /// Simplified slab elements (floor areas when `slab_element` is `simplified`; empty otherwise).
    pub(crate) simplified_slabs: &'a [SimplifiedSlabEl],
    /// The joints tied to an area's edge.
    pub(crate) edges: &'a [EdgeTie],
    /// The rotational springs at the wall corners frames meet.
    pub(crate) walls: &'a [WallJoint],
    /// The linear links.
    pub(crate) links: &'a [LinearLink],
    /// The springs at each joint.
    pub(crate) springs: &'a JointSprings,
}

impl<'a> Elements<'a> {
    /// Visit the groups in `order`; `added` holds the springs P-Delta adds from mass (empty for none).
    pub(crate) fn groups(
        &self,
        order: Order,
        added: &'a [[f64; NDF]],
        mut visit: impl FnMut(Group<'a>),
    ) {
        visit(Group::Frames(self.frames));
        visit(Group::Shells(self.shells));
        visit(Group::SimplifiedWalls(self.simplified_walls));
        visit(Group::SimplifiedSlabs(self.simplified_slabs));
        match order {
            Order::Assembly => {
                visit(Group::EdgeTies(self.edges));
                visit(Group::WallJoints(self.walls));
            }
            Order::Sums => {
                visit(Group::WallJoints(self.walls));
                visit(Group::EdgeTies(self.edges));
            }
        }
        visit(Group::Links(self.links));
        visit(Group::JointSprings(self.springs));
        visit(Group::Added(added));
    }
}

impl Structure<'_> {
    /// The element lists, borrowed.
    pub(crate) fn elements(&self) -> Elements<'_> {
        Elements {
            frames: &self.frames,
            shells: &self.shells,
            simplified_walls: &self.simplified_walls,
            simplified_slabs: &self.simplified_slabs,
            edges: &self.edge_ties,
            walls: &self.wall_joints,
            links: &self.linear_links,
            springs: &self.joint_springs,
        }
    }
    /// Visit every element in `order`, group by group: `include` decides per group (a cut may skip
    /// whole groups it does not cross), `visit` gets each element of an included group.
    #[cfg(test)]
    pub(crate) fn each<'a>(
        &'a self,
        order: Order,
        added: &'a [[f64; NDF]],
        include: impl Fn(Group<'a>) -> bool,
        mut visit: impl FnMut(ElementRef<'a>),
    ) {
        self.elements().groups(order, added, |group| {
            if include(group) {
                group.each(&mut visit);
            }
        });
    }
    /// The name of stiffness block `b` for a message, counted in the assembly order (frames, shells,
    /// simplified walls, edge ties, frame-to-wall joints; any later block is a link or a spring).
    pub(crate) fn block_name(&self, b: usize) -> String {
        let model = self.model;
        let block_counts = [
            self.frames.len(),
            self.shells.len(),
            self.simplified_walls.len(),
            self.simplified_slabs.len(),
            self.edge_ties.len(),
            self.wall_joints.len(),
        ];
        let [frames, areas, swalls, sslabs, ties, joints] = block_counts;
        if b < frames {
            self.frames[b].name(model, b)
        } else if b < frames + areas {
            let i = b - frames;
            self.shells[i].name(model, i)
        } else if b < frames + areas + swalls {
            let i = b - frames - areas;
            self.simplified_walls[i].name(model, i)
        } else if b < frames + areas + swalls + sslabs {
            let i = b - frames - areas - swalls;
            self.simplified_slabs[i].name(model, i)
        } else if b < frames + areas + swalls + sslabs + ties {
            let i = b - frames - areas - swalls - sslabs;
            self.edge_ties[i].name(model, i)
        } else if b < frames + areas + swalls + sslabs + ties + joints {
            let i = b - frames - areas - swalls - sslabs - ties;
            self.wall_joints[i].name(model, i)
        } else {
            LINK_OR_SPRING.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembly_and_sums_visit_the_seven_kinds_in_order() {
        // The tied edge marks both its wall corners as framed, giving one wall joint at each.
        let model = Model::from_json(r#"{
            "materials": [{"id": "m", "E": 200e6, "nu": 0.3}],
            "sections": [{"id": "s", "A": 0.01, "I22": 5e-5, "I33": 2e-4, "J": 1e-5}],
            "area_sections": [{"id": "W", "type": "shell-thin", "material": "m", "thickness": 0.2}],
            "nodes": [{"id": "1"}, {"id": "2", "x": 2}, {"id": "3", "x": 2, "z": 2},
                      {"id": "4", "z": 2}, {"id": "5", "x": 1, "z": 2}, {"id": "6", "x": 1, "y": 2, "z": 2}],
            "frames": [{"id":"B", "type":"frame", "nodes":["5","6"], "material":"m", "section":"s"}],
            "areas": [{"id": "W1", "nodes": ["1","2","3","4"], "section": "W"}],
            "edge_constraints": [{"area": "W1", "edge": ["3","4"], "node": "5"}],
            "link_properties": [{"id": "K", "stiffness": {"U1": 100}}],
            "links": [{"id": "L", "type": "linear", "nodes": ["1","6"], "property": "K"}],
            "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
            "springs": [{"node": "6", "uz": 50}],
            "load_cases": [{"id": "P", "node_loads": [{"node": "6", "fz": -1}]}]
        }"#).unwrap();
        let (structure, _) = Structure::build(
            &model,
            &Default::default(),
            &mut Vec::new(),
            &mut crate::timing::Clock::new(),
        )
        .unwrap();
        // Added blocks arrive after the structure is built.
        let mut added = vec![[0.0; NDF]; model.nodes.len()];
        added[5][0] = -25.0;
        let visit = |order| {
            let mut entries = Vec::new();
            structure.each(
                order,
                &added,
                |_| true,
                |el| {
                    entries.push(match el {
                        ElementRef::Frame(i, _) => ("frame", i),
                        ElementRef::Shell(i, _) => ("shell", i),
                        ElementRef::SimplifiedWall(i, _) => ("simplified_wall", i),
                        ElementRef::SimplifiedSlab(i, _) => ("simplified_slab", i),
                        ElementRef::EdgeTie(i, _) => ("tie", i),
                        ElementRef::WallJoint(i, _) => ("wall", i),
                        ElementRef::Link(i, _) => ("link", i),
                        ElementRef::JointSpring(s) => ("joint", s.node),
                        ElementRef::Added(s) => ("added", s.node),
                    })
                },
            );
            entries
        };
        assert_eq!(
            visit(Order::Assembly),
            [
                ("frame", 0),
                ("shell", 0),
                ("tie", 0),
                ("wall", 0),
                ("wall", 1),
                ("link", 0),
                ("joint", 5),
                ("added", 5)
            ]
        );
        assert_eq!(
            visit(Order::Sums),
            [
                ("frame", 0),
                ("shell", 0),
                ("wall", 0),
                ("wall", 1),
                ("tie", 0),
                ("link", 0),
                ("joint", 5),
                ("added", 5)
            ]
        );
    }
}
