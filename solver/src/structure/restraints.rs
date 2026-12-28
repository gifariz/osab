//! Restraints: supports, the DOFs a plane model leaves out, and the DOFs nothing stiffens (restrained
//! automatically).

use std::collections::HashMap;

use super::element::{Elements, Group, Order};
use crate::dof::NDF;
use crate::model::{Id, Model, DOF_NAMES};
use crate::rigid::Ties;
use crate::structure::blocks::Block;
use crate::timing;
use crate::Error;

/// A free DOF gets no stiffness from any element (e.g. rotations at truss-only nodes) and is restrained
/// automatically when its stiffness diagonal is below this fraction of the largest stiffness a single
/// element gives its joint in the same kind of direction (the three translations, or the three
/// rotations). The measure is the joint's own elements, never the model's largest diagonal: a very
/// stiff member elsewhere must not make a connected joint count as free.
pub(crate) const ZERO_STIFFNESS: f64 = 1e-12;

/// Which DOFs are held, and why. Slaves (tied DOFs) have no equations either (see `Ties::own`).
pub(crate) struct Restraints {
    /// Every DOF held: by a support, by a plane model, or automatically.
    pub(crate) restrained: Vec<bool>,
    /// The DOFs the supports hold.
    pub(crate) user_restrained: Vec<bool>,
    /// The joints with a support.
    pub(crate) supported: Vec<bool>,
    /// The DOFs restrained automatically (no element gives them stiffness).
    pub(crate) auto_restrained: Vec<bool>,
    /// The largest part one element gives each DOF's diagonal, carried (see [`diagonals`]) and before
    /// carrying (see [`own_part`]): what [`Restraints::own_scale`] reads.
    largest_part: Vec<f64>,
    own_part: Vec<f64>,
}

impl Restraints {
    /// The supports and the DOFs a plane model leaves out; nothing restrained automatically yet.
    pub(crate) fn given(
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        ties: &Ties,
    ) -> Result<Restraints, Error> {
        let n_nodes = model.nodes.len();
        // Restraints: supports, plane-frame DOFs, then DOFs nothing stiffens. Slaves have no equations.
        let mut restrained = vec![false; n_nodes * NDF];
        let mut user_restrained = vec![false; n_nodes * NDF];
        let mut supported = vec![false; n_nodes];
        for s in &model.supports {
            let n = node_index[&s.node];
            supported[n] = true;
            for (d, r) in s.restraints()?.iter().enumerate() {
                if *r {
                    restrained[n * NDF + d] = true;
                    user_restrained[n * NDF + d] = true;
                }
            }
        }
        // A plane frame (2D) or plane grid holds the DOFs it leaves out at every node; tied DOFs follow
        // their master's zero motion there.
        let inactive = model.dimension.inactive();
        for n in 0..n_nodes {
            for &d in inactive {
                restrained[n * NDF + d] |= ties.own[n * NDF + d];
            }
        }
        Ok(Restraints {
            restrained,
            user_restrained,
            supported,
            auto_restrained: vec![false; n_nodes * NDF],
            largest_part: Vec::new(),
            own_part: Vec::new(),
        })
    }

    /// Restrains the free DOFs nothing stiffens, judged by the stiffness diagonals `diag` against the
    /// joints' own parts (from [`diagonals`] and [`own_part`]), and notes them.
    pub(crate) fn automatic(
        &mut self,
        model: &Model,
        diag: &[f64],
        largest_part: Vec<f64>,
        own_part: Vec<f64>,
        ties: &Ties,
        notes: &mut Vec<String>,
    ) {
        let n_nodes = model.nodes.len();
        self.largest_part = largest_part;
        self.own_part = own_part;
        timing::note(|| {
            let max_diag = diag.iter().cloned().fold(0.0, f64::max);
            let Some(at) = diag.iter().position(|v| *v == max_diag) else {
                return "no stiffness diagonals".into();
            };
            format!(
                "largest stiffness diagonal {:.6e} at {}:{}; free DOFs: below {:.0e} of the joint's own",
                max_diag,
                model.nodes[at / NDF].id,
                DOF_NAMES[at % NDF],
                ZERO_STIFFNESS
            )
        });
        let mut auto_list = Vec::new();
        for k in 0..n_nodes * NDF {
            if !self.restrained[k] && ties.own[k] && diag[k] <= ZERO_STIFFNESS * self.own_scale(k) {
                self.restrained[k] = true;
                self.auto_restrained[k] = true;
                auto_list.push(format!(
                    "{}:{}",
                    model.nodes[k / NDF].id,
                    DOF_NAMES[k % NDF]
                ));
            }
        }
        if !auto_list.is_empty() {
            notes.push(format!(
                "Restrained automatically (no element gives these DOFs stiffness): {}",
                auto_list.join(", ")
            ));
        }
    }

    /// What a DOF's diagonal is judged against: the largest part among its joint's three translations,
    /// or three rotations, carried or before carrying (so a diaphragm joint is judged as the same joint
    /// outside a diaphragm; at a joint that keeps all its DOFs the two are the same).
    pub(crate) fn own_scale(&self, k: usize) -> f64 {
        own_scale_of(&self.largest_part, &self.own_part, k)
    }
}

/// [`Restraints::own_scale`] from explicit carried and uncarried part lists (also used per stage).
pub(crate) fn own_scale_of(largest_part: &[f64], own_part: &[f64], k: usize) -> f64 {
    let first = k - k % 3;
    largest_part[first..first + 3]
        .iter()
        .chain(&own_part[first..first + 3])
        .cloned()
        .fold(0.0, f64::max)
}

/// The stiffness diagonal of each DOF, and the largest part of it one block gives.
pub(crate) fn diagonals(blocks: &[Block], n_nodes: usize) -> (Vec<f64>, Vec<f64>) {
    diagonals_of(blocks, n_nodes)
}

/// [`diagonals`] over any sequence of blocks (e.g. a stage's present blocks without copying).
pub(crate) fn diagonals_of<'a>(
    blocks: impl IntoIterator<Item = &'a Block>,
    n_nodes: usize,
) -> (Vec<f64>, Vec<f64>) {
    // Each DOF's stiffness diagonal, and the largest part of it that one element gives (several rows of
    // an element can share a carrier DOF, so an element's part is summed first).
    let mut diag = vec![0.0f64; n_nodes * NDF];
    let mut largest_part = vec![0.0f64; n_nodes * NDF];
    let mut part: Vec<(usize, f64)> = Vec::new();
    for blk in blocks {
        let size = blk.size();
        part.clear();
        for a in 0..size {
            let dof = blk.dof(a);
            let sum: f64 = (0..size)
                .filter(|&b| blk.dof(b) == dof)
                .map(|b| blk.k[a * size + b])
                .sum();
            match part.iter_mut().find(|(d, _)| *d == dof) {
                Some((_, v)) => *v += sum,
                None => part.push((dof, sum)),
            }
        }
        for &(dof, v) in &part {
            diag[dof] += v;
            largest_part[dof] = largest_part[dof].max(v.abs());
        }
    }
    (diag, largest_part)
}

/// The largest diagonal one element or spring gives each DOF at its own joints, before carrying.
pub(crate) fn own_part(n_nodes: usize, elements: &Elements) -> Vec<f64> {
    // The largest diagonal one element (or spring) gives each DOF at its own joints, before carrying: a
    // diaphragm joint's UX, UY and RZ, and a tied joint's DOFs, go to other joints, but what its elements
    // give it there still sizes the joint.
    let mut own_part = vec![0.0f64; n_nodes * NDF];
    elements.groups(Order::Assembly, &[], |group| match group {
        Group::JointSprings(springs) => {
            for n in 0..n_nodes {
                for r in 0..NDF {
                    let v = (springs.spread[n][r][r] + springs.spring[n][r]).abs();
                    own_part[n * NDF + r] = own_part[n * NDF + r].max(v);
                }
            }
        }
        group => group.each(|el| {
            if let Some((nodes, k)) = el.matrix() {
                let size = NDF * nodes.len();
                for a in 0..size {
                    let dof = nodes[a / NDF] * NDF + a % NDF;
                    own_part[dof] = own_part[dof].max(k[a * size + a].abs());
                }
            }
        }),
    });
    own_part
}
