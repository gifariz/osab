//! Laws with memory: a backbone and a hysteresis rule on
//! one scalar deformation (a plastic link direction, a hinge, a fiber).
//!
//! - The **backbone** is points (deformation, force) of both signs through (0, 0). Beyond the last point of a
//!   side its last slope goes on; a falling last segment stops at a floor (0.001 of the side's largest force, or
//!   the last point's force when that is lower; a concrete law's tension side at zero).
//! - The **rule** says what happens off the backbone: `Elastic` (the backbone both ways), `Kinematic` (the
//!   clipped sum of sliders), `Takeda`, `Pivot` (eta 0), `Concrete` (the energy factor, the pivot at (S/E, S)),
//!   `Isotropic`.
//! - **The falling part of a backbone is a bound**: each side keeps the largest deformation reached, and past
//!   the point where the backbone first drops below its concave hull the strength on that side is the backbone's
//!   value there; the rule acts inside it (the kinematic sliders give up what the bound takes, the last first;
//!   Takeda's, pivot's and concrete's returns aim at the force kept at the extreme).
//! - On a symmetric kinematic drop both sides instead share the least strength reached past C (section 29).
//! - [`Hysteretic::respond`] works from the **committed memory** only: it walks the linear pieces of the law from
//!   the committed deformation to the trial one, so one call crosses any number of kinks exactly and a trial never
//!   changes what is committed. It gives the force, the tangent, the trial memory (committed by the caller when
//!   the step is accepted) and the **branch**: equal branches from one memory have equal tangents. Laws whose
//!   tangent depends on where they turned (Takeda, pivot, isotropic, concrete) count their reversals in the
//!   memory and put the count in the branch.
//!
//! Plastic links use it (`structure::laws`); materials (fibers), hinges' series form and the `components` results
//! come in later steps of a4, which use the parts marked so.

use std::sync::{Arc, Mutex};

mod restart_codec;

const INF: f64 = f64::INFINITY;

/// The fraction of a side's largest force a falling last segment stops at.
const FLOOR: f64 = 0.001;

/// Side index: 0 the negative side, 1 the positive.
fn side_of(positive: bool) -> usize {
    usize::from(positive)
}

/// The sign of side `s` (-1, +1).
fn sign(s: usize) -> f64 {
    if s == 1 {
        1.0
    } else {
        -1.0
    }
}

/// One linear piece of a law: force f0 + k (x - x0) for x in [lo, hi].
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    lo: f64,
    hi: f64,
    x0: f64,
    f0: f64,
    k: f64,
    id: u32,
}

impl Piece {
    fn at(&self, x: f64) -> f64 {
        self.f0 + self.k * (x - self.x0)
    }

    /// The end met moving in `dir`.
    fn end(&self, dir: i8) -> f64 {
        if dir > 0 {
            self.hi
        } else {
            self.lo
        }
    }

    /// The line from `a` to `b`.
    fn line(a: [f64; 2], b: [f64; 2], id: u32) -> Piece {
        Piece {
            lo: a[0].min(b[0]),
            hi: a[0].max(b[0]),
            x0: a[0],
            f0: a[1],
            k: (b[1] - a[1]) / (b[0] - a[0]),
            id,
        }
    }

    /// The line through `a` with slope `k`, from `a` to `b` (a deformation).
    fn ray(a: [f64; 2], k: f64, b: f64, id: u32) -> Piece {
        Piece {
            lo: a[0].min(b),
            hi: a[0].max(b),
            x0: a[0],
            f0: a[1],
            k,
            id,
        }
    }
}

/// One side of a backbone's concave hull, in magnitudes (deformation and force away from zero): its vertices
/// after the origin, the slopes between them (from the origin) and the slope beyond the last.
#[derive(Debug, Clone, PartialEq)]
struct Hull {
    knots: Vec<f64>,
    slopes: Vec<f64>,
    /// The magnitude past which the backbone lies below the hull (infinite where it never does).
    depart: f64,
}

/// A backbone: points (deformation, force) of both signs through (0, 0).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Backbone {
    points: Vec<[f64; 2]>,
    /// The index of (0, 0).
    zero: usize,
    /// Per side, the force magnitude a falling last segment stops at.
    floor: [f64; 2],
    peak: [f64; 2],
    hull: [Hull; 2],
}

impl Backbone {
    /// The backbone of `points` (deformations strictly increasing, one point (0, 0), at least one point on each
    /// side, every force on its side's sign or zero, the first point off zero not zero).
    pub(crate) fn new(points: Vec<[f64; 2]>) -> Result<Backbone, String> {
        Self::with_tension(points, false)
    }

    /// A concrete curve may give positive strains with no tensile strength.
    pub(crate) fn with_tension(
        points: Vec<[f64; 2]>,
        allow_zero_tension: bool,
    ) -> Result<Backbone, String> {
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("a backbone point is not a finite number".into());
        }
        if points.windows(2).any(|w| w[1][0] <= w[0][0]) {
            return Err("the backbone's deformations do not increase".into());
        }
        let Some(zero) = points.iter().position(|p| p[0] == 0.0) else {
            return Err("the backbone has no point at zero deformation".into());
        };
        if points[zero][1] != 0.0 {
            return Err("the backbone does not pass through (0, 0)".into());
        }
        if zero == 0 || zero + 1 == points.len() {
            return Err("the backbone needs points on both sides of zero".into());
        }
        for (i, p) in points.iter().enumerate() {
            let s = sign(side_of(i > zero));
            if i != zero && s * p[1] < 0.0 {
                return Err(format!(
                    "the backbone's force {} at {} has the other side's sign",
                    p[1], p[0]
                ));
            }
        }
        if points[zero - 1][1] == 0.0
            || (points[zero + 1][1] == 0.0
                && !(allow_zero_tension && points[zero + 1..].iter().all(|p| p[1] == 0.0)))
        {
            return Err("the backbone's first point on a side has no force".into());
        }
        let mut b = Backbone {
            points,
            zero,
            floor: [0.0; 2],
            peak: [0.0; 2],
            hull: [Hull::default(), Hull::default()],
        };
        for s in 0..2 {
            let side: Vec<_> = b.side(s).collect();
            let peak = side.iter().map(|p| p[1]).fold(0.0, f64::max);
            b.peak[s] = peak;
            b.floor[s] = (FLOOR * peak).min(side[side.len() - 1][1]);
            b.hull[s] = Hull::of(&side);
        }
        Ok(b)
    }

    /// A backbone on the total deformation from one on a plastic deformation (points (p, F), p not decreasing,
    /// through (0, 0)) with an elastic flexibility `flexibility` in series: each point becomes (p + e F, F). A
    /// rigid part (several points at p = 0) becomes the elastic slope 1 / e.
    #[allow(dead_code)]
    pub(crate) fn in_series(plastic: &[[f64; 2]], flexibility: f64) -> Result<Backbone, String> {
        if !(flexibility > 0.0 && flexibility.is_finite()) {
            return Err("the flexibility in series is not a positive number".into());
        }
        Backbone::new(
            plastic
                .iter()
                .map(|p| [p[0] + flexibility * p[1], p[1]])
                .collect(),
        )
    }

    /// The backbone's total-deformation points `(d, F)`.
    pub(crate) fn points(&self) -> &[[f64; 2]] {
        &self.points
    }

    pub(crate) fn symmetric(&self) -> bool {
        self.points.len() == 2 * self.zero + 1
            && self.points[..self.zero]
                .iter()
                .zip(self.points.iter().rev())
                .all(|(a, b)| {
                    a.iter()
                        .zip(b)
                        .all(|(x, y)| (x + y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0))
                })
    }

    /// Side `s`'s points in magnitudes, from the origin outward.
    fn side(&self, s: usize) -> impl ExactSizeIterator<Item = [f64; 2]> + '_ {
        let len = if s == 1 {
            self.points.len() - self.zero
        } else {
            self.zero + 1
        };
        let g = sign(s);
        (0..len).map(move |i| {
            let p = self.points[if s == 1 { self.zero + i } else { self.zero - i }];
            [g * p[0], g * p[1]]
        })
    }

    /// The first point off zero on side `s` (signed): where the backbone first bends.
    pub(crate) fn first(&self, s: usize) -> [f64; 2] {
        if s == 1 {
            self.points[self.zero + 1]
        } else {
            self.points[self.zero - 1]
        }
    }

    /// The slope of side `s`'s first segment.
    pub(crate) fn initial_slope(&self, s: usize) -> f64 {
        let p = self.first(s);
        p[1] / p[0]
    }

    /// The largest force magnitude on side `s`'s points.
    pub(crate) fn peak(&self, s: usize) -> f64 {
        self.peak[s]
    }

    /// The force at `x`.
    pub(crate) fn force(&self, x: f64) -> f64 {
        self.piece(x, 1).at(x)
    }

    /// The piece at `x` that a move in `dir` follows (at a point, the one on that side of it).
    fn piece(&self, x: f64, dir: i8) -> Piece {
        let s = if x > 0.0 {
            1
        } else if x < 0.0 {
            0
        } else {
            side_of(dir >= 0)
        };
        let g = sign(s);
        let out = f64::from(dir) * g >= 0.0;
        let mut m = self.side(s);
        let mx = g * x;
        let n = m.len() - 1;
        let base = 1000 * s as u32;
        // A piece in magnitudes [a, b] with slope k through (a0, f0), signed back.
        let signed = |a: f64, b: f64, a0: f64, f0: f64, k: f64, id: u32| {
            let (lo, hi) = if s == 1 { (a, b) } else { (-b, -a) };
            Piece {
                lo,
                hi,
                x0: g * a0,
                f0: g * f0,
                k,
                id: base + id,
            }
        };
        let mut b = m.next().unwrap();
        let mut a = b;
        for (i, next) in m.enumerate() {
            a = b;
            b = next;
            let inside = if out { mx < b[0] } else { mx <= b[0] };
            if inside {
                let k = (b[1] - a[1]) / (b[0] - a[0]);
                return signed(a[0], b[0], a[0], a[1], k, i as u32);
            }
        }
        let k = (b[1] - a[1]) / (b[0] - a[0]);
        if k >= 0.0 {
            return signed(b[0], INF, b[0], b[1], k, n as u32);
        }
        let fl = self.floor[s];
        let xf = if b[1] > fl {
            b[0] + (fl - b[1]) / k
        } else {
            b[0]
        };
        let falling = if out { mx < xf } else { mx <= xf };
        if falling {
            signed(b[0], xf, b[0], b[1], k, n as u32)
        } else {
            signed(xf, INF, xf, fl, 0.0, n as u32 + 1)
        }
    }

    /// Side `s`'s strength when the largest deformation reached on it is `ext` (a magnitude): the backbone's
    /// force there once the backbone has dropped below its concave hull, else none.
    fn bound(&self, s: usize, ext: f64) -> Option<f64> {
        (ext > self.hull[s].depart).then(|| sign(s) * self.force(sign(s) * ext))
    }
}

impl Default for Hull {
    fn default() -> Hull {
        Hull {
            knots: Vec::new(),
            slopes: Vec::new(),
            depart: INF,
        }
    }
}

impl Hull {
    /// The least concave majorant of a side `m` (magnitudes from the origin) with its last slope going on (a
    /// falling end: flat at the largest force).
    fn of(m: &[[f64; 2]]) -> Hull {
        let slope = |a: [f64; 2], b: [f64; 2]| (b[1] - a[1]) / (b[0] - a[0]);
        // Indices into m of the hull's vertices.
        let mut h: Vec<usize> = vec![0];
        for i in 1..m.len() {
            while h.len() >= 2
                && slope(m[h[h.len() - 2]], m[h[h.len() - 1]]) < slope(m[h[h.len() - 1]], m[i])
            {
                h.pop();
            }
            h.push(i);
        }
        let n = m.len() - 1;
        let ray = slope(m[n - 1], m[n]).max(0.0);
        while h.len() >= 2 && slope(m[h[h.len() - 2]], m[h[h.len() - 1]]) < ray * (1.0 - 1e-12) {
            h.pop();
        }
        let knots: Vec<f64> = h[1..].iter().map(|&i| m[i][0]).collect();
        let mut slopes: Vec<f64> = h.windows(2).map(|w| slope(m[w[0]], m[w[1]])).collect();
        slopes.push(ray);
        // The backbone follows the hull up to the first point that is not a vertex in order, and beyond the last
        // point only while its last slope rises as the hull's does.
        let mut depart = INF;
        for (i, &v) in h.iter().enumerate() {
            if v != i {
                depart = m[i - 1][0];
                break;
            }
        }
        if depart == INF && (h.len() < m.len() || slope(m[n - 1], m[n]) != ray) {
            depart = m[h[h.len() - 1]][0];
        }
        Hull {
            knots,
            slopes,
            depart,
        }
    }
}

/// What happens off the backbone.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)] // Elastic, Concrete and Isotropic: the materials' fibers
pub(crate) enum Rule {
    /// The backbone both ways (no memory but the extremes).
    Elastic,
    /// The clipped sum: per bend of the backbone's concave hull a slider whose state moves with the deformation
    /// within the bend's deformation; the force is the last slope times the deformation plus each slider's
    /// state times the drop of slope at its bend (per side). A symmetric drop replaces these with two sliders.
    Kinematic,
    /// Unloading on the initial slope to zero force; then toward the extreme reached on the new side (its first
    /// point while not past it), then the backbone.
    Takeda,
    /// Pivot with eta 0: unloading toward -alpha1 (from a positive force) or -alpha2 (from a negative force)
    /// times the other side's first point; from zero force toward beta1 (positive) or beta2 (negative) times
    /// the new side's first point, then the extreme reached there (or that first point), then the backbone.
    Pivot {
        alpha1: f64,
        alpha2: f64,
        beta1: f64,
        beta2: f64,
    },
    /// Concrete (compression negative): in compression, a return line from the extreme toward (S/E, S) (S the
    /// compression peak's size, E the initial slope) to zero force, then zero; reloading from (1 - energy) times
    /// that zero toward the extreme; in tension, the line through the origin to the tension extreme.
    Concrete { energy: f64 },
    /// Isotropic (plastic links and fibers): from a turn, a line of slope rho E / Fy (rho the largest force
    /// reached, Fy and E the first point's force and slope) to rho on the new side, then a chord to the next
    /// point of the backbone past rho (or flat at the degraded cap after a falling segment), then the backbone.
    Isotropic,
    /// Isotropic for frame hinges: unloads at the initial elastic slope to the symmetric strength envelope
    /// (rising with the backbone pre-drop, shrinking on falling segments post-drop), then yields along
    /// `flat_slope` until rejoining the opposite backbone.
    IsotropicHinge { flat_slope: f64 },
    /// Fiber kinematic rule: symmetric curves keep the concave-hull sliders before any drop and
    /// switch to the shared r-scaled 2-slider law on drop; unsymmetric curves track an elastic band of
    /// width `ey_neg + ey_pos` with straight-line aim to the opposite peak `C` on unsaturated inelastic
    /// reversals, transitioning permanently into the shared r-scaled 2-slider law at either peak or drop.
    FiberKinematic,
}

impl Rule {
    /// The pivot rule; an `eta` other than 0 is refused.
    pub(crate) fn pivot(
        alpha1: f64,
        alpha2: f64,
        beta1: f64,
        beta2: f64,
        eta: f64,
    ) -> Result<Rule, String> {
        if eta != 0.0 {
            return Err(format!(
                "pivot eta {eta}: only eta 0 is taken in this version"
            ));
        }
        Ok(Rule::Pivot {
            alpha1,
            alpha2,
            beta1,
            beta2,
        })
    }
}

/// Where a law with a path is: on the backbone, unloading from a turn, on its way to a target, toward a knee,
/// on a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Envelope,
    Unload,
    Toward,
    Knee,
    Chord,
}

impl Mode {
    fn code(self) -> u32 {
        self as u32
    }
}

/// A law's committed memory.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Memory {
    /// The force at the committed deformation.
    pub(crate) force: f64,
    /// The largest (at least 0) and smallest (at most 0) deformations reached, and the forces there.
    pub(crate) max: f64,
    pub(crate) min: f64,
    pub(crate) f_max: f64,
    pub(crate) f_min: f64,
    /// The largest force size reached.
    pub(crate) peak: f64,
    /// The turns counted (those that change the law's path).
    pub(crate) reversals: u32,
    /// The last direction moved (0 before any move).
    dir: i8,
    mode: Mode,
    state: State,
}

// Turns and sliders are mutually exclusive. The four numbers needed by a
// turn also fit the usual steel curves. A symmetric drop needs just two
// sliders and the least strength reached.
#[derive(Debug, Clone, PartialEq)]
enum State {
    /// Start deformation and force, slope and knee size.
    Path([f64; 4]),
    /// Path rule with a post-drop isotropic capacity cap.
    CappedPath {
        p: [f64; 4],
        cap: f64,
    },
    Sliders {
        z: [f64; 4],
        len: u8,
    },
    Long(LongSliders),
    Capped {
        z: [f64; 2],
        cap: f64,
    },
}

type SpareSliders = Arc<Mutex<Vec<Box<[f64]>>>>;

// User curves have no bound on their number of bends. Keep spare storage
// with this component's memory, shared only by its snapshots and trials.
// A live trial always has exclusive ownership of its values.
#[derive(Debug)]
struct LongSliders {
    z: Box<[f64]>,
    spare: SpareSliders,
}

impl LongSliders {
    fn new(n: usize) -> Self {
        let zeros = || vec![0.; n].into_boxed_slice();
        Self {
            z: zeros(),
            spare: Arc::new(Mutex::new(vec![zeros(), zeros()])),
        }
    }
}

impl Clone for LongSliders {
    fn clone(&self) -> Self {
        let spare = self.spare.clone();
        let z = match spare.lock().unwrap().pop() {
            Some(mut z) => {
                z.copy_from_slice(&self.z);
                z
            }
            // Grow only for a new high-water mark of simultaneous snapshots.
            None => self.z.clone(),
        };
        Self { z, spare }
    }
}

impl Drop for LongSliders {
    fn drop(&mut self) {
        if Arc::strong_count(&self.spare) > 1 {
            self.spare.lock().unwrap().push(std::mem::take(&mut self.z));
        }
    }
}

impl PartialEq for LongSliders {
    fn eq(&self, other: &Self) -> bool {
        self.z == other.z
    }
}

impl Memory {
    fn path(&self) -> &[f64; 4] {
        match &self.state {
            State::Path(p) | State::CappedPath { p, .. } => p,
            _ => unreachable!("path rule"),
        }
    }

    fn path_mut(&mut self) -> &mut [f64; 4] {
        match &mut self.state {
            State::Path(p) | State::CappedPath { p, .. } => p,
            _ => unreachable!("path rule"),
        }
    }

    fn set_path(&mut self, next: [f64; 4]) {
        match &mut self.state {
            State::Path(p) | State::CappedPath { p, .. } => *p = next,
            _ => self.state = State::Path(next),
        }
    }

    fn start(&mut self, point: [f64; 2]) {
        self.path_mut()[..2].copy_from_slice(&point);
    }

    fn f_cap(&self) -> Option<f64> {
        match self.state {
            State::Capped { cap, .. } | State::CappedPath { cap, .. } => Some(cap),
            _ => None,
        }
    }

    fn set_path_cap(&mut self, v: f64) {
        match &mut self.state {
            State::CappedPath { cap, .. } => *cap = cap.min(v),
            State::Path(p) => {
                let p = *p;
                self.state = State::CappedPath { p, cap: v };
            }
            _ => unreachable!("isotropic path rule"),
        }
    }

    fn sliders(&self) -> &[f64] {
        match &self.state {
            State::Sliders { z, len } => &z[..*len as usize],
            State::Long(s) => &s.z,
            State::Capped { z, .. } => z,
            State::Path(_) | State::CappedPath { .. } => &[],
        }
    }

    fn sliders_mut(&mut self) -> &mut [f64] {
        match &mut self.state {
            State::Sliders { z, len } => &mut z[..*len as usize],
            State::Long(s) => &mut s.z,
            State::Capped { z, .. } => z,
            State::Path(_) | State::CappedPath { .. } => unreachable!("kinematic rule"),
        }
    }

    /// The direction it last moved in (up before any move).
    pub(crate) fn last_direction(&self) -> i8 {
        if self.dir == 0 {
            1
        } else {
            self.dir
        }
    }
}

/// What a trial gives.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Response {
    pub(crate) force: f64,
    pub(crate) tangent: f64,
    /// The memory at the trial deformation, to commit when the step is accepted.
    pub(crate) memory: Memory,
    pub(crate) branch: u32,
}

/// The piece a move starts on (see [`Hysteretic::ahead`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ahead {
    pub(crate) branch: u32,
    pub(crate) tangent: f64,
    pub(crate) end: f64,
}

/// What results show of a component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Measures {
    pub(crate) deformation: f64,
    pub(crate) force: f64,
    /// The deformation less the force over the initial slope of its side.
    pub(crate) plastic: f64,
    pub(crate) max: f64,
    pub(crate) min: f64,
    pub(crate) reversals: u32,
}

/// The kinematic sliders, from the concave hull of each side: per slider its reach and its weight (the drop of
/// slope at its bend) on each side, and the slope beyond the last bend.
#[derive(Debug, Clone, PartialEq)]
struct Sliders {
    drop_from: Option<[f64; 2]>,
    reach: [Vec<f64>; 2],
    weight: [Vec<f64>; 2],
    last: [f64; 2],
}

struct CapSliders {
    reach: [f64; 2],
    weight: [f64; 2],
}

impl Sliders {
    fn of(b: &Backbone) -> Sliders {
        let n = b.hull[0].knots.len().max(b.hull[1].knots.len());
        let mut reach = [vec![0.0; n], vec![0.0; n]];
        let mut weight = [vec![0.0; n], vec![0.0; n]];
        for s in 0..2 {
            let h = &b.hull[s];
            for i in 0..n {
                if i < h.knots.len() {
                    reach[s][i] = h.knots[i];
                    weight[s][i] = h.slopes[i] - h.slopes[i + 1];
                } else {
                    // A side with fewer bends: the slider reaches as far as on the other side and adds nothing.
                    reach[s][i] = b.hull[1 - s].knots[i];
                }
            }
        }
        let peak = b.peak(1);
        let drop_from = b.points[b.zero..]
            .windows(2)
            .find(|w| w[0][1] == peak && w[1][1] < peak && b.symmetric())
            .map(|w| w[0]);
        Sliders {
            drop_from,
            reach,
            weight,
            last: [
                b.hull[0].slopes[b.hull[0].slopes.len() - 1],
                b.hull[1].slopes[b.hull[1].slopes.len() - 1],
            ],
        }
    }

    /// The weight slider `i` acts with at state `z` (at 0, the side `dir` moves to).
    fn weight_at(&self, i: usize, z: f64, dir: i8) -> f64 {
        self.weight[side_of(z > 0.0 || (z == 0.0 && dir > 0))][i]
    }

    fn force(&self, z: &[f64], x: f64) -> f64 {
        let mut f = if x >= 0.0 {
            self.last[1] * x
        } else {
            self.last[0] * x
        };
        for (i, &zi) in z.iter().enumerate() {
            f += self.weight_at(i, zi, 1) * zi;
        }
        f
    }

    /// Takes `delta` (positive: down) off the sliders' sum, the last slider first, each within its reach.
    fn give(&self, z: &mut [f64], delta: f64) {
        let down = delta > 0.0;
        let mut need = delta.abs();
        for i in (0..z.len()).rev() {
            // Toward zero on its own side, then on into the other side.
            let (near, far) = if down { (1, 0) } else { (0, 1) };
            let g = sign(near);
            if g * z[i] > 0.0 && self.weight[near][i] > 0.0 {
                let dz = (g * z[i]).min(need / self.weight[near][i]);
                z[i] -= g * dz;
                need -= dz * self.weight[near][i];
            }
            if need > 0.0 && g * z[i] <= 0.0 && self.weight[far][i] > 0.0 {
                let room = self.reach[far][i] - (-g * z[i]);
                let dz = room.min(need / self.weight[far][i]).max(0.0);
                z[i] -= g * dz;
                need -= dz * self.weight[far][i];
            }
            if need <= 0.0 {
                break;
            }
        }
    }
}

/// Precomputed backbone parameters for [`Rule::FiberKinematic`].
#[derive(Debug, Clone, PartialEq)]
struct FiberSteel {
    symmetric: bool,
    ey: [f64; 2],
    fy: [f64; 2],
    e0: f64,
    ec: [f64; 2],
    fc: [f64; 2],
    drop: [f64; 2],
    w0: f64,
    w1: f64,
    e1: [f64; 2],
}

impl FiberSteel {
    fn of(b: &Backbone) -> FiberSteel {
        let neg: Vec<_> = b.side(0).collect();
        let pos: Vec<_> = b.side(1).collect();
        let ey = [neg[1][0], pos[1][0]];
        let fy = [neg[1][1], pos[1][1]];
        let e0 = (fy[0] + fy[1]) / (ey[0] + ey[1]);
        let peak_of = |side: &[[f64; 2]]| {
            let fc = side.iter().map(|p| p[1]).fold(0.0, f64::max);
            let ec = side
                .iter()
                .find(|p| p[1] == fc)
                .map_or(side[1][0], |p| p[0]);
            let drop = side
                .windows(2)
                .find(|w| w[0][1] == fc && w[1][1] < fc)
                .map_or(INF, |w| w[0][0]);
            (ec, fc, drop)
        };
        let (ec0, fc0, drop0) = peak_of(&neg);
        let (ec1, fc1, drop1) = peak_of(&pos);
        let ec = [ec0, ec1];
        let fc = [fc0, fc1];
        let drop = [drop0, drop1];
        let denom = (ec[0] + ec[1]) - (ey[0] + ey[1]);
        let (w0, w1, e1) = if denom > 1e-15 * (ey[0] + ey[1]) {
            let kh = (((fc[0] + fc[1]) - (fy[0] + fy[1])) / denom).clamp(0.0, e0);
            let w0 = e0 - kh;
            let w1 = kh;
            if w1 > 0.0 {
                (
                    w0,
                    w1,
                    [(fc[0] - w0 * ey[0]) / w1, (fc[1] - w0 * ey[1]) / w1],
                )
            } else {
                (e0, 0.0, ey)
            }
        } else {
            (e0, 0.0, ey)
        };
        FiberSteel {
            symmetric: b.symmetric(),
            ey,
            fy,
            e0,
            ec,
            fc,
            drop,
            w0,
            w1,
            e1,
        }
    }
}

/// A law with memory: a backbone and a rule.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hysteretic {
    pub(crate) backbone: Backbone,
    pub(crate) rule: Rule,
    sliders: Option<Sliders>,
    fiber_steel: Option<FiberSteel>,
}

/// FNV-1a over the parts: a branch number.
fn mix(parts: &[u32]) -> u32 {
    parts.iter().copied().fold(0x811c_9dc5, mix_part)
}

fn mix_part(mut h: u32, part: u32) -> u32 {
    for b in part.to_le_bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// The direction of a move from `from` to `to` (when none, the last one, else up).
fn direction(from: f64, to: f64, last: i8) -> i8 {
    if to > from {
        1
    } else if to < from {
        -1
    } else if last != 0 {
        last
    } else {
        1
    }
}

/// What a walk does at the end of a piece.
enum Next {
    /// The next piece of the same mode (found by the deformation).
    Same,
    /// A new mode starting at a point.
    Mode(Mode, [f64; 2]),
}

/// The most pieces one call may cross for each point of the backbone (and a few more).
const WALK: usize = 6;

impl Hysteretic {
    /// The law of `backbone` and `rule`. Concrete's tension side stops at zero; a pivot's numbers and concrete's
    /// energy factor are checked.
    pub(crate) fn new(mut backbone: Backbone, rule: Rule) -> Result<Hysteretic, String> {
        match rule {
            Rule::Pivot {
                alpha1,
                alpha2,
                beta1,
                beta2,
            } => {
                if [alpha1, alpha2, beta1, beta2]
                    .iter()
                    .any(|v| !(*v > 0.0 && v.is_finite()))
                {
                    return Err("pivot alphas and betas must be positive numbers".into());
                }
            }
            Rule::Concrete { energy } => {
                if !(0.0..=1.0).contains(&energy) {
                    return Err(format!(
                        "concrete energy factor {energy} is not from 0 to 1"
                    ));
                }
                backbone.floor[1] = 0.0;
            }
            _ => {}
        }
        let fiber_steel = (rule == Rule::FiberKinematic).then(|| FiberSteel::of(&backbone));
        let sliders = (rule == Rule::Kinematic
            || (rule == Rule::FiberKinematic && backbone.symmetric()))
        .then(|| Sliders::of(&backbone));
        Ok(Hysteretic {
            backbone,
            rule,
            sliders,
            fiber_steel,
        })
    }

    /// The memory of a law that has not moved.
    pub(crate) fn fresh(&self) -> Memory {
        let p = match &self.fiber_steel {
            Some(fs) if !fs.symmetric => [fs.ey[1], fs.fy[1], 0.0, 0.0],
            _ => [0.0; 4],
        };
        Memory {
            force: 0.0,
            max: 0.0,
            min: 0.0,
            f_max: 0.0,
            f_min: 0.0,
            peak: 0.0,
            reversals: 0,
            dir: 0,
            mode: Mode::Envelope,
            state: match self.sliders.as_ref().map(|s| s.reach[0].len()) {
                None => State::Path(p),
                Some(n) if n <= 4 => State::Sliders {
                    z: [0.; 4],
                    len: n as u8,
                },
                Some(n) => State::Long(LongSliders::new(n)),
            },
        }
    }

    /// The trial at `d` from the memory `kept` committed at `d_kept`.
    pub(crate) fn respond(&self, kept: &Memory, d_kept: f64, d: f64) -> Response {
        match self.rule {
            Rule::Kinematic => self.kinematic(kept, d_kept, d),
            Rule::FiberKinematic => self.fiber_kinematic(kept, d_kept, d),
            _ => self.walk(kept, d_kept, d),
        }
    }

    /// The piece a move in `dir` starts on from the memory `kept` committed at `d_kept`: its branch and
    /// tangent (those of any trial short of its end) and the deformation where it ends (infinite where it does
    /// not; a turn from a yielding branch has a branch of its own at once). What events need. A kinematic law's
    /// end may come early (a point where nothing changes).
    pub(crate) fn ahead(&self, kept: &Memory, d_kept: f64, dir: i8) -> Ahead {
        match self.rule {
            Rule::Kinematic => self.kinematic_ahead(kept, d_kept, dir),
            Rule::FiberKinematic => self.fiber_kinematic_ahead(kept, d_kept, dir),
            _ => self.walk_ahead(kept, d_kept, dir),
        }
    }

    /// The length below which a piece ahead is round-off (an event's step may end that short of its kink): it
    /// is stepped over.
    fn sliver(&self, d: f64, kept: &Memory) -> f64 {
        let scale = self.backbone.first(0)[0]
            .abs()
            .max(self.backbone.first(1)[0])
            .max(kept.max)
            .max(-kept.min);
        1e-12 * d.abs().max(scale)
    }

    fn walk_ahead(&self, kept: &Memory, d_kept: f64, dir: i8) -> Ahead {
        let mut m = kept.clone();
        if kept.dir != 0 && dir != kept.dir {
            self.turn(&mut m, d_kept, kept.force, dir);
        }
        m.dir = dir;
        let tol = self.sliver(d_kept, kept);
        let mut x = d_kept;
        for _ in 0..WALK * (self.backbone.points.len() + 4) {
            let (p, next) = self.piece(&m, x, dir);
            let end = p.end(dir);
            if f64::from(dir) * (end - d_kept) > tol {
                return Ahead {
                    branch: self.branch(&m, &p),
                    tangent: p.k,
                    end,
                };
            }
            Self::visit(&mut m, end, p.at(end));
            self.track_isotropic_cap(&mut m, &p, p.at(end));
            x = end;
            if let Next::Mode(mode, point) = next {
                m.mode = mode;
                m.start(point);
            }
        }
        unreachable!("a law's walk found no piece ahead")
    }

    fn kinematic_ahead(&self, kept: &Memory, d_kept: f64, dir: i8) -> Ahead {
        let sl = self.sliders.as_ref().expect("kinematic sliders");
        if let Some(cap) = kept.f_cap() {
            return self.cap_piece(kept, d_kept, dir, self.cap_sliders(cap));
        }
        let mut m = kept.clone();
        m.dir = dir;
        let r = self.kinematic(&m, d_kept, d_kept);
        let g = f64::from(dir);
        // The bound of the side moved toward (in magnitudes along it).
        let s = side_of(dir > 0);
        let tol = self.sliver(d_kept, kept);
        let x = g * d_kept;
        let e = if s == 1 { kept.max } else { -kept.min };
        let touch = 1e-12 * self.backbone.peak(s);
        // Already riding a falling or flat bound outward: the bound governs the whole piece ahead,
        // and internal sliders backed off by `sl.give` do not create events along it.
        if self.backbone.hull[s].depart.is_finite()
            && x >= self.backbone.hull[s].depart - tol
            && x >= e - tol
            && g * kept.force >= g * self.backbone.force(d_kept) - touch
        {
            let p = self.backbone.piece(d_kept, dir);
            if p.k <= 0.0 {
                let end = p.end(dir);
                let dist = g * (end - d_kept);
                if dist > tol {
                    return Ahead {
                        branch: mix(&[0, 1 + u32::from(dir > 0), p.id]),
                        tangent: p.k,
                        end,
                    };
                }
                let past = end;
                let m = self.kinematic(kept, d_kept, past).memory;
                return self.kinematic_ahead(&m, past, dir);
            }
        }
        // The distances along the move to every point where something may change.
        let mut t = INF;
        let mut near = |v: f64| {
            if v > 0.0 {
                t = t.min(v);
            }
        };
        for (i, &z) in kept.sliders().iter().enumerate() {
            let (lo, hi) = (-sl.reach[0][i], sl.reach[1][i]);
            if (z > lo && z < hi) || (z >= hi && dir < 0) || (z <= lo && dir > 0) {
                near(if dir > 0 { hi - z } else { z - lo });
            }
            if g * z < 0.0 && sl.weight[0][i] != sl.weight[1][i] {
                near(z.abs());
            }
        }
        if g * d_kept < 0.0 && sl.last[0] != sl.last[1] {
            near(d_kept.abs());
        }
        near(e - x);
        near(self.backbone.hull[s].depart - x);
        if x >= e {
            near(g * (self.backbone.piece(d_kept, dir).end(dir) - d_kept));
        }
        if let Some(bound) = self.backbone.bound(s, e.max(x)) {
            let fs = g * kept.force;
            if fs < bound - touch {
                let kb = if x >= e {
                    self.backbone.piece(d_kept, dir).k
                } else {
                    0.0
                };
                if r.tangent > kb {
                    near((bound - fs) / (r.tangent - kb));
                }
            }
        }
        if t <= tol {
            // A kink within round-off: from beyond it (step by `tol` when `t` is below half an ULP of
            // `d_kept`, so `past` advances).
            let past = if d_kept + g * t == d_kept {
                d_kept + g * tol
            } else {
                d_kept + g * t
            };
            let m = self.kinematic(kept, d_kept, past).memory;
            return self.kinematic_ahead(&m, past, dir);
        }
        Ahead {
            branch: r.branch,
            tangent: r.tangent,
            end: d_kept + g * t,
        }
    }

    /// What results show of the memory `kept` committed at `d_kept`.
    pub(crate) fn measures(&self, kept: &Memory, d_kept: f64) -> Measures {
        let f = kept.force;
        let plastic = if f == 0.0 {
            d_kept
        } else {
            d_kept - f / self.backbone.initial_slope(side_of(f > 0.0))
        };
        Measures {
            deformation: d_kept,
            force: f,
            plastic,
            max: kept.max,
            min: kept.min,
            reversals: kept.reversals,
        }
    }

    /// Notes the point (x, f) reached.
    fn visit(m: &mut Memory, x: f64, f: f64) {
        if x > m.max {
            m.max = x;
            m.f_max = f;
        }
        if x < m.min {
            m.min = x;
            m.f_min = f;
        }
        m.peak = m.peak.max(f.abs());
        m.force = f;
    }

    // ----- Kinematic: the clipped sum, exact for any move in one direction. -----

    /// Invert the actual fall, taking the start of a plateau
    /// (including the terminal floor), independent of where the step landed.
    fn cap_sliders(&self, cap: f64) -> CapSliders {
        let b = &self.backbone;
        let pts = &b.points[b.zero..];
        let peak = pts.iter().map(|p| p[1]).fold(0., f64::max);
        let fb = (pts[1][1] / peak) * cap;
        let k0 = b.initial_slope(1);
        let db = fb / k0;
        for (i, w) in pts
            .windows(2)
            .enumerate()
            .skip_while(|(_, w)| w[0][1] != peak)
        {
            let [x, f] = w[0];
            let [y, g] = w[1];
            if f > g && (cap >= g || i + 2 == pts.len()) {
                let reach = x + (cap - f) / ((g - f) / (y - x));
                let k1 = (cap - fb) / (reach - db);
                return CapSliders {
                    reach: [db, reach],
                    weight: [k0 - k1, k1],
                };
            }
        }
        unreachable!("a cap comes from a falling segment")
    }

    /// Work along dir in magnitudes. Inside the largest deformation reached on either side the cap
    /// stays fixed; once at that reach with both sliders saturated, follow the backbone outward
    /// (falling, flat or rising).
    fn cap_piece(&self, m: &Memory, d: f64, dir: i8, sl: CapSliders) -> Ahead {
        let g = f64::from(dir);
        let x = d * g;
        let tol = self.sliver(d, m);
        let mut end = INF;
        let mut tangent = 0.;
        let mut active = 0;
        for (i, z) in m.sliders().iter().enumerate() {
            let room = sl.reach[i] - g * z;
            if room > tol {
                tangent += sl.weight[i];
                active |= 1 << i;
                end = end.min(x + room);
            }
        }
        let reach = m.max.max(-m.min);
        if x + tol < reach {
            // Inside the largest deformation reached on either side, the cap stays fixed.
            end = end.min(reach);
        } else if active == 0 {
            let mut p = self.backbone.piece(d, dir);
            if g * p.end(dir) <= x + tol {
                p = self.backbone.piece(p.end(dir), dir);
            }
            return Ahead {
                branch: mix(&[0, 1 + u32::from(dir > 0), p.id]),
                tangent: p.k,
                end: p.end(dir),
            };
        }
        Ahead {
            branch: mix(&[0, 3, active]),
            tangent,
            end: g * end,
        }
    }

    fn capped(&self, kept: &Memory, d_kept: f64, d: f64, bound: f64) -> Response {
        let dir = direction(d_kept, d, kept.dir);
        let g = f64::from(dir);
        let mut m = kept.clone();
        m.dir = dir;
        let mut sl = self.cap_sliders(kept.f_cap().unwrap_or(bound));
        let reach_prev = kept.max.max(-kept.min);
        let reset = if kept.f_cap().is_some() {
            if dir != kept.dir && m.sliders().iter().zip(sl.reach).any(|(z, r)| -g * z >= r) {
                m.reversals += 1;
            }
            let dd = d - d_kept;
            for (z, r) in m.sliders_mut().iter_mut().zip(sl.reach) {
                *z = (*z + dd).clamp(-r, r);
            }
            if dd != 0. {
                m.force = sl.weight[0] * m.sliders()[0] + sl.weight[1] * m.sliders()[1];
            }
            d.abs() > reach_prev
        } else {
            true
        };
        if reset {
            if kept.f_cap().is_some() {
                sl = self.cap_sliders(bound);
            }
            m.state = State::Capped {
                cap: bound,
                z: sl.reach.map(|r| g * r),
            };
            m.force = g * bound;
        }
        let force = m.force;
        Self::visit(&mut m, d, force);
        let a = self.cap_piece(&m, d, dir, sl);
        Response {
            force,
            tangent: a.tangent,
            branch: a.branch,
            memory: m,
        }
    }

    fn kinematic(&self, kept: &Memory, d_kept: f64, d: f64) -> Response {
        let sl = self.sliders.as_ref().expect("kinematic sliders");
        if let Some([dc, fc]) = sl.drop_from {
            let bound = if d.abs() > dc {
                self.backbone.force(d.abs())
            } else {
                INF
            };
            if kept.f_cap().is_some() || bound < fc {
                return self.capped(kept, d_kept, d, bound);
            }
        }
        let dir = direction(d_kept, d, kept.dir);
        let mut m = kept.clone();
        let dd = d - d_kept;
        if dd != 0.0 {
            // A turn from a yielding state (a slider at the end of its reach).
            let held = kept.sliders().iter().enumerate().any(|(i, &z)| {
                (kept.dir > 0 && z >= sl.reach[1][i]) || (kept.dir < 0 && -z >= sl.reach[0][i])
            });
            if kept.dir != 0 && dir != kept.dir && held {
                m.reversals += 1;
            }
            m.dir = dir;
            for (i, z) in m.sliders_mut().iter_mut().enumerate() {
                *z = (*z + dd).clamp(-sl.reach[0][i], sl.reach[1][i]);
            }
        }
        let rule = sl.force(m.sliders(), d);
        let mut f = if dd == 0.0 { kept.force } else { rule };
        let (max, min) = (m.max.max(d), m.min.min(d));
        // The bound of each side: the sliders give up what it takes; with no move, a law at its bound moving
        // into it is on it.
        let touch = 1e-12 * self.backbone.peak(0).max(self.backbone.peak(1));
        let mut capped = 0i8;
        if let Some(s) = self.backbone.bound(1, max) {
            if dd != 0.0 && rule > s {
                sl.give(m.sliders_mut(), rule - s);
                f = s;
                capped = 1;
            } else if dd == 0.0 && dir > 0 && rule >= s - touch {
                capped = 1;
            }
        }
        if let Some(s) = self.backbone.bound(0, -min) {
            if dd != 0.0 && rule < -s {
                sl.give(m.sliders_mut(), rule + s);
                f = -s;
                capped = -1;
            } else if dd == 0.0 && dir < 0 && rule <= -s + touch {
                capped = -1;
            }
        }
        Self::visit(&mut m, d, f);
        let mut branch = mix(&[0]);
        let tangent = if capped != 0 {
            let outward = if capped > 0 {
                dir > 0 && d >= kept.max
            } else {
                dir < 0 && d <= kept.min
            };
            let p = self.backbone.piece(d, dir);
            branch = mix_part(branch, 1 + u32::from(capped > 0));
            branch = mix_part(branch, if outward { p.id } else { 9999 });
            if outward {
                p.k
            } else {
                0.0
            }
        } else {
            let positive = d > 0.0 || (d == 0.0 && dir > 0);
            let mut k = sl.last[side_of(positive)];
            // A side counts only where it changes the slope.
            branch = mix_part(branch, u32::from(positive && sl.last[0] != sl.last[1]));
            for (i, &z) in m.sliders().iter().enumerate() {
                let (lo, hi) = (-sl.reach[0][i], sl.reach[1][i]);
                let active = (z > lo && z < hi) || (z >= hi && dir < 0) || (z <= lo && dir > 0);
                let w = sl.weight_at(i, z, dir);
                if active {
                    k += w;
                }
                let sided = sl.weight[0][i] != sl.weight[1][i];
                branch = mix_part(
                    branch,
                    u32::from(active) * 2 + u32::from(sided && (z > 0.0 || (z == 0.0 && dir > 0))),
                );
            }
            k
        };
        Response {
            force: f,
            tangent,
            branch,
            memory: m,
        }
    }

    // ----- FiberKinematic: unified steel rule. -----

    fn fiber_two_slider_ahead(&self, m: &Memory, d: f64, dir: i8) -> (Ahead, bool) {
        let fs = self.fiber_steel.as_ref().expect("fiber steel");
        let r = m.f_cap().expect("two-slider ratio");
        let g = f64::from(dir);
        let s = side_of(dir > 0);
        let x = g * d;
        let tol = self.sliver(d, m);
        let touch = 1e-12 * fs.fc[0].max(fs.fc[1]);

        let sl_z = m.sliders();
        let room0 = r * fs.ey[s] - g * sl_z[0];
        let room1 = if fs.w1 > 0.0 {
            r * fs.e1[s] - g * sl_z[1]
        } else {
            0.0
        };

        if fs.symmetric && fs.drop[s].is_finite() {
            let reach = m.max.max(-m.min);
            if x + tol >= reach && room0 <= tol && room1 <= tol {
                let mut p = self.backbone.piece(d, dir);
                if g * p.end(dir) <= x + tol {
                    p = self.backbone.piece(p.end(dir), dir);
                }
                return (
                    Ahead {
                        branch: mix(&[6, 4 + s as u32, p.id]),
                        tangent: p.k,
                        end: p.end(dir),
                    },
                    true,
                );
            }
        } else if fs.drop[s].is_finite() && x >= fs.drop[s] - tol {
            // Unsymmetric curve: check whether moving outward into a falling segment lowers r continuously.
            let mut p = self.backbone.piece(d, dir);
            if g * p.end(dir) <= x + tol {
                p = self.backbone.piece(p.end(dir), dir);
            }
            let f_bb = g * p.at(d);
            let r_cap_f = r * fs.fc[s];
            if f_bb <= r_cap_f + touch && p.k < 0.0 {
                return (
                    Ahead {
                        branch: mix(&[6, 4 + s as u32, p.id]),
                        tangent: p.k,
                        end: p.end(dir),
                    },
                    true,
                );
            }
        }

        let mut tangent = 0.0;
        let mut active = 0u32;
        let mut end_mag = INF;
        if room0 > tol {
            tangent += fs.w0;
            active |= 1;
            end_mag = end_mag.min(x + room0);
        }
        if room1 > tol {
            tangent += fs.w1;
            active |= 2;
            end_mag = end_mag.min(x + room1);
        }

        if fs.symmetric && fs.drop[s].is_finite() {
            let reach = m.max.max(-m.min);
            if x + tol < reach {
                end_mag = end_mag.min(reach);
            }
        } else if fs.drop[s].is_finite() {
            if x < fs.drop[s] - tol {
                end_mag = end_mag.min(fs.drop[s]);
            } else {
                let mut p = self.backbone.piece(d, dir);
                if g * p.end(dir) <= x + tol {
                    p = self.backbone.piece(p.end(dir), dir);
                }
                let f_bb = g * p.at(d);
                let r_cap_f = r * fs.fc[s];
                if f_bb > r_cap_f + touch {
                    end_mag = end_mag.min(g * p.end(dir));
                    if p.k < 0.0 {
                        let x_cross = x + (r_cap_f - f_bb) / p.k;
                        if x_cross > x + tol {
                            end_mag = end_mag.min(x_cross);
                        }
                    }
                } else if p.end(dir).is_finite() && g * p.end(dir) > x + tol {
                    end_mag = end_mag.min(g * p.end(dir));
                }
            }
        }

        (
            Ahead {
                branch: mix(&[6, 7, active]),
                tangent,
                end: g * end_mag,
            },
            false,
        )
    }

    fn fiber_kinematic_ahead(&self, kept: &Memory, d_kept: f64, dir: i8) -> Ahead {
        let fs = self.fiber_steel.as_ref().expect("fiber steel");
        let g = f64::from(dir);
        let s = side_of(dir > 0);
        let tol = self.sliver(d_kept, kept);

        if fs.symmetric && kept.f_cap().is_none() {
            if fs.drop[s].is_finite() && g * d_kept >= fs.drop[s] - tol {
                let mut p = self.backbone.piece(d_kept, dir);
                if g * p.end(dir) <= g * d_kept + tol {
                    p = self.backbone.piece(p.end(dir), dir);
                }
                if p.k < 0.0 {
                    return Ahead {
                        branch: mix(&[6, 4 + s as u32, p.id]),
                        tangent: p.k,
                        end: p.end(dir),
                    };
                }
            }
            return self.kinematic_ahead(kept, d_kept, dir);
        }

        let mut m = kept.clone();
        if m.f_cap().is_none()
            && kept.dir != 0
            && dir != kept.dir
            && (m.path()[2] != 0.0 || m.path()[3] != 0.0)
        {
            m.reversals += 1;
        }
        m.dir = dir;

        if m.f_cap().is_some() {
            return self.fiber_two_slider_ahead(&m, d_kept, dir).0;
        }

        // Unsymmetric pre-peak piece ahead.
        let touch = 1e-12 * fs.fc[0].max(fs.fc[1]);
        let e_el_hi = m.path()[0];
        let f_hi = m.path()[1];
        let w = fs.ey[0] + fs.ey[1];
        let df = fs.fy[0] + fs.fy[1];
        let e_el_lo = e_el_hi - w;
        let f_lo = f_hi - df;
        let y_neg = m.path()[2] != 0.0;
        let y_pos = m.path()[3] != 0.0;

        if dir > 0 {
            if d_kept < e_el_hi - tol {
                Ahead {
                    branch: mix(&[6, 1, 0]),
                    tangent: fs.e0,
                    end: e_el_hi,
                }
            } else if d_kept >= fs.ec[1] - tol || f_hi >= fs.fc[1] - touch {
                m.state = State::Capped {
                    z: [fs.ey[1], fs.e1[1]],
                    cap: 1.0,
                };
                m.force = fs.fc[1];
                self.fiber_two_slider_ahead(&m, d_kept, dir).0
            } else if !y_neg {
                let mut p = self.backbone.piece(d_kept, 1);
                if p.end(1) <= d_kept + tol {
                    p = self.backbone.piece(p.end(1), 1);
                }
                Ahead {
                    branch: mix(&[6, 2, p.id]),
                    tangent: p.k,
                    end: p.end(1).min(fs.ec[1]),
                }
            } else {
                let k_aim = (fs.fc[1] - f_hi) / (fs.ec[1] - e_el_hi);
                Ahead {
                    branch: mix(&[6, 3, m.reversals]),
                    tangent: k_aim,
                    end: fs.ec[1],
                }
            }
        } else if d_kept > e_el_lo + tol {
            Ahead {
                branch: mix(&[6, 1, 0]),
                tangent: fs.e0,
                end: e_el_lo,
            }
        } else if d_kept <= -fs.ec[0] + tol || f_lo <= -fs.fc[0] + touch {
            m.state = State::Capped {
                z: [-fs.ey[0], -fs.e1[0]],
                cap: 1.0,
            };
            m.force = -fs.fc[0];
            self.fiber_two_slider_ahead(&m, d_kept, dir).0
        } else if !y_pos {
            let mut p = self.backbone.piece(d_kept, -1);
            if p.end(-1) >= d_kept - tol {
                p = self.backbone.piece(p.end(-1), -1);
            }
            Ahead {
                branch: mix(&[6, 2, p.id]),
                tangent: p.k,
                end: p.end(-1).max(-fs.ec[0]),
            }
        } else {
            let k_aim = (-fs.fc[0] - f_lo) / (-fs.ec[0] - e_el_lo);
            Ahead {
                branch: mix(&[6, 3, m.reversals]),
                tangent: k_aim,
                end: -fs.ec[0],
            }
        }
    }

    fn fiber_kinematic(&self, kept: &Memory, d_kept: f64, d: f64) -> Response {
        let fs = self.fiber_steel.as_ref().expect("fiber steel");
        let dir = direction(d_kept, d, kept.dir);
        let g = f64::from(dir);

        // Symmetric curves keep multi-slider kinematic before any drop, then switch to r-scaled 2-slider.
        if fs.symmetric && kept.f_cap().is_none() {
            let s = side_of(d >= 0.0);
            let ad = d.abs();
            if fs.drop[s].is_finite() && ad > fs.drop[s] {
                let r = (self.backbone.force(ad) / fs.fc[s]).clamp(0.0, 1.0);
                if r < 1.0 {
                    let mut m = kept.clone();
                    if kept.dir != 0 && dir != kept.dir {
                        let sl = self.sliders.as_ref().expect("symmetric fiber sliders");
                        let held = kept.sliders().iter().enumerate().any(|(i, &z)| {
                            (kept.dir > 0 && z >= sl.reach[1][i])
                                || (kept.dir < 0 && -z >= sl.reach[0][i])
                        });
                        if held {
                            m.reversals += 1;
                        }
                    }
                    let gd = sign(s);
                    m.dir = dir;
                    m.state = State::Capped {
                        z: [gd * r * fs.ey[s], gd * r * fs.e1[s]],
                        cap: r,
                    };
                    let force = gd * r * fs.fc[s];
                    Self::visit(&mut m, d, force);
                    let a = self.fiber_two_slider_ahead(&m, d, dir).0;
                    return Response {
                        force,
                        tangent: a.tangent,
                        branch: a.branch,
                        memory: m,
                    };
                }
            }
            return self.kinematic(kept, d_kept, d);
        }

        // Symmetric curves past the peak keep the cap as the backbone strength at the largest
        // deformation reached on either side, matching `Kinematic::capped` directly without a walk.
        if fs.symmetric {
            if let Some(r) = kept.f_cap() {
                let mut m = kept.clone();
                m.dir = dir;
                let dd = d - d_kept;
                if dd != 0.0 {
                    let prev_s = side_of(kept.dir > 0);
                    let prev_g = f64::from(kept.dir);
                    let sl_z = m.sliders();
                    let held = prev_g * sl_z[0] >= r * fs.ey[prev_s] - 1e-12 * fs.ey[prev_s]
                        || (fs.w1 > 0.0
                            && prev_g * sl_z[1] >= r * fs.e1[prev_s] - 1e-12 * fs.e1[prev_s]);
                    if kept.dir != 0 && dir != kept.dir && held {
                        m.reversals += 1;
                    }
                    let reach_prev = kept.max.max(-kept.min);
                    if d.abs() > reach_prev {
                        let s = side_of(d >= 0.0);
                        let gd = sign(s);
                        let r_next = (self.backbone.force(d.abs()) / fs.fc[s]).clamp(0.0, 1.0);
                        m.state = State::Capped {
                            z: [gd * r_next * fs.ey[s], gd * r_next * fs.e1[s]],
                            cap: r_next,
                        };
                        m.force = gd * r_next * fs.fc[s];
                    } else {
                        let sl_z = m.sliders_mut();
                        sl_z[0] = (sl_z[0] + dd).clamp(-r * fs.ey[0], r * fs.ey[1]);
                        sl_z[1] = (sl_z[1] + dd).clamp(-r * fs.e1[0], r * fs.e1[1]);
                        m.force = fs.w0 * sl_z[0] + fs.w1 * sl_z[1];
                    }
                }
                let force = m.force;
                Self::visit(&mut m, d, force);
                let a = self.fiber_two_slider_ahead(&m, d, dir).0;
                return Response {
                    force,
                    tangent: a.tangent,
                    branch: a.branch,
                    memory: m,
                };
            }
        }

        let mut m = kept.clone();
        let dd = d - d_kept;
        if dd == 0.0 {
            m.dir = dir;
            let a = self.fiber_kinematic_ahead(kept, d_kept, dir);
            return Response {
                force: kept.force,
                tangent: a.tangent,
                branch: a.branch,
                memory: m,
            };
        }

        // Count a reversal once at the start of the move.
        if kept.dir != 0 && dir != kept.dir {
            if let Some(r) = m.f_cap() {
                let prev_s = side_of(kept.dir > 0);
                let prev_g = f64::from(kept.dir);
                let sl_z = m.sliders();
                let held = prev_g * sl_z[0] >= r * fs.ey[prev_s] - 1e-12 * fs.ey[prev_s]
                    || (fs.w1 > 0.0
                        && prev_g * sl_z[1] >= r * fs.e1[prev_s] - 1e-12 * fs.e1[prev_s]);
                if held {
                    m.reversals += 1;
                }
            } else if m.path()[2] != 0.0 || m.path()[3] != 0.0 {
                m.reversals += 1;
            }
        }
        m.dir = dir;

        let touch = 1e-12 * fs.fc[0].max(fs.fc[1]);
        let w = fs.ey[0] + fs.ey[1];
        let df = fs.fy[0] + fs.fy[1];
        let mut x = d_kept;

        for _ in 0..WALK * (self.backbone.points.len() + 8) {
            let tol = self.sliver(x, &m);
            if let Some(r) = m.f_cap() {
                let (a, falling) = self.fiber_two_slider_ahead(&m, x, dir);
                let x_next = if dir > 0 { d.min(a.end) } else { d.max(a.end) };
                if falling {
                    let s = side_of(dir > 0);
                    let mut p = self.backbone.piece(x, dir);
                    if g * p.end(dir) <= g * x + tol {
                        p = self.backbone.piece(p.end(dir), dir);
                    }
                    let f_next = p.at(x_next);
                    let r_max = if fs.symmetric { 1.0 } else { r };
                    let r_next = (g * f_next / fs.fc[s]).clamp(0.0, r_max);
                    m.state = State::Capped {
                        z: [g * r_next * fs.ey[s], g * r_next * fs.e1[s]],
                        cap: r_next,
                    };
                    m.force = g * r_next * fs.fc[s];
                } else {
                    let step = x_next - x;
                    let sl_z = m.sliders_mut();
                    sl_z[0] = (sl_z[0] + step).clamp(-r * fs.ey[0], r * fs.ey[1]);
                    sl_z[1] = (sl_z[1] + step).clamp(-r * fs.e1[0], r * fs.e1[1]);
                    m.force = fs.w0 * sl_z[0] + fs.w1 * sl_z[1];
                }
                let f_now = m.force;
                Self::visit(&mut m, x_next, f_now);
                if g * (d - x_next) <= tol {
                    break;
                }
                x = x_next;
            } else {
                // Unsymmetric pre-peak walk.
                let e_el_hi = m.path()[0];
                let f_hi = m.path()[1];
                let e_el_lo = e_el_hi - w;
                let f_lo = f_hi - df;
                let y_neg = m.path()[2] != 0.0;
                let y_pos = m.path()[3] != 0.0;

                if dir > 0 {
                    if x < e_el_hi - tol {
                        let x_next = d.min(e_el_hi);
                        m.force = f_hi + fs.e0 * (x_next - e_el_hi);
                        let f_now = m.force;
                        Self::visit(&mut m, x_next, f_now);
                        if d - x_next <= tol {
                            break;
                        }
                        x = x_next;
                    } else if x >= fs.ec[1] - tol || f_hi >= fs.fc[1] - touch {
                        m.state = State::Capped {
                            z: [fs.ey[1], fs.e1[1]],
                            cap: 1.0,
                        };
                        m.force = fs.fc[1];
                    } else if !y_neg {
                        let mut p = self.backbone.piece(x, 1);
                        if p.end(1) <= x + tol {
                            p = self.backbone.piece(p.end(1), 1);
                        }
                        let end = p.end(1).min(fs.ec[1]);
                        let x_next = d.min(end);
                        let f_now = p.at(x_next);
                        m.force = f_now;
                        let pm = m.path_mut();
                        pm[0] = x_next;
                        pm[1] = f_now;
                        pm[3] = 1.0;
                        Self::visit(&mut m, x_next, f_now);
                        if x_next >= fs.ec[1] - tol {
                            m.state = State::Capped {
                                z: [fs.ey[1], fs.e1[1]],
                                cap: 1.0,
                            };
                            m.force = fs.fc[1];
                        }
                        if d - x_next <= tol {
                            break;
                        }
                        x = x_next;
                    } else {
                        let k_aim = (fs.fc[1] - f_hi) / (fs.ec[1] - e_el_hi);
                        let x_next = d.min(fs.ec[1]);
                        let f_now = f_hi + k_aim * (x_next - e_el_hi);
                        m.force = f_now;
                        let pm = m.path_mut();
                        pm[0] = x_next;
                        pm[1] = f_now;
                        pm[3] = 1.0;
                        Self::visit(&mut m, x_next, f_now);
                        if x_next >= fs.ec[1] - tol {
                            m.state = State::Capped {
                                z: [fs.ey[1], fs.e1[1]],
                                cap: 1.0,
                            };
                            m.force = fs.fc[1];
                        }
                        if d - x_next <= tol {
                            break;
                        }
                        x = x_next;
                    }
                } else if x > e_el_lo + tol {
                    let x_next = d.max(e_el_lo);
                    m.force = f_lo + fs.e0 * (x_next - e_el_lo);
                    let f_now = m.force;
                    Self::visit(&mut m, x_next, f_now);
                    if x_next - d <= tol {
                        break;
                    }
                    x = x_next;
                } else if x <= -fs.ec[0] + tol || f_lo <= -fs.fc[0] + touch {
                    m.state = State::Capped {
                        z: [-fs.ey[0], -fs.e1[0]],
                        cap: 1.0,
                    };
                    m.force = -fs.fc[0];
                } else if !y_pos {
                    let mut p = self.backbone.piece(x, -1);
                    if p.end(-1) >= x - tol {
                        p = self.backbone.piece(p.end(-1), -1);
                    }
                    let end = p.end(-1).max(-fs.ec[0]);
                    let x_next = d.max(end);
                    let f_now = p.at(x_next);
                    m.force = f_now;
                    let pm = m.path_mut();
                    pm[0] = x_next + w;
                    pm[1] = f_now + df;
                    pm[2] = 1.0;
                    Self::visit(&mut m, x_next, f_now);
                    if x_next <= -fs.ec[0] + tol {
                        m.state = State::Capped {
                            z: [-fs.ey[0], -fs.e1[0]],
                            cap: 1.0,
                        };
                        m.force = -fs.fc[0];
                    }
                    if x_next - d <= tol {
                        break;
                    }
                    x = x_next;
                } else {
                    let k_aim = (-fs.fc[0] - f_lo) / (-fs.ec[0] - e_el_lo);
                    let x_next = d.max(-fs.ec[0]);
                    let f_now = f_lo + k_aim * (x_next - e_el_lo);
                    m.force = f_now;
                    let pm = m.path_mut();
                    pm[0] = x_next + w;
                    pm[1] = f_now + df;
                    pm[2] = 1.0;
                    Self::visit(&mut m, x_next, f_now);
                    if x_next <= -fs.ec[0] + tol {
                        m.state = State::Capped {
                            z: [-fs.ey[0], -fs.e1[0]],
                            cap: 1.0,
                        };
                        m.force = -fs.fc[0];
                    }
                    if x_next - d <= tol {
                        break;
                    }
                    x = x_next;
                }
            }
        }

        let a = self.fiber_kinematic_ahead(&m, d, dir);
        Response {
            force: m.force,
            tangent: a.tangent,
            branch: a.branch,
            memory: m,
        }
    }

    // ----- The rules with a path: walked piece by piece. -----

    /// Whether the law has left the backbone's first segments on either side.
    fn yielded(&self, m: &Memory) -> bool {
        m.max > self.backbone.first(1)[0] || m.min < self.backbone.first(0)[0]
    }

    /// The point a return on side `s` aims at: the extreme reached there, or the side's first point.
    fn target(&self, m: &Memory, s: usize) -> [f64; 2] {
        let y = self.backbone.first(s);
        if s == 1 && m.max > y[0] {
            [m.max, m.f_max]
        } else if s == 0 && m.min < y[0] {
            [m.min, m.f_min]
        } else {
            y
        }
    }

    /// The turn at (x, f) to the direction `dir`.
    fn turn(&self, m: &mut Memory, x: f64, f: f64, dir: i8) {
        match self.rule {
            Rule::Elastic | Rule::Kinematic | Rule::FiberKinematic => {}
            Rule::Concrete { .. } => {
                if x < 0.0 || (x == 0.0 && dir < 0) {
                    m.reversals += 1;
                    m.mode = if dir > 0 { Mode::Unload } else { Mode::Toward };
                    m.state = State::Path([x, f, 0.0, 0.0]);
                }
            }
            Rule::Takeda | Rule::Pivot { .. } => {
                if m.mode == Mode::Unload || (m.mode == Mode::Envelope && !self.yielded(m)) {
                    return;
                }
                let k = match self.rule {
                    Rule::Pivot { alpha1, alpha2, .. } => {
                        let q = if f > 0.0 {
                            let y = self.backbone.first(1);
                            [-alpha1 * y[0], -alpha1 * y[1]]
                        } else {
                            let y = self.backbone.first(0);
                            [-alpha2 * y[0], -alpha2 * y[1]]
                        };
                        (f - q[1]) / (x - q[0])
                    }
                    _ => self
                        .backbone
                        .initial_slope(side_of(f > 0.0 || (f == 0.0 && dir < 0))),
                };
                m.reversals += 1;
                m.mode = Mode::Unload;
                m.state = State::Path([x, f, k, 0.0]);
            }
            Rule::Isotropic => {
                if m.mode == Mode::Envelope && !self.yielded(m) {
                    return;
                }
                let s = side_of(dir > 0);
                let y = self.backbone.first(s);
                let r = m.peak.max(f.abs()).max(y[1].abs());
                let k = r * self.backbone.initial_slope(s) / y[1].abs();
                let size = m.f_cap().unwrap_or(r);
                m.reversals += 1;
                m.mode = Mode::Knee;
                m.set_path([x, f, k, size]);
            }
            Rule::IsotropicHinge { .. } => {
                if m.mode == Mode::Envelope && !self.yielded(m) {
                    return;
                }
                let s = side_of(dir > 0);
                let y = self.backbone.first(s);
                let k = self.backbone.initial_slope(s);
                let size = match m.f_cap() {
                    Some(0.0) => 0.0,
                    Some(cap) => match m.mode {
                        Mode::Chord => f.abs().max(cap),
                        Mode::Knee => m.path()[3].max(cap),
                        _ => cap,
                    },
                    None => m.peak.max(f.abs()).max(y[1].abs()),
                };
                m.reversals += 1;
                m.mode = Mode::Knee;
                m.set_path([x, f, k, size]);
            }
        }
    }

    /// Updates the degraded capacity `f_cap` for isotropic rules after reaching `(x, f)` on `p`.
    fn track_isotropic_cap(&self, m: &mut Memory, p: &Piece, f: f64) {
        if matches!(self.rule, Rule::Isotropic | Rule::IsotropicHinge { .. })
            && m.mode == Mode::Envelope
            && p.k < 0.0
        {
            let peak = self.backbone.peak(0).max(self.backbone.peak(1));
            let v = if f.abs() <= 1e-12 * peak {
                0.0
            } else {
                f.abs()
            };
            m.set_path_cap(v);
        }
    }

    /// Where a flat post-drop isotropic plastic-link plateau at `size` rejoins side `s`'s falling backbone.
    fn isotropic_post_drop_rejoin(&self, s: usize, u_start: f64, size: f64) -> Option<[f64; 2]> {
        let g = sign(s);
        let mut pts = self.backbone.side(s).skip(1);
        let mut prev = pts.next()?;
        for cur in pts {
            let ([u0, y0], [u1, y1]) = (prev, cur);
            prev = cur;
            if u1 <= u_start || y1 >= y0 {
                continue;
            }
            let u_a = u0.max(u_start);
            let k_seg = (y1 - y0) / (u1 - u0);
            let y_bb_a = y0 + k_seg * (u_a - u0);
            if y1 <= size {
                let u_hit = if y_bb_a <= size {
                    u_a
                } else {
                    (u_a + (y_bb_a - size) / (-k_seg)).clamp(u_a, u1)
                };
                return Some([g * u_hit, g * size]);
            }
        }
        None
    }

    /// Where an isotropic frame-hinge flat-yielding ray (from `u_start`, force `y_start`, slope `flat_slope`)
    /// rejoins side `s`'s backbone (rising segments pre-drop; falling segments only post-drop).
    fn isotropic_hinge_rejoin(
        &self,
        s: usize,
        u_start: f64,
        y_start: f64,
        flat_slope: f64,
        cap: Option<f64>,
    ) -> Option<[f64; 2]> {
        let g = sign(s);
        let mut pts = self.backbone.side(s).skip(1);
        let mut prev = pts.next()?;
        let post_drop = cap.is_some();
        for cur in pts {
            let ([u0, y0], [u1, y1]) = (prev, cur);
            prev = cur;
            if u1 <= u_start {
                continue;
            }
            let u_a = u0.max(u_start);
            let k_seg = (y1 - y0) / (u1 - u0);
            let y_bb_a = y0 + k_seg * (u_a - u0);
            let y_ray_a = y_start + flat_slope * (u_a - u_start);
            let y_ray_1 = y_start + flat_slope * (u1 - u_start);
            if !post_drop && k_seg > flat_slope && y1 >= y_ray_1 {
                let u_hit = if y_bb_a >= y_ray_a {
                    u_a
                } else {
                    (u_a + (y_ray_a - y_bb_a) / (k_seg - flat_slope)).clamp(u_a, u1)
                };
                let y_hit = y_start + flat_slope * (u_hit - u_start);
                return Some([g * u_hit, g * y_hit]);
            }
            if k_seg < 0.0 && y1 <= y_ray_1 && cap.is_none_or(|c| y1 < c - 1e-9 * c.max(1.0)) {
                let u_hit = if y_bb_a <= y_ray_a {
                    u_a
                } else {
                    (u_a + (y_bb_a - y_ray_a) / (flat_slope - k_seg)).clamp(u_a, u1)
                };
                let y_hit = y_start + flat_slope * (u_hit - u_start);
                return Some([g * u_hit, g * y_hit]);
            }
        }
        None
    }

    /// The piece the memory `m` follows from `x` moving in `dir`, and what comes at its end.
    fn piece(&self, m: &Memory, x: f64, dir: i8) -> (Piece, Next) {
        if let Rule::Concrete { energy } = self.rule {
            return self.concrete_piece(m, x, dir, energy);
        }
        let s = side_of(dir > 0);
        let g = sign(s);
        match m.mode {
            Mode::Envelope => (self.backbone.piece(x, dir), Next::Same),
            Mode::Unload => {
                let (r, k) = ([m.path()[0], m.path()[1]], m.path()[2]);
                let z = r[0] - r[1] / k;
                let away = f64::from(dir) * (z - r[0]) > 0.0 || r[1] == 0.0;
                if away {
                    (Piece::ray(r, k, z, 1), Next::Mode(Mode::Toward, [z, 0.0]))
                } else {
                    (Piece::ray(r, k, r[0], 1), Next::Mode(Mode::Toward, r))
                }
            }
            Mode::Toward => {
                let p = [m.path()[0], m.path()[1]];
                let t = self.target(m, s);
                // From a zero of force or from a turn: different lines.
                let from = if p[1] == 0.0 { 0 } else { 10 };
                if let Rule::Pivot { beta1, beta2, .. } = self.rule {
                    let beta = if s == 1 { beta1 } else { beta2 };
                    let y = self.backbone.first(s);
                    let b = [beta * y[0], beta * y[1]];
                    if g * (b[0] - p[0]) > 0.0 && g * (t[0] - b[0]) > 0.0 && b[1].abs() < t[1].abs()
                    {
                        return (
                            Piece::line(p, b, 100 * s as u32 + 2 + from),
                            Next::Mode(Mode::Toward, b),
                        );
                    }
                }
                if g * (t[0] - p[0]) > 0.0 {
                    (
                        Piece::line(p, t, 100 * s as u32 + 3 + from),
                        Next::Mode(Mode::Envelope, t),
                    )
                } else {
                    (Piece::ray(p, 0.0, p[0], 6), Next::Mode(Mode::Envelope, p))
                }
            }
            Mode::Knee => {
                let (r, k, size) = ([m.path()[0], m.path()[1]], m.path()[2], m.path()[3]);
                if size == 0.0 && r[1] == 0.0 {
                    return (Piece::ray(r, 0.0, g * INF, 5), Next::Same);
                }
                let knee = [r[0] + (g * size - r[1]) / k, g * size];
                (Piece::ray(r, k, knee[0], 4), Next::Mode(Mode::Chord, knee))
            }
            Mode::Chord => {
                let (c, size) = ([m.path()[0], m.path()[1]], m.path()[3]);
                if let Rule::IsotropicHinge { flat_slope } = self.rule {
                    if size == 0.0 {
                        return (Piece::ray(c, 0.0, g * INF, 5), Next::Same);
                    }
                    return match self.isotropic_hinge_rejoin(
                        s,
                        g * c[0],
                        size,
                        flat_slope,
                        m.f_cap(),
                    ) {
                        Some(q) => (
                            Piece::ray(c, flat_slope, q[0], 5),
                            Next::Mode(Mode::Envelope, q),
                        ),
                        None => (Piece::ray(c, flat_slope, g * INF, 5), Next::Same),
                    };
                }
                if m.f_cap().is_some() {
                    if size == 0.0 {
                        return (Piece::ray(c, 0.0, g * INF, 5), Next::Same);
                    }
                    return match self.isotropic_post_drop_rejoin(s, g * c[0], size) {
                        Some(q) => (Piece::ray(c, 0.0, q[0], 5), Next::Mode(Mode::Envelope, q)),
                        None => (Piece::ray(c, 0.0, g * INF, 5), Next::Same),
                    };
                }
                let next = self
                    .backbone
                    .side(s)
                    .map(|q| [g * q[0], g * q[1]])
                    .find(|q| g * q[0] > g * c[0] && q[1].abs() > size);
                match next {
                    Some(q) => (Piece::line(c, q, 5), Next::Mode(Mode::Envelope, q)),
                    None => (
                        Piece::ray(c, 0.0, g * INF, 5),
                        Next::Mode(Mode::Envelope, c),
                    ),
                }
            }
        }
    }

    /// Concrete's piece: by the region (tension, the compression backbone, inside the compression reached) and,
    /// inside, by the line it is on.
    fn concrete_piece(&self, m: &Memory, x: f64, dir: i8, energy: f64) -> (Piece, Next) {
        let tension = x > 0.0 || (x == 0.0 && dir > 0);
        if tension {
            if dir > 0 && x >= m.max {
                return (self.backbone.piece(x, dir), Next::Same);
            }
            let k = if m.max > 0.0 { m.f_max / m.max } else { 0.0 };
            let into = if dir > 0 {
                Next::Same
            } else {
                Next::Mode(Mode::Toward, [0.0, 0.0])
            };
            return (Piece::ray([0.0, 0.0], k, m.max, 10), into);
        }
        if dir < 0 && x <= m.min {
            return (self.backbone.piece(x, dir), Next::Same);
        }
        let c = [m.min, m.f_min];
        let peak = self.backbone.peak(0);
        let pivot = [peak / self.backbone.initial_slope(0), peak];
        let ku = (pivot[1] - c[1]) / (pivot[0] - c[0]);
        let zu = (c[0] - c[1] / ku).min(0.0);
        // The line's start: the memory's when it is on a line in this direction, else where the walk is.
        let on_line = (dir > 0 && m.mode == Mode::Unload) || (dir < 0 && m.mode == Mode::Toward);
        let p = if on_line {
            [m.path()[0], m.path()[1]]
        } else {
            [x, m.force]
        };
        if dir > 0 {
            // Unloading from p on a line parallel to the return line, then zero to the origin.
            let zp = if p[1] < 0.0 { p[0] - p[1] / ku } else { p[0] };
            if p[1] < 0.0 && x < zp {
                return (
                    Piece::ray(p, ku, zp, 11),
                    Next::Mode(Mode::Unload, [zp, 0.0]),
                );
            }
            return (
                Piece::ray([0.0, 0.0], 0.0, zp.min(x), 12),
                Next::Mode(Mode::Unload, [0.0, 0.0]),
            );
        }
        // Reloading from p: zero to (1 - energy) times the return line's zero, then toward the extreme.
        let zr = (1.0 - energy) * zu;
        let start = if p[1] >= 0.0 {
            if x > zr {
                return (
                    Piece::ray([0.0, 0.0], 0.0, zr, 12),
                    Next::Mode(Mode::Toward, [zr, 0.0]),
                );
            }
            [p[0].min(zr), 0.0]
        } else {
            p
        };
        if start[0] <= c[0] {
            return (
                Piece::ray(start, 0.0, start[0], 13),
                Next::Mode(Mode::Envelope, c),
            );
        }
        (Piece::line(start, c, 13), Next::Mode(Mode::Envelope, c))
    }

    /// The walk from `kept` at `d_kept` to `d`.
    fn walk(&self, kept: &Memory, d_kept: f64, d: f64) -> Response {
        let mut m = kept.clone();
        let dir = direction(d_kept, d, kept.dir);
        let mut x = d_kept;
        if d != d_kept {
            if kept.dir != 0 && dir != kept.dir {
                self.turn(&mut m, x, kept.force, dir);
            }
            m.dir = dir;
        }
        let limit = WALK * (self.backbone.points.len() + 4);
        for _ in 0..limit {
            let (p, next) = self.piece(&m, x, dir);
            let end = p.end(dir);
            let reached = if dir > 0 { d <= end } else { d >= end };
            if reached {
                let f = if d == d_kept { kept.force } else { p.at(d) };
                Self::visit(&mut m, d, f);
                if d != d_kept {
                    self.track_isotropic_cap(&mut m, &p, f);
                }
                let branch = self.branch(&m, &p);
                return Response {
                    force: f,
                    tangent: p.k,
                    memory: m,
                    branch,
                };
            }
            let f = p.at(end);
            Self::visit(&mut m, end, f);
            self.track_isotropic_cap(&mut m, &p, f);
            x = end;
            if let Next::Mode(mode, point) = next {
                m.mode = mode;
                m.start(point);
            }
        }
        unreachable!("a law's walk crossed more pieces than its backbone has")
    }

    fn branch(&self, m: &Memory, p: &Piece) -> u32 {
        match self.rule {
            Rule::Elastic => p.id,
            _ => mix(&[m.reversals, m.mode.code(), p.id]),
        }
    }
}

#[cfg(test)]
mod tests;
