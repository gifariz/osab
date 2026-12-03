//! Joint DOFs that follow the Membrane floors' plate stiffness.

use std::collections::HashMap;

use crate::dof::NDF;
use crate::structure::shell_el::ShellEl;

/// Joint DOFs that only Membrane elements reach out of their plane (a floor corner with nothing under
/// it, an opening's corner): Membrane elements have only a vanishing plate stiffness, so such a joint
/// follows the floor with no load on it; OSAB holds these DOFs (automatic restraints) and then places
/// them where that plate stiffness puts them: P_ff u_f = -P_fs u_s, P assembled from the Membrane
/// elements' plate stiffness. DOFs at the joints of a plated element (one given its vanishing plate
/// stiffness in its own stiffness, `plate_at`) are not placed: the solve held them at zero with that
/// element's stiffness in it, so its forces are recovered with them at zero too, and they balance.
pub(crate) struct Followers {
    /// Free (placed) DOFs and the other DOFs the Membrane elements reach.
    f: Vec<usize>,
    /// P restricted to f x f (row-major), and to f x others as (row, dof, value).
    pff: Vec<f64>,
    pfs: Vec<(usize, usize, f64)>,
    /// Cholesky factor of P_ff (with a tiny diagonal shift for floating parts), made on first use.
    factor: std::sync::OnceLock<Vec<f64>>,
}

impl Followers {
    pub(crate) fn new(shells: &[ShellEl], auto_restrained: &[bool]) -> Followers {
        let mut p: HashMap<(usize, usize), f64> = HashMap::new();
        for sh in shells {
            let Some(k) = sh.shell.membrane_plate_global() else {
                continue;
            };
            let size = 6 * sh.nodes.len();
            for a in 0..size {
                for b in 0..size {
                    let v = k[a * size + b];
                    if v != 0.0 {
                        let (da, db) =
                            (sh.nodes[a / 6] * NDF + a % 6, sh.nodes[b / 6] * NDF + b % 6);
                        *p.entry((da, db)).or_insert(0.0) += v;
                    }
                }
            }
        }
        let plated: std::collections::HashSet<usize> = shells
            .iter()
            .filter(|sh| sh.plated)
            .flat_map(|sh| sh.nodes.iter().copied())
            .collect();
        let mut f: Vec<usize> = p
            .keys()
            .map(|k| k.0)
            .filter(|&d| auto_restrained[d] && !plated.contains(&(d / NDF)))
            .collect();
        f.sort_unstable();
        f.dedup();
        let at: HashMap<usize, usize> = f.iter().enumerate().map(|(i, &d)| (d, i)).collect();
        let n = f.len();
        let mut pff = vec![0.0; n * n];
        let mut pfs = Vec::new();
        for (&(a, b), &v) in &p {
            if let Some(&i) = at.get(&a) {
                match at.get(&b) {
                    Some(&j) => pff[i * n + j] += v,
                    None => pfs.push((i, b, v)),
                }
            }
        }
        pfs.sort_by_key(|x| (x.0, x.1));
        Followers {
            f,
            pff,
            pfs,
            factor: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn place(&self, u: &mut [f64]) {
        let n = self.f.len();
        let mut rhs = vec![0.0; n];
        for &(i, d, v) in &self.pfs {
            rhs[i] -= v * u[d];
        }
        if rhs.iter().all(|v| *v == 0.0) {
            return;
        }
        let l = self.factor.get_or_init(|| {
            let big = (0..n).map(|i| self.pff[i * n + i]).fold(0.0, f64::max);
            let mut a = self.pff.clone();
            for i in 0..n {
                a[i * n + i] += 1e-12 * big;
            }
            // Cholesky, lower triangle in place.
            for j in 0..n {
                let mut d = a[j * n + j];
                for k in 0..j {
                    d -= a[j * n + k] * a[j * n + k];
                }
                let d = d.max(1e-300).sqrt();
                a[j * n + j] = d;
                for i in j + 1..n {
                    let mut s = a[i * n + j];
                    for k in 0..j {
                        s -= a[i * n + k] * a[j * n + k];
                    }
                    a[i * n + j] = s / d;
                }
            }
            a
        });
        for i in 0..n {
            let mut s = rhs[i];
            for k in 0..i {
                s -= l[i * n + k] * rhs[k];
            }
            rhs[i] = s / l[i * n + i];
        }
        for i in (0..n).rev() {
            let mut s = rhs[i];
            for k in i + 1..n {
                s -= l[k * n + i] * rhs[k];
            }
            rhs[i] = s / l[i * n + i];
        }
        for (i, &d) in self.f.iter().enumerate() {
            u[d] = rhs[i];
        }
    }
}
