//! Shell results: the reported per-length forces at the corners.

use crate::results::{ShellCorner, ShellResults};
use crate::structure::element::gather;
use crate::timing;

impl super::Recover<'_> {
    /// Shells, simplified walls and simplified slabs: the reported per-length forces at the
    /// corners, in `model.areas` order.
    pub(super) fn shell_results(&self, u: &[f64]) -> Vec<ShellResults> {
        #[cfg(test)]
        super::history::count_kind();
        let structure = self.structure;
        let model = structure.model;
        let _time = timing::Span::new("recovery: shells");
        let shells = self.shells;
        let simplified_walls = self.simplified_walls;
        let simplified_slabs = self.simplified_slabs;
        let stage = self.stage;
        let zero_corners = |area: &crate::model::Area, axes| ShellResults {
            element: area.id.clone(),
            area: area.id.clone(),
            nodes: area.nodes.clone(),
            axes,
            corners: area
                .nodes
                .iter()
                .map(|n| ShellCorner::new(n.clone(), [0.0; 8]))
                .collect(),
        };
        if simplified_walls.is_empty() && simplified_slabs.is_empty() {
            // Fast path: every area is a shell in `model.areas` order.
            let at: Vec<usize> = (0..shells.len().min(model.areas.len())).collect();
            return self
                .resources
                .map_in_blocks(&at, crate::parallel::BLOCK, |&i| {
                    let sh = &shells[i];
                    let area = &model.areas[sh.area];
                    let mut ug = match stage {
                        None => gather(&sh.nodes, u),
                        Some((view, base)) => {
                            if !view.area_present(sh.area) {
                                return zero_corners(area, sh.shell.axes);
                            }
                            let b = view.shell_block_index(i);
                            view.element_u(b, &sh.nodes, base.block(b), u)
                        }
                    };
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
                });
        }
        // Mixed or all-simplified: compute each area's result in `model.areas` order.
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
        let at: Vec<usize> = (0..model.areas.len()).collect();
        self.resources
            .map_in_blocks(&at, crate::parallel::BLOCK, |&ai| {
                let area = &model.areas[ai];
                let (kind, idx) = by_area[ai];
                match kind {
                    1 => {
                        let sw = &simplified_walls[idx];
                        let mut ug = match stage {
                            None => gather(&sw.nodes, u),
                            Some((view, base)) => {
                                if !view.area_present(sw.area) {
                                    return zero_corners(area, sw.wall.axes);
                                }
                                let b = view.swall_block_index(idx);
                                view.element_u(b, &sw.nodes, base.block(b), u)
                            }
                        };
                        if let Some(e) = &sw.arm {
                            crate::arms::to_ends(&mut ug, e);
                        }
                        let f = sw.wall.corner_forces(&ug);
                        ShellResults {
                            element: area.id.clone(),
                            area: area.id.clone(),
                            nodes: area.nodes.clone(),
                            axes: sw.wall.axes,
                            corners: area
                                .nodes
                                .iter()
                                .zip(f)
                                .map(|(n, v)| ShellCorner::new(n.clone(), v))
                                .collect(),
                        }
                    }
                    2 => {
                        let ss = &simplified_slabs[idx];
                        let mut ug = match stage {
                            None => gather(&ss.nodes, u),
                            Some((view, base)) => {
                                if !view.area_present(ss.area) {
                                    return zero_corners(area, ss.slab.axes);
                                }
                                let b = view.sslab_block_index(idx);
                                view.element_u(b, &ss.nodes, base.block(b), u)
                            }
                        };
                        if let Some(e) = &ss.arm {
                            crate::arms::to_ends(&mut ug, e);
                        }
                        let f = ss.slab.corner_forces(&ug);
                        ShellResults {
                            element: area.id.clone(),
                            area: area.id.clone(),
                            nodes: area.nodes.clone(),
                            axes: ss.slab.axes,
                            corners: area
                                .nodes
                                .iter()
                                .zip(f)
                                .map(|(n, v)| ShellCorner::new(n.clone(), v))
                                .collect(),
                        }
                    }
                    _ => {
                        let sh = &shells[idx];
                        let mut ug = match stage {
                            None => gather(&sh.nodes, u),
                            Some((view, base)) => {
                                if !view.area_present(sh.area) {
                                    return zero_corners(area, sh.shell.axes);
                                }
                                let b = view.shell_block_index(idx);
                                view.element_u(b, &sh.nodes, base.block(b), u)
                            }
                        };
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
                    }
                }
            })
    }
}
