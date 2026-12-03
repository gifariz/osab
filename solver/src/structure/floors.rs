//! The floor elements of semi-rigid levels, found under a point in plan.

use crate::diaphragm::Level;
use crate::model::Model;
use crate::structure::shell_el::ShellEl;

/// The floor element of a semi-rigid level under a point (in plan), with its shape function values: the
/// first element, in the model's order, whose corners are all the level's and that holds the point. Each
/// level's elements are indexed once, when a load first asks (a model's generated story loads come as a
/// row per joint, hundreds of thousands of them).
pub(crate) struct Floors {
    /// Each shell's joints.
    shell_nodes: Vec<Vec<usize>>,
    /// Each diaphragm group's floor elements indexed in plan, made when a load first asks.
    floor_index: Vec<std::sync::OnceLock<crate::area::PlanIndex>>,
}

impl Floors {
    pub(crate) fn new(shells: &[ShellEl], groups: &[Level]) -> Floors {
        let shell_nodes: Vec<Vec<usize>> = shells.iter().map(|sh| sh.nodes.clone()).collect();
        let floor_index: Vec<std::sync::OnceLock<crate::area::PlanIndex>> =
            groups.iter().map(|_| std::sync::OnceLock::new()).collect();
        Floors {
            shell_nodes,
            floor_index,
        }
    }

    /// The floor element of level `g` under the point `p` (in plan) and its shape function values; `groups`
    /// are the diaphragm groups the index was made for (`g` is one of them, or another level).
    pub(crate) fn at(
        &self,
        model: &Model,
        groups: &[Level],
        g: &Level,
        p: (f64, f64),
    ) -> Option<Vec<(usize, f64)>> {
        let (shell_nodes, floor_index) = (&self.shell_nodes, &self.floor_index);
        let plan = |nodes: &[usize]| -> Vec<[f64; 2]> {
            nodes
                .iter()
                .map(|&n| [model.nodes[n].x, model.nodes[n].y])
                .collect()
        };
        let shape = |nodes: &[usize]| {
            let s = crate::area::plan_shape(&plan(nodes), [p.0, p.1])?;
            Some(nodes.iter().copied().zip(s).collect())
        };
        let Some(k) = groups.iter().position(|h| std::ptr::eq(h, g)) else {
            let mine: std::collections::HashSet<usize> = g.mass_joints().collect();
            return shell_nodes
                .iter()
                .filter(|nodes| nodes.iter().all(|n| mine.contains(n)))
                .find_map(|nodes| shape(nodes));
        };
        let index = floor_index[k].get_or_init(|| {
            let mine: std::collections::HashSet<usize> = g.mass_joints().collect();
            let own: Vec<(usize, Vec<[f64; 2]>)> = shell_nodes
                .iter()
                .enumerate()
                .filter(|(_, nodes)| nodes.iter().all(|n| mine.contains(n)))
                .map(|(i, nodes)| (i, plan(nodes)))
                .collect();
            crate::area::PlanIndex::new(own)
        });
        index
            .candidates([p.0, p.1])
            .iter()
            .find_map(|&i| shape(&shell_nodes[i]))
    }
}
