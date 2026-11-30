//! Plane geometry: 2D points in an area's plane, the plane itself, polygons and segments.

use osab_solver::axes::{self, Axes, Vec3};

pub type P2 = [f64; 2];

pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn scale(a: P2, s: f64) -> P2 {
    [a[0] * s, a[1] * s]
}

pub fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// z of the 3D cross product.
pub fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn norm(a: P2) -> f64 {
    dot(a, a).sqrt()
}

pub fn dist(a: P2, b: P2) -> f64 {
    norm(sub(a, b))
}

pub fn lerp(a: P2, b: P2, t: f64) -> P2 {
    add(a, scale(sub(b, a), t))
}

/// Twice the signed area of triangle a b c (> 0 counterclockwise).
pub fn orient(a: P2, b: P2, c: P2) -> f64 {
    cross(sub(b, a), sub(c, a))
}

/// Signed area of a polygon (> 0 counterclockwise).
pub fn area(p: &[P2]) -> f64 {
    let n = p.len();
    (0..n).map(|k| cross(p[k], p[(k + 1) % n])).sum::<f64>() / 2.0
}

/// Distance from `p` to segment a-b.
pub fn seg_dist(p: P2, a: P2, b: P2) -> f64 {
    let d = sub(b, a);
    let l2 = dot(d, d);
    if l2 == 0.0 {
        return dist(p, a);
    }
    let t = (dot(sub(p, a), d) / l2).clamp(0.0, 1.0);
    dist(p, lerp(a, b, t))
}

/// Inside test for a polygon (even-odd rule); points on the boundary count as inside when within `tol`.
pub fn inside(p: P2, poly: &[P2], tol: f64) -> bool {
    let n = poly.len();
    if (0..n).any(|k| seg_dist(p, poly[k], poly[(k + 1) % n]) <= tol) {
        return true;
    }
    let mut c = false;
    for k in 0..n {
        let (a, b) = (poly[k], poly[(k + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                c = !c;
            }
        }
    }
    c
}

/// Parameters (t on a-b, u on c-d) where two segments cross, if they do (ends included within `tol`
/// relative to the segment lengths). Parallel segments give None.
pub fn seg_cross(a: P2, b: P2, c: P2, d: P2, tol: f64) -> Option<(f64, f64)> {
    let r = sub(b, a);
    let s = sub(d, c);
    let den = cross(r, s);
    if den.abs() <= 1e-12 * norm(r) * norm(s) {
        return None;
    }
    let t = cross(sub(c, a), s) / den;
    let u = cross(sub(c, a), r) / den;
    let (tt, tu) = (tol / norm(r), tol / norm(s));
    (t >= -tt && t <= 1.0 + tt && u >= -tu && u <= 1.0 + tu).then_some((t, u))
}

/// An area's plane: origin, local axes (rows 1, 2, 3 = normal) and the conversions to 2D (u, v) along
/// local 1 and 2. A polygon whose corners are not in one plane has a `surface`: 2D points are placed on
/// it (height along the normal), so its mesh joints lie on the surface through its edges.
#[derive(Debug, Clone)]
pub struct Plane {
    pub origin: Vec3,
    pub axes: Axes,
    pub surface: Option<std::sync::Arc<Surface>>,
}

impl Plane {
    pub fn flat(origin: Vec3, axes: Axes) -> Plane {
        Plane {
            origin,
            axes,
            surface: None,
        }
    }

    pub fn to2(&self, p: Vec3) -> P2 {
        let d = axes::sub(p, self.origin);
        [axes::dot(d, self.axes[0]), axes::dot(d, self.axes[1])]
    }

    pub fn to3(&self, p: P2) -> Vec3 {
        let h = self.surface.as_ref().map_or(0.0, |s| s.height(p));
        axes::add(
            self.origin,
            axes::add(
                axes::add(
                    axes::scale(self.axes[0], p[0]),
                    axes::scale(self.axes[1], p[1]),
                ),
                axes::scale(self.axes[2], h),
            ),
        )
    }

    /// Distance of a 3D point from the plane (from the surface, along the normal, when there is one).
    pub fn offset(&self, p: Vec3) -> f64 {
        let h = self.surface.as_ref().map_or(0.0, |s| s.height(self.to2(p)));
        (axes::dot(axes::sub(p, self.origin), self.axes[2]) - h).abs()
    }

    /// The largest height of the surface (0 when flat): boxes around the plane grow by it.
    pub fn bulge(&self) -> f64 {
        self.surface.as_ref().map_or(0.0, |s| s.bulge)
    }
}

/// The surface through a polygon's edges whose corners are not in one plane: the corners' heights off
/// the plane (along its normal), interpolated by mean value coordinates (Floater 2003; Hormann and Floater
/// 2006 for any polygon), which are linear along each edge (so the surface passes through the straight
/// edges between the corners) and give a flat polygon no height. Outside the polygon: the height at the
/// nearest point of its edges.
#[derive(Debug)]
pub struct Surface {
    corners: Vec<P2>,
    heights: Vec<f64>,
    size: f64,
    bulge: f64,
}

impl Surface {
    pub fn new(corners: Vec<P2>, heights: Vec<f64>) -> Surface {
        let size = corners
            .iter()
            .flat_map(|a| corners.iter().map(move |b| dist(*a, *b)))
            .fold(0.0, f64::max);
        // Mean value coordinates of a non-convex polygon can be negative: allow some overshoot.
        let bulge = 2.0 * heights.iter().fold(0.0f64, |m, h| m.max(h.abs()));
        Surface {
            corners,
            heights,
            size,
            bulge,
        }
    }

    pub fn height(&self, q: P2) -> f64 {
        let (c, z) = (&self.corners, &self.heights);
        let n = c.len();
        let along = |k: usize, t: f64| z[k] + (z[(k + 1) % n] - z[k]) * t.clamp(0.0, 1.0);
        if !inside(q, c, 0.0) {
            // The nearest edge point.
            let (mut best, mut at) = (f64::INFINITY, 0.0);
            for k in 0..n {
                let (a, b) = (c[k], c[(k + 1) % n]);
                let ab = sub(b, a);
                let l2 = dot(ab, ab);
                let t = if l2 > 0.0 {
                    (dot(sub(q, a), ab) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d = dist(q, lerp(a, b, t));
                if d < best {
                    best = d;
                    at = along(k, t);
                }
            }
            return at;
        }
        let d: Vec<P2> = c.iter().map(|v| sub(*v, q)).collect();
        let r: Vec<f64> = d.iter().map(|v| norm(*v)).collect();
        if let Some(k) = (0..n).find(|&k| r[k] <= 1e-14 * self.size) {
            return z[k];
        }
        // tan(a/2) of the angle a at q between corners k and k+1, in the form that keeps its digits.
        let mut tan_half = vec![0.0; n];
        for k in 0..n {
            let (a, b) = (d[k], d[(k + 1) % n]);
            let (det, dp, rr) = (cross(a, b), dot(a, b), r[k] * r[(k + 1) % n]);
            if dp < 0.0 && det.abs() <= 1e-13 * rr {
                // On the edge: linear along it.
                return along(k, r[k] / (r[k] + r[(k + 1) % n]));
            }
            tan_half[k] = if dp >= 0.0 {
                det / (rr + dp)
            } else {
                (rr - dp) / det
            };
        }
        let (mut sw, mut swz) = (0.0, 0.0);
        for k in 0..n {
            let w = (tan_half[(k + n - 1) % n] + tan_half[k]) / r[k];
            sw += w;
            swz += w * z[k];
        }
        swz / sw
    }
}

pub fn dist3(a: Vec3, b: Vec3) -> f64 {
    let d = axes::sub(a, b);
    axes::dot(d, d).sqrt()
}

/// Position of `p` along segment a-b (0 at a, 1 at b) when it lies on the segment's line within `tol`,
/// else None.
pub fn on_segment3(p: Vec3, a: Vec3, b: Vec3, tol: f64) -> Option<f64> {
    let d = axes::sub(b, a);
    let l2 = axes::dot(d, d);
    if l2 == 0.0 {
        return None;
    }
    let t = axes::dot(axes::sub(p, a), d) / l2;
    let q = axes::add(a, axes::scale(d, t));
    (dist3(p, q) <= tol).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An L-shaped polygon (non-convex) and a few points inside, on edges and outside.
    fn l_shape() -> (Vec<P2>, Vec<P2>) {
        let c = vec![
            [0.0, 0.0],
            [8.0, 0.0],
            [8.0, 4.0],
            [4.0, 4.0],
            [4.0, 8.0],
            [0.0, 8.0],
        ];
        let mut q = Vec::new();
        for i in 0..=40 {
            for j in 0..=40 {
                q.push([-1.0 + 0.25 * i as f64, -1.0 + 0.25 * j as f64]);
            }
        }
        (c, q)
    }

    #[test]
    fn the_surface_passes_through_the_corners_and_the_straight_edges() {
        let (c, q) = l_shape();
        let z = vec![0.0, 0.03, -0.02, 0.05, 0.01, -0.04];
        let s = Surface::new(c.clone(), z.clone());
        for k in 0..c.len() {
            assert!((s.height(c[k]) - z[k]).abs() < 1e-15);
            let (a, b) = (c[k], c[(k + 1) % c.len()]);
            for t in [1e-12, 0.1, 0.37, 0.5, 0.9, 1.0 - 1e-12] {
                let want = z[k] + (z[(k + 1) % c.len()] - z[k]) * t;
                let h = s.height(lerp(a, b, t));
                assert!((h - want).abs() < 1e-12, "edge {k} at {t}: {h} vs {want}");
            }
        }
        // Just inside and just outside an edge: close to the edge's value (continuous).
        for e in [1e-9, 1e-6] {
            let want = 0.03 + (-0.02 - 0.03) * 0.5;
            for p in [[8.0 - e, 2.0], [8.0 + e, 2.0]] {
                assert!((s.height(p) - want).abs() < 1e-5, "{p:?}: {}", s.height(p));
            }
        }
        // Bounded everywhere near the polygon.
        for p in q {
            assert!(s.height(p).abs() <= s.bulge, "{p:?}");
        }
    }

    #[test]
    fn corners_in_one_plane_give_that_plane() {
        // Heights of a tilted plane: reproduced exactly inside (linear precision), so a flat polygon is
        // unchanged.
        let (c, q) = l_shape();
        let plane = |p: P2| 0.013 * p[0] - 0.021 * p[1] + 0.4;
        let s = Surface::new(c.clone(), c.iter().map(|p| plane(*p)).collect());
        for p in q.into_iter().filter(|p| inside(*p, &c, 0.0)) {
            assert!((s.height(p) - plane(p)).abs() < 1e-12, "{p:?}");
        }
    }
}
