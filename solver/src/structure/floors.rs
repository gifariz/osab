//! The floor elements of semi-rigid levels, found under a point in plan.

use crate::diaphragm::Level;
use crate::model::Model;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;

/// The floor element of a semi-rigid level under a point (in plan), with its shape function values: the
/// first element, in the model's order, whose corners are all the level's and that holds the point. Each
/// level's elements are indexed once, when a load first asks (a model's generated story loads come as a
/// row per joint, hundreds of thousands of them).
pub(crate) struct Floors {
    /// Each shell's and simplified slab's joints (shells first, keeping order unchanged without the key).
    shell_nodes: Vec<Vec<usize>>,
    /// Each diaphragm group's floor elements indexed in plan, made when a load first asks.
    floor_index: Vec<std::sync::OnceLock<crate::area::PlanIndex>>,
}

impl Floors {
    pub(crate) fn new(
        shells: &[ShellEl],
        simplified_slabs: &[SimplifiedSlabEl],
        groups: &[Level],
    ) -> Floors {
        let shell_nodes: Vec<Vec<usize>> = shells
            .iter()
            .map(|sh| sh.nodes.clone())
            .chain(simplified_slabs.iter().map(|ss| ss.nodes.to_vec()))
            .collect();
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

#[cfg(test)]
mod tests {
    use crate::model::Model;
    use crate::structure::Structure;

    #[test]
    fn b59_wsf_point_gets_same_joints_and_shares_with_simplified_slab() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/benchmarks/b59_diaphragm_centres/model.json");
        let raw = std::fs::read_to_string(&path).expect("read b59 model");

        let find_shares = |simplified: bool| {
            let mut val: serde_json::Value = serde_json::from_str(&raw).unwrap();
            if simplified {
                val["version"] = serde_json::json!(5);
                val["slab_element"] = serde_json::json!("simplified");
            }
            let m = Model::from_json(&val.to_string()).unwrap();
            let (s, _) = Structure::build(
                &m,
                &Default::default(),
                &mut Vec::new(),
                &mut crate::timing::Clock::new(),
            )
            .unwrap();
            let g = s
                .groups
                .iter()
                .find(|g| g.diaphragm.0 == "SR1")
                .expect("semi-rigid diaphragm SR1");
            let shares = s
                .floors
                .at(&m, &s.groups, g, (23.0, 2.0))
                .expect("point (23, 2) must lie on a floor element");
            shares
                .into_iter()
                .map(|(n, w)| (m.nodes[n].id.0.clone(), w))
                .collect::<Vec<_>>()
        };

        let shell_shares = find_shares(false);
        let simp_shares = find_shares(true);
        assert!(!shell_shares.is_empty());
        assert_eq!(shell_shares.len(), simp_shares.len());
        for ((id_a, w_a), (id_b, w_b)) in shell_shares.iter().zip(&simp_shares) {
            assert_eq!(id_a, id_b);
            assert!(
                (w_a - w_b).abs() <= 1e-12,
                "share mismatch at {id_a}: shell={w_a}, simp={w_b}"
            );
        }
    }
}
