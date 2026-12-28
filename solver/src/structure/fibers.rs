//! Vertical strain and curvature on one rectangular wall, in any corner order.
//! The host contains the linear terms. Nonlinear assembly and recovery add
//! only the difference from those terms, without changing the host block order.

use super::laws::{Component, LawPool, Owner};
use crate::dof::NDF;
use crate::elements::link::fiber_turns;
use crate::links::LinearLink;
use crate::model::{Area, HingeDirection, Model};
use crate::{arms, axes};
use std::collections::BTreeMap;

pub(crate) type FiberLoads = BTreeMap<usize, Vec<f64>>;

/// One fiber of a `fiber-frame` hinge link (`~hingeN`, H1): axial extension
/// `d_i = du1 + z_i dth2 - y_i dth3` over hinge length `L_p` (`eps_i = d_i / L_p`), `dth2` and `dth3` the turns of end j
/// beyond end i.
#[derive(Clone)]
pub(crate) struct LinkFiberRow {
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) steel: bool,
    /// Its stretch per unit of the link's R2 and R3 ([`fiber_turns`]).
    pub(crate) turns: [f64; 2],
    /// Local-nodes deformation row over the link's 12 joint DOFs (`[nodes[0]*6..+6, nodes[1]*6..+6]`).
    pub(crate) b_local: [f64; 12],
    /// Global-DOF projection `(joint * 6 + dof, coef)` for non-zero entries.
    pub(crate) b: Vec<(usize, f64)>,
    /// Linear elastic stiffness `E_i * A_i / L_p`.
    pub(crate) k: f64,
}

impl LinkFiberRow {
    pub(crate) fn deformation(&self, u: &[f64]) -> f64 {
        self.b.iter().map(|&(dof, c)| c * u[dof]).sum()
    }
}

/// Fiber section hosted on a `~hingeN` linear link (`LinkProperty::fiber_hinge`, H1).
#[derive(Clone)]
pub(crate) struct FiberLink {
    /// Index into `Structure::linear_links`.
    pub(crate) link: usize,
    /// Plastic hinge length `L_p`.
    pub(crate) length: f64,
    pub(crate) has_m2: bool,
    pub(crate) has_m3: bool,
    pub(crate) rows: Vec<LinkFiberRow>,
}

impl FiberLink {
    pub(crate) fn new(model: &Model, li: usize, l: &LinearLink) -> Option<Self> {
        let link = &model.links[l.index];
        let prop = model.link_property(link.property.as_ref()?)?;
        let fh = prop.fiber_hinge.as_ref()?;
        let has_m2 = fh.actions.contains(&HingeDirection::M2);
        let has_m3 = fh.actions.contains(&HingeDirection::M3);
        let mut rows = Vec::with_capacity(fh.fibers.len());
        for f in &fh.fibers {
            let mat = model.material(&f.material).expect("checked fiber material");
            let turns = fiber_turns(f.y, f.z);
            let mut b_local = [0.0f64; 12];
            for a in 0..12 {
                let mut v = l.b[0][a];
                if has_m2 {
                    v += turns[0] * l.b[4][a];
                }
                if has_m3 {
                    v += turns[1] * l.b[5][a];
                }
                b_local[a] = v;
            }
            let b: Vec<(usize, f64)> = (0..12)
                .filter(|&a| b_local[a] != 0.0)
                .map(|a| (l.nodes[a / NDF] * NDF + a % NDF, b_local[a]))
                .collect();
            rows.push(LinkFiberRow {
                y: f.y,
                z: f.z,
                steel: f.steel,
                turns,
                b_local,
                b,
                k: mat.e * f.area / fh.length,
            });
        }
        Some(Self {
            link: li,
            length: fh.length,
            has_m2,
            has_m3,
            rows,
        })
    }

    /// `12 x 12` linear elastic fiber stiffness matrix `sum_i k_i b_i b_i^T`.
    pub(crate) fn stiffness(&self) -> Vec<f64> {
        let mut k = vec![0.0f64; 144];
        for r in &self.rows {
            for i in 0..12 {
                let bi = r.b_local[i];
                if bi == 0.0 {
                    continue;
                }
                let kb = r.k * bi;
                for j in 0..12 {
                    k[i * 12 + j] += kb * r.b_local[j];
                }
            }
        }
        k
    }

    pub(super) fn components(
        &self,
        model: &Model,
        l: &LinearLink,
        pool: &mut LawPool,
        out: &mut Vec<Component>,
    ) {
        let link = &model.links[l.index];
        let prop = model
            .link_property(link.property.as_ref().expect("checked property"))
            .expect("checked property");
        let fh = prop.fiber_hinge.as_ref().expect("fiber hinge");
        for (direction, (row, f)) in self.rows.iter().zip(&fh.fibers).enumerate() {
            let mat = model.material(&f.material).expect("checked material");
            let nl = mat.nonlinear.as_ref().expect("checked material");
            out.push(Component {
                owner: Owner::FiberLink(self.link),
                direction,
                b: row.b.clone(),
                k_lin: row.k,
                law: pool.fiber(nl, self.length, f.area),
                static_stops: Vec::new(),
            });
        }
    }
}

#[derive(Clone)]
pub(crate) struct FiberWall {
    pub(crate) height: f64,
    width: f64,
    pub(crate) rows: Vec<Row>,
}

#[derive(Clone)]
pub(crate) struct Row {
    pub(crate) x: f64,
    pub(crate) steel: bool,
    // Vertical displacements of the corners, before insertion arms.
    b: [f64; 4],
    pub(crate) k: f64,
}

impl Row {
    fn projection(&self, nodes: &[usize], arms: Option<&[[f64; 3]]>) -> Vec<(usize, f64)> {
        let mut local = [0.; 24];
        for (i, v) in self.b.iter().enumerate() {
            local[6 * i + 2] = *v;
        }
        if let Some(arms) = arms {
            arms::to_joints(&mut local, arms);
        }
        local
            .iter()
            .enumerate()
            .filter(|(_, v)| **v != 0.)
            .map(|(i, &v)| (6 * nodes[i / 6] + i % 6, v))
            .collect()
    }

    pub(crate) fn own(&self, ends: &[f64], free: f64) -> f64 {
        super::laws::Deformation::new(self.deformation(ends), free).own
    }

    fn deformation(&self, ends: &[f64]) -> f64 {
        (0..4).map(|i| self.b[i] * ends[6 * i + 2]).sum()
    }
}

impl FiberWall {
    pub(crate) fn new(model: &Model, a: &Area, p: &[[f64; 3]]) -> Option<Box<Self>> {
        let sec = model.area_section(&a.section)?;
        let (section, thickness) = model
            .wall_fiber_section(a, sec)
            .expect("checked reinforcement")?;
        let axis = axes::area_axes(p, 0.)[0];
        let centre = axes::scale(axes::add(p[0], p[2]), 0.5);
        let x: [f64; 4] = std::array::from_fn(|i| axes::dot(axes::sub(p[i], centre), axis));
        let width = x[0].abs() * 2.;
        let height = (p[0][2] - p[2][2]).abs();
        let rows = section
            .fibers(width, thickness)
            .map(|f| {
                // h (B_ez + x_i B_kz): interpolate along each edge and subtract bottom from top.
                let b = std::array::from_fn(|i| {
                    (p[i][2] - centre[2]).signum() * (0.5 + x[i].signum() * f.x / width)
                });
                Row {
                    x: f.x,
                    steel: f.steel,
                    b,
                    k: f.material.e * f.area / height,
                }
            })
            .collect();
        Some(Box::new(Self {
            height,
            width,
            rows,
        }))
    }

    pub(super) fn components(
        &self,
        model: &Model,
        area: usize,
        nodes: &[usize],
        arms: Option<&[[f64; 3]]>,
        pool: &mut LawPool,
        out: &mut Vec<Component>,
    ) {
        let a = &model.areas[area];
        let sec = model.area_section(&a.section).expect("checked section");
        let (section, thickness) = model
            .wall_fiber_section(a, sec)
            .expect("checked reinforcement")
            .expect("fiber wall");
        for (direction, (row, f)) in self
            .rows
            .iter()
            .zip(section.fibers(self.width, thickness))
            .enumerate()
        {
            let material = f.material.nonlinear.as_ref().expect("checked material");
            let b = row.projection(nodes, arms);
            out.push(Component {
                owner: Owner::Fiber(area),
                direction,
                b,
                k_lin: row.k,
                law: pool.fiber(material, self.height, f.area),
                static_stops: Vec::new(),
            });
        }
    }

    pub(crate) fn add_linear(&self, k: &mut [f64]) {
        for r in &self.rows {
            for i in 0..4 {
                for j in 0..4 {
                    k[(6 * i + 2) * 24 + 6 * j + 2] += r.k * r.b[i] * r.b[j];
                }
            }
        }
    }

    /// Integrate the vertical part of grad(N)' S grad(N) at the actual fibers.
    /// For a common roof translation the sum is the section axial force / h.
    pub(crate) fn add_geometric(&self, k: &mut [f64], u: &[f64], forces: Option<&[f64]>) {
        for (idx, r) in self.rows.iter().enumerate() {
            // A continuing case supplies forces evaluated at the offset rows.
            // A separate linear load starts with no stress-free displacement.
            let force = forces.map_or_else(|| r.k * r.own(u, 0.), |v| v[idx]);
            for i in 0..4 {
                for j in 0..4 {
                    let v = force / self.height * r.b[i] * r.b[j];
                    for d in 0..3 {
                        k[(6 * i + d) * 24 + 6 * j + d] += v;
                    }
                }
            }
        }
    }

    pub(crate) fn correct(&self, end: &mut [f64], extra: &[f64], arm: Option<&[[f64; 3]]>) {
        let mut load = [0.; 24];
        for (r, f) in self.rows.iter().zip(extra) {
            for i in 0..4 {
                load[6 * i + 2] += r.b[i] * f;
            }
        }
        if let Some(arm) = arm {
            arms::to_joints(&mut load, arm)
        }
        for (a, b) in end.iter_mut().zip(load) {
            *a += b;
        }
    }
}

impl super::Structure<'_> {
    /// Strain at the two outer strip centres, including corner insertion arms.
    pub(crate) fn fiber_edges(&self, id: &crate::Id, steel: bool) -> [Vec<(usize, f64)>; 2] {
        let a = self
            .model
            .areas
            .iter()
            .position(|a| &a.id == id)
            .expect("checked wall");
        let (wall, nodes, arm) = self
            .shells
            .iter()
            .find(|e| e.area == a)
            .map(|e| (&e.fibers, e.nodes.as_slice(), e.arm.as_deref()))
            .or_else(|| {
                self.simplified_walls
                    .iter()
                    .find(|e| e.area == a)
                    .map(|e| (&e.fibers, e.nodes.as_slice(), e.arm.as_deref()))
            })
            .expect("checked element");
        let wall = wall.as_ref().expect("checked fiber section");
        let mut rows = wall.rows.iter().filter(|r| r.steel == steel);
        let Some(first) = rows.next() else {
            return [Vec::new(), Vec::new()];
        };
        let (mut min_row, mut max_row) = (first, first);
        for r in rows {
            if r.x < min_row.x {
                min_row = r;
            }
            if r.x > max_row.x {
                max_row = r;
            }
        }
        [min_row, max_row].map(|r| {
            let mut p = r.projection(nodes, arm);
            for (_, v) in &mut p {
                *v /= wall.height;
            }
            p
        })
    }
}
