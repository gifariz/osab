//! Linear buckling cases: (K + lambda G) phi = 0, K the case's
//! start stiffness, G the geometric stiffness of the forces its loads give on K.
//!
//! - **The forces:** one linear solve of the case's loads on the start stiffness (the factors scale exactly with
//!   the loads); each frame's mean axial force and each shell's membrane forces from it.
//! - **G alone,** assembled through the same ties and rigid diaphragms as K: a frame's is its stiffness with the
//!   axial force less its stiffness without (the consistent cubic matrix `plain_geometric`, the string P / L of a
//!   truss, the rigid end zones' arms as P-Delta has them); for a member with releases condensed out, the
//!   condensed stiffness's change for a small axial force, scaled (the linearized geometric stiffness); a
//!   shell's that of its membrane forces on its three translations.
//! - **Its own subspace iteration** on K^-1 (-G) with K as the inner product: each pass solves K Y = (-G) X, then
//!   the small problem (Y^T (-G) Y) z = mu (Y^T K Y) z, Y^T K Y = Y^T (-G) X; lambda = 1 / mu. It converges to the
//!   factors nearest zero, of both signs; G may be indefinite. K must be positive definite (every negative pivot
//!   counts): else the case is refused.
//! - **The count is checked:** K + lambda* G just above the largest positive factor found has as many negative
//!   pivots as positive factors were found below it, or a warning says one may be missed.
//! - Factors listed by size, a negative one noted ("buckles under the reversed loads"); no factor (nothing in
//!   compression) fails the case. Shapes scaled to a largest translation of 1 (a shape of rotations alone: a
//!   largest rotation of 1), its largest component positive.

use super::{Cases, Displacements};
use crate::dof::NDF;
use crate::eigen::{jacobi, SymSparse};
use crate::elements::Props;
use crate::loads::{case_loads, LoadContext};
use crate::model::history::BucklingCase;
use crate::model::{CaseStiffness, Id, Model};
use crate::results::{BucklingMode, BucklingResults, FailedCase, NodeValues};
use crate::sparse::{Factor, SymMatrix};
use crate::structure::blocks::{assemble, Block};
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::stage::StageView;
use crate::structure::Structure;
use crate::Error;

/// Passes of the subspace iteration at most.
const PASSES: usize = 300;
/// The factors have settled when none changes by more than this share from one pass to the next.
const SETTLED: f64 = 1e-12;
/// Passes after the factors have settled, for the shapes.
const EXTRA: usize = 8;
/// A small problem's value below this share of the largest is no factor (G has a lower rank).
const RANK: f64 = 1e-9;

/// A frame's geometric stiffness (global, 12 x 12 row-major) for the mean axial force `p` (tension positive).
pub(crate) fn frame_geometric(el: &Elem, p: f64) -> Vec<f64> {
    let k = |pd: f64| {
        el.global_stiffness(&Props {
            pd,
            ..el.props.clone()
        })
    };
    let flat = |m: [[f64; 12]; 12]| m.iter().flatten().copied().collect::<Vec<f64>>();
    if !el.rel.contains(&true) {
        // Linear in the axial force: the stiffness with it less the stiffness without.
        let (a, b) = (flat(k(p)), flat(k(0.0)));
        return a.iter().zip(&b).map(|(x, y)| x - y).collect();
    }
    // Releases condensed out: the condensed stiffness's change for a small axial force (a share of the member's
    // Euler load), scaled to `p`.
    let ei = (el.props.e * el.props.i22.min(el.props.i33)).max(1e-30);
    let delta = 1e-5 * std::f64::consts::PI.powi(2) * ei / (el.props.l * el.props.l);
    let (a, b) = (flat(k(delta)), flat(k(-delta)));
    a.iter()
        .zip(&b)
        .map(|(x, y)| p * (x - y) / (2.0 * delta))
        .collect()
}

/// The geometric stiffness of the frames' axial forces `axial` and of the shells' membrane forces at `u`, on the
/// equations, both triangles. When `stage` is given, absent areas are skipped.
#[allow(clippy::too_many_arguments)]
fn geometric(
    structure: &Structure,
    frames: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    axial: &[f64],
    u: &[f64],
    stage: Option<&StageView>,
) -> SymSparse {
    let ties = &structure.ties;
    let map = &structure.map;
    let blocks: Vec<Block> = frames
        .iter()
        .zip(axial)
        .filter(|(_, p)| **p != 0.0)
        .map(|(el, &p)| Block::carried(&el.nodes, frame_geometric(el, p), ties))
        .chain(
            shells
                .iter()
                .filter(|sh| stage.is_none_or(|v| v.area_present(sh.area)))
                .map(|sh| Block::carried(&sh.nodes, sh.geometric(u), ties)),
        )
        .chain(
            simplified_walls
                .iter()
                .filter(|sw| stage.is_none_or(|v| v.area_present(sw.area)))
                .map(|sw| Block::carried(&sw.nodes, sw.geometric(u), ties)),
        )
        .chain(
            simplified_slabs
                .iter()
                .filter(|ss| stage.is_none_or(|v| v.area_present(ss.area)))
                .map(|ss| Block::carried(&ss.nodes, ss.geometric(u), ties)),
        )
        .collect();
    let mut entries = Vec::new();
    for blk in &blocks {
        let size = blk.size();
        for a in 0..size {
            let Some(ea) = map.eq[blk.dof(a)] else {
                continue;
            };
            for b in 0..size {
                let Some(eb) = map.eq[blk.dof(b)] else {
                    continue;
                };
                let v = blk.k[a * size + b];
                if v != 0.0 {
                    entries.push((ea, eb, v));
                }
            }
        }
    }
    entries.sort_by_key(|e| (e.0, e.1));
    SymSparse {
        n: map.n_eq,
        entries,
    }
}

/// The factors nearest zero of K phi = -lambda G phi and their shapes on the equations (`factor` K's, `minus_g`
/// -G), at most `p`, by size.
fn eigen(factor: &Factor, minus_g: &SymSparse, p: usize) -> Vec<(f64, Vec<f64>)> {
    let n = minus_g.n;
    let q = n.min((2 * p).max(p + 8));
    if q == 0 {
        return Vec::new();
    }
    // Start: pseudo-random vectors (the same every run).
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut x: Vec<f64> = (0..n * q)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        })
        .collect();
    let dot = |a: &[f64], b: &[f64], i: usize, j: usize| -> f64 {
        (0..n).map(|e| a[e * q + i] * b[e * q + j]).sum()
    };
    let mut last: Vec<f64> = Vec::new();
    let mut found: Vec<(f64, Vec<f64>)> = Vec::new();
    let mut extra = 0;
    for _ in 0..PASSES {
        let gx = minus_g.mul_many(&x, q);
        let mut y = gx.clone();
        factor.solve_many(&mut y, q);
        let gy = minus_g.mul_many(&y, q);
        let mut a = vec![0.0; q * q];
        let mut b = vec![0.0; q * q];
        for i in 0..q {
            for j in i..q {
                a[i * q + j] = dot(&y, &gy, i, j);
                a[j * q + i] = a[i * q + j];
                // Y^T K Y = Y^T (-G) X, symmetric up to round-off.
                let s = 0.5 * (dot(&y, &gx, i, j) + dot(&y, &gx, j, i));
                b[i * q + j] = s;
                b[j * q + i] = s;
            }
        }
        // B = Y^T K Y positive definite on the part of the space with stiffness: T = V diag(1/sqrt(mu)).
        let (mb, vb) = jacobi(&b, q);
        let top = mb.iter().fold(0.0f64, |m, v| m.max(*v));
        let keep: Vec<usize> = (0..q).filter(|&j| mb[j] > 1e-14 * top).collect();
        let e = keep.len();
        if e == 0 {
            return Vec::new();
        }
        let t: Vec<Vec<f64>> = keep
            .iter()
            .map(|&j| (0..q).map(|i| vb[i * q + j] / mb[j].sqrt()).collect())
            .collect();
        let mut c = vec![0.0; e * e];
        for r in 0..e {
            for s in 0..e {
                let mut sum = 0.0;
                for i in 0..q {
                    for j in 0..q {
                        sum += t[r][i] * a[i * q + j] * t[s][j];
                    }
                }
                c[r * e + s] = sum;
            }
        }
        let (mu, w) = jacobi(&c, e);
        let mut order: Vec<usize> = (0..e).collect();
        order.sort_by(|&i, &j| mu[j].abs().total_cmp(&mu[i].abs()));
        // The new vectors: Y T w, K-orthonormal, largest |mu| first.
        let z: Vec<Vec<f64>> = order
            .iter()
            .map(|&k| {
                (0..q)
                    .map(|i| (0..e).map(|r| t[r][i] * w[r * e + k]).sum())
                    .collect()
            })
            .collect();
        let mut next = vec![0.0; n * q];
        for (col, zk) in z.iter().enumerate() {
            for eq in 0..n {
                next[eq * q + col] = (0..q).map(|i| y[eq * q + i] * zk[i]).sum();
            }
        }
        x = next;
        let largest = mu.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let values: Vec<f64> = order
            .iter()
            .map(|&k| mu[k])
            .take(p)
            .filter(|m| m.abs() > RANK * largest)
            .map(|m| 1.0 / m)
            .collect();
        let settled = !values.is_empty()
            && values.len() == last.len()
            && values
                .iter()
                .zip(&last)
                .all(|(a, b)| (a - b).abs() <= SETTLED * a.abs());
        found = values
            .iter()
            .enumerate()
            .map(|(col, l)| (*l, (0..n).map(|eq| x[eq * q + col]).collect()))
            .collect();
        if largest == 0.0 {
            break;
        }
        // The shapes settle more slowly than the factors: a few passes more once these have.
        if settled {
            extra += 1;
            if extra > EXTRA {
                break;
            }
        }
        last = values;
    }
    found
}

/// A buckling case's start stiffness: its factor, its matrix (None: the run's base blocks), and the frames and
/// shells on it (for the forces of its loads).
pub(crate) struct Start<'a> {
    pub(crate) factor: &'a Factor,
    pub(crate) matrix: Option<&'a SymMatrix>,
    pub(crate) frames: &'a [Elem],
    pub(crate) shells: &'a [ShellEl],
    pub(crate) simplified_walls: &'a [SimplifiedWallEl],
    pub(crate) simplified_slabs: &'a [SimplifiedSlabEl],
    /// Staged end view (incremental), model at end, and source case id when buckling on a staged end.
    pub(crate) stage: Option<(&'a StageView, &'a Model, &'a Id)>,
}

impl Cases<'_> {
    /// The buckling cases (after the load cases); none in a replay (their results are made by the run). A case
    /// that cannot be analysed (an unstable start stiffness, no factor) is listed in `failed` with why; the others
    /// go on.
    pub(crate) fn buckling(
        &mut self,
        failed: &mut Vec<FailedCase>,
    ) -> Result<Vec<BucklingResults>, Error> {
        let structure = self.recover.structure;
        let model = structure.model;
        let Displacements::Solve(base) = self.displacements else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        let mut on_tangent = std::mem::take(&mut self.buckled);
        for case in &model.buckling_cases {
            // On a nonlinear case's end tangent: analysed with the load cases (its failure listed there).
            if case.stiffness_from.is_some() {
                if let Some(k) = on_tangent.iter().position(|b| b.id == case.id) {
                    out.push(on_tangent.swap_remove(k));
                }
                continue;
            }
            match self.buckling_case(structure, base, case) {
                Ok(r) => out.push(r),
                Err(Error::Invalid(reason)) => {
                    self.notes.push(format!("Warning: {reason}"));
                    failed.push(FailedCase {
                        case: case.id.clone(),
                        reason,
                    });
                }
                Err(e) => return Err(e),
            }
            self.clock.lap("buckling cases");
        }
        Ok(out)
    }

    fn buckling_case(
        &mut self,
        structure: &Structure,
        base: &Factor,
        case: &BucklingCase,
    ) -> Result<BucklingResults, Error> {
        let what = format!("buckling case {}", case.id);
        let unstable = || {
            Error::Invalid(format!(
                "{what}: the structure is not stable on its start stiffness (it has a direction without stiffness \
                 or one that buckles already)"
            ))
        };
        // The start stiffness and the frames and shells on it.
        let unstressed = case.stiffness == CaseStiffness::Unstressed && self.unstressed.is_some();
        let own: Option<(SymMatrix, Factor)> = if unstressed {
            let m = self
                .unstressed
                .expect("under P-Delta from loads")
                .matrix(structure, self.blocks);
            let (f, _) = m.factorize().map_err(|_| unstable())?;
            Some((m, f))
        } else {
            if !self.mended.is_empty() || base.negative_pivots() > 0 {
                return Err(unstable());
            }
            None
        };
        let factor = own.as_ref().map_or(base, |(_, f)| f);
        let (frames, shells, simplified_walls, simplified_slabs) =
            match (unstressed, self.first_order) {
                (true, Some(f)) => (
                    &f.frames[..],
                    &f.shells[..],
                    &f.simplified_walls[..],
                    &f.simplified_slabs[..],
                ),
                _ => (
                    &structure.frames[..],
                    &structure.shells[..],
                    &structure.simplified_walls[..],
                    &structure.simplified_slabs[..],
                ),
            };
        let start = Start {
            factor,
            matrix: own.as_ref().map(|(m, _)| m),
            frames,
            shells,
            simplified_walls,
            simplified_slabs,
            stage: None,
        };
        self.analyse(structure, &start, case)
    }

    /// A buckling case on its start stiffness `start`.
    pub(crate) fn analyse(
        &mut self,
        structure: &Structure,
        start: &Start<'_>,
        case: &BucklingCase,
    ) -> Result<BucklingResults, Error> {
        let model = structure.model;
        let what = format!("buckling case {}", case.id);
        let (factor, frames, shells, simplified_walls, simplified_slabs) = (
            start.factor,
            start.frames,
            start.shells,
            start.simplified_walls,
            start.simplified_slabs,
        );
        // Its loads, solved once.
        let loads = case
            .expanded
            .as_deref()
            .ok_or_else(|| Error::Invalid(format!("{what}: its loads were not prepared")))?;
        let cx = LoadContext {
            model,
            elems: frames,
            shells,
            simplified_walls,
            simplified_slabs,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: self.inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
            periods: &[],
            modes: None,
        };
        let mut case_notes = Vec::new();
        let (l, mut v) = match start.stage {
            Some((view, model_at_end, named)) => {
                let filtered = crate::cases::staged::loads_there(
                    structure,
                    view,
                    model_at_end,
                    loads,
                    &what,
                    named,
                    self.notes,
                );
                let (l, mut rhs) = case_loads(&cx, &filtered, None, &mut case_notes)?;
                crate::cases::staged::check_idle_rhs(structure, view, &mut rhs, named)
                    .map_err(|why| Error::Invalid(format!("{what}: {why}")))?;
                (l, rhs)
            }
            None => case_loads(&cx, loads, None, &mut case_notes)?,
        };
        self.notes
            .extend(case_notes.into_iter().map(|n| format!("{what}: {n}")));
        factor.solve(&mut v);
        let n_dofs = self.n_nodes * NDF;
        let place = |v: &[f64]| {
            let mut u = vec![0.0f64; n_dofs];
            for (kk, e) in structure.map.eq.iter().enumerate() {
                if let Some(e) = e {
                    u[kk] = v[*e];
                }
            }
            structure.ties.place(&mut u);
            structure.followers.place(&mut u);
            u
        };
        let u = place(&v);
        let stage_view = start.stage.map(|(v, ..)| v);
        let axial: Vec<f64> = frames
            .iter()
            .enumerate()
            .map(|(i, el)| {
                if stage_view.is_some_and(|view| !view.frame_present(i)) {
                    0.0
                } else {
                    super::pdelta::axial_at(el, &u, &l.fixed[i], &l.elem_loads[i])
                }
            })
            .collect();
        let g = geometric(
            structure,
            frames,
            shells,
            simplified_walls,
            simplified_slabs,
            &axial,
            &u,
            stage_view,
        );
        let minus_g = SymSparse {
            n: g.n,
            entries: g.entries.iter().map(|&(i, j, x)| (i, j, -x)).collect(),
        };
        let found = eigen(factor, &minus_g, case.modes.max(1));
        if found.is_empty() {
            return Err(Error::Invalid(format!(
                "{what}: no buckling factor: its loads put nothing in compression"
            )));
        }
        let mut found = found;
        // By size; a pair of equal size (to 1e-9) and opposite signs (a symmetric structure under a load that turns
        // with the reflection): the positive one first.
        found.sort_by(|a, b| {
            let (x, y) = (a.0.abs(), b.0.abs());
            if (x - y).abs() <= 1e-9 * x.max(y) {
                b.0.total_cmp(&a.0)
            } else {
                x.total_cmp(&y)
            }
        });
        // The count: K + lambda* G just above the largest positive factor found.
        if let Some(top) = found
            .iter()
            .map(|f| f.0)
            .filter(|l| *l > 0.0)
            .fold(None, |m: Option<f64>, l| Some(m.map_or(l, |m| m.max(l))))
        {
            let positive = found.iter().filter(|f| f.0 > 0.0).count();
            let star = top * (1.0 + 1e-6);
            let mut m = match start.matrix {
                Some(m) => m.clone(),
                None => {
                    let mut s = SymMatrix::with_resources(
                        structure.map.pattern.clone(),
                        structure.resources,
                    );
                    assemble(self.blocks, &structure.map, &mut s);
                    s
                }
            };
            for &(i, j, x) in &g.entries {
                if i <= j && m.contains(i, j) {
                    m.add(i, j, star * x);
                }
            }
            match m.negative_pivots() {
                Ok(count) if count == positive => {}
                Ok(count) => self.notes.push(format!(
                    "Warning: {what}: {count} factor(s) lie below {star:.6e} and {positive} were found: one may be \
                     missed (more modes would find it)"
                )),
                Err(_) => {}
            }
        }
        let modes = found
            .into_iter()
            .enumerate()
            .map(|(k, (factor, shape))| {
                if factor < 0.0 {
                    self.notes.push(format!(
                        "{what}: factor {} is {factor:.6e}: it buckles under the reversed loads",
                        k + 1
                    ));
                }
                let mut u = place(&shape);
                // The largest translation 1 (rotations alone: the largest rotation), its largest component
                // positive.
                let largest = |from: usize| {
                    (0..u.len())
                        .filter(|kk| kk % NDF >= from && kk % NDF < from + 3)
                        .fold(
                            0.0f64,
                            |m: f64, kk| if u[kk].abs() > m.abs() { u[kk] } else { m },
                        )
                };
                let mut s = largest(0);
                if s == 0.0 {
                    s = largest(3);
                }
                if s != 0.0 {
                    for x in &mut u {
                        *x /= s;
                    }
                }
                BucklingMode {
                    mode: k + 1,
                    factor,
                    shape: (0..self.n_nodes)
                        .map(|nd| {
                            let mut v = [0.0; 6];
                            if stage_view.is_none_or(|view| view.joint_present(nd)) {
                                v.copy_from_slice(&u[nd * NDF..nd * NDF + NDF]);
                            }
                            NodeValues {
                                node: model.nodes[nd].id.clone(),
                                values: v.into(),
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        Ok(BucklingResults {
            id: case.id.clone(),
            modes,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::elements::frame::{local_stiffness, plain_geometric};
    use crate::elements::Props;

    #[test]
    fn a_frames_stiffness_with_its_axial_force_less_without_is_the_consistent_cubic_matrix() {
        // One element, both planes, no shear deformation: K(P) - K(0) = plain_geometric(P), to round-off, for
        // compression and tension.
        for pd in [-100.0, 37.5] {
            let p = Props {
                kind: crate::model::FrameKind::Frame,
                e: 2.0e8,
                g: 8.0e7,
                a: 0.01,
                i22: 2.0e-5,
                i33: 3.0e-5,
                j: 1.0e-5,
                as2: 0.0,
                as3: 0.0,
                l: 4.0,
                ri: 0.0,
                rj: 0.0,
                ri3: 0.0,
                rj3: 0.0,
                oi: 0.0,
                oj: 0.0,
                pd,
                geometric_stiffness: crate::elements::FrameGeometric::Consistent,
                profile: None,
                x0: 0.0,
            };
            let with = local_stiffness(&p);
            let without = local_stiffness(&Props {
                pd: 0.0,
                ..p.clone()
            });
            let g = plain_geometric(&p);
            for r in 0..12 {
                for c in 0..12 {
                    let d = with[r][c] - without[r][c];
                    assert!(
                        (d - g[r][c]).abs() <= 1e-9 * (1.0 + with[r][c].abs()),
                        "{pd} ({r}, {c}): {d} {}",
                        g[r][c]
                    );
                }
            }
            // The 1-2 plane's consistent matrix: P / (30 L) [36, 3L, -36, 3L; 3L, 4L^2, -3L, -L^2; ...].
            let c = pd / (30.0 * p.l);
            assert!((g[1][1] - 36.0 * c).abs() <= 1e-12 * c.abs() * 36.0);
            assert!((g[5][5] - 4.0 * p.l * p.l * c).abs() <= 1e-12 * (c * p.l * p.l).abs() * 4.0);
            assert!((g[1][5] - 3.0 * p.l * c).abs() <= 1e-12 * (c * p.l).abs() * 3.0);
        }
    }
}
