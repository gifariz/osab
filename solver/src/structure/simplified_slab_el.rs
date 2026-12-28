//! The simplified slab element of the analysis and its stiffness at the joints.

use std::collections::HashMap;

use crate::axes;
use crate::dof::NDF;
use crate::elements::simplified_slab::SimplifiedSlab;
use crate::model::{coords, Id, Model};

/// A simplified slab element (rectangular floor area, 4 corners) and its global stiffness
/// (24 x 24, row-major).
#[derive(Clone)]
pub(crate) struct SimplifiedSlabEl {
    /// Index of this element's area in `model.areas`.
    pub(crate) area: usize,
    pub(crate) nodes: [usize; 4],
    pub(crate) slab: SimplifiedSlab,
    /// Global stiffness at the joints (with P-Delta from loads, its geometric stiffness included).
    pub(crate) k_global: Vec<f64>,
    /// Rigid arm from each joint to the element's corner (an insertion point that changes the
    /// stiffness, plus any tiny warp arm to its mean plane), one per node.
    pub(crate) arm: Option<Vec<[f64; 3]>>,
    /// The insertion point's part of the arms (the same at every corner): area loads act at the
    /// mid-plane and turn the joints through it.
    pub(crate) load_arm: Option<[f64; 3]>,
}

/// The simplified slab element of area `a` (index `area` in `model.areas`) and its stiffness at
/// the joints (`node_index`: each joint's index).
pub(crate) fn simplified_slab_element(
    model: &Model,
    area: usize,
    a: &crate::model::Area,
    node_index: &HashMap<&Id, usize>,
) -> SimplifiedSlabEl {
    let nodes: [usize; 4] = std::array::from_fn(|k| node_index[&a.nodes[k]]);
    let pts: [[f64; 3]; 4] = nodes.map(|n| coords(&model.nodes[n]));
    let sec = model.area_section(&a.section).expect("validated");
    let (mat_id, t) = sec.analysed();
    let mat = model.material(mat_id).expect("validated");
    let ax = axes::area_axes(&pts, a.angle);
    let ins = model.area_arm(a, ax[2]);
    let warp = crate::area::warp_arms(&pts, &ax);
    let arm: Option<Vec<[f64; 3]>> = match (ins, warp) {
        (None, None) => None,
        (i, w) => Some(
            (0..4)
                .map(|k| {
                    let wk = w.as_ref().map_or([0.0; 3], |w| w[k]);
                    axes::add(wk, i.unwrap_or([0.0; 3]))
                })
                .collect(),
        ),
    };
    let at: [[f64; 3]; 4] =
        std::array::from_fn(|k| arm.as_ref().map_or(pts[k], |e| axes::add(pts[k], e[k])));
    let slab = SimplifiedSlab::new(
        sec.kind != crate::model::ShellType::Membrane,
        &at,
        ax,
        mat.shell(),
        t,
        model.area_modifiers(a).stiffness(),
    );
    let k_global = match &arm {
        Some(e) => crate::arms::stiffness(&slab.k_global(), e),
        None => slab.k_global(),
    };
    SimplifiedSlabEl {
        area,
        nodes,
        slab,
        k_global,
        arm,
        load_arm: ins,
    }
}

impl SimplifiedSlabEl {
    /// The geometric stiffness at the joints (global) of the membrane forces the joint displacements
    /// `u` (all joints) give (see `SimplifiedSlab::geometric`).
    pub(crate) fn geometric(&self, u: &[f64]) -> Vec<f64> {
        let ug: Vec<f64> = (0..NDF * 4)
            .map(|a| u[self.nodes[a / NDF] * NDF + a % NDF])
            .collect();
        self.geometric_on(ug)
    }

    pub(crate) fn geometric_on(&self, mut ug: Vec<f64>) -> Vec<f64> {
        if let Some(e) = &self.arm {
            crate::arms::to_ends(&mut ug, e);
        }
        let kg = self.slab.geometric(&ug);
        match &self.arm {
            Some(e) => crate::arms::stiffness(&kg, e),
            None => kg,
        }
    }
}
