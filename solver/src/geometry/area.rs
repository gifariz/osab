//! Area geometry: corner order, flatness and shape checks, local plane coordinates.

use crate::axes::{self, Axes, Vec3};

/// The round-off of a corner's distance off the mean plane, as a multiple of eps times the corners'
/// largest coordinate (or the area's size, if larger): a quad flat to that is flat.
const PLANE_ROUNDOFF: f64 = 4.0;

/// A warped quad (any corner off its mean plane by more than the round-off of its own coordinates,
/// `PLANE_ROUNDOFF`) is analysed as the flat element on its mean plane (through the corner centroid,
/// normal from the lines joining opposite mid-sides, as the local axes), with rigid arms along the
/// normal from each joint to its corner's projection there (docs/SOURCES.md). Returns those arms, or
/// None for a flat area or a triangle. However small the warp, the flat element alone would not be
/// free under the joints' rigid rotations: an offset h turning by θ moves its corner h θ in the plane,
/// a strain of about h / size (forces that do not balance).
pub fn warp_arms(p: &[Vec3], ax: &Axes) -> Option<Vec<Vec3>> {
    if p.len() != 4 {
        return None;
    }
    let c = axes::scale(p.iter().fold([0.0; 3], |s, q| axes::add(s, *q)), 0.25);
    let h: Vec<f64> = p
        .iter()
        .map(|q| axes::dot(axes::sub(*q, c), ax[2]))
        .collect();
    let far = p
        .iter()
        .flat_map(|q| q.iter())
        .fold(size(p), |m, v| m.max(v.abs()));
    if h.iter()
        .all(|v| v.abs() <= PLANE_ROUNDOFF * f64::EPSILON * far)
    {
        return None;
    }
    Some(h.iter().map(|v| axes::scale(ax[2], -v)).collect())
}

/// How far a quad's corners lie off its mean plane (the largest distance), and the twist: the largest angle
/// (degrees) between the normals at two corners (each normal square to the two sides meeting there).
pub fn warp(p: &[Vec3]) -> (f64, f64) {
    if p.len() != 4 {
        return (0.0, 0.0);
    }
    let ax = axes::area_axes(p, 0.0);
    let c = axes::scale(p.iter().fold([0.0; 3], |s, q| axes::add(s, *q)), 0.25);
    let off = p
        .iter()
        .map(|q| axes::dot(axes::sub(*q, c), ax[2]).abs())
        .fold(0.0, f64::max);
    let normals: Vec<Vec3> = (0..4)
        .map(|k| {
            let n = axes::cross(
                axes::sub(p[(k + 1) % 4], p[k]),
                axes::sub(p[(k + 3) % 4], p[k]),
            );
            axes::scale(n, 1.0 / axes::dot(n, n).sqrt())
        })
        .collect();
    let mut twist = 0.0f64;
    for i in 0..4 {
        for j in i + 1..4 {
            twist = twist.max(
                axes::dot(normals[i], normals[j])
                    .clamp(-1.0, 1.0)
                    .acos()
                    .to_degrees(),
            );
        }
    }
    (off, twist)
}

/// Size of an area: the largest distance between two corners (a quad's longer diagonal, a
/// triangle's longest side).
pub fn size(p: &[Vec3]) -> f64 {
    let d = |a: Vec3, b: Vec3| axes::dot(axes::sub(a, b), axes::sub(a, b)).sqrt();
    let mut s = 0.0f64;
    for i in 0..p.len() {
        for j in i + 1..p.len() {
            s = s.max(d(p[i], p[j]));
        }
    }
    s
}

/// An area's corners are analysed starting at the first corner (in the given order) at the lowest Z;
/// the direction is kept. Returns that corner's index.
pub fn first_corner(p: &[Vec3]) -> usize {
    let low = p.iter().fold(f64::INFINITY, |m, q| m.min(q[2]));
    let tol = 1e-9 * size(p).max(1.0);
    p.iter().position(|q| q[2] - low <= tol).unwrap_or(0)
}

/// Corner coordinates in the area's local 1-2 plane, relative to the corner centroid.
pub fn local_xy(p: &[Vec3], ax: &Axes) -> Vec<[f64; 2]> {
    let c = axes::scale(
        p.iter().fold([0.0; 3], |s, q| axes::add(s, *q)),
        1.0 / p.len() as f64,
    );
    p.iter()
        .map(|q| {
            let d = axes::sub(*q, c);
            [axes::dot(d, ax[0]), axes::dot(d, ax[1])]
        })
        .collect()
}

/// Inside angle (degrees) at each corner, in the area's plane.
fn corner_angles(xy: &[[f64; 2]]) -> Vec<f64> {
    let n = xy.len();
    let mut out = vec![0.0; n];
    for k in 0..n {
        let (prev, cur, next) = (xy[(k + n - 1) % n], xy[k], xy[(k + 1) % n]);
        let a = [prev[0] - cur[0], prev[1] - cur[1]];
        let b = [next[0] - cur[0], next[1] - cur[1]];
        // Counterclockwise corners: the inside angle turns from b to a.
        let ang = (b[0] * a[1] - b[1] * a[0]).atan2(b[0] * a[0] + b[1] * a[1]);
        out[k] = ang.to_degrees();
    }
    out
}

/// Why a 4- or 3-corner area cannot be analysed (not convex, degenerate), or None.
pub fn shape_problem(p: &[Vec3]) -> Option<String> {
    let s = size(p);
    if !(s > 1e-9) {
        return Some("its corners are (almost) at the same point".into());
    }
    if p.len() == 3 {
        let n = axes::cross(axes::sub(p[1], p[0]), axes::sub(p[2], p[0]));
        if !(axes::dot(n, n).sqrt() > 1e-9 * s * s) {
            return Some("its corners are in one line".into());
        }
        return None;
    }
    // Quads need not be flat: a warped quad is analysed on its mean plane (`warp_arms`).
    let ax = axes::area_axes(p, 0.0);
    let angles = corner_angles(&local_xy(p, &ax));
    if angles.iter().any(|a| !(*a > 1e-6 && *a < 180.0 - 1e-6)) {
        return Some(
            "it is not convex (every corner angle must be below 180 degrees, and corners must not cross)"
                .into(),
        );
    }
    None
}

/// Whether an area counts as a wall by its slope from horizontal (`wall_slope_deg`: 20 degrees by default).
pub fn is_wall_area(p: &[Vec3], wall_slope_deg: f64) -> bool {
    let normal = axes::area_axes(p, 0.0)[2];
    let slope = normal[2].abs().clamp(0.0, 1.0).acos().to_degrees();
    slope >= wall_slope_deg - 1e-9
}

/// Why a wall or slab element is not a flat rectangle (required by the simplified element), or None.
pub fn rectangle_problem(p: &[Vec3], kind: &str) -> Option<String> {
    if p.len() != 4 {
        return Some(format!(
            "the simplified {kind} element accepts rectangles only (got {} corners)",
            p.len()
        ));
    }
    let ax = axes::area_axes(p, 0.0);
    let angles = corner_angles(&local_xy(p, &ax));
    const RIGHT_ANGLE_TOL_DEG: f64 = 1e-2;
    if let Some(&bad) = angles
        .iter()
        .find(|&&a| (a - 90.0).abs() > RIGHT_ANGLE_TOL_DEG)
    {
        return Some(format!(
            "the simplified {kind} element accepts rectangles only (corner angle {bad:.2} degrees)"
        ));
    }
    let s = size(p);
    let (off, _) = warp(p);
    if off > 1e-4 * s {
        return Some(format!(
            "the simplified {kind} element accepts flat rectangles only (corners are out of plane)"
        ));
    }
    None
}

/// Elements in plan on a grid of cells, for asking which hold a point: each cell lists, in the elements' own
/// order, every element whose box widened by a margin touches it. `plan_shape` accepts a point only within about
/// 1e-9 of an element's size of it, far inside the margin, so the elements of the point's cell, tried in order,
/// give the first element of all that holds it.
pub struct PlanIndex {
    lo: [f64; 2],
    cell: f64,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<usize>>,
}

impl PlanIndex {
    /// `elems`: each element's number and its corners in plan, in ascending numbers.
    pub fn new(elems: Vec<(usize, Vec<[f64; 2]>)>) -> PlanIndex {
        let boxes: Vec<(usize, [f64; 2], [f64; 2])> = elems
            .iter()
            .map(|(i, p)| {
                let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for c in p {
                    for d in 0..2 {
                        lo[d] = lo[d].min(c[d]);
                        hi[d] = hi[d].max(c[d]);
                    }
                }
                let m = 1e-6 * (hi[0] - lo[0]).max(hi[1] - lo[1])
                    + 1e-9 * lo[0].abs().max(lo[1].abs()).max(1.0);
                (*i, [lo[0] - m, lo[1] - m], [hi[0] + m, hi[1] + m])
            })
            .collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for (_, l, h) in &boxes {
            for d in 0..2 {
                lo[d] = lo[d].min(l[d]);
                hi[d] = hi[d].max(h[d]);
            }
        }
        if boxes.is_empty() {
            return PlanIndex {
                lo: [0.0; 2],
                cell: 1.0,
                cols: 1,
                rows: 1,
                cells: vec![Vec::new()],
            };
        }
        let (w, h) = ((hi[0] - lo[0]).max(1e-300), (hi[1] - lo[1]).max(1e-300));
        let cell = (w * h / boxes.len() as f64).sqrt().max(w.max(h) / 4096.0);
        let cols = ((w / cell).ceil() as usize).clamp(1, 4096);
        let rows = ((h / cell).ceil() as usize).clamp(1, 4096);
        let mut index = PlanIndex {
            lo,
            cell,
            cols,
            rows,
            cells: vec![Vec::new(); cols * rows],
        };
        for (i, l, h) in boxes {
            let (i0, i1, j0, j1) = (
                index.at(l[0], 0),
                index.at(h[0], 0),
                index.at(l[1], 1),
                index.at(h[1], 1),
            );
            for j in j0..=j1 {
                for c in i0..=i1 {
                    index.cells[j * cols + c].push(i);
                }
            }
        }
        index
    }

    fn at(&self, x: f64, d: usize) -> usize {
        let n = if d == 0 { self.cols } else { self.rows };
        (((x - self.lo[d]) / self.cell).floor().max(0.0) as usize).min(n - 1)
    }

    /// The elements that may hold `q`, in ascending numbers (none when `q` is outside every element's box).
    pub fn candidates(&self, q: [f64; 2]) -> &[usize] {
        let span = [self.cols as f64 * self.cell, self.rows as f64 * self.cell];
        if !(0..2).all(|d| q[d] >= self.lo[d] && q[d] <= self.lo[d] + span[d]) {
            return &[];
        }
        &self.cells[self.at(q[1], 1) * self.cols + self.at(q[0], 0)]
    }
}

/// Shape function values of a 3- or 4-corner element at the point `q`, everything in plan (x, y): area
/// coordinates on a triangle, bilinear on a quad (its natural coordinates found by Newton's method). None
/// when `q` lies off the element.
pub fn plan_shape(p: &[[f64; 2]], q: [f64; 2]) -> Option<Vec<f64>> {
    let span = p
        .iter()
        .flat_map(|c| p.iter().map(move |d| (c[0] - d[0]).hypot(c[1] - d[1])))
        .fold(0.0f64, f64::max);
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    if p.len() == 3 {
        let a = cross(p[0], p[1], p[2]);
        if a == 0.0 {
            return None;
        }
        let s = vec![
            cross(q, p[1], p[2]) / a,
            cross(p[0], q, p[2]) / a,
            cross(p[0], p[1], q) / a,
        ];
        let tol = 1e-9;
        return s.iter().all(|v| *v >= -tol).then_some(s);
    }
    if p.len() != 4 || span == 0.0 {
        return None;
    }
    const XI: [[f64; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let n = |s: f64, t: f64| XI.map(|c| 0.25 * (1.0 + c[0] * s) * (1.0 + c[1] * t));
    let (mut s, mut t) = (0.0f64, 0.0f64);
    for _ in 0..50 {
        let w = n(s, t);
        let (mut x, mut j, mut k) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        for c in 0..4 {
            let ds = 0.25 * XI[c][0] * (1.0 + XI[c][1] * t);
            let dt = 0.25 * XI[c][1] * (1.0 + XI[c][0] * s);
            for d in 0..2 {
                x[d] += w[c] * p[c][d];
                j[d] += ds * p[c][d];
                k[d] += dt * p[c][d];
            }
        }
        let r = [q[0] - x[0], q[1] - x[1]];
        let det = j[0] * k[1] - j[1] * k[0];
        if det == 0.0 {
            return None;
        }
        let (a, b) = (
            (r[0] * k[1] - r[1] * k[0]) / det,
            (j[0] * r[1] - j[1] * r[0]) / det,
        );
        s += a;
        t += b;
        if a.abs() + b.abs() < 1e-14 {
            break;
        }
    }
    let tol = 1e-9;
    (s.abs() <= 1.0 + tol && t.abs() <= 1.0 + tol).then(|| n(s, t).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_rotates_axes_1_and_2_about_3() {
        let p = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let ax = axes::area_axes(&p, 90.0);
        let want = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        for r in 0..3 {
            for d in 0..3 {
                assert!((ax[r][d] - want[r][d]).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn shape_checks() {
        let warped = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.1],
            [0.0, 1.0, 0.0],
        ];
        // A warped quad is analysed (on its mean plane).
        assert!(shape_problem(&warped).is_none());
        let (off, twist) = warp(&warped);
        assert!((off - 0.025).abs() < 1e-3 && twist < 30.0, "{off} {twist}");
        let twisted = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
        ];
        let dart = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 2.0, 0.0],
        ];
        assert!(shape_problem(&dart).unwrap().contains("convex"));
        let bow = [
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        assert!(shape_problem(&bow).is_some());
        let long = [
            [0.0, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            [5.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let skew = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [3.5, 1.0, 0.0],
            [1.5, 1.0, 0.0],
        ];
        let ok = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.5, 0.0],
            [0.0, 1.5, 0.0],
        ];
        // Twisted, long, skewed or plain: each is analysed as it is (no message; shapes are explained in
        // the user guide).
        for q in [&twisted, &long, &skew, &ok] {
            assert!(shape_problem(q).is_none());
        }
    }

    /// The plan index gives the element a scan of all elements in order gives: the first that holds the
    /// point, for points at corners and on shared edges (held by several elements), inside and outside.
    #[test]
    fn the_plan_index_finds_the_first_element_a_full_scan_finds() {
        // A skewed 12 x 9 grid of quads, every third cell split into two triangles.
        let at = |i: usize, j: usize| {
            let (x, y) = (i as f64, j as f64);
            [
                1.3 * x + 0.21 * y + 0.05 * (x * y).sin(),
                0.9 * y + 0.13 * x,
            ]
        };
        let mut elems: Vec<Vec<[f64; 2]>> = Vec::new();
        for i in 0..12 {
            for j in 0..9 {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                if (i + j) % 3 == 0 {
                    elems.push(vec![q[0], q[1], q[2]]);
                    elems.push(vec![q[0], q[2], q[3]]);
                } else {
                    elems.push(q.to_vec());
                }
            }
        }
        let index = PlanIndex::new(elems.iter().cloned().enumerate().collect());
        let scan = |q: [f64; 2]| elems.iter().position(|e| plan_shape(e, q).is_some());
        let fast = |q: [f64; 2]| {
            index
                .candidates(q)
                .iter()
                .copied()
                .find(|&k| plan_shape(&elems[k], q).is_some())
        };
        let mut points = Vec::new();
        for i in 0..=12 {
            for j in 0..=9 {
                let (p, r) = (at(i, j), at((i + 1).min(12), j));
                points.push(p);
                points.push([(p[0] + r[0]) / 2.0, (p[1] + r[1]) / 2.0]);
                points.push([p[0] + 0.37, p[1] + 0.29]);
                points.push([p[0] - 0.61, p[1] - 0.83]);
            }
        }
        let mut held = 0;
        for q in points {
            assert_eq!(fast(q), scan(q), "{q:?}");
            held += usize::from(scan(q).is_some());
        }
        assert!(held > 300, "{held}");
    }
}
