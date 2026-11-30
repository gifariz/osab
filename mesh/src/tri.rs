//! Quad-dominant mesh of an irregular face: a square lattice of spacing h inside the face, a constrained
//! Delaunay triangulation of the lattice, the boundary and fixed points, triangles paired into quads
//! (best pairs first), then smoothing that keeps the boundary. Where that leaves an element edge over h, the
//! lattice again with a narrower band and edge splitting keep every edge within 1.1 h (`mesh`). Written from the textbook methods
//! (Bowyer-Watson insertion, edge recovery by flips, greedy pairing, Laplacian smoothing).

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

use crate::geom::{self, P2};
use crate::grade;

/// A multiply-rotate hash for the index pairs of edges (the maps are only looked up, or their entries sorted
/// before use, so the hash decides no result; the default one cost a third of the triangulation's time).
#[derive(Default)]
struct PairHasher(u64);

impl Hasher for PairHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

type Pairs = BuildHasherDefault<PairHasher>;
type EdgeMap<V> = HashMap<(usize, usize), V, Pairs>;
type EdgeSet = HashSet<(usize, usize), Pairs>;

/// What to mesh: `pts` (boundary and fixed points; they stay where they are), the edges that must
/// appear (`fixed_edges`, index pairs), the face as polygons (`outer` counterclockwise, `holes`), the
/// target size and the lattice's origin (its rows and columns follow the area's local axes).
pub struct Input<'a> {
    pub pts: Vec<P2>,
    pub fixed_edges: Vec<[usize; 2]>,
    pub outer: &'a [P2],
    pub holes: &'a [Vec<P2>],
    pub h: f64,
    pub origin: P2,
    /// Grading (`crate::grade`): the lattice gets half spacing near these corners. Empty: none.
    pub hot: &'a [P2],
}

/// The mesh: all points (the given ones first, unchanged) and elements (3 or 4 indices, counterclockwise).
pub struct Output {
    pub pts: Vec<P2>,
    pub elems: Vec<Vec<usize>>,
    /// The longest element edge left over `MAX_EDGE` x the size (its length and midpoint), when the mesh
    /// could not be divided further; None when every edge is within it.
    pub long_edge: Option<(f64, P2)>,
}

/// Pairs need corner angles within this many degrees of 90 to become a quad.
const MAX_SKEW: f64 = 60.0;
const SMOOTH_PASSES: usize = 8;

/// No element edge longer than this many times the set size (edges of the face's own boundary, divided to
/// the size already, are not counted).
const MAX_EDGE: f64 = 1.1;
/// The second mesh: lattice spacing as a share of the size, and the band along fixed edges and points with
/// no lattice point as a share of that spacing. At the size itself the lattice's rows pass through joints
/// drawn at multiples of the size, so the mesh around them is alike at half the size and a floor meshed
/// finer and finer converges evenly.
const FINE_LATTICE: f64 = 1.0;
const FINE_GAP: f64 = 0.3;
/// Rounds of splitting edges over `MAX_EDGE` x the size, and how near another point (share of the size) a
/// split point may come.
const SPLIT_ROUNDS: usize = 6;
const SPLIT_GAP: f64 = 0.3;

/// The mesh of the face. First the lattice at the size, smoothed: kept when no element edge is over the
/// size. Otherwise the lattice with a narrower band, smoothed so that no move lengthens a point's longest
/// edge past the size, and the edges still over `MAX_EDGE` x the size split at their midpoints, again until
/// none is left; a round whose triangulation fails gives the last good mesh, and `long_edge` names the
/// longest edge still over `MAX_EDGE` x the size (none on any mesh measured; never left unreported).
pub fn mesh(inp: &Input) -> Result<Output, String> {
    let nfixed = inp.pts.len();
    let fixed: EdgeSet = inp.fixed_edges.iter().map(|e| key(e[0], e[1])).collect();
    // Free element edges longer than `limit`.
    let over = |pts: &[P2], elems: &[Vec<usize>], limit: f64| -> Vec<(usize, usize)> {
        let mut seen = EdgeSet::default();
        let mut out = Vec::new();
        for e in elems {
            for i in 0..e.len() {
                let (a, b) = (e[i], e[(i + 1) % e.len()]);
                if !fixed.contains(&key(a, b))
                    && seen.insert(key(a, b))
                    && geom::dist(pts[a], pts[b]) > limit
                {
                    out.push((a, b));
                }
            }
        }
        out
    };
    let mut pts = lattice(inp, 1.0, 0.6);
    let tris = triangulate(&pts, inp)?;
    let mut elems = pair_into_quads(&pts, &tris, &inp.fixed_edges);
    smooth(&mut pts, &mut elems, nfixed, None);
    if over(&pts, &elems, inp.h * (1.0 + 1e-9)).is_empty() {
        return Ok(Output {
            pts,
            elems,
            long_edge: None,
        });
    }
    let first = Output {
        pts,
        elems,
        long_edge: None,
    };
    let split_at = MAX_EDGE * inp.h * (1.0 + 1e-9);
    let split_gap = SPLIT_GAP * inp.h;
    let mut pts = lattice(inp, FINE_LATTICE, FINE_GAP);
    let mut best: Option<Output> = None;
    for round in 0..=SPLIT_ROUNDS {
        let Ok(tris) = triangulate(&pts, inp) else {
            break;
        };
        let mut elems = pair_into_quads(&pts, &tris, &inp.fixed_edges);
        smooth(&mut pts, &mut elems, nfixed, Some(inp.h));
        let _split_time = osab_solver::timing::Span::new("floor mesh: long edges split");
        let mut add: Vec<P2> = Vec::new();
        for (a, b) in over(&pts, &elems, split_at) {
            let m = geom::lerp(pts[a], pts[b], 0.5);
            if pts
                .iter()
                .chain(add.iter())
                .all(|q| geom::dist(*q, m) >= split_gap)
            {
                add.push(m);
            }
        }
        let done = add.is_empty() || round == SPLIT_ROUNDS;
        best = Some(compact(pts.clone(), elems, nfixed));
        if done {
            break;
        }
        pts.extend(add);
    }
    let mut out = best.unwrap_or(first);
    out.long_edge = over(&out.pts, &out.elems, split_at)
        .into_iter()
        .map(|(a, b)| {
            (
                geom::dist(out.pts[a], out.pts[b]),
                geom::lerp(out.pts[a], out.pts[b], 0.5),
            )
        })
        .max_by(|x, y| x.0.total_cmp(&y.0));
    Ok(out)
}

/// The given points first, unchanged, then only the new points some element uses.
fn compact(pts: Vec<P2>, mut elems: Vec<Vec<usize>>, nfixed: usize) -> Output {
    let mut new_id = vec![usize::MAX; pts.len()];
    let mut out: Vec<P2> = pts[..nfixed].to_vec();
    for (k, id) in new_id.iter_mut().enumerate().take(nfixed) {
        *id = k;
    }
    for e in elems.iter_mut() {
        for v in e.iter_mut() {
            if new_id[*v] == usize::MAX {
                new_id[*v] = out.len();
                out.push(pts[*v]);
            }
            *v = new_id[*v];
        }
    }
    Output {
        pts: out,
        elems,
        long_edge: None,
    }
}

/// The constrained Delaunay triangles of the lattice, the boundary and the fixed points (counterclockwise),
/// before they are paired into quads: for a field solved on triangles (a section's torsion).
pub fn triangles(inp: &Input) -> Result<(Vec<P2>, Vec<[usize; 3]>), String> {
    let pts = lattice(inp, 1.0, 0.6);
    let tris = triangulate(&pts, inp)?;
    Ok((pts, tris))
}

/// The given points and the lattice points inside the face: spacing `share` x the size (half that with grading
/// where the size field is below 3/4 of the full size), none nearer a fixed edge or point than `gap` x the local
/// spacing.
fn lattice(inp: &Input, share: f64, gap_share: f64) -> Vec<P2> {
    let _time = osab_solver::timing::Span::new("floor mesh: lattice");
    let mut pts = inp.pts.clone();
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in inp.outer {
        for d in 0..2 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let h = inp.h;
    let s = share * h;
    let field = grade::Field { h, hot: inp.hot };
    // With grading the lattice has half spacing; its in-between points are kept only where the size
    // field is below 3/4 of the full size.
    let sub = if inp.hot.is_empty() { 1 } else { 2 };
    let step = s / sub as f64;
    let face = Face::new(inp);
    // No gap is wider than at the full size.
    let near = Near::new(inp, gap_share * share * h);
    let (i0, i1) = (
        ((lo[0] - inp.origin[0]) / s).floor() as i64 * sub,
        ((hi[0] - inp.origin[0]) / s).ceil() as i64 * sub,
    );
    let (j0, j1) = (
        ((lo[1] - inp.origin[1]) / s).floor() as i64 * sub,
        ((hi[1] - inp.origin[1]) / s).ceil() as i64 * sub,
    );
    for i in i0..=i1 {
        for j in j0..=j1 {
            let p = [
                inp.origin[0] + i as f64 * step,
                inp.origin[1] + j as f64 * step,
            ];
            let size = field.size(p);
            if (i % sub != 0 || j % sub != 0) && size >= 0.75 * h {
                continue;
            }
            if !face.inside(p) {
                continue;
            }
            let gap = gap_share * share * size;
            let near_edge = near.edges(p).iter().any(|&k| {
                let e = inp.fixed_edges[k];
                geom::seg_dist(p, inp.pts[e[0]], inp.pts[e[1]]) < gap
            });
            let near_point = near
                .points(p)
                .iter()
                .any(|&k| geom::dist(inp.pts[k], p) < gap);
            if !near_edge && !near_point {
                pts.push(p);
            }
        }
    }
    pts
}

/// The face's polygons with their edges binned by height ([`Binned`]): `inside` answers exactly as
/// `geom::inside(p, outer, 0.0)` and not inside any hole, reading only the edges that can matter.
struct Face<'a> {
    outer: Binned<'a>,
    holes: Vec<Binned<'a>>,
}

impl<'a> Face<'a> {
    fn new(inp: &Input<'a>) -> Face<'a> {
        Face {
            outer: Binned::new(inp.outer),
            holes: inp.holes.iter().map(|h| Binned::new(h)).collect(),
        }
    }

    fn inside(&self, p: P2) -> bool {
        self.outer.inside(p) && self.holes.iter().all(|h| !h.inside(p))
    }
}

/// A polygon's edges binned by height. `geom::inside(p, poly, 0.0)` is decided by the edges whose two ends
/// lie on either side of p's height (they cross its ray) and by an edge p lies on (its distance exactly 0):
/// both reach p's height. Each bin lists every edge whose heights, widened by a margin far above rounding,
/// reach into it, and the test runs `geom::inside`'s own steps over the edges of p's bin only: the same
/// answer, at a cost that no longer grows with the polygon's length.
struct Binned<'a> {
    poly: &'a [P2],
    lo: f64,
    step: f64,
    bins: Vec<Vec<usize>>,
}

impl<'a> Binned<'a> {
    fn new(poly: &'a [P2]) -> Binned<'a> {
        let n = poly.len();
        let (lo, hi) = poly
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), q| {
                (l.min(q[1]), h.max(q[1]))
            });
        let span = (hi - lo).max(1e-300);
        let margin = 1e-9 * span.max(lo.abs()).max(hi.abs());
        let count = n.clamp(1, 4096);
        let step = (span + 2.0 * margin) / count as f64;
        let lo = lo - margin;
        let mut bins = vec![Vec::new(); count];
        let bin = |y: f64| (((y - lo) / step).floor().max(0.0) as usize).min(count - 1);
        for k in 0..n {
            let (a, b) = (poly[k], poly[(k + 1) % n]);
            let (y0, y1) = (a[1].min(b[1]) - margin, a[1].max(b[1]) + margin);
            for list in &mut bins[bin(y0)..=bin(y1)] {
                list.push(k);
            }
        }
        Binned {
            poly,
            lo,
            step,
            bins,
        }
    }

    /// `geom::inside(p, poly, 0.0)`.
    fn inside(&self, p: P2) -> bool {
        let at = (p[1] - self.lo) / self.step;
        if !(at >= 0.0 && at < self.bins.len() as f64) {
            return false;
        }
        let edges = &self.bins[at as usize];
        let n = self.poly.len();
        let edge = |k: usize| (self.poly[k], self.poly[(k + 1) % n]);
        if edges.iter().any(|&k| {
            let (a, b) = edge(k);
            geom::seg_dist(p, a, b) <= 0.0
        }) {
            return true;
        }
        let mut c = false;
        for &k in edges {
            let (a, b) = edge(k);
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if p[0] < x {
                    c = !c;
                }
            }
        }
        c
    }
}

/// The fixed edges and points binned on a square grid in plan, each in every cell its box widened by `reach`
/// touches: a point's cell lists every edge and point within `reach` of it (and others), so a test of a
/// distance below `reach` over them gives the answer of a test over all.
struct Near {
    lo: P2,
    cell: f64,
    cols: usize,
    rows: usize,
    edges: Vec<Vec<usize>>,
    points: Vec<Vec<usize>>,
}

impl Near {
    fn new(inp: &Input, reach: f64) -> Near {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for q in inp.outer.iter().chain(&inp.pts) {
            for d in 0..2 {
                lo[d] = lo[d].min(q[d]);
                hi[d] = hi[d].max(q[d]);
            }
        }
        let reach = reach.max(0.0) * (1.0 + 1e-9) + 1e-12 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
        lo = [lo[0] - reach, lo[1] - reach];
        hi = [hi[0] + reach, hi[1] + reach];
        // About as many cells as fixed edges and points, none narrower than the reach.
        let items = (inp.fixed_edges.len() + inp.pts.len()).max(1) as f64;
        let area = ((hi[0] - lo[0]) * (hi[1] - lo[1])).max(1e-300);
        let cell = (area / items).sqrt().max(reach).max(1e-300);
        let cols = (((hi[0] - lo[0]) / cell).ceil() as usize).clamp(1, 1024);
        let rows = (((hi[1] - lo[1]) / cell).ceil() as usize).clamp(1, 1024);
        let cell = ((hi[0] - lo[0]) / cols as f64).max((hi[1] - lo[1]) / rows as f64);
        let mut near = Near {
            lo,
            cell,
            cols,
            rows,
            edges: vec![Vec::new(); cols * rows],
            points: vec![Vec::new(); cols * rows],
        };
        let boxed = |a: P2, b: P2| {
            (
                [a[0].min(b[0]) - reach, a[1].min(b[1]) - reach],
                [a[0].max(b[0]) + reach, a[1].max(b[1]) + reach],
            )
        };
        for (k, e) in inp.fixed_edges.iter().enumerate() {
            let (l, h) = boxed(inp.pts[e[0]], inp.pts[e[1]]);
            for c in near.cells(l, h) {
                near.edges[c].push(k);
            }
        }
        for (k, q) in inp.pts.iter().enumerate() {
            let (l, h) = boxed(*q, *q);
            for c in near.cells(l, h) {
                near.points[c].push(k);
            }
        }
        near
    }

    fn at(&self, x: f64, d: usize) -> usize {
        let n = if d == 0 { self.cols } else { self.rows };
        (((x - self.lo[d]) / self.cell).floor().max(0.0) as usize).min(n - 1)
    }

    fn cells(&self, l: P2, h: P2) -> Vec<usize> {
        let (i0, i1, j0, j1) = (
            self.at(l[0], 0),
            self.at(h[0], 0),
            self.at(l[1], 1),
            self.at(h[1], 1),
        );
        let mut out = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                out.push(j * self.cols + i);
            }
        }
        out
    }

    fn cell_of(&self, p: P2) -> usize {
        self.at(p[1], 1) * self.cols + self.at(p[0], 0)
    }

    fn edges(&self, p: P2) -> &[usize] {
        &self.edges[self.cell_of(p)]
    }

    fn points(&self, p: P2) -> &[usize] {
        &self.points[self.cell_of(p)]
    }
}

/// The constrained Delaunay triangles of the points inside the face.
fn triangulate(pts: &[P2], inp: &Input) -> Result<Vec<[usize; 3]>, String> {
    // The edges are recovered while the enclosing triangle is still there: next to boundary points that
    // are nearly in line, the triangulation's own border can miss an edge between them, and only flips
    // of triangles at the enclosing points bring it in.
    let (all, mut tris) = {
        let _time = osab_solver::timing::Span::new("floor mesh: delaunay");
        delaunay(pts)?
    };
    {
        let _time = osab_solver::timing::Span::new("floor mesh: edge recovery");
        recover_edges(&all, &mut tris, &inp.fixed_edges)?;
    }
    let _time = osab_solver::timing::Span::new("floor mesh: triangles inside");
    tris.retain(|t| t.iter().all(|&v| v < pts.len()));
    let face = Face::new(inp);
    tris.retain(|t| {
        let c = geom::scale(
            geom::add(geom::add(pts[t[0]], pts[t[1]]), pts[t[2]]),
            1.0 / 3.0,
        );
        face.inside(c)
    });
    if tris.is_empty() {
        return Err("the face is too thin to mesh".into());
    }
    Ok(tris)
}

/// Share of the incircle determinant's error bound (the sum of its terms' magnitudes) below which a value
/// counts as zero: above the rounding error of the determinant in f64, far below any real distance.
const INCIRCLE_TOL: f64 = 1e-14;

/// Whether p lies inside the circle through a, b, c (counterclockwise). The determinant must exceed its own
/// rounding-error bound, so points on the circle (the corners of a lattice's squares) count as outside, at
/// any size of the triangle against the face.
fn in_circle(a: P2, b: P2, c: P2, p: P2) -> bool {
    let (ax, ay) = (a[0] - p[0], a[1] - p[1]);
    let (bx, by) = (b[0] - p[0], b[1] - p[1]);
    let (cx, cy) = (c[0] - p[0], c[1] - p[1]);
    let (la, lb, lc) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    let v = la * (bx * cy - cx * by) - lb * (ax * cy - cx * ay) + lc * (ax * by - bx * ay);
    if v <= 0.0 {
        return false;
    }
    let bound = la * ((bx * cy).abs() + (cx * by).abs())
        + lb * ((ax * cy).abs() + (cx * ay).abs())
        + lc * ((ax * by).abs() + (bx * ay).abs());
    v > INCIRCLE_TOL * bound
}

/// Bowyer-Watson Delaunay triangulation (counterclockwise triangles) of the points and an enclosing
/// triangle: returns the points with the enclosing triangle's three corners appended, and the triangles,
/// those at the three corners included.
fn delaunay(pts: &[P2]) -> Result<(Vec<P2>, Vec<[usize; 3]>), String> {
    let n = pts.len();
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in pts {
        for d in 0..2 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-12);
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut all = pts.to_vec();
    all.push([mid[0] - 20.0 * size, mid[1] - 10.0 * size]);
    all.push([mid[0] + 20.0 * size, mid[1] - 10.0 * size]);
    all.push([mid[0], mid[1] + 20.0 * size]);
    let mut tris: Vec<[usize; 3]> = vec![[n, n + 1, n + 2]];
    // The triangle left of each directed edge (a triangle's edges run counterclockwise; the triangle across
    // an edge a-b owns b-a).
    let mut owner = Owners::new(all.len());
    let mut marks = Marks::default();
    for e in edges_of(tris[0]) {
        owner.insert(e, 0);
    }
    for i in 0..n {
        let p = all[i];
        let bad = cavity(&all, &tris, &owner, p, &mut marks)?;
        // The hole's edges: those of the cavity's triangles whose triangle across is not in the cavity (each
        // edge has two triangles, one or both of them taken; `marks` still holds the cavity).
        let mut hole = Vec::new();
        for &k in &bad {
            let t = tris[k];
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                if !owner.get((b, a)).is_some_and(|m| marks.has(m)) {
                    hole.push([a, b]);
                }
            }
        }
        // Highest index first: what swap_remove moves into a freed place is never in the cavity.
        for &k in bad.iter().rev() {
            for e in edges_of(tris[k]) {
                owner.remove(e);
            }
            tris.swap_remove(k);
            if k < tris.len() {
                for e in edges_of(tris[k]) {
                    owner.insert(e, k);
                }
            }
        }
        for [a, b] in hole {
            if geom::orient(all[a], all[b], p) <= 0.0 {
                return Err("triangulation failed (points too close together)".into());
            }
            for e in edges_of([a, b, i]) {
                owner.insert(e, tris.len());
            }
            tris.push([a, b, i]);
        }
    }
    Ok((all, tris))
}

/// Which triangles a cavity has taken: a stamp per triangle, so a test costs the same however many are taken
/// (`taken.contains` gave the same answers at a cost growing with the cavity).
#[derive(Default)]
struct Marks {
    stamp: Vec<u32>,
    now: u32,
}

impl Marks {
    /// A new cavity among `n` triangles.
    fn next(&mut self, n: usize) {
        if self.stamp.len() < n {
            self.stamp.resize(n, 0);
        }
        self.now = self.now.wrapping_add(1);
        if self.now == 0 {
            self.stamp.fill(0);
            self.now = 1;
        }
    }

    fn set(&mut self, k: usize) {
        self.stamp[k] = self.now;
    }

    fn has(&self, k: usize) -> bool {
        self.stamp[k] == self.now
    }
}

/// The triangle left of each directed edge.
struct Owners {
    map: EdgeMap<usize>,
}

impl Owners {
    fn new(n: usize) -> Owners {
        let mut map = EdgeMap::default();
        map.reserve(6 * n);
        Owners { map }
    }

    fn insert(&mut self, e: (usize, usize), t: usize) {
        self.map.insert(e, t);
    }

    fn remove(&mut self, e: (usize, usize)) {
        self.map.remove(&e);
    }

    fn get(&self, e: (usize, usize)) -> Option<usize> {
        self.map.get(&e).copied()
    }
}

/// A triangle's edges, each from a corner to the next (counterclockwise).
fn edges_of(t: [usize; 3]) -> [(usize, usize); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
}

/// The triangles to replace when p is inserted (indices ascending): the triangle that holds p, grown across
/// only the edges p sees from inside to triangles whose circle holds p, each taken in only where every one of
/// its edges is seen from inside or borders a triangle already taken. The hole is then star-shaped from p
/// whatever the in-circle test answers near a tie, so the new triangles to p never overlap; with exact answers
/// it is every triangle whose circle holds p (Bowyer-Watson's cavity).
fn cavity(
    all: &[P2],
    tris: &[[usize; 3]],
    owner: &Owners,
    p: P2,
    marks: &mut Marks,
) -> Result<Vec<usize>, String> {
    let side = |a: usize, b: usize| geom::orient(all[a], all[b], p);
    // The triangle that holds p: one with p on no outer side of an edge, searched from the newest (the
    // points come in rows, so p is mostly in a triangle made a moment ago); when rounding leaves p outside
    // them all, the one it is least outside.
    let mut seed = None;
    let mut least = f64::NEG_INFINITY;
    for (k, t) in tris.iter().enumerate().rev() {
        let m = side(t[0], t[1]).min(side(t[1], t[2])).min(side(t[2], t[0]));
        if m >= 0.0 {
            seed = Some(k);
            break;
        }
        if m > least {
            least = m;
            seed = Some(k);
        }
    }
    let seed = seed.ok_or("triangulation failed (a point outside every triangle)")?;
    // A cavity is a handful of triangles: a short list.
    marks.next(tris.len());
    marks.set(seed);
    let mut taken = vec![seed];
    let mut todo = vec![seed];
    // An edge of the seed that p lies on (or outside, by rounding): the triangle across it holds p too.
    for (a, b) in edges_of(tris[seed]) {
        if side(a, b) <= 0.0 {
            if let Some(k) = owner.get((b, a)) {
                if !marks.has(k) {
                    marks.set(k);
                    taken.push(k);
                    todo.push(k);
                }
            }
        }
    }
    while let Some(k) = todo.pop() {
        for (a, b) in edges_of(tris[k]) {
            if side(a, b) <= 0.0 {
                continue;
            }
            let Some(m) = owner.get((b, a)) else {
                continue;
            };
            let u = tris[m];
            if marks.has(m) || !in_circle(all[u[0]], all[u[1]], all[u[2]], p) {
                continue;
            }
            let star = edges_of(u)
                .iter()
                .all(|&(c, d)| side(c, d) > 0.0 || owner.get((d, c)).is_some_and(|q| marks.has(q)));
            if star {
                marks.set(m);
                taken.push(m);
                todo.push(m);
            }
        }
    }
    taken.sort_unstable();
    Ok(taken)
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

fn edge_map(tris: &[[usize; 3]]) -> EdgeMap<Vec<usize>> {
    let mut m: EdgeMap<Vec<usize>> = EdgeMap::default();
    for (k, t) in tris.iter().enumerate() {
        for e in 0..3 {
            m.entry(key(t[e], t[(e + 1) % 3])).or_default().push(k);
        }
    }
    m
}

/// Makes every fixed edge an edge of the triangulation by flipping the edges that cross it (the first
/// flippable one in edge order, again until the edge appears). The edge map is kept up to date at each
/// flip.
fn recover_edges(pts: &[P2], tris: &mut [[usize; 3]], fixed: &[[usize; 2]]) -> Result<(), String> {
    // Mostly every fixed edge is there already: then nothing is flipped and the map below is not needed.
    let mut have = EdgeSet::default();
    have.reserve(2 * tris.len());
    for t in tris.iter() {
        for e in 0..3 {
            have.insert(key(t[e], t[(e + 1) % 3]));
        }
    }
    if fixed.iter().all(|&[a, b]| have.contains(&key(a, b))) {
        return Ok(());
    }
    drop(have);
    let mut m = edge_map(tris);
    for &[a, b] in fixed {
        for _round in 0..10_000 {
            if m.contains_key(&key(a, b)) {
                break;
            }
            // Edges that properly cross a-b.
            let mut crossing: Vec<(usize, usize)> = m
                .keys()
                .copied()
                .filter(|&(c, d)| {
                    c != a && c != b && d != a && d != b && {
                        let (pa, pb, pc, pd) = (pts[a], pts[b], pts[c], pts[d]);
                        geom::orient(pa, pb, pc) * geom::orient(pa, pb, pd) < 0.0
                            && geom::orient(pc, pd, pa) * geom::orient(pc, pd, pb) < 0.0
                    }
                })
                .collect();
            if crossing.is_empty() {
                return Err(format!(
                    "could not recover a boundary edge near ({:.3}, {:.3})",
                    pts[a][0], pts[a][1]
                ));
            }
            crossing.sort_unstable();
            let mut flipped = false;
            for (c, d) in crossing {
                let ts = &m[&(c, d)];
                if ts.len() != 2 {
                    continue;
                }
                let (t1, t2) = (ts[0], ts[1]);
                let e = *tris[t1].iter().find(|&&v| v != c && v != d).unwrap();
                let f = *tris[t2].iter().find(|&&v| v != c && v != d).unwrap();
                // Convex quad c-e-d-f: the new diagonal e-f must cross c-d.
                let (pc, pd, pe, pf) = (pts[c], pts[d], pts[e], pts[f]);
                if geom::orient(pe, pf, pc) * geom::orient(pe, pf, pd) >= 0.0 {
                    continue;
                }
                let ccw = |t: [usize; 3]| {
                    if geom::orient(pts[t[0]], pts[t[1]], pts[t[2]]) > 0.0 {
                        t
                    } else {
                        [t[0], t[2], t[1]]
                    }
                };
                tris[t1] = ccw([e, f, c]);
                tris[t2] = ccw([e, f, d]);
                // c-d becomes e-f; d-e moves from t1 to t2 and c-f from t2 to t1.
                m.remove(&(c, d));
                m.insert(key(e, f), vec![t1, t2]);
                for (edge, from, to) in [(key(d, e), t1, t2), (key(c, f), t2, t1)] {
                    let list = m.get_mut(&edge).expect("edge of a triangle");
                    for t in list.iter_mut().filter(|t| **t == from) {
                        *t = to;
                    }
                    list.sort_unstable();
                }
                flipped = true;
                break;
            }
            if !flipped {
                return Err("could not recover a boundary edge (no flip possible)".into());
            }
        }
    }
    Ok(())
}

/// Corner angles (degrees) of a polygon given counterclockwise.
fn angles(p: &[P2]) -> impl Iterator<Item = f64> + '_ {
    let n = p.len();
    (0..n).map(move |k| {
        let a = geom::sub(p[(k + n - 1) % n], p[k]);
        let b = geom::sub(p[(k + 1) % n], p[k]);
        geom::cross(b, a).atan2(geom::dot(a, b)).to_degrees()
    })
}

fn convex(p: &[P2]) -> bool {
    let n = p.len();
    (0..n).all(|k| geom::orient(p[k], p[(k + 1) % n], p[(k + 2) % n]) > 0.0)
}

/// Greedy pairing of neighbouring triangles (not across fixed edges) into quads, best first.
fn pair_into_quads(pts: &[P2], tris: &[[usize; 3]], fixed: &[[usize; 2]]) -> Vec<Vec<usize>> {
    let _time = osab_solver::timing::Span::new("floor mesh: quads");
    let fixed: EdgeSet = fixed.iter().map(|e| key(e[0], e[1])).collect();
    // Each edge's number of triangles and its first two (in triangle order), as `edge_map` gives them.
    let mut m: EdgeMap<(usize, [usize; 2])> = EdgeMap::default();
    m.reserve(2 * tris.len());
    for (k, t) in tris.iter().enumerate() {
        for e in 0..3 {
            let entry = m.entry(key(t[e], t[(e + 1) % 3])).or_insert((0, [0; 2]));
            if entry.0 < 2 {
                entry.1[entry.0] = k;
            }
            entry.0 += 1;
        }
    }
    let mut cands: Vec<(f64, usize, usize, [usize; 4])> = Vec::new();
    // The candidates are sorted below by their skew and corners (no two the same), so the map's order
    // decides nothing.
    for (&(c, d), &(n, ts)) in &m {
        if n != 2 || fixed.contains(&(c, d)) {
            continue;
        }
        let (t1, t2) = (ts[0], ts[1]);
        // t1 = (c, d, e) in some rotation; the quad goes e -> c -> f -> d around.
        let r = tris[t1];
        let k = (0..3).find(|&k| r[k] != c && r[k] != d).unwrap();
        let (e, u, v) = (r[k], r[(k + 1) % 3], r[(k + 2) % 3]);
        let f = *tris[t2].iter().find(|&&x| x != c && x != d).unwrap();
        let q = [e, u, f, v];
        let p: [P2; 4] = q.map(|i| pts[i]);
        if !convex(&p) {
            continue;
        }
        let worst = angles(&p).map(|a| (a - 90.0).abs()).fold(0.0, f64::max);
        if worst <= MAX_SKEW {
            cands.push((worst, t1, t2, q));
        }
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.3.cmp(&b.3)));
    let mut used = vec![false; tris.len()];
    let mut out = Vec::new();
    for (_, t1, t2, q) in cands {
        if used[t1] || used[t2] {
            continue;
        }
        used[t1] = true;
        used[t2] = true;
        out.push(q.to_vec());
    }
    for (k, t) in tris.iter().enumerate() {
        if !used[k] {
            out.push(t.to_vec());
        }
    }
    out
}

fn valid(pts: &[P2], e: &[usize]) -> bool {
    if e.len() == 3 {
        geom::orient(pts[e[0]], pts[e[1]], pts[e[2]]) > 0.0
    } else {
        let n = e.len();
        (0..n).all(|k| geom::orient(pts[e[k]], pts[e[(k + 1) % n]], pts[e[(k + 2) % n]]) > 0.0)
    }
}

/// Laplacian smoothing of the free points (index >= `nfixed`); a move that would spoil an element is
/// not made. With `max`, a move that makes the point's longest edge longer than `max` and than before is
/// not made either, and a move held back is tried at half and a quarter of the way.
fn smooth(pts: &mut [P2], elems: &mut [Vec<usize>], nfixed: usize, max: Option<f64>) {
    let _time = osab_solver::timing::Span::new("floor mesh: smoothing");
    let n = pts.len();
    let mut nbr: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, e) in elems.iter().enumerate() {
        for i in 0..e.len() {
            let (a, b) = (e[i], e[(i + 1) % e.len()]);
            if !nbr[a].contains(&b) {
                nbr[a].push(b);
            }
            if !nbr[b].contains(&a) {
                nbr[b].push(a);
            }
            of[a].push(k);
        }
    }
    let tries: &[f64] = if max.is_some() {
        &[1.0, 0.5, 0.25]
    } else {
        &[1.0]
    };
    for _ in 0..SMOOTH_PASSES {
        for v in nfixed..n {
            if nbr[v].is_empty() {
                continue;
            }
            let mut c = [0.0; 2];
            for &w in &nbr[v] {
                c = geom::add(c, pts[w]);
            }
            let full = geom::scale(c, 1.0 / nbr[v].len() as f64);
            let old = pts[v];
            let longest = |pts: &[P2], p: P2| {
                nbr[v]
                    .iter()
                    .map(|&w| geom::dist(p, pts[w]))
                    .fold(0.0, f64::max)
            };
            for &t in tries {
                let target = if t == 1.0 {
                    full
                } else {
                    geom::lerp(old, full, t)
                };
                if let Some(max) = max {
                    let after = longest(pts, target);
                    if after > max * (1.0 + 1e-9) && after > longest(pts, old) {
                        continue;
                    }
                }
                pts[v] = target;
                if of[v].iter().all(|&k| valid(pts, &elems[k])) {
                    break;
                }
                pts[v] = old;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(outer: &[P2], holes: &[Vec<P2>], h: f64) -> Output {
        // Boundary points every h/2-ish: the polygon's corners split equally.
        let mut pts = Vec::new();
        let mut edges = Vec::new();
        for poly in std::iter::once(outer.to_vec()).chain(holes.iter().cloned()) {
            let start = pts.len();
            let n = poly.len();
            for k in 0..n {
                let (a, b) = (poly[k], poly[(k + 1) % n]);
                let m = (geom::dist(a, b) / h).ceil() as usize;
                for s in 0..m {
                    pts.push(geom::lerp(a, b, s as f64 / m as f64));
                }
            }
            let end = pts.len();
            for i in start..end {
                edges.push([i, if i + 1 == end { start } else { i + 1 }]);
            }
        }
        mesh(&Input {
            pts,
            fixed_edges: edges,
            outer,
            holes,
            h,
            origin: [0.0, 0.0],
            hot: &[],
        })
        .unwrap()
    }

    fn total_area(o: &Output) -> f64 {
        o.elems
            .iter()
            .map(|e| geom::area(&e.iter().map(|&i| o.pts[i]).collect::<Vec<_>>()))
            .sum()
    }

    #[test]
    fn a_long_sliver_with_nearly_straight_edges_is_meshed() {
        // A wedge 26 m long and 6 mm wide at most: its top edge level, its bottom edge tilted, both split
        // every 26/27 m, and a line from the top edge's last point to the bottom edge's last one before
        // the tip. Along the bottom edge the points are in line, and the triangulation's own border missed
        // an edge there (when the enclosing triangle went first).
        let (l, w, n) = (26.0, 0.006, 27);
        let x = |k: usize| -(k as f64) * l / n as f64;
        let mut outer = vec![[0.0, 0.0]];
        outer.extend((0..n - 1).map(|k| [x(k), w]));
        let low = |k: usize| [x(k), w * k as f64 / n as f64];
        outer.push(low(n - 1));
        outer.push([x(n), w]);
        outer.extend((1..n).rev().map(low));
        // The point before the tip is walked twice (there and back): one point, two edges.
        let mut pts: Vec<P2> = Vec::new();
        let ids: Vec<usize> = outer
            .iter()
            .map(|p| {
                pts.iter().position(|q| q == p).unwrap_or_else(|| {
                    pts.push(*p);
                    pts.len() - 1
                })
            })
            .collect();
        let mut edges: Vec<[usize; 2]> = Vec::new();
        for k in 0..ids.len() {
            let e = [ids[k], ids[(k + 1) % ids.len()]];
            if !edges.contains(&e) && !edges.contains(&[e[1], e[0]]) {
                edges.push(e);
            }
        }
        let o = mesh(&Input {
            pts,
            fixed_edges: edges,
            outer: &outer,
            holes: &[],
            h: 1.0,
            origin: [0.0, 0.0],
            hot: &[],
        })
        .unwrap();
        let want = geom::area(&outer);
        assert!(
            (total_area(&o) - want).abs() < 1e-9 * want,
            "{} {want}",
            total_area(&o)
        );
    }

    #[test]
    fn l_shape_is_covered_with_mostly_good_quads() {
        let l = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 3.0],
            [3.0, 3.0],
            [3.0, 6.0],
            [0.0, 6.0],
        ];
        let o = run(&l, &[], 1.25);
        assert!((total_area(&o) - 27.0).abs() < 1e-9);
        let quads = o.elems.iter().filter(|e| e.len() == 4).count();
        assert!(
            quads * 10 >= o.elems.len() * 7,
            "{quads} quads of {}",
            o.elems.len()
        );
        for e in &o.elems {
            assert!(valid(&o.pts, e));
        }
    }

    #[test]
    fn opening_and_skew_edges() {
        let outer = [[0.0, 0.0], [6.0, 0.0], [5.0, 4.0], [1.5, 4.0]];
        let hole = vec![[2.5, 1.0], [2.5, 2.2], [3.5, 2.2], [3.5, 1.0]];
        let o = run(&outer, &[hole], 1.0);
        let want = (6.0 + 3.5) / 2.0 * 4.0 - 1.2;
        assert!((total_area(&o) - want).abs() < 1e-9);
        for e in &o.elems {
            assert!(valid(&o.pts, e));
        }
    }

    /// Small triangles in a large face: a jittered lattice at 0.01 with two points 9 away. The triangulation
    /// is Delaunay (no point inside another triangle's circle). With the in-circle tolerance set in the face's
    /// size (1e-12 x 9^4) points inside the small triangles' circles were let through.
    #[test]
    fn small_triangles_in_a_large_face_stay_delaunay() {
        let mut pts: Vec<P2> = vec![[9.0, 0.0], [0.0, 9.0]];
        let mut s: u64 = 12345;
        let mut jitter = || {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            0.4 * ((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5)
        };
        for i in 0..30 {
            for j in 0..30 {
                let (dx, dy) = (jitter(), jitter());
                pts.push([0.01 * (i as f64 + dx), 0.01 * (j as f64 + dy)]);
            }
        }
        let (all, tris) = delaunay(&pts).unwrap();
        let n = pts.len();
        for t in tris.iter().filter(|t| t.iter().all(|&v| v < n)) {
            for (k, &p) in pts.iter().enumerate() {
                assert!(
                    t.contains(&k) || !in_circle(all[t[0]], all[t[1]], all[t[2]], p),
                    "point {k} inside the circle of triangle {t:?}"
                );
            }
        }
    }

    /// Five points from B36's floor (a smoothed point within 1e-14 of a lattice point; a 1.0 lattice at
    /// 0.0625 m) where an in-circle answer near a tie left the triangulation not Delaunay at one edge, so the
    /// next point's cavity, taken as every triangle whose circle holds it, was not star-shaped and the
    /// triangulation failed. Grown from the triangle that holds the point, the cavity always is: the
    /// triangles are counterclockwise and cover the enclosing triangle exactly once.
    #[test]
    fn a_tie_in_the_circle_test_still_gives_a_valid_triangulation() {
        let pts: Vec<P2> = vec![
            [4.3125, 0.0],
            [4.375, 0.0],
            [3.375, 0.9375],
            [3.3750000000000093, 1.0000000000000202],
            [3.4375, 0.625],
        ];
        let (all, tris) = delaunay(&pts).unwrap();
        let n = pts.len();
        let area = |t: &[usize; 3]| geom::orient(all[t[0]], all[t[1]], all[t[2]]) / 2.0;
        assert!(tris.iter().all(|t| area(t) > 0.0));
        let whole = area(&[n, n + 1, n + 2]);
        let sum: f64 = tris.iter().map(area).sum();
        assert!(
            (sum - whole).abs() <= 1e-12 * whole,
            "{sum} against {whole}"
        );
        for k in 0..n {
            assert!(tris.iter().any(|t| t.contains(&k)), "point {k} left out");
        }
    }
}
