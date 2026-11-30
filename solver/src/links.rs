//! Linear links: two-joint links with six internal deformations in their local axes, each fixed, a
//! linear spring or free (docs/phases/PARTLY_FIXED_LINKS_STUDY.md).
//!
//! The deformations, in local axes (u, r at ends i and j; L the length; dj2, dj3 where the shears are
//! measured, from end j):
//! - U1 = u1j - u1i, R1 = r1j - r1i;
//! - U2 = u2j - u2i - dj2 r3j - (L - dj2) r3i, R3 = r3j - r3i;
//! - U3 = u3j - u3i + dj3 r2j + (L - dj3) r2i, R2 = r2i - r2j.
//!
//! All six are zero under any rigid-body motion. A fixed direction is an exact constraint (its
//! deformation is zero; [`crate::rigid::Ties::constrain`]); a spring adds k Bᵀ B to the stiffness. A
//! link fixed in all six directions so ties its joints as one rigid body, also when they are in rigid
//! diaphragms (a `rigid` link is a rigid body of [`crate::rigid::Bodies`] instead).
//!
//! Link forces f: a spring's f = k δ, a fixed direction's the force its constraint carries (recovered
//! from the joints' equilibrium, [`fixed_forces`]), none in a free direction. P = f(U1), V2 = f(U2),
//! V3 = f(U3), T = f(R1), and at distance d from end j M2 = f(R2) + V3 (d - dj3), M3 = f(R3) + V2 (d - dj2).
//!
//! The ends stay as drawn (no end-order swap). For the masses, a fixed direction's dependent DOF is a
//! rotation at end i when the equation has one, and a joint mass there is passed on by the squares of
//! the coefficients ([`crate::rigid::Ties::carry_mass`]); a link fixed in all six directions passes the
//! masses in full.

use std::collections::HashMap;

use crate::axes::{self, Axes};
use crate::model::{coords, length, Id, LinkKind, Model};
use crate::results::ElementResults;

/// A linear link.
pub struct LinearLink {
    /// Index into `model.links`.
    pub index: usize,
    pub nodes: [usize; 2],
    pub axes: Axes,
    pub length: f64,
    pub fixed: [bool; 6],
    pub k: [f64; 6],
    /// Deformations from the global displacements of ends i and j: δ = B u.
    pub b: [[f64; 12]; 6],
}

/// The linear links of a model.
pub fn linear_links(model: &Model, node_index: &HashMap<&Id, usize>) -> Vec<LinearLink> {
    model
        .links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == LinkKind::Linear)
        .map(|(index, l)| {
            let p = model
                .link_property(l.property.as_ref().expect("validated"))
                .expect("validated");
            let (fixed, k) = p.directions();
            let (i, j) = (node_index[&l.nodes[0]], node_index[&l.nodes[1]]);
            let (ni, nj) = (&model.nodes[i], &model.nodes[j]);
            let ax = axes::local_axes(coords(ni), coords(nj), l.angle);
            let len = length(ni, nj);
            LinearLink {
                index,
                nodes: [i, j],
                axes: ax,
                length: len,
                fixed,
                k,
                b: deformation_matrix(&ax, len, p.dj2, p.dj3),
            }
        })
        .collect()
}

/// B with δ = B u, u the global displacements of ends i and j (12 values).
pub fn deformation_matrix(ax: &Axes, l: f64, dj2: f64, dj3: f64) -> [[f64; 12]; 6] {
    // In local axes: columns u1i u2i u3i r1i r2i r3i, then the same at j.
    let mut b = [[0.0; 12]; 6];
    b[0][6] = 1.0;
    b[0][0] = -1.0;
    b[1][7] = 1.0;
    b[1][1] = -1.0;
    b[1][11] = -dj2;
    b[1][5] = -(l - dj2);
    b[2][8] = 1.0;
    b[2][2] = -1.0;
    b[2][10] = dj3;
    b[2][4] = l - dj3;
    b[3][9] = 1.0;
    b[3][3] = -1.0;
    b[4][4] = 1.0;
    b[4][10] = -1.0;
    b[5][11] = 1.0;
    b[5][5] = -1.0;
    // Local = R global per 3-vector, so B_global = B_local diag(R).
    let mut g = [[0.0; 12]; 6];
    for (row, out) in b.iter().zip(g.iter_mut()) {
        for blk in 0..4 {
            for c in 0..3 {
                out[3 * blk + c] = (0..3).map(|a| row[3 * blk + a] * ax[a][c]).sum();
            }
        }
    }
    g
}

impl LinearLink {
    /// The springs' stiffness on the global DOFs of ends i and j (12 x 12, row-major); `None` without
    /// springs.
    pub fn stiffness(&self) -> Option<Vec<f64>> {
        let springs: Vec<usize> = (0..6)
            .filter(|&d| !self.fixed[d] && self.k[d] > 0.0)
            .collect();
        if springs.is_empty() {
            return None;
        }
        let mut k = vec![0.0; 144];
        for &d in &springs {
            for a in 0..12 {
                for c in 0..12 {
                    k[a * 12 + c] += self.k[d] * self.b[d][a] * self.b[d][c];
                }
            }
        }
        Some(k)
    }

    /// The fixed directions as constraint equations over joint DOFs (node * 6 + d, coefficient), with
    /// their direction.
    pub fn constraints(&self) -> Vec<(usize, Vec<(usize, f64)>)> {
        (0..6)
            .filter(|&d| self.fixed[d])
            .map(|d| (d, self.equation(d)))
            .collect()
    }

    /// Direction d's deformation as an equation over joint DOFs.
    fn equation(&self, d: usize) -> Vec<(usize, f64)> {
        (0..12)
            .filter(|&a| self.b[d][a] != 0.0)
            .map(|a| (self.nodes[a / 6] * 6 + a % 6, self.b[d][a]))
            .collect()
    }

    fn ends(&self, u: &[f64]) -> [f64; 12] {
        std::array::from_fn(|a| u[self.nodes[a / 6] * 6 + a % 6])
    }

    /// The springs' forces at the ends i and j, global (what the link applies to the joints, negated:
    /// K u), for the equilibrium of the joints.
    pub fn end_forces_global(&self, u: &[f64]) -> Vec<f64> {
        let ue = self.ends(u);
        let f = self.spring_forces(&ue);
        (0..12)
            .map(|a| (0..6).map(|d| self.b[d][a] * f[d]).sum())
            .collect()
    }

    fn spring_forces(&self, ue: &[f64; 12]) -> [f64; 6] {
        std::array::from_fn(|d| {
            if self.fixed[d] {
                return 0.0;
            }
            self.k[d] * (0..12).map(|a| self.b[d][a] * ue[a]).sum::<f64>()
        })
    }

    /// Member results (P, V2, V3, T, M2, M3 at stations) from the springs' forces and the fixed
    /// directions' forces `fixed` (per direction; zero where not fixed).
    pub fn results(
        &self,
        model: &Model,
        u: &[f64],
        fixed: &[f64; 6],
        stations: usize,
    ) -> ElementResults {
        let l = &model.links[self.index];
        let ue = self.ends(u);
        let springs = self.spring_forces(&ue);
        let f: [f64; 6] = std::array::from_fn(|d| springs[d] + fixed[d]);
        let g: [f64; 12] = std::array::from_fn(|a| (0..6).map(|d| self.b[d][a] * f[d]).sum());
        let [i, j] = self.nodes;
        let mut er = ElementResults {
            element: l.id.clone(),
            nodes: l.nodes.clone(),
            length: self.length,
            offsets: [0.0; 2],
            axes: self.axes,
            stations: Vec::new(),
            end_forces: axes::vec12_to_local(&self.axes, &g),
            loads: Vec::new(),
            end_displacements: axes::vec12_to_local(&self.axes, &ue),
            hinges: crate::elements::frame::Hinges::default(),
            enveloped: false,
            pieces: Vec::new(),
            pdelta: None,
        };
        er.make_stations(stations);
        for s in &mut er.stations {
            let t = s.x / self.length;
            let lerp = |d: usize| u[i * 6 + d] + t * (u[j * 6 + d] - u[i * 6 + d]);
            [s.ux, s.uy, s.uz] = [lerp(0), lerp(1), lerp(2)];
        }
        er
    }
}

/// The forces the fixed directions of the links carry (per link, per direction), from `need`: per joint DOF
/// what the elements, springs and links' springs need minus the applied load, which is what the ties, the
/// link constraints and the restraints supply. `order`: (link, direction, index into `taken`) of each
/// equation [`crate::rigid::Ties::constrain`] took, in the order taken. Walking them backwards, each
/// equation's force is read at its dependent DOF (carried to the DOFs independent before it, where no
/// earlier equation acts), then its share is taken off the joints. The force is the link's force in that
/// direction, as a spring's would be (the link applies -Bᵀ f to its joints). An equation that other ties
/// or restraints already held carries none (its share cannot be told apart).
pub fn fixed_forces(
    links: &[LinearLink],
    order: &[(usize, usize, usize)],
    taken: &[crate::rigid::Taken],
    need: &[f64],
) -> Vec<[f64; 6]> {
    let mut out = vec![[0.0; 6]; links.len()];
    if order.is_empty() {
        return out;
    }
    let mut rest = need.to_vec();
    for &(li, d, k) in order.iter().rev() {
        let t = &taken[k];
        let mu = t.followers.iter().map(|&(a, v)| v * rest[a]).sum::<f64>() / t.pivot;
        for (a, c) in links[li].equation(d) {
            rest[a] -= c * mu;
        }
        out[li][d] = -mu;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rigid_motion_does_not_deform() {
        let ax = axes::local_axes([0.0, 0.0, 3.0], [0.4, 0.3, 3.2], 25.0);
        let len = (0.16f64 + 0.09 + 0.04).sqrt();
        let b = deformation_matrix(&ax, len, 0.1, 0.3);
        // A small rigid rotation θ about a point c plus a translation t.
        let (th, c, t) = ([0.01, -0.02, 0.03], [1.0, 2.0, -1.0], [0.1, 0.2, 0.3]);
        let mut u = [0.0; 12];
        for (e, x) in [[0.0, 0.0, 3.0], [0.4, 0.3, 3.2]].iter().enumerate() {
            let m = axes::cross(th, axes::sub(*x, c));
            for d in 0..3 {
                u[6 * e + d] = t[d] + m[d];
                u[6 * e + 3 + d] = th[d];
            }
        }
        for row in &b {
            let v: f64 = (0..12).map(|a| row[a] * u[a]).sum();
            assert!(v.abs() < 1e-15, "{v}");
        }
    }
}
