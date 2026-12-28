//! Edge constraints (on by default for floors and walls): every joint lying on an
//! edge of a shell element, between its two corners, is tied to that edge.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

use osab_solver::axes::Vec3;
use osab_solver::model::{coords, EdgeConstraint, Model};

use crate::geom;

/// A multiply-rotate hash for the grid's cells (the grid is only looked up: the hash decides no result).
#[derive(Default)]
struct CellHasher(u64);

impl Hasher for CellHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

type Cells = BuildHasherDefault<CellHasher>;

/// Joints lying inside an edge of an area element (within `Model::edge_tie` of it, and that far from its
/// ends), one record per joint and element edge.
pub fn find(m: &Model) -> Vec<EdgeConstraint> {
    if m.areas.is_empty() {
        return Vec::new();
    }
    let xyz: Vec<Vec3> = m.nodes.iter().map(coords).collect();
    let index: HashMap<&osab_solver::Id, usize> = m
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    // Joints in a grid of cells about the size of an element edge.
    let mut edge_len = Vec::new();
    for a in &m.areas {
        for k in 0..a.nodes.len() {
            let (Some(&i), Some(&j)) = (
                index.get(&a.nodes[k]),
                index.get(&a.nodes[(k + 1) % a.nodes.len()]),
            ) else {
                continue;
            };
            edge_len.push(geom::dist3(xyz[i], xyz[j]));
        }
    }
    edge_len.sort_by(|a, b| a.total_cmp(b));
    let cell = edge_len
        .get(edge_len.len() / 2)
        .copied()
        .unwrap_or(1.0)
        .max(m.edge_tie());
    let key = |p: Vec3| p.map(|v| (v / cell).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>, Cells> = HashMap::default();
    // Do not tie both coincident ends of a zero-length link (e.g. a mesh-made hinge link) to an area
    // edge: keep the object/first joint on the edge and skip the new coincident hinge joint.
    let skip_hinge_end: HashSet<usize> = m
        .links
        .iter()
        .filter(|l| l.direction.is_some())
        .filter_map(|l| {
            let skip = if l.nodes[0].0.starts_with('~') && !l.nodes[1].0.starts_with('~') {
                &l.nodes[0]
            } else {
                &l.nodes[1]
            };
            index.get(skip).copied()
        })
        .collect();
    for (i, p) in xyz.iter().enumerate() {
        if !skip_hinge_end.contains(&i) {
            grid.entry(key(*p)).or_default().push(i);
        }
    }
    let tol = m.edge_tie();
    // A joint within `tol` of an edge lies in the edge's box widened by `tol` (and the margin, far above
    // rounding): only the cells that box touches can hold one. Their order is the order the cells around the
    // edge were read in before, so the joints found come in the same order.
    let reach = tol * (1.0 + 1e-6) + 1e-9 * cell;
    let mut out = Vec::new();
    for a in &m.areas {
        if a.opening {
            continue;
        }
        let n = a.nodes.len();
        let corners: Vec<Option<usize>> = a.nodes.iter().map(|id| index.get(id).copied()).collect();
        for k in 0..n {
            let (ida, idb) = (&a.nodes[k], &a.nodes[(k + 1) % n]);
            let (Some(ia), Some(ib)) = (corners[k], corners[(k + 1) % n]) else {
                continue;
            };
            let (pa, pb) = (xyz[ia], xyz[ib]);
            let len = geom::dist3(pa, pb);
            let lo = key([0, 1, 2].map(|d| pa[d].min(pb[d]) - reach));
            let hi = key([0, 1, 2].map(|d| pa[d].max(pb[d]) + reach));
            let mut found: Vec<(f64, usize)> = Vec::new();
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        let Some(list) = grid.get(&[x, y, z]) else {
                            continue;
                        };
                        for &j in list {
                            // A corner of the area itself (by its joint; two ids name two joints).
                            if corners.contains(&Some(j)) {
                                continue;
                            }
                            if let Some(t) = geom::on_segment3(xyz[j], pa, pb, tol) {
                                if t * len > tol && (1.0 - t) * len > tol {
                                    found.push((t, j));
                                }
                            }
                        }
                    }
                }
            }
            found.sort_by(|x, y| x.0.total_cmp(&y.0));
            for (_, j) in found {
                out.push(EdgeConstraint {
                    area: a.id.clone(),
                    edge: [ida.clone(), idb.clone()],
                    node: m.nodes[j].id.clone(),
                });
            }
        }
    }
    out
}
