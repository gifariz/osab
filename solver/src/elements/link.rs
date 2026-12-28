//! Linear links: two-joint links with six internal deformations in their local axes, each fixed, a
//! linear spring or free.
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
//! from the joints' equilibrium, [`crate::links::fixed_forces`]), none in a free direction. P = f(U1), V2 = f(U2),
//! V3 = f(U3), T = f(R1), and at distance d from end j M2 = f(R2) + V3 (d - dj3), M3 = f(R3) + V2 (d - dj2).
//!
//! The ends stay as drawn (no end-order swap). For the masses, a fixed direction's dependent DOF is a
//! rotation at end i when the equation has one, and a joint mass there is passed on by the squares of
//! the coefficients ([`crate::rigid::Ties::carry_mass`]); a link fixed in all six directions passes the
//! masses in full.

use crate::axes::Axes;

/// The stretch of a fiber at `y`, `z` (along local 2 and 3) per unit of the link's R2 and R3. A turn of end j beyond
/// end i about local 2 stretches a fiber at +z, and R2 counts that turn from j to i; one about local 3 shortens a fiber
/// at +y.
pub(crate) fn fiber_turns(y: f64, z: f64) -> [f64; 2] {
    [-z, -y]
}

/// The pairs of directions a fiber section couples: P with M2, P with M3, M2 with M3.
const COUPLED: [(usize, usize); 3] = [(0, 4), (0, 5), (4, 5)];

/// The forces of a link's directions that follow a law (None: by its spring).
pub type LawForces = [Option<f64>; 6];

/// A linear link.
pub struct LinearLink {
    /// Index into `model.links`.
    pub index: usize,
    pub nodes: [usize; 2],
    pub axes: Axes,
    pub length: f64,
    pub fixed: [bool; 6],
    pub k: [f64; 6],
    /// What a fiber hinge's section couples ([`COUPLED`]); zero for every other link and for a symmetric section.
    pub coupled: [f64; 3],
    /// Whether this link's spring stiffness enters stiffness-proportional damping (false for zero-length
    /// mesh-made hinge links: initial damping acts on the exterior segment joints).
    pub damped: bool,
    /// Deformations from the global displacements of ends i and j: δ = B u.
    pub b: [[f64; 12]; 6],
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
        self.stiffness_in(0..6)
    }

    pub(crate) fn stiffness_in(
        &self,
        directions: impl IntoIterator<Item = usize>,
    ) -> Option<Vec<f64>> {
        let springs: Vec<usize> = directions
            .into_iter()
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
        for (&(p, q), &kpq) in COUPLED.iter().zip(&self.coupled) {
            if kpq != 0.0 && springs.contains(&p) && springs.contains(&q) {
                let (bp, bq) = (&self.b[p], &self.b[q]);
                for a in 0..12 {
                    for c in 0..12 {
                        k[a * 12 + c] += kpq * (bp[a] * bq[c] + bq[a] * bp[c]);
                    }
                }
            }
        }
        Some(k)
    }

    pub(crate) fn ends(&self, u: &[f64]) -> [f64; 12] {
        std::array::from_fn(|a| u[self.nodes[a / 6] * 6 + a % 6])
    }

    /// The springs' forces at the ends i and j, global (what the link applies to the joints, negated:
    /// K u), for the equilibrium of the joints.
    pub fn end_forces_global(&self, u: &[f64]) -> Vec<f64> {
        self.end_forces_with(u, &[None; 6])
    }

    pub(crate) fn end_forces_with(&self, u: &[f64], law: &LawForces) -> Vec<f64> {
        self.end_forces_at(&self.ends(u), law)
    }
    pub(crate) fn end_forces_at(&self, ue: &[f64; 12], law: &LawForces) -> Vec<f64> {
        let f = self.spring_forces(ue, law);
        (0..12)
            .map(|a| (0..6).map(|d| self.b[d][a] * f[d]).sum())
            .collect()
    }

    /// `law` supplies a direction's force where it follows its law.
    pub(crate) fn spring_forces(&self, ue: &[f64; 12], law: &LawForces) -> [f64; 6] {
        std::array::from_fn(|d| {
            if let Some(force) = law[d] {
                return force;
            }
            if self.fixed[d] {
                return 0.0;
            }
            let deformation = |d: usize| (0..12).map(|a| self.b[d][a] * ue[a]).sum::<f64>();
            let mut force = self.k[d] * deformation(d);
            for (&(p, q), &kpq) in COUPLED.iter().zip(&self.coupled) {
                if kpq != 0.0 && (p == d || q == d) {
                    force += kpq * deformation(p + q - d);
                }
            }
            force
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::axes;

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
