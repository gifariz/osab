//! The shell element of the analysis and its stiffness at the joints.

use std::collections::HashMap;

use crate::axes;
use crate::dof::NDF;
use crate::elements::shell::Shell;
use crate::model::{coords, Id, Model};

/// A shell element (one per area in Phase 3a, 4 or 3 corners) and its global stiffness (6n x 6n,
/// row-major).
#[derive(Clone)]
pub(crate) struct ShellEl {
    /// Index of this element's area in `model.areas`.
    pub(crate) area: usize,
    pub(crate) fibers: Option<Box<super::fibers::FiberWall>>,
    pub(crate) nodes: Vec<usize>,
    pub(crate) shell: Shell,
    /// Global stiffness at the joints (with P-Delta from loads, its geometric stiffness included).
    pub(crate) k_global: Vec<f64>,
    /// Rigid arm from each joint to the element's corner (an insertion point that changes the
    /// stiffness, plus a warped quad's arm to its mean plane), one per node.
    pub(crate) arm: Option<Vec<[f64; 3]>>,
    /// The insertion point's part of the arms (the same at every corner): area loads act at the
    /// mid-plane and turn the joints through it. A warped quad's arms do not move its loads
    /// (docs/SOURCES.md).
    pub(crate) load_arm: Option<[f64; 3]>,
    /// Whether its vanishing plate stiffness (a Membrane element's) has been added to `k_global`.
    pub(crate) plated: bool,
}

/// The shell element of area `a` (index `area` in `model.areas`) and its stiffness at the joints
/// (`node_index`: each joint's index).
pub(crate) fn shell_element(
    model: &Model,
    area: usize,
    a: &crate::model::Area,
    node_index: &HashMap<&Id, usize>,
) -> ShellEl {
    let nodes: Vec<usize> = a.nodes.iter().map(|id| node_index[id]).collect();
    let pts: Vec<[f64; 3]> = nodes.iter().map(|&n| coords(&model.nodes[n])).collect();
    let sec = model.area_section(&a.section).expect("validated");
    let (mat_id, t) = sec.analysed();
    let mat = model.material(mat_id).expect("validated");
    let ax = axes::area_axes(&pts, a.angle);
    // An insertion point that changes the stiffness: the element lies on the shell's mid-plane,
    // tied to the joints by rigid arms along local 3. A warped quad: the flat element on its
    // mean plane, tied to the joints by rigid arms along the normal.
    let ins = model.area_arm(a, ax[2]);
    let warp = crate::area::warp_arms(&pts, &ax);
    let arm: Option<Vec<[f64; 3]>> = match (ins, warp) {
        (None, None) => None,
        (i, w) => Some(
            (0..pts.len())
                .map(|k| {
                    let wk = w.as_ref().map_or([0.0; 3], |w| w[k]);
                    axes::add(wk, i.unwrap_or([0.0; 3]))
                })
                .collect(),
        ),
    };
    let at: Vec<[f64; 3]> = pts
        .iter()
        .enumerate()
        .map(|(k, p)| arm.as_ref().map_or(*p, |e| axes::add(*p, e[k])))
        .collect();
    // Walls without the Poisson coupling (model-wide `wall_poisson` `off`): an element whose normal is at
    // least the wall slope from vertical, as the mesh step tells walls from floors.
    let wall = || {
        let slope = axes::dot(ax[2], [0.0, 0.0, 1.0])
            .abs()
            .clamp(0.0, 1.0)
            .acos()
            .to_degrees();
        slope >= model.wall_slope() - 1e-9
    };
    let material = match model.wall_poisson {
        crate::model::WallPoisson::Off if wall() => mat.shell().without_poisson(),
        _ => mat.shell(),
    };
    let fibers = super::fibers::FiberWall::new(model, a, &at);
    let shell = Shell::build(
        sec.kind,
        &at,
        ax,
        material,
        t,
        model.area_modifiers(a).stiffness(),
        model.drilling_stiffness == crate::model::DrillingStiffness::On,
        fibers.is_some(),
    );
    let mut k = shell.k_global();
    if let Some(w) = &fibers {
        w.add_linear(&mut k);
    }
    let k_global = match &arm {
        Some(e) => crate::arms::stiffness(&k, e),
        None => k,
    };
    ShellEl {
        area,
        nodes,
        fibers,
        k_global,
        shell,
        arm,
        load_arm: ins,
        plated: false,
    }
}

impl ShellEl {
    pub(crate) fn scaled(&self, r: f64) -> Self {
        let mut el = self.clone();
        el.shell.scale(r);
        for x in &mut el.k_global {
            *x *= r
        }
        el
    }

    /// The geometric stiffness at the joints (global) of the membrane forces the joint displacements
    /// `u` (all joints) give (see `Shell::geometric`).
    pub(crate) fn geometric(&self, u: &[f64]) -> Vec<f64> {
        self.geometric_at(u, None)
    }

    pub(crate) fn geometric_at(&self, u: &[f64], forces: Option<&[f64]>) -> Vec<f64> {
        let ug: Vec<f64> = (0..NDF * self.nodes.len())
            .map(|a| u[self.nodes[a / NDF] * NDF + a % NDF])
            .collect();
        self.geometric_on(ug, forces)
    }

    pub(crate) fn geometric_on(&self, mut ug: Vec<f64>, forces: Option<&[f64]>) -> Vec<f64> {
        if let Some(e) = &self.arm {
            crate::arms::to_ends(&mut ug, e);
        }
        let mut kg = self.shell.geometric(&ug);
        if let Some(w) = &self.fibers {
            w.add_geometric(&mut kg, &ug, forces);
        }
        match &self.arm {
            Some(e) => crate::arms::stiffness(&kg, e),
            None => kg,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The largest force-row and moment-row result of the six rigid motions of the joints at `pos` (about
    /// their centre, each scaled to a largest joint displacement of 1) over the largest sum of |K_ab v_b|
    /// in the same rows under any of them: the block's own scale.
    fn rigid_leak(pos: &[[f64; 3]], k: &[f64]) -> (f64, f64) {
        let m = NDF * pos.len();
        let c = axes::scale(
            pos.iter().fold([0.0; 3], |s, q| axes::add(s, *q)),
            1.0 / pos.len() as f64,
        );
        let r = pos
            .iter()
            .map(|p| axes::dot(axes::sub(*p, c), axes::sub(*p, c)).sqrt())
            .fold(0.0, f64::max);
        let (mut g, mut s) = ([0.0f64; 2], [0.0f64; 2]);
        for mode in 0..6 {
            let mut v = vec![0.0; m];
            for (q, p) in pos.iter().enumerate() {
                if mode < 3 {
                    v[q * NDF + mode] = 1.0;
                } else {
                    let mut th = [0.0; 3];
                    th[mode - 3] = 1.0 / r;
                    let d = axes::cross(th, axes::sub(*p, c));
                    v[q * NDF..q * NDF + 3].copy_from_slice(&d);
                    v[q * NDF + 3..q * NDF + 6].copy_from_slice(&th);
                }
            }
            for a in 0..m {
                let row = &k[a * m..(a + 1) * m];
                let kv: f64 = row.iter().zip(&v).map(|(x, y)| x * y).sum();
                let sum: f64 = row.iter().zip(&v).map(|(x, y)| (x * y).abs()).sum();
                let t = usize::from(a % NDF >= 3);
                g[t] = g[t].max(kv.abs());
                s[t] = s[t].max(sum);
            }
        }
        (g[0] / s[0], g[1] / s[1])
    }

    #[test]
    fn rigid_motions_of_the_joints_cost_a_shell_nothing_however_small_its_warp() {
        // A skewed quad on a tilted plane about 100 m from the origin, its corners lifted off the plane
        // by +w, -w, +w, -w times its size: from round-off to 1e-3, every kind, with and without an
        // insertion point that moves the stiffness, and a triangle. Rigid motions of the real joints
        // must leave only the round-off of the coordinates (eps |X| / size). Before, a quad off its
        // plane by less than 1e-6 of its size had no arms, and leaked about its warp (02: 5736 quads).
        let base = [80.0, -60.0, 30.0];
        let (e1, e2) = ([0.8, 0.0, 0.6], [-0.36, 0.8, 0.48]);
        let n = axes::cross(e1, e2);
        let flat = [[0.0, 0.0], [2.1, 0.3], [2.4, 1.9], [-0.2, 1.6]];
        let size = 2.4f64.hypot(1.9);
        let at = |k: usize, w: f64| {
            let h = if k.is_multiple_of(2) {
                w * size
            } else {
                -w * size
            };
            let p = axes::add(
                axes::scale(e1, flat[k][0]),
                axes::add(axes::scale(e2, flat[k][1]), axes::scale(n, h)),
            );
            axes::add(base, p)
        };
        let far = 100.0f64.max(size);
        let tol = 64.0 * f64::EPSILON * (1.0 + far / size);
        for kind in ["shell-thin", "shell-thick", "membrane"] {
            for ins in ["", r#", "insertion": {"point": "top", "transform": true}"#] {
                for w in [0.0, 1e-14, 1e-12, 1e-10, 1e-8, 1e-6, 1e-4, 1e-3] {
                    for corners in [4, 3] {
                        if corners == 3 && w > 0.0 {
                            continue;
                        }
                        let nodes: Vec<String> = (0..corners)
                            .map(|k| {
                                let p = at(k, w);
                                format!(
                                    r#"{{"id": "{k}", "x": {}, "y": {}, "z": {}}}"#,
                                    p[0], p[1], p[2]
                                )
                            })
                            .collect();
                        let ids: Vec<String> = (0..corners).map(|k| format!(r#""{k}""#)).collect();
                        let json = format!(
                            r#"{{"materials": [{{"id": "m", "E": 25e6, "nu": 0.2}}], "sections": [],
                            "area_sections": [{{"id": "S", "type": "{kind}", "material": "m", "thickness": 0.25}}],
                            "nodes": [{}], "areas": [{{"id": "A", "nodes": [{}], "section": "S"{ins}}}]}}"#,
                            nodes.join(", "),
                            ids.join(", ")
                        );
                        let model = Model::from_json(&json).unwrap();
                        let index: HashMap<&Id, usize> = model
                            .nodes
                            .iter()
                            .enumerate()
                            .map(|(i, n)| (&n.id, i))
                            .collect();
                        let sh = shell_element(&model, 0, &model.areas[0], &index);
                        let scaled = sh.scaled(0.8);
                        let other = Model::from_json(&json.replace("25e6", "20e6")).unwrap();
                        let rebuilt = shell_element(&other, 0, &other.areas[0], &index);
                        let compare = |a: &[f64], b: &[f64]| {
                            let peak = b.iter().map(|x| x.abs()).fold(0., f64::max);
                            assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-13 * peak));
                        };
                        compare(&scaled.k_global, &rebuilt.k_global);
                        let u: Vec<_> = (0..corners * 6).map(|i| (i as f64).sin()).collect();
                        compare(
                            scaled.shell.corner_forces(&u).as_flattened(),
                            rebuilt.shell.corner_forces(&u).as_flattened(),
                        );
                        let pos: Vec<[f64; 3]> = model.nodes.iter().map(coords).collect();
                        let what = format!("{kind}{ins} warp {w:e}, {corners} corners");
                        let (f, m) = rigid_leak(&pos, &sh.k_global);
                        assert!(
                            f < tol && m < tol,
                            "{what}: leak {f:.2e} {m:.2e} (limit {tol:.1e})"
                        );
                        // A Membrane element's vanishing plate stiffness, alone and as `plate_at` adds it
                        // (without the arms: along the normal, they move no DOF the plate part has).
                        if let Some(kp) = sh.shell.membrane_plate_global() {
                            let (f, m) = rigid_leak(&pos, &kp);
                            assert!(f < tol && m < tol, "{what}, plate: leak {f:.2e} {m:.2e}");
                            let plated: Vec<f64> = sh
                                .k_global
                                .iter()
                                .zip(&kp)
                                .map(|(a, b)| a + crate::elements::edge::MEMBRANE_BENDING * b)
                                .collect();
                            let (f, m) = rigid_leak(&pos, &plated);
                            assert!(f < tol && m < tol, "{what}, plated: leak {f:.2e} {m:.2e}");
                        }
                    }
                }
            }
        }
    }
}
