//! Shell results: the reported per-length forces at the corners.

use crate::dof::NDF;
use crate::results::{ShellCorner, ShellResults};
use crate::timing;

impl super::Recover<'_> {
    /// Shells: the reported per-length forces at the corners.
    pub(super) fn shell_results(&self, u: &[f64]) -> Vec<ShellResults> {
        let structure = self.structure;
        let model = structure.model;
        let _time = timing::Span::new("recovery: shells");
        structure
            .shells
            .iter()
            .zip(&model.areas)
            .map(|(sh, area)| {
                let m = NDF * sh.nodes.len();
                let mut ug: Vec<f64> = (0..m)
                    .map(|a| u[sh.nodes[a / NDF] * NDF + a % NDF])
                    .collect();
                if let Some(e) = &sh.arm {
                    crate::arms::to_ends(&mut ug, e);
                }
                let f = sh.shell.corner_forces(&ug);
                ShellResults {
                    element: area.id.clone(),
                    area: area.id.clone(),
                    nodes: area.nodes.clone(),
                    axes: sh.shell.axes,
                    corners: area
                        .nodes
                        .iter()
                        .zip(f)
                        .map(|(n, v)| ShellCorner::new(n.clone(), v))
                        .collect(),
                }
            })
            .collect()
    }
}
