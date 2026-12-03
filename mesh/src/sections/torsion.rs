use std::collections::HashMap;

use osab_solver::sparse::{Pattern, SymMatrix};
use osab_solver::Error;

use super::bad;
use super::outline::{bounds, Region, CIRCLE_SIDES};
use super::properties::poly_moments;
use crate::geom::P2;
use crate::tri;

// ---- Torsion ----

/// The region as polygons for the torsion mesh: circles become inscribed 24-sided polygons.
fn torsion_polys(r: &Region) -> Vec<Vec<P2>> {
    let mut out = r.polys.clone();
    for &(c, rad, sign) in &r.circles {
        let mut p: Vec<P2> = (0..CIRCLE_SIDES)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / CIRCLE_SIDES as f64;
                [c[0] + rad * t.cos(), c[1] + rad * t.sin()]
            })
            .collect();
        if sign < 0.0 {
            p.reverse();
        }
        out.push(p);
    }
    out
}

/// Groups polygons into faces: each counterclockwise outline with the clockwise holes inside it.
fn faces(polys: &[Vec<P2>]) -> Vec<(Vec<P2>, Vec<Vec<P2>>)> {
    let signed = |p: &Vec<P2>| poly_moments(p).a;
    let mut out: Vec<(Vec<P2>, Vec<Vec<P2>>)> = polys
        .iter()
        .filter(|p| signed(p) > 0.0)
        .map(|p| (p.clone(), Vec::new()))
        .collect();
    for h in polys.iter().filter(|p| signed(p) < 0.0) {
        let c = h[0];
        let probe = [
            h.iter().map(|p| p[0]).sum::<f64>() / h.len() as f64,
            h.iter().map(|p| p[1]).sum::<f64>() / h.len() as f64,
        ];
        let _ = c;
        if let Some(f) = out
            .iter_mut()
            .find(|(o, _)| crate::geom::inside(probe, o, 0.0))
        {
            f.1.push(h.clone());
        }
    }
    out
}

/// Saint-Venant torsion constant of one face (an outline with holes): the warping function ω minimises
/// ½ ∫ g |∇ω - (v, -h)|² (g: the shear modulus factor of each material) and J = ∫ g (h² + v²) - ωᵀ f,
/// solved by quadratic triangles. `inner`: lines between two materials inside the face (kept as mesh
/// edges); `factor`: g at a point. `size`: the mesh's target edge length.
pub(super) fn face_torsion(
    outer: &[P2],
    holes: &[Vec<P2>],
    inner: &[Vec<P2>],
    factor: &dyn Fn(P2) -> f64,
    size: f64,
) -> Result<f64, Error> {
    let outer: &[P2] = &clean(outer);
    let holes: &[Vec<P2>] = &holes.iter().map(|h| clean(h)).collect::<Vec<_>>();
    let inner: &[Vec<P2>] = &inner.iter().map(|h| clean(h)).collect::<Vec<_>>();
    // Boundary points every `size` along each edge.
    let mut pts: Vec<P2> = Vec::new();
    let mut edges: Vec<[usize; 2]> = Vec::new();
    for ring in std::iter::once(outer)
        .chain(holes.iter().map(|h| h.as_slice()))
        .chain(inner.iter().map(|h| h.as_slice()))
    {
        let start = pts.len();
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            let n = ((crate::geom::dist(a, b) / size).ceil() as usize).max(1);
            for s in 0..n {
                pts.push(crate::geom::lerp(a, b, s as f64 / n as f64));
            }
        }
        let count = pts.len() - start;
        for k in 0..count {
            edges.push([start + k, start + (k + 1) % count]);
        }
    }
    let input = tri::Input {
        pts,
        fixed_edges: edges,
        outer,
        holes,
        h: size,
        origin: [0.0, 0.0],
        hot: &[],
    };
    let (nodes, tris) =
        tri::triangles(&input).map_err(|e| bad(format!("section torsion mesh: {e}")))?;
    let weights: Vec<f64> = tris
        .iter()
        .map(|t| {
            let c = [
                (nodes[t[0]][0] + nodes[t[1]][0] + nodes[t[2]][0]) / 3.0,
                (nodes[t[0]][1] + nodes[t[1]][1] + nodes[t[2]][1]) / 3.0,
            ];
            factor(c)
        })
        .collect();
    torsion_on(&nodes, &tris, &weights)
}

/// The polygon without repeated corners and corners on a straight line (a tee whose web is as wide as
/// its flange is a rectangle).
fn clean(p: &[P2]) -> Vec<P2> {
    let span = p
        .iter()
        .flat_map(|a| p.iter().map(move |b| crate::geom::dist(*a, *b)))
        .fold(0.0, f64::max);
    let mut q: Vec<P2> = p.to_vec();
    loop {
        let n = q.len();
        let drop = (0..n).find(|&k| {
            let (a, b, c) = (q[(k + n - 1) % n], q[k], q[(k + 1) % n]);
            crate::geom::dist(a, b) <= 1e-12 * span
                || crate::geom::cross(crate::geom::sub(b, a), crate::geom::sub(c, b)).abs()
                    <= 1e-12 * span * span
        });
        match drop {
            Some(k) if n > 3 => {
                q.remove(k);
            }
            _ => return q,
        }
    }
}

/// J on a triangle mesh, with quadratic (6-node) triangles: corner nodes and a node at each edge's middle.
fn torsion_on(corners: &[P2], tris: &[[usize; 3]], weights: &[f64]) -> Result<f64, Error> {
    let mut nodes: Vec<P2> = corners.to_vec();
    let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
    let mut elems: Vec<[usize; 6]> = Vec::with_capacity(tris.len());
    for t in tris {
        let mut e = [t[0], t[1], t[2], 0, 0, 0];
        for (k, (a, b)) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
            .into_iter()
            .enumerate()
        {
            let key = (a.min(b), a.max(b));
            let id = *mid.entry(key).or_insert_with(|| {
                nodes.push(crate::geom::lerp(corners[a], corners[b], 0.5));
                nodes.len() - 1
            });
            e[3 + k] = id;
        }
        elems.push(e);
    }
    let n = nodes.len();
    // ω is defined up to a constant: node 0 is held at 0, the others are the equations.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n - 1];
    for e in &elems {
        for &a in e {
            for &b in e {
                if a != b && a > 0 && b > 0 {
                    adj[a - 1].push(b - 1);
                }
            }
        }
    }
    for list in &mut adj {
        list.sort_unstable();
        list.dedup();
    }
    let pattern = std::sync::Arc::new(Pattern::new(&adj, &vec![1; n - 1]));
    let eq = |v: usize| pattern.first_equation(v - 1);
    let mut k = SymMatrix::new(pattern.clone());
    let mut f = vec![0.0; n];
    let mut ip = 0.0;
    // 3-point rule at the edge midpoints (exact for quadratics).
    const QP: [[f64; 3]; 3] = [[0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]];
    for (e, &gw) in elems.iter().zip(weights) {
        let [p1, p2, p3] = [nodes[e[0]], nodes[e[1]], nodes[e[2]]];
        let det = (p2[0] - p1[0]) * (p3[1] - p1[1]) - (p3[0] - p1[0]) * (p2[1] - p1[1]);
        if det <= 0.0 {
            return Err(bad("section torsion mesh: a triangle is turned over"));
        }
        let area = det / 2.0;
        // Gradients of the area coordinates L1, L2, L3.
        let g = [
            [(p2[1] - p3[1]) / det, (p3[0] - p2[0]) / det],
            [(p3[1] - p1[1]) / det, (p1[0] - p3[0]) / det],
            [(p1[1] - p2[1]) / det, (p2[0] - p1[0]) / det],
        ];
        let mut ke = [[0.0; 6]; 6];
        for l in QP {
            let w = gw * area / 3.0;
            // Shape function gradients: corners (4Li - 1) ∇Li, mid-edge 4(Li ∇Lj + Lj ∇Li).
            let mut dn = [[0.0; 2]; 6];
            for i in 0..3 {
                for c in 0..2 {
                    dn[i][c] = (4.0 * l[i] - 1.0) * g[i][c];
                }
            }
            for (m, (i, j)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
                for c in 0..2 {
                    dn[3 + m][c] = 4.0 * (l[i] * g[j][c] + l[j] * g[i][c]);
                }
            }
            let x = [
                l[0] * p1[0] + l[1] * p2[0] + l[2] * p3[0],
                l[0] * p1[1] + l[1] * p2[1] + l[2] * p3[1],
            ];
            ip += w * (x[0] * x[0] + x[1] * x[1]);
            for a in 0..6 {
                // f = ∫ g ∇N · (v, -h)
                f[e[a]] += w * (dn[a][0] * x[1] - dn[a][1] * x[0]);
                for b in 0..6 {
                    ke[a][b] += w * (dn[a][0] * dn[b][0] + dn[a][1] * dn[b][1]);
                }
            }
        }
        // Each pair of distinct nodes once.
        for a in 0..6 {
            for b in 0..6 {
                let (u, v) = (e[a], e[b]);
                if u > 0 && v > 0 && u <= v {
                    k.add(eq(u), eq(v), ke[a][b]);
                }
            }
        }
    }
    let (factor, _) = k
        .factorize()
        .map_err(|_| bad("section torsion: the mesh is not connected"))?;
    let mut rhs = vec![0.0; n - 1];
    for v in 1..n {
        rhs[eq(v)] = f[v];
    }
    factor.solve(&mut rhs);
    let wf: f64 = (1..n).map(|v| rhs[eq(v)] * f[v]).sum();
    Ok(ip - wf)
}

/// The torsion constant of a region: the sum over its separate faces.
pub(super) fn region_torsion(r: &Region, thin: f64) -> Result<f64, Error> {
    let polys = torsion_polys(r);
    let mut j = 0.0;
    for (outer, holes) in faces(&polys) {
        let (lo, hi) = bounds(std::slice::from_ref(&outer));
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let size = (thin / 3.0).min(span / 30.0);
        j += face_torsion(&outer, &holes, &[], &|_| 1.0, size)?;
    }
    Ok(j)
}
