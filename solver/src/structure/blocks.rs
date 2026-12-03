//! Element stiffness blocks over whole joints, and their assembly.

use super::element::{Element, Elements, Group, Order};
use crate::dof::{DofMap, NDF};
use crate::numerics::resources::Resources;
use crate::rigid::Ties;
use crate::sparse::SymMatrix;

/// A stiffness matrix over whole nodes (6 DOFs each), already carried over to the nodes' carriers
/// (rigid-body and diaphragm masters), so it assembles straight into the equations.
pub(crate) struct Block {
    /// Carrier node of each group of 6 rows.
    pub(crate) nodes: Vec<usize>,
    /// Row-major, 6n x 6n.
    pub(crate) k: Vec<f64>,
}

impl Block {
    pub(crate) fn carried(nodes: &[usize], k: Vec<f64>, ties: &Ties) -> Block {
        let (nodes, k) = ties.carry(nodes, k);
        Block { nodes, k }
    }

    pub(crate) fn size(&self) -> usize {
        NDF * self.nodes.len()
    }

    /// DOF index (carrier node * 6 + d) of row or column `a`.
    pub(crate) fn dof(&self, a: usize) -> usize {
        self.nodes[a / NDF] * NDF + a % NDF
    }
}

/// Adds the blocks' stiffness to a matrix numbered by `map`.
pub(crate) fn assemble(blocks: &[Block], map: &DofMap, k: &mut SymMatrix) {
    for blk in blocks {
        let size = blk.size();
        for a in 0..size {
            let Some(ea) = map.eq[blk.dof(a)] else {
                continue;
            };
            for b in 0..size {
                let Some(eb) = map.eq[blk.dof(b)] else {
                    continue;
                };
                // The matrix stores one triangle: (ea, eb) stands for (eb, ea) too, so each pair of
                // distinct equations is added once. Entries that land on the same equation
                // (members inside a rigid body) are all added.
                let v = blk.k[a * size + b];
                if ea <= eb && v != 0.0 {
                    k.add(ea, eb, v);
                }
            }
        }
    }
}

/// The stiffness blocks of the structure on carrier (master) DOFs, in the assembly order: frames, shells,
/// edge ties, frame-to-wall joints, the linear links' springs, then the joints' springs.
pub(crate) fn carried_blocks(elements: &Elements, ties: &Ties, resources: Resources) -> Vec<Block> {
    let mut blocks = Vec::new();
    elements.groups(Order::Assembly, &[], |group| {
        append_blocks(&mut blocks, group, ties, resources)
    });
    blocks
}

pub(super) fn carried_element<E: Element>(el: &E, ties: &Ties) -> Block {
    Block::carried(
        el.joints(),
        el.stiffness()
            .expect("a frame or shell has stiffness")
            .into_owned(),
        ties,
    )
}

pub(crate) fn append_blocks(
    blocks: &mut Vec<Block>,
    group: Group<'_>,
    ties: &Ties,
    resources: Resources,
) {
    match group {
        Group::Frames(frames) => blocks.extend(frames.iter().map(|el| carried_element(el, ties))),
        Group::Shells(shells) => {
            blocks.extend(resources.map(shells, |sh| carried_element(sh, ties)))
        }
        group => group.each(|el| {
            if let Some((nodes, k)) = el.matrix() {
                blocks.push(Block::carried(nodes, k.into_owned(), ties));
            }
        }),
    }
}
