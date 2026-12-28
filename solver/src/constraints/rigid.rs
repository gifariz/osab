//! Rigid bodies: joints joined by rigid links move as one rigid body (master/slave constraint).
//!
//! One joint of each body is its master; every other joint (a slave) follows it exactly:
//! u_slave = u_master + 罐_master 횞 r and 罐_slave = 罐_master, with r = x_slave ??x_master.
//! The analysis keeps equations for masters only and carries members, springs and loads at slaves over
//! to the master with the 6 횞 6 matrix of [`transform`]. No stiff numbers are involved, so the
//! constraint is exact (like a link with all DOFs fixed).

use std::collections::{HashMap, VecDeque};

use crate::axes::{self, Vec3};
use crate::model::{coords, Id, LinkKind, Model};
use crate::Error;

pub struct Bodies {
    /// Each node's carrier: the master of its rigid body, or the node itself.
    pub carrier: Vec<usize>,
    /// Offset of each node from its carrier (zero for carriers).
    pub offset: Vec<Vec3>,
    /// `(slave, link, parent)` for every slave, breadth-first from its master: `link` (an index into
    /// `model.links`) joins the slave to `parent`, which is the master or an earlier slave.
    pub tree: Vec<(usize, usize, usize)>,
}

impl Bodies {
    /// Builds the rigid bodies of a model whose links refer to existing joints. Fails when links form
    /// a closed loop or when more than one joint of a body has restraints.
    pub fn new(model: &Model) -> Result<Bodies, Error> {
        let n = model.nodes.len();
        let index: HashMap<&Id, usize> = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, nd)| (&nd.id, i))
            .collect();
        let mut root: Vec<usize> = (0..n).collect();
        fn find(root: &mut [usize], mut x: usize) -> usize {
            while root[x] != x {
                root[x] = root[root[x]];
                x = root[x];
            }
            x
        }
        let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
        // Rigid links only; a linear link's fixed directions are constraints of their own
        // ([`Ties::constrain`]).
        for (k, l) in model.links.iter().enumerate() {
            if l.kind != LinkKind::Rigid {
                continue;
            }
            let (Some(&a), Some(&b)) = (index.get(&l.nodes[0]), index.get(&l.nodes[1])) else {
                return Err(Error::Invalid(format!("link {}: unknown node", l.id)));
            };
            let (ra, rb) = (find(&mut root, a), find(&mut root, b));
            if ra == rb {
                return Err(Error::Invalid(format!(
                    "rigid link {} closes a loop: joints {} and {} are already joined rigidly by other \
                     links (remove one link of the loop; the body stays rigid)",
                    l.id, l.nodes[0], l.nodes[1]
                )));
            }
            root[ra] = rb;
            adj[a].push((b, k));
            adj[b].push((a, k));
        }

        let mut restrained = vec![[false; 6]; n];
        for s in &model.supports {
            if let (Some(&i), Ok(r)) = (index.get(&s.node), s.restraints()) {
                for (h, x) in restrained[i].iter_mut().zip(r) {
                    *h |= x;
                }
            }
        }
        let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in (0..n).filter(|&i| !adj[i].is_empty()) {
            groups.entry(find(&mut root, i)).or_default().push(i);
        }
        let tol = crate::constraints::diaphragm::tolerance(model);
        let mut masters: Vec<usize> = Vec::new();
        for members in groups.values() {
            let held: Vec<usize> = members
                .iter()
                .copied()
                .filter(|&i| restrained[i].iter().any(|x| *x))
                .collect();
            // The master: the restrained joint, so its restraints act directly on the body. Other joints of
            // the body may have restraints too when the master's restraints already hold them there (both
            // fixed, say): the first restrained joint whose restraints hold every other's is the master.
            let holds_at = |m: usize, s: usize| {
                let r = axes::sub(coords(&model.nodes[s]), coords(&model.nodes[m]));
                holds(restrained[m], r, restrained[s], tol)
            };
            let master = held
                .iter()
                .copied()
                .find(|&m| held.iter().all(|&s| s == m || holds_at(m, s)));
            match master {
                Some(m) => masters.push(m),
                None if held.is_empty() => masters.push(members[0]),
                None => {
                    let other = held[1..]
                        .iter()
                        .copied()
                        .find(|&s| !holds_at(held[0], s))
                        .unwrap_or(held[1]);
                    return Err(Error::Invalid(format!(
                        "joints {} and {} are joined by rigid links and both have restraints, and no joint's \
                         restraints hold all the others'; a rigid body can have restraints at one joint only, or \
                         at more joints when one joint's restraints already hold them all (for example every one \
                         fixed)",
                        model.nodes[held[0]].id, model.nodes[other].id
                    )));
                }
            }
        }
        masters.sort_unstable();

        let mut carrier: Vec<usize> = (0..n).collect();
        let mut offset = vec![[0.0; 3]; n];
        let mut tree = Vec::new();
        let mut seen = vec![false; n];
        for m in masters {
            seen[m] = true;
            let xm = coords(&model.nodes[m]);
            let mut queue = VecDeque::from([m]);
            while let Some(v) = queue.pop_front() {
                for &(w, k) in &adj[v] {
                    if !seen[w] {
                        seen[w] = true;
                        carrier[w] = m;
                        offset[w] = axes::sub(coords(&model.nodes[w]), xm);
                        tree.push((w, k, v));
                        queue.push_back(w);
                    }
                }
            }
        }
        Ok(Bodies {
            carrier,
            offset,
            tree,
        })
    }

    pub fn is_slave(&self, node: usize) -> bool {
        self.carrier[node] != node
    }
}

/// Whether a rigid body whose master is restrained in `rm` (UX UY UZ RX RY RZ) already holds a joint at
/// `r` from the master (global) where `rs` restrains it: the joint follows the master as u = u_m + 罐_m 횞 r,
/// 罐 = 罐_m, so u_x = u_xm + 罐y r_z - 罐z r_y is held when the master's UX is and, for each of the two terms,
/// the rotation is restrained or its arm is zero (within `tol`); u_y and u_z likewise; a rotation when the
/// master's is.
pub(crate) fn holds(rm: [bool; 6], r: Vec3, rs: [bool; 6], tol: f64) -> bool {
    let zero = |a: f64| a.abs() <= tol;
    let [rx, ry, rz] = r;
    let held = [
        rm[0] && (zero(rz) || rm[4]) && (zero(ry) || rm[5]),
        rm[1] && (zero(rx) || rm[5]) && (zero(rz) || rm[3]),
        rm[2] && (zero(ry) || rm[3]) && (zero(rx) || rm[4]),
        rm[3],
        rm[4],
        rm[5],
    ];
    rs.iter().zip(held).all(|(s, h)| !s || h)
}

pub type Mat6 = [[f64; 6]; 6];

/// How every joint's displacements follow the independent ones: u_node = 誇 T u_carrier over its parts.
/// A free joint is its own carrier; a rigid-body slave has one part (its master, [`transform`]); a
/// diaphragm slave two: itself for UZ, RX, RY and its master for UX, UY, RZ ([`in_plane`]).
pub struct Ties {
    /// Parts of each joint; `None` = the joint itself.
    pub parts: Vec<Option<Vec<(usize, Mat6)>>>,
    /// Per DOF (node * 6 + d): whether it is independent (gets an equation unless restrained).
    pub own: Vec<bool>,
    /// DOFs a linear link's fixed direction made dependent: their mass is passed to the DOFs they
    /// follow by the squares of the coefficients, without coupling terms ([`Ties::carry_mass`]).
    pub lumped: Vec<usize>,
    /// Joints whose masses follow other parts than their displacements: a rigid diaphragm's mass-only
    /// joints, their lateral mass carried to the master as if tied ([`Ties::tie_masses`]).
    pub mass_parts: HashMap<usize, Vec<(usize, Mat6)>>,
    /// Each equation [`Ties::constrain`] made a DOF dependent for, in order: what recovers its force.
    pub taken: Vec<Taken>,
}

/// An equation of [`Ties::constrain`] as it was taken: its dependent DOF's coefficient in the equation
/// written in the DOFs independent at that point, and every joint DOF that followed the dependent DOF then
/// (joint DOF, coefficient). Forces f at the joint DOFs (what the equations and the restraints supply, the
/// equations taken later removed) give the equation's force as 誇 coefficient f / `pivot`: carried to the
/// DOFs independent before it, only this equation acts on its dependent DOF.
pub struct Taken {
    pub pivot: f64,
    pub followers: Vec<(usize, f64)>,
}

impl Ties {
    /// Ties of rigid-link bodies and of diaphragm levels (the master first; none in a plane grid).
    pub fn new(
        n: usize,
        bodies: &Bodies,
        levels: &[crate::diaphragm::Level],
        x: impl Fn(usize) -> Vec3,
    ) -> Ties {
        let mut parts: Vec<Option<Vec<(usize, Mat6)>>> = vec![None; n];
        let mut own = vec![true; n * 6];
        for s in (0..n).filter(|&s| bodies.is_slave(s)) {
            parts[s] = Some(vec![(bodies.carrier[s], transform(bodies.offset[s]))]);
            own[s * 6..s * 6 + 6].fill(false);
        }
        for l in levels {
            let m = l.joints[0];
            for &s in &l.joints[1..] {
                let mut keep = [[0.0; 6]; 6];
                for d in [2, 3, 4] {
                    keep[d][d] = 1.0;
                    own[s * 6 + d] = true;
                }
                for d in [0, 1, 5] {
                    own[s * 6 + d] = false;
                }
                parts[s] = Some(vec![(s, keep), (m, in_plane(axes::sub(x(s), x(m))))]);
            }
        }
        Ties {
            parts,
            own,
            lumped: Vec::new(),
            mass_parts: HashMap::new(),
            taken: Vec::new(),
        }
    }

    /// Adds the constraint 誇 c u = 0 over joint DOFs (`eq`: DOF index node * 6 + d and its coefficient;
    /// joint DOFs may already be tied). The equation is first written in the independent DOFs; DOFs
    /// that `held` (restrained, zero) drop out. One of the rest becomes dependent: of the DOFs in
    /// `first` that are left, else of all, the one with the largest coefficient; u_s = -誇 (c_k / c_s)
    /// u_k is substituted in every joint that used it. With `lump`, the dependent DOF is `lumped` for
    /// the masses. Returns it, or `None` when nothing independent is left (the equation already holds: a direction
    /// the other ties or the restraints fix).
    pub fn constrain(
        &mut self,
        eq: &[(usize, f64)],
        first: &[usize],
        lump: bool,
        held: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        // In independent DOFs.
        // `size`: the largest single contribution, so that what cancels out (two links giving the
        // same equation, or a direction the ties already fix) is recognised as zero.
        let mut terms: Vec<(usize, f64)> = Vec::new();
        let mut size = 0.0f64;
        let mut add = |k: usize, v: f64| {
            size = size.max(v.abs());
            match terms.iter_mut().find(|(t, _)| *t == k) {
                Some((_, c)) => *c += v,
                None => terms.push((k, v)),
            }
        };
        for &(k, c) in eq {
            let (n, d) = (k / 6, k % 6);
            match &self.parts[n] {
                None => add(k, c),
                Some(parts) => {
                    for (carrier, t) in parts {
                        for (col, v) in t[d].iter().enumerate() {
                            if *v != 0.0 {
                                add(carrier * 6 + col, c * v);
                            }
                        }
                    }
                }
            }
        }
        terms.retain(|&(_, c)| c.abs() > 1e-10 * size);
        let largest = |only: &dyn Fn(usize) -> bool| {
            terms
                .iter()
                .filter(|(k, _)| !held(*k) && only(*k))
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .copied()
        };
        let (s, cs) = largest(&|k| first.contains(&k)).or_else(|| largest(&|_| true))?;
        let row: Vec<(usize, f64)> = terms
            .iter()
            .filter(|(k, _)| *k != s)
            .map(|&(k, c)| (k, -c / cs))
            .collect();
        let (sn, sd) = (s / 6, s % 6);
        if self.parts[sn].is_none() {
            self.parts[sn] = Some(vec![(sn, transform([0.0; 3]))]);
        }
        // Every part that uses the dependent DOF (column sd of a part carried by sn) uses its terms.
        let mut followers: Vec<(usize, f64)> = Vec::new();
        for (n, parts) in self
            .parts
            .iter_mut()
            .enumerate()
            .filter_map(|(n, p)| Some((n, p.as_mut()?)))
        {
            let mut extra: Vec<(usize, usize, f64)> = Vec::new();
            for (carrier, t) in parts.iter_mut() {
                if *carrier != sn {
                    continue;
                }
                for (r, trow) in t.iter_mut().enumerate() {
                    let v = std::mem::take(&mut trow[sd]);
                    if v != 0.0 {
                        followers.push((n * 6 + r, v));
                        extra.extend(row.iter().map(|&(k, c)| (r, k, v * c)));
                    }
                }
            }
            for (r, k, v) in extra {
                let (c, col) = (k / 6, k % 6);
                let at = match parts.iter().position(|(p, _)| *p == c) {
                    Some(i) => i,
                    None => {
                        parts.push((c, [[0.0; 6]; 6]));
                        parts.len() - 1
                    }
                };
                parts[at].1[r][col] += v;
            }
        }
        self.own[s] = false;
        if lump {
            self.lumped.push(s);
        }
        self.taken.push(Taken {
            pivot: cs,
            followers,
        });
        Some(s)
    }

    /// Parts that give `t` times a joint's displacements in the independent DOFs.
    fn rows_via(&self, node: usize, t: &Mat6) -> Vec<(usize, Mat6)> {
        match &self.parts[node] {
            None => vec![(node, *t)],
            Some(p) => p
                .iter()
                .map(|(c, pt)| {
                    let mut out = [[0.0; 6]; 6];
                    for (r, row) in out.iter_mut().enumerate() {
                        for (col, v) in row.iter_mut().enumerate() {
                            *v = (0..6).map(|k| t[r][k] * pt[k][col]).sum();
                        }
                    }
                    (*c, out)
                })
                .collect(),
        }
    }

    /// The masses of a rigid level's `mass_only` joints: UX, UY and RZ follow the master as if the joint
    /// were tied (u = u_m - 罐z (y - y_m), v = v_m + 罐z (x - x_m)), UZ, RX and RY the joint itself.
    pub fn tie_masses(&mut self, groups: &[crate::diaphragm::Level], x: impl Fn(usize) -> Vec3) {
        let mut vertical = [[0.0; 6]; 6];
        for d in [2, 3, 4] {
            vertical[d][d] = 1.0;
        }
        for g in groups
            .iter()
            .filter(|g| !g.semi_rigid && !g.joints.is_empty())
        {
            let m = g.joints[0];
            for &n in &g.mass_only {
                let mut parts = self.rows_via(n, &vertical);
                parts.extend(self.rows_via(m, &in_plane(axes::sub(x(n), x(m)))));
                self.mass_parts.insert(n, parts);
            }
        }
    }

    /// A joint's diagonal masses carried to its carriers: B巢 M B (through its `mass_parts` when it has
    /// them), except that the mass at a `lumped` DOF goes to each DOF it follows times the square of its
    /// coefficient (no coupling terms).
    pub fn carry_mass(&self, n: usize, m: &[f64; 6]) -> (Vec<usize>, Vec<f64>) {
        let own = self.parts[n].as_deref();
        let parts = self.mass_parts.get(&n).map(|p| p.as_slice()).or(own);
        let lumped: Vec<usize> = (0..6)
            .filter(|&d| m[d] != 0.0 && self.lumped.contains(&(n * 6 + d)))
            .collect();
        let mut d = vec![0.0; 36];
        for a in (0..6).filter(|a| !lumped.contains(a)) {
            d[a * 6 + a] = m[a];
        }
        let (carriers, mut mm) = self.carry_by(&[n], d, &|_| parts);
        if let Some(parts) = parts {
            let size = 6 * carriers.len();
            for &a in &lumped {
                for (c, t) in parts {
                    let at = 6 * carriers.iter().position(|x| x == c).expect("a carrier");
                    for (col, v) in t[a].iter().enumerate() {
                        mm[(at + col) * size + at + col] += m[a] * v * v;
                    }
                }
            }
        }
        (carriers, mm)
    }

    /// A stiffness matrix over `nodes` (6 DOFs each, row-major) carried over to their carriers: B巢 K B.
    /// Returns the carriers (each once) and the matrix over them.
    pub fn carry(&self, nodes: &[usize], k: Vec<f64>) -> (Vec<usize>, Vec<f64>) {
        self.carry_by(nodes, k, &|n| self.parts[n].as_deref())
    }

    /// [`Ties::carry`] with each node's parts given by `parts_of` (`None` = the node itself).
    fn carry_by<'a>(
        &self,
        nodes: &[usize],
        k: Vec<f64>,
        parts_of: &dyn Fn(usize) -> Option<&'a [(usize, Mat6)]>,
    ) -> (Vec<usize>, Vec<f64>) {
        if nodes.iter().all(|&n| parts_of(n).is_none()) {
            return (nodes.to_vec(), k);
        }
        let mut carriers: Vec<usize> = Vec::new();
        let mut slot = |c: usize| match carriers.iter().position(|&x| x == c) {
            Some(i) => i,
            None => {
                carriers.push(c);
                carriers.len() - 1
            }
        };
        let identity = transform([0.0; 3]);
        let maps: Vec<Vec<(usize, Mat6)>> = nodes
            .iter()
            .map(|&n| match parts_of(n) {
                None => vec![(slot(n), identity)],
                Some(p) => p.iter().map(|&(c, t)| (slot(c), t)).collect(),
            })
            .collect();
        let (s, m) = (6 * nodes.len(), 6 * carriers.len());
        // K B
        let mut kb = vec![0.0; s * m];
        for (bn, map) in maps.iter().enumerate() {
            for (ci, t) in map {
                for i in 0..s {
                    let row = &k[i * s + 6 * bn..i * s + 6 * bn + 6];
                    for c in 0..6 {
                        kb[i * m + 6 * ci + c] += (0..6).map(|r| row[r] * t[r][c]).sum::<f64>();
                    }
                }
            }
        }
        // B巢 (K B)
        let mut out = vec![0.0; m * m];
        for (bn, map) in maps.iter().enumerate() {
            for (ci, t) in map {
                for c in 0..6 {
                    for j in 0..m {
                        out[(6 * ci + c) * m + j] += (0..6)
                            .map(|r| t[r][c] * kb[(6 * bn + r) * m + j])
                            .sum::<f64>();
                    }
                }
            }
        }
        (carriers, out)
    }

    /// Forces at a node, as they act on its carriers (T巢 f for each part).
    pub fn carried(&self, n: usize, f: &[f64]) -> Vec<(usize, [f64; 6])> {
        match &self.parts[n] {
            None => vec![(n, f.try_into().expect("6 values"))],
            Some(p) => p
                .iter()
                .map(|(c, t)| (*c, apply_transposed(t, f)))
                .collect(),
        }
    }

    /// Sizes of forces at a node (`f`: absolute values) as they reach its carriers: |T|巢 |f| for each part,
    /// a bound on the size of every term the carried force is summed from (no cancellation).
    pub fn carried_sizes(&self, n: usize, f: &[f64]) -> Vec<(usize, [f64; 6])> {
        match &self.parts[n] {
            None => vec![(n, f.try_into().expect("6 values"))],
            Some(p) => p
                .iter()
                .map(|(c, t)| {
                    let mut out = [0.0; 6];
                    for (k, o) in out.iter_mut().enumerate() {
                        *o = (0..6).map(|r| t[r][k].abs() * f[r]).sum();
                    }
                    (*c, out)
                })
                .collect(),
        }
    }

    /// Fills in the displacements of the tied nodes from their carriers'.
    pub fn place(&self, u: &mut [f64]) {
        for (n, p) in self.parts.iter().enumerate() {
            let Some(p) = p else { continue };
            let mut un = [0.0; 6];
            for (c, t) in p {
                let v = apply(t, &u[c * 6..c * 6 + 6]);
                for d in 0..6 {
                    un[d] += v[d];
                }
            }
            u[n * 6..n * 6 + 6].copy_from_slice(&un);
        }
    }
}

/// The in-plane part of a rigid diaphragm, for a joint at offset `r` from its master: UX, UY and RZ follow
/// the master's (u = u_m - 罐z r_y, v = v_m + 罐z r_x); UZ, RX, RY rows are zero.
pub fn in_plane(r: Vec3) -> Mat6 {
    let mut t = [[0.0; 6]; 6];
    t[0][0] = 1.0;
    t[0][5] = -r[1];
    t[1][1] = 1.0;
    t[1][5] = r[0];
    t[5][5] = 1.0;
    t
}

/// 6 횞 6 matrix T with u_node = T u_carrier, for a node at offset `r` from its carrier:
/// translations get 罐 횞 r added, rotations are equal.
pub fn transform(r: Vec3) -> [[f64; 6]; 6] {
    let mut t = [[0.0; 6]; 6];
    for (d, row) in t.iter_mut().enumerate() {
        row[d] = 1.0;
    }
    // 罐 횞 r = (罐y rz ??罐z ry, 罐z rx ??罐x rz, 罐x ry ??罐y rx)
    t[0][4] = r[2];
    t[0][5] = -r[1];
    t[1][3] = -r[2];
    t[1][5] = r[0];
    t[2][3] = r[1];
    t[2][4] = -r[0];
    t
}

/// T u: carrier displacements -> node displacements.
pub fn apply(t: &[[f64; 6]; 6], u: &[f64]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (r, o) in out.iter_mut().enumerate() {
        *o = (0..6).map(|c| t[r][c] * u[c]).sum();
    }
    out
}

/// T巢 f: forces at the node -> the same forces acting on the carrier (moved to its position).
pub fn apply_transposed(t: &[[f64; 6]; 6], f: &[f64]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (c, o) in out.iter_mut().enumerate() {
        *o = (0..6).map(|r| t[r][c] * f[r]).sum();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_master_holds_what_its_restraints_and_the_arm_fix() {
        let t = true;
        let f = false;
        let fixed = [t; 6];
        let pinned = [t, t, t, f, f, f];
        let tol = 1e-9;
        // A fixed master holds everything anywhere.
        assert!(holds(fixed, [1.0, 2.0, 3.0], fixed, tol));
        // A pinned master holds translations only along a zero arm (the same point within tol).
        assert!(holds(pinned, [0.0, 0.0, 1e-12], pinned, tol));
        assert!(!holds(pinned, [1.0, 0.0, 0.0], [f, f, t, f, f, f], tol));
        // Arm along X: u_x = u_xm + 罐y r_z - 罐z r_y needs no rotation; u_z = u_zm - 罐y r_x needs RY;
        // u_y = u_ym + 罐z r_x needs RZ.
        let no_ry = [t, t, t, t, f, t];
        let along_x = [1.0, 0.0, 0.0];
        assert!(holds([t, f, f, f, f, f], along_x, [t, f, f, f, f, f], tol));
        assert!(!holds(no_ry, along_x, [f, f, t, f, f, f], tol));
        assert!(holds(no_ry, along_x, [t, t, f, f, f, f], tol));
        assert!(!holds(no_ry, along_x, [f, f, f, f, t, f], tol));
        // Arm along Z: u_x needs RY, u_y needs RX, u_z needs none.
        let along_z = [0.0, 0.0, 2.0];
        assert!(holds([f, f, t, f, f, f], along_z, [f, f, t, f, f, f], tol));
        assert!(!holds(no_ry, along_z, [t, f, f, f, f, f], tol));
        assert!(holds(no_ry, along_z, [f, t, t, t, f, t], tol));
    }

    #[test]
    fn transform_moves_with_the_rotation() {
        // Rotation about Z at the master moves a slave at +X along +Y.
        let t = transform([2.0, 0.0, 0.0]);
        let u = apply(&t, &[0.0, 0.0, 0.0, 0.0, 0.0, 0.1]);
        assert_eq!(u, [0.0, 0.2, 0.0, 0.0, 0.0, 0.1]);
        // A force at the slave gives the master the same force plus r x F.
        let f = apply_transposed(&t, &[0.0, 0.0, -5.0, 0.0, 0.0, 0.0]);
        assert_eq!(f, [0.0, 0.0, -5.0, 0.0, 10.0, 0.0]);
    }

    #[test]
    fn constraints_substitute_and_skip_what_already_holds() {
        // Joints 0, 1, 2 free; joint 2 a diaphragm slave of joint 1 (UX, UY, RZ).
        let mut keep = [[0.0; 6]; 6];
        for k in [2, 3, 4] {
            keep[k][k] = 1.0;
        }
        let mut ties = Ties {
            parts: vec![
                None,
                None,
                Some(vec![(2, keep), (1, in_plane([0.0, 3.0, 0.0]))]),
            ],
            own: (0..18)
                .map(|k| !(k >= 12 && [0, 1, 5].contains(&(k % 6))))
                .collect(),
            lumped: Vec::new(),
            mass_parts: HashMap::new(),
            taken: Vec::new(),
        };
        // UY of joint 2 equals UY of joint 0: uy1 + 0 rz1 = uy0 (joint 2 is beside joint 1 along Y).
        let eq = [(2 * 6 + 1, 1.0), (1, -1.0)];
        let s = ties
            .constrain(&eq, &[], true, |_| false)
            .expect("a dependent DOF");
        assert!(s == 1 || s == 7, "{s}");
        // The same equation again already holds.
        assert_eq!(ties.constrain(&eq, &[], true, |_| false), None);
        // Placing: joint 2 follows joint 1, which (or joint 0) follows the other.
        let mut u = vec![0.0; 18];
        u[if s == 1 { 7 } else { 1 }] = 0.25;
        ties.place(&mut u);
        assert_eq!((u[1], u[7], u[13]), (0.25, 0.25, 0.25));
        // A restrained DOF stays as the dependent DOF's carrier: x0 = x1 with x0 held makes x1 follow x0
        // (zero displacement when placed, and forces at x1 carry into x0's support reaction).
        assert_eq!(
            ties.constrain(&[(0, 1.0), (6, -1.0)], &[], false, |k| k == 0),
            Some(6)
        );
        let carried = ties.carried(1, &[10.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(carried
            .iter()
            .any(|&(c, f)| c == 0 && (f[0] - 10.0).abs() < 1e-12));
        let mut u_held = vec![0.0; 18];
        u_held[6] = 1.0;
        ties.place(&mut u_held);
        assert_eq!(u_held[6], 0.0);
    }

    #[test]
    fn carry_moves_stiffness_to_the_carriers() {
        let free = Ties {
            parts: vec![None, None],
            own: vec![true; 12],
            lumped: Vec::new(),
            mass_parts: HashMap::new(),
            taken: Vec::new(),
        };
        let k: Vec<f64> = (0..144).map(|v| v as f64).collect();
        assert_eq!(free.carry(&[0, 1], k.clone()), (vec![0, 1], k));
        // Spring of stiffness 3 in UY at a rigid-body slave 2 m along X: master gets k (UY, RZ) coupling.
        let mut d = vec![0.0; 36];
        d[6 + 1] = 3.0;
        let body = Ties {
            parts: vec![None, Some(vec![(0, transform([2.0, 0.0, 0.0]))])],
            own: [vec![true; 6], vec![false; 6]].concat(),
            lumped: Vec::new(),
            mass_parts: HashMap::new(),
            taken: Vec::new(),
        };
        let (nodes, kc) = body.carry(&[1], d.clone());
        assert_eq!(nodes, vec![0]);
        assert_eq!((kc[6 + 1], kc[6 + 5], kc[5 * 6 + 5]), (3.0, 6.0, 12.0));
        // The same spring at a diaphragm slave: UY and RZ go to the master, UZ, RX, RY stay its own.
        let mut keep = [[0.0; 6]; 6];
        for k in [2, 3, 4] {
            keep[k][k] = 1.0;
        }
        let dia = Ties {
            parts: vec![None, Some(vec![(1, keep), (0, in_plane([2.0, 0.0, 0.0]))])],
            own: vec![true; 12],
            lumped: Vec::new(),
            mass_parts: HashMap::new(),
            taken: Vec::new(),
        };
        let (nodes, kc) = dia.carry(&[1], d);
        assert_eq!(nodes, vec![1, 0]);
        assert_eq!(
            (kc[7 * 12 + 7], kc[7 * 12 + 11], kc[11 * 12 + 11]),
            (3.0, 6.0, 12.0)
        );
        assert!(kc[..72].iter().all(|v| *v == 0.0));
    }
}
