//! The components of nonlinear static cases: gap, hook and multilinear elastic laws on link directions and
//! one-sided point, line and area springs.
//!
//! Each component is one scalar law on one scalar deformation d = b · u: a link direction's row of B, a
//! joint's translation, or one element's share of a line or area spring along its own axis (each share on its
//! own, so at a wall on a mat each acts along its own normal). `k_lin` is what the linear cases use for it:
//! the link direction's effective stiffness, the spring's whole stiffness (both ways). The linear cases'
//! blocks do not change. A nonlinear case adds each link law's force directly and corrects the base joint
//! spring forces for their laws. Its tangent remakes the blocks of the links and joints that carry components.
//!
//! The state of a component is its **segment** (a [`Set`] holds one per component): a gap or hook is open (0)
//! or engaged (1); a multilinear law is on the segment between two of its points (0 the first, its line going
//! on below the first point; the last going on above the last point). The tangent takes each segment's slope.
//!
//! A plastic law has **memory** ([`Kept`]): its force and tangent come from
//! its committed memory and the trial deformation ([`Hysteretic::respond`]), its entry in the set is its branch
//! number, its slope is given beside the set, and it is never read again from displacements alone.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::blocks::Block;
use super::element::Elements;
use super::hysteresis::{Backbone, Hysteretic, Memory, Rule};
use super::springs::{each_spread, Spring};
use crate::dof::NDF;
use crate::model::{
    HingeProperty, HingeYield, Hysteresis, Id, LawKind, LinkLaw, Model, OneSided, StaticStop,
    StaticStopKind, LINK_DIRECTIONS, ONE_SIDED_JOINT,
};
use crate::numerics::resources::Resources;
use crate::rigid::Ties;

/// What [`Laws::blocks_staged`] needs from a construction stage view.
pub(crate) trait StageMask: Sync {
    fn component_present(&self, i: usize) -> bool;
    fn link_present(&self, model_link_index: usize) -> bool;
    fn joint_rest_stiffness(&self, node: usize) -> Option<[[f64; NDF]; NDF]>;
}

/// What [`Laws::evaluate_staged`], [`Laws::set_at_staged`] and [`Laws::corrections_staged`] need
/// from a construction stage view at one displacement vector (with element/share displacements
/// gathered once per element or share).
pub(crate) trait StageEval: StageMask {
    fn component_deformations(&self, i: usize, c: &Component, free: f64) -> Deformation;
}

/// The segment of each component, in the components' order.
pub(crate) type Set = Vec<u32>;

/// A law: the force on the deformation d. At touching (a breakpoint) the force is the same on both sides; the
/// tangent there keeps the segment of the factor in use (see `cases::nonlinear_static`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Law {
    /// Resists d below -opening: force k (d + opening) there, else 0. A gap (tension positive); a
    /// compression-only spring (opening 0: resists a negative displacement along its direction).
    Compression { k: f64, opening: f64 },
    /// Resists d above opening: force k (d - opening) there, else 0. A hook; a tension-only spring.
    Tension { k: f64, opening: f64 },
    /// Multilinear elastic: the points (deformation, force), deformations increasing, two or more; the first
    /// and last segments go on beyond the ends. The same curve both ways.
    Multilinear { points: Vec<[f64; 2]> },
    /// A law with memory: read from its committed memory (see the module's notes), never by the methods on
    /// a deformation alone below.
    Memory(Arc<Hysteretic>),
}

impl crate::model::NonlinearMaterial {
    /// Convert the entered chords directly into a force-extension law. Unit area
    /// and length give the material itself, in stress and strain.
    pub(crate) fn fiber_law(&self, height: f64, area: f64) -> Result<Hysteretic, String> {
        let rule = self.fiber_rule()?;
        let points = self.fiber_points(height, area).collect();
        Hysteretic::new(
            Backbone::with_tension(points, matches!(rule, Rule::Concrete { .. }))?,
            rule,
        )
    }

    fn fiber_points(&self, height: f64, area: f64) -> impl Iterator<Item = [f64; 2]> + '_ {
        self.points
            .iter()
            .map(move |&[x, y]| [height * x, area * y])
    }

    fn fiber_rule(&self) -> Result<Rule, String> {
        use crate::model::MaterialRule::*;
        if self.hysteresis != Concrete && self.energy_factor.is_some() {
            return Err("energy_factor needs concrete hysteresis".into());
        }
        if self.hysteresis != Pivot && self.pivot.is_some() {
            return Err("pivot parameters need pivot hysteresis".into());
        }
        let rule = match self.hysteresis {
            Kinematic => Rule::FiberKinematic,
            Isotropic => Rule::Isotropic,
            Takeda => Rule::Takeda,
            Concrete => Rule::Concrete {
                energy: self.energy_factor.unwrap_or(0.0),
            },
            Pivot => {
                let p = self.pivot.ok_or("give pivot parameters")?;
                Rule::pivot(p.alpha1, p.alpha2, p.beta1, p.beta2, p.eta.unwrap_or(0.0))?
            }
        };
        Ok(rule)
    }
}

// Compare the actual force-extension curves, including the bits of signed
// zeros. Different heights or tributary areas can scale one material differently.
#[derive(Hash, PartialEq, Eq)]
struct LawKey {
    rule: std::mem::Discriminant<Rule>,
    parameters: [u64; 4],
    points: Vec<[u64; 2]>,
}

/// Only needed during construction. Each component keeps its own reference.
#[derive(Default)]
pub(super) struct LawPool(HashMap<LawKey, Arc<Hysteretic>>);

impl LawPool {
    fn share(&mut self, rule: Rule, points: impl Iterator<Item = [f64; 2]>) -> Arc<Hysteretic> {
        let parameters = match rule {
            Rule::Pivot {
                alpha1,
                alpha2,
                beta1,
                beta2,
            } => [alpha1, alpha2, beta1, beta2],
            Rule::Concrete { energy } => [energy, 0., 0., 0.],
            Rule::IsotropicHinge { flat_slope } => [flat_slope, 0., 0., 0.],
            Rule::Elastic
            | Rule::Kinematic
            | Rule::FiberKinematic
            | Rule::Takeda
            | Rule::Isotropic => [0.; 4],
        };
        let key = LawKey {
            rule: std::mem::discriminant(&rule),
            parameters: parameters.map(f64::to_bits),
            points: points.map(|p| p.map(f64::to_bits)).collect(),
        };
        self.0
            .entry(key)
            .or_insert_with_key(|key| {
                let points = key.points.iter().map(|p| p.map(f64::from_bits)).collect();
                let backbone =
                    Backbone::with_tension(points, matches!(rule, Rule::Concrete { .. }))
                        .expect("checked backbone");
                Arc::new(Hysteretic::new(backbone, rule).expect("checked rule"))
            })
            .clone()
    }

    pub(super) fn fiber(
        &mut self,
        material: &crate::model::NonlinearMaterial,
        height: f64,
        area: f64,
    ) -> Law {
        let rule = material.fiber_rule().expect("checked material");
        Law::Memory(self.share(rule, material.fiber_points(height, area)))
    }

    fn plastic(&mut self, law: &LinkLaw, is_hinge: bool) -> Arc<Hysteretic> {
        let rule = match law.hysteresis.expect("checked: a hysteresis") {
            Hysteresis::Kinematic => Rule::Kinematic,
            Hysteresis::Isotropic => {
                if is_hinge {
                    Rule::IsotropicHinge {
                        flat_slope: law.stiffness,
                    }
                } else {
                    Rule::Isotropic
                }
            }
            Hysteresis::Takeda => Rule::Takeda,
            Hysteresis::Pivot => {
                let p = law.pivot.expect("checked: pivot numbers");
                Rule::pivot(p.alpha1, p.alpha2, p.beta1, p.beta2, p.eta).expect("checked: eta 0")
            }
        };
        self.share(rule, law.points.iter().copied())
    }
}

/// Applies the small positive stabilization slope `k_flat` to zero-slope non-zero segments on both sides
/// of a frame hinge's resolved backbone (e.g. C -> CD and D -> E).
fn apply_flat_slope(points: &mut [[f64; 2]], k_flat: f64) {
    if !(k_flat > 0.0 && k_flat.is_finite()) {
        return;
    }
    let Some(zero) = points.iter().position(|p| p[0] == 0.0 && p[1] == 0.0) else {
        return;
    };
    // Positive side: zero + 1 outward.
    let mut prev_orig_f = points[zero + 1][1];
    let mut peak = prev_orig_f;
    for i in (zero + 1)..(points.len() - 1) {
        let cur_orig_f = points[i + 1][1];
        if cur_orig_f == prev_orig_f && prev_orig_f != 0.0 {
            let dx = points[i + 1][0] - points[i][0];
            let slope = if points[i][1] < peak && dx > 0.0 {
                k_flat.min(0.01 * (peak - points[i][1]) / dx)
            } else {
                k_flat
            };
            points[i + 1][1] = points[i][1] + slope * dx;
        }
        peak = peak.max(points[i + 1][1]);
        prev_orig_f = cur_orig_f;
    }
    // Negative side: zero - 1 outward (down to 0).
    if zero >= 2 {
        let mut prev_orig_f = points[zero - 1][1];
        let mut peak = -prev_orig_f;
        for i in (1..zero).rev() {
            let cur_orig_f = points[i - 1][1];
            if cur_orig_f == prev_orig_f && prev_orig_f != 0.0 {
                let dx = points[i][0] - points[i - 1][0];
                let y_mag = -points[i][1];
                let slope = if y_mag < peak && dx > 0.0 {
                    k_flat.min(0.01 * (peak - y_mag) / dx)
                } else {
                    k_flat
                };
                points[i - 1][1] = points[i][1] - slope * dx;
            }
            peak = peak.max(-points[i - 1][1]);
            prev_orig_f = cur_orig_f;
        }
    }
}

/// Builds the plastic [`LinkLaw`] for a meshed frame hinge from its property, optional assignment yield
/// override, elastic flexibility `e = 1 / K_h` (B at `e * F_B`, C/D/E at entered total deformations),
/// optional flat-yielding stabilization slope `k_flat = 1e-4 * EI_eff / L` for bending hinges, and
/// optional negative-slope magnitude cap `k_neg_max = ratio * EI_eff / L_seg`.
pub fn hinge_link_law(
    prop: &HingeProperty,
    assign_yield: Option<HingeYield>,
    flexibility: f64,
    flat_slope: Option<f64>,
    negative_limit: Option<f64>,
) -> Result<LinkLaw, String> {
    let (mut total_pts, static_stops) =
        prop.resolved_backbone_with_limit(assign_yield, flexibility, negative_limit)?;
    let k_flat = flat_slope.unwrap_or(0.0);
    if k_flat > 0.0 {
        apply_flat_slope(&mut total_pts, k_flat);
    }
    let backbone = Backbone::new(total_pts)?;
    let rule = match prop.hysteresis {
        Hysteresis::Kinematic => Rule::Kinematic,
        Hysteresis::Isotropic => Rule::IsotropicHinge { flat_slope: k_flat },
        Hysteresis::Takeda => Rule::Takeda,
        Hysteresis::Pivot => {
            let p = prop.pivot.ok_or_else(|| {
                format!(
                    "hinge property {} needs its pivot numbers (alpha1, alpha2, beta1, beta2)",
                    prop.id
                )
            })?;
            Rule::pivot(p.alpha1, p.alpha2, p.beta1, p.beta2, p.eta)?
        }
    };
    let points = backbone.points().to_vec();
    // Validate the backbone and hysteresis rule together at mesh time.
    Hysteretic::new(backbone, rule)?;
    Ok(LinkLaw {
        law: LawKind::Plastic,
        stiffness: k_flat,
        opening: 0.0,
        points,
        hysteresis: Some(prop.hysteresis),
        pivot: prop.pivot,
        static_stops,
        limits: std::collections::BTreeMap::new(),
    })
}

const READ_FROM_MEMORY: &str = "a law with memory is read from its memory";

impl Law {
    /// The segment d is on: past touching engaged (1), else open (0); a multilinear law's segment, a point
    /// counting with the segment above it.
    pub(crate) fn segment(&self, d: f64) -> u32 {
        match self {
            Law::Compression { opening, .. } => u32::from(d + opening < 0.0),
            Law::Tension { opening, .. } => u32::from(d - opening > 0.0),
            Law::Multilinear { points } => {
                let inner = &points[1..points.len() - 1];
                inner.iter().take_while(|p| p[0] <= d).count() as u32
            }
            Law::Memory(_) => unreachable!("{READ_FROM_MEMORY}"),
        }
    }

    /// At a breakpoint exactly (touching; a multilinear law's inner point): the two segments meeting there,
    /// the one to take when the factor in use is on neither first. None elsewhere.
    pub(crate) fn at_break(&self, d: f64) -> Option<(u32, u32, u32)> {
        match self {
            Law::Compression { opening, .. } => (d + opening == 0.0).then_some((0, 1, 0)),
            Law::Tension { opening, .. } => (d - opening == 0.0).then_some((0, 1, 0)),
            Law::Multilinear { points } => points[1..points.len() - 1]
                .iter()
                .position(|p| p[0] == d)
                .map(|k| (k as u32, k as u32 + 1, k as u32 + 1)),
            Law::Memory(_) => unreachable!("{READ_FROM_MEMORY}"),
        }
    }

    /// The force at d.
    pub(crate) fn force(&self, d: f64) -> f64 {
        match self {
            Law::Compression { k, opening } if d + opening < 0.0 => k * (d + opening),
            Law::Tension { k, opening } if d - opening > 0.0 => k * (d - opening),
            Law::Multilinear { points } => {
                let s = self.segment(d) as usize;
                let (a, b) = (points[s], points[s + 1]);
                a[1] + (d - a[0]) * (b[1] - a[1]) / (b[0] - a[0])
            }
            Law::Memory(_) => unreachable!("{READ_FROM_MEMORY}"),
            _ => 0.0,
        }
    }

    /// The tangent stiffness on segment `s`: a gap or hook k engaged, 0 open; a multilinear law the segment's
    /// slope (negative on a falling segment).
    pub(crate) fn slope(&self, s: u32) -> f64 {
        match self {
            Law::Compression { k, .. } | Law::Tension { k, .. } => {
                if s == 1 {
                    *k
                } else {
                    0.0
                }
            }
            Law::Multilinear { points } => {
                let (a, b) = (points[s as usize], points[s as usize + 1]);
                (b[1] - a[1]) / (b[0] - a[0])
            }
            Law::Memory(_) => unreachable!("{READ_FROM_MEMORY}"),
        }
    }

    /// The largest stiffness it can have: a gap or hook k engaged; a multilinear law its steepest segment's
    /// (by size).
    pub(crate) fn stiffness(&self) -> f64 {
        match self {
            Law::Compression { k, .. } | Law::Tension { k, .. } => *k,
            Law::Multilinear { points } => (0..points.len() as u32 - 1)
                .map(|s| self.slope(s).abs())
                .fold(0.0, f64::max),
            Law::Memory(h) => h.backbone.initial_slope(0).max(h.backbone.initial_slope(1)),
        }
    }

    /// The deformations segment `s` spans, (lower, upper), infinite where it goes on.
    pub(crate) fn range(&self, s: u32) -> (f64, f64) {
        let inf = f64::INFINITY;
        match self {
            Law::Compression { opening, .. } if s == 1 => (-inf, -opening),
            Law::Compression { opening, .. } => (-opening, inf),
            Law::Tension { opening, .. } if s == 1 => (*opening, inf),
            Law::Tension { opening, .. } => (-inf, *opening),
            Law::Multilinear { points } => {
                let s = s as usize;
                let lo = if s == 0 { -inf } else { points[s][0] };
                let hi = if s + 2 == points.len() {
                    inf
                } else {
                    points[s + 1][0]
                };
                (lo, hi)
            }
            Law::Memory(_) => unreachable!("{READ_FROM_MEMORY}"),
        }
    }

    /// The segment beyond segment `s`'s upper (`up`) or lower bound.
    pub(crate) fn across(&self, s: u32, up: bool) -> u32 {
        match self {
            Law::Compression { .. } => u32::from(!up),
            Law::Tension { .. } => u32::from(up),
            Law::Multilinear { .. } if up => s + 1,
            Law::Multilinear { .. } => s - 1,
            Law::Memory(_) => unreachable!("{READ_FROM_MEMORY}"),
        }
    }
}

/// What carries a component: a linear link (its index among the structure's linear links) or a joint's
/// springs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Fiber(usize),
    FiberLink(usize),
    Link(usize),
    Joint(usize, Spring),
}

/// One one-sided component.
#[derive(Debug, Clone)]
pub(crate) struct Component {
    pub(crate) owner: Owner,
    /// A link component's direction (0 U1 .. 5 R3); a spring axis or a fiber number.
    pub(crate) direction: usize,
    /// The deformation's row: (joint DOF, joint * 6 + direction; coefficient).
    pub(crate) b: Vec<(usize, f64)>,
    /// The stiffness the linear cases use for it.
    pub(crate) k_lin: f64,
    pub(crate) law: Law,
    /// Signed total deformations where a static case stops on an outward move (mesh-made hinges).
    pub(crate) static_stops: Vec<StaticStop>,
}

/// The linear block sees the total. Only the law sees the stress-free offset.
pub(crate) struct Deformation {
    pub(crate) total: f64,
    pub(crate) own: f64,
}

impl Deformation {
    pub(crate) fn new(total: f64, free: f64) -> Self {
        Self {
            total,
            own: total - free,
        }
    }
}

impl Component {
    pub(crate) fn deformations(&self, u: &[f64], free: f64) -> Deformation {
        Deformation::new(self.deformation(u), free)
    }

    /// d = b · u, `u` every joint DOF.
    pub(crate) fn deformation(&self, u: &[f64]) -> f64 {
        self.b.iter().map(|&(k, c)| c * u[k]).sum()
    }

    /// Whether `d` sits at a static stop (within round-off); returns `(sign, at, kind)` where `sign` is
    /// `+1` on the positive side and `-1` on the negative side.
    pub(crate) fn at_static_stop(&self, d: f64) -> Option<(i8, f64, StaticStopKind)> {
        for s in &self.static_stops {
            let tol = 1e-9 * s.at.abs().max(1e-12);
            if (d - s.at).abs() <= tol {
                return Some((if s.at > 0.0 { 1 } else { -1 }, s.at, s.kind));
            }
        }
        None
    }

    /// Whether moving from `d` by `dd` pushes outward across a static stop already reached,
    /// ignoring `skip_at` (a stop the component was already sitting on when a continued case began).
    pub(crate) fn static_stop_at(
        &self,
        d: f64,
        dd: f64,
        skip_at: Option<f64>,
    ) -> Option<StaticStopKind> {
        if dd == 0.0 || self.static_stops.is_empty() {
            return None;
        }
        for s in &self.static_stops {
            if skip_at.is_some_and(|a| (a - s.at).abs() <= 1e-12 * s.at.abs().max(1.0)) {
                continue;
            }
            let tol = 1e-9 * s.at.abs().max(1e-12);
            if s.at > 0.0 && dd > 0.0 && d >= s.at - tol {
                return Some(s.kind);
            }
            if s.at < 0.0 && dd < 0.0 && d <= s.at + tol {
                return Some(s.kind);
            }
        }
        None
    }

    /// Its own block with stiffness `k`: k b bᵀ over its joints.
    pub(crate) fn block(&self, k: f64, ties: &Ties) -> Block {
        let mut nodes: Vec<usize> = Vec::new();
        for &(dof, _) in &self.b {
            if !nodes.contains(&(dof / NDF)) {
                nodes.push(dof / NDF);
            }
        }
        let size = NDF * nodes.len();
        let at = |dof: usize| {
            nodes
                .iter()
                .position(|&n| n == dof / NDF)
                .expect("its joint")
                * NDF
                + dof % NDF
        };
        let mut m = vec![0.0; size * size];
        for &(da, ca) in &self.b {
            for &(db, cb) in &self.b {
                m[at(da) * size + at(db)] += k * ca * cb;
            }
        }
        Block::carried(&nodes, m, ties)
    }
}

/// A law-bearing link direction's contribution to recovered link forces.
pub(crate) enum LinkU1 {
    Law(f64),
    /// The force increment over the linear link for a linear case on a frozen tangent.
    FrozenCorrection(f64),
}

/// Link U1 forces and joint spring corrections for recovery (see [`Laws::corrections`]).
pub(crate) struct Corrections {
    pub(crate) fibers: super::fibers::FiberLoads,
    /// (linear link index, direction, contribution), in link order, then direction order.
    pub(crate) links: Vec<(usize, usize, LinkU1)>,
    /// The extra force of the springs at each joint DOF (as the springs' own forces, K u).
    pub(crate) joints: Vec<f64>,
}

/// A fiber's deformation row in the joint numbering of its panel.
struct PanelFiber {
    component: usize,
    row: Vec<(usize, f64)>,
}

#[derive(Default)]
struct Panel {
    nodes: Vec<usize>,
    fibers: Vec<PanelFiber>,
}

impl Panel {
    /// Number panels and their joints on first use. Only the lookup uses area indices.
    fn group(components: &[Component]) -> Vec<Self> {
        let mut panels = Vec::new();
        let mut by_area = HashMap::new();
        for (component, c) in components.iter().enumerate() {
            let Owner::Fiber(area) = c.owner else {
                continue;
            };
            let index = *by_area.entry(area).or_insert_with(|| {
                panels.push(Self::default());
                panels.len() - 1
            });
            let panel = &mut panels[index];
            let row = c
                .b
                .iter()
                .map(|&(dof, coef)| {
                    let node = dof / NDF;
                    let joint = panel
                        .nodes
                        .iter()
                        .position(|&n| n == node)
                        .unwrap_or_else(|| {
                            panel.nodes.push(node);
                            panel.nodes.len() - 1
                        });
                    (joint * NDF + dof % NDF, coef)
                })
                .collect();
            panel.fibers.push(PanelFiber { component, row });
        }
        panels
    }

    /// The host already includes the linear terms. Add the corrections in component
    /// order before carrying the whole panel to its masters.
    fn block(
        &self,
        components: &[Component],
        slopes: &[f64],
        present: Option<&[bool]>,
        ties: &Ties,
    ) -> Option<Block> {
        let size = self.nodes.len() * NDF;
        let mut matrix = None;
        for fiber in &self.fibers {
            let i = fiber.component;
            if present.is_some_and(|p| !p[i]) {
                continue;
            }
            let dk = slopes[i] - components[i].k_lin;
            if dk == 0.0 {
                continue;
            }
            let m = matrix.get_or_insert_with(|| vec![0.0; size * size]);
            for &(a, ca) in &fiber.row {
                for &(b, cb) in &fiber.row {
                    m[a * size + b] += dk * ca * cb;
                }
            }
        }
        matrix.map(|m| Block::carried(&self.nodes, m, ties))
    }
}

/// The model's one-sided components, and what the tangent of a nonlinear case needs to remake the blocks
/// that carry them.
/// Per fiber-link metadata: `(has_m2, has_m3, [fiber_turns; n_fibers])` for resultant integration.
type FiberLinkInfo = (bool, bool, Vec<[f64; 2]>);

pub(crate) struct Laws {
    /// In a fixed order: the links' (in the links' order), then the joints' (point springs, line springs
    /// frame by frame, area springs area by area), so the corrections are summed alike in every run.
    pub(crate) components: Vec<Component>,
    /// The links that carry a law (their index among the linear links), in order.
    pub(crate) links: Vec<usize>,
    /// The joints whose springs carry a component, in order, with their springs' 6 x 6 block without the
    /// components.
    pub(crate) joints: Vec<(usize, [[f64; NDF]; NDF])>,
    // Link components are contiguous. Spring shares at one joint can be
    // interleaved with other joints, so keep their original indices in order.
    link_ranges: Vec<std::ops::Range<usize>>,
    /// Per fiber-link index `li`: `(has_m2, has_m3, [fiber_turns; n_fibers])` for resultant integration.
    fiber_link_info: HashMap<usize, FiberLinkInfo>,
    joint_components: Vec<Vec<usize>>,
    panels: Vec<Panel>,
    /// Whether a component has a multilinear law (its cases are solved step by step, event to event).
    pub(crate) multilinear: bool,
    /// Whether a component has a law with memory (its cases too are solved step by step).
    pub(crate) memory: bool,
}

/// What results show of a law with memory at a committed state: its deformation, force, plastic deformation
/// (the deformation less the force over its side's initial slope), and the slope and branch of the piece ahead
/// in the way it last moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ComponentState {
    pub(crate) deformation: f64,
    pub(crate) force: f64,
    pub(crate) plastic: f64,
    pub(crate) tangent: f64,
    pub(crate) branch: u32,
}

/// The committed memory of the components with memory (None for the others) and the deformations it was
/// committed at.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Kept {
    /// One stress-free deformation per row, including laws without memory.
    /// A continuing solve can change these without changing the previous law state.
    pub(crate) free: Vec<f64>,
    pub(crate) memory: Vec<Option<Memory>>,
    pub(crate) d: Vec<f64>,
}

/// A trial before any force correction, scaling or scatter. Only laws with memory
/// have a state to commit. The other laws use their segment number as the branch.
pub(crate) struct ComponentTrial {
    pub(crate) total: f64,
    pub(crate) deformation: f64,
    pub(crate) force: f64,
    pub(crate) branch: u32,
    pub(crate) tangent: f64,
    pub(crate) memory: Option<Memory>,
}

pub(crate) const PAST_C: &str = "Warning: past C the kinematic law is not checked";

impl Laws {
    /// Independent trials from the last committed state, returned in component
    /// order so the caller can sum forces serially. At a break keep the factor's
    /// segment if it is one of the two meeting there.
    pub(crate) fn evaluate(
        &self,
        u: &[f64],
        kept: &Kept,
        cached: Option<&[u32]>,
        resources: Resources,
    ) -> Vec<ComponentTrial> {
        self.evaluate_staged(None, u, kept, cached, resources)
    }

    /// [`Laws::evaluate`] with an optional stage view: absent components yield zero force, zero
    /// tangent, branch 0 and untouched memory; present components read both deformations from the view.
    pub(crate) fn evaluate_staged(
        &self,
        stage: Option<&dyn StageEval>,
        u: &[f64],
        kept: &Kept,
        cached: Option<&[u32]>,
        resources: Resources,
    ) -> Vec<ComponentTrial> {
        resources.map_indexed(&self.components, |i, c| {
            if stage.is_some_and(|s| !s.component_present(i)) {
                return ComponentTrial {
                    total: 0.0,
                    deformation: 0.0,
                    force: 0.0,
                    branch: 0,
                    tangent: 0.0,
                    memory: None,
                };
            }
            let Deformation {
                total,
                own: deformation,
            } = match stage {
                Some(s) => s.component_deformations(i, c, kept.free[i]),
                None => c.deformations(u, kept.free[i]),
            };
            if let Law::Memory(h) = &c.law {
                let m = kept.memory[i].as_ref().expect("committed memory");
                let t = h.respond(m, kept.d[i], deformation);
                ComponentTrial {
                    total,
                    deformation,
                    force: t.force,
                    branch: t.branch,
                    tangent: t.tangent,
                    memory: Some(t.memory),
                }
            } else {
                let branch = match c.law.at_break(deformation) {
                    Some((lo, hi, other)) => cached
                        .and_then(|set| set.get(i).copied())
                        .filter(|&s| s == lo || s == hi)
                        .unwrap_or(other),
                    None => c.law.segment(deformation),
                };
                ComponentTrial {
                    total,
                    deformation,
                    force: c.law.force(deformation),
                    branch,
                    tangent: c.law.slope(branch),
                    memory: None,
                }
            }
        })
    }

    pub(crate) fn fiber_loads(
        &self,
        force: impl Fn(usize, &Component) -> f64,
    ) -> super::fibers::FiberLoads {
        self.fiber_loads_in(None, force)
    }

    /// [`Laws::fiber_loads`], yielding 0.0 for fibers not present in `present`.
    pub(crate) fn fiber_loads_in(
        &self,
        present: Option<&[bool]>,
        force: impl Fn(usize, &Component) -> f64,
    ) -> super::fibers::FiberLoads {
        let mut loads = super::fibers::FiberLoads::new();
        for (i, c) in self.components.iter().enumerate() {
            if let Owner::Fiber(a) = c.owner {
                let v = if present.is_some_and(|p| !p[i]) {
                    0.0
                } else {
                    force(i, c)
                };
                loads.entry(a).or_default().push(v);
            }
        }
        loads
    }

    /// Only accepted excursions count, even when an output interval spans several steps.
    pub(crate) fn past_c(&self, kept: &Kept) -> bool {
        self.components.iter().zip(&kept.memory).any(|(c, m)| {
            let (Law::Memory(law), Some(m)) = (&c.law, m) else {
                return false;
            };
            law.rule == Rule::Kinematic
                && !law.backbone.symmetric()
                && law.backbone.points().windows(2).any(|w| {
                    let [x, f] = w[0];
                    let [y, g] = w[1];
                    g < f && (x >= 0.0 && m.max > x || y <= 0.0 && m.min < y)
                })
        })
    }
}

impl Laws {
    /// The components of `model` (None when it has none). `user_restrained`: per joint DOF, held by a
    /// support (a point spring there has no effect, and gets no component).
    pub(crate) fn new(
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        elements: &Elements,
        fiber_links: &[super::fibers::FiberLink],
        user_restrained: &[bool],
    ) -> Option<Laws> {
        let inactive = model.dimension.inactive();
        let mut pool = LawPool::default();
        let mut components = Vec::new();
        let mut links = Vec::new();
        let mut link_ranges = vec![0..0; elements.links.len()];
        let mut fiber_link_info: HashMap<usize, FiberLinkInfo> = HashMap::new();
        for (li, l) in elements.links.iter().enumerate() {
            let link = &model.links[l.index];
            let Some(p) = link
                .property
                .as_ref()
                .and_then(|id| model.link_property(id))
            else {
                continue;
            };
            let start = components.len();
            // A gap, hook or multilinear law on U1 only (as before); a plastic law on any direction, each on its
            // own, in the directions' order.
            for (d, name) in LINK_DIRECTIONS.iter().enumerate() {
                let Some(law) = p.nonlinear.get(*name) else {
                    continue;
                };
                let k = law.stiffness;
                let law_of = match law.law {
                    LawKind::Gap => Law::Compression {
                        k,
                        opening: law.opening,
                    },
                    LawKind::Hook => Law::Tension {
                        k,
                        opening: law.opening,
                    },
                    LawKind::Multilinear => Law::Multilinear {
                        points: law.points.clone(),
                    },
                    LawKind::Plastic => {
                        Law::Memory(pool.plastic(law, link.id.0.starts_with("~hinge")))
                    }
                };
                components.push(Component {
                    owner: Owner::Link(li),
                    direction: d,
                    b: (0..12)
                        .filter(|&a| l.b[d][a] != 0.0)
                        .map(|a| (l.nodes[a / NDF] * NDF + a % NDF, l.b[d][a]))
                        .collect(),
                    k_lin: if l.fixed[d] { 0.0 } else { l.k[d] },
                    law: law_of,
                    static_stops: law.static_stops.clone(),
                });
            }
            if let Some(fl) = fiber_links.iter().find(|fl| fl.link == li) {
                fl.components(model, l, &mut pool, &mut components);
                fiber_link_info.insert(
                    li,
                    (
                        fl.has_m2,
                        fl.has_m3,
                        fl.rows.iter().map(|r| r.turns).collect(),
                    ),
                );
            }
            if start != components.len() {
                link_ranges[li] = start..components.len();
                links.push(li);
            }
        }
        let law = |sided: OneSided, k: f64| match sided {
            OneSided::Compression => Law::Compression { k, opening: 0.0 },
            OneSided::Tension => Law::Tension { k, opening: 0.0 },
        };
        let springs = elements.springs;
        // Point springs: per one-sided direction a joint's translation.
        let mut joint_sided: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for s in &model.springs {
            let n = node_index[&s.node];
            for (d, name) in ONE_SIDED_JOINT.iter().enumerate() {
                let Some(&sided) = s.one_sided.get(*name) else {
                    continue;
                };
                let k = springs.spring[n][d];
                let held = user_restrained[n * NDF + d] || inactive.contains(&d);
                if k <= 0.0 || held {
                    continue;
                }
                components.push(Component {
                    owner: Owner::Joint(n, Spring::Point),
                    direction: d,
                    b: vec![(n * NDF + d, 1.0)],
                    k_lin: k,
                    law: law(sided, k),
                    static_stops: Vec::new(),
                });
                joint_sided.entry(n).or_default().push(d);
            }
        }
        // Line and area springs: each element's share at each of its joints, along its own axis.
        each_spread(
            model,
            elements.frames,
            elements.shells,
            elements.simplified_walls,
            elements.simplified_slabs,
            |n, k, e, rot, sided, source, direction| {
                if let (Some(sided), false) = (sided, rot) {
                    if k > 0.0 {
                        components.push(Component {
                            owner: Owner::Joint(n, source),
                            direction,
                            b: (0..3)
                                .filter(|&d| e[d] != 0.0 && !inactive.contains(&d))
                                .map(|d| (n * NDF + d, e[d]))
                                .collect(),
                            k_lin: k,
                            law: law(sided, k),
                            static_stops: Vec::new(),
                        });
                    }
                }
            },
        );
        for sh in elements.shells {
            if let Some(w) = &sh.fibers {
                w.components(
                    model,
                    sh.area,
                    &sh.nodes,
                    sh.arm.as_deref(),
                    &mut pool,
                    &mut components,
                );
            }
        }
        for sw in elements.simplified_walls {
            if let Some(w) = &sw.fibers {
                w.components(
                    model,
                    sw.area,
                    &sw.nodes,
                    sw.arm.as_deref(),
                    &mut pool,
                    &mut components,
                );
            }
        }
        if components.is_empty() {
            return None;
        }
        // The joints' springs without their components: the point springs of the other directions, the
        // shares without a law.
        let mut rest = BTreeMap::new();
        for (i, c) in components.iter().enumerate() {
            if let Owner::Joint(n, _) = c.owner {
                let (_, indices) = rest
                    .entry(n)
                    .or_insert_with(|| ([[0.; NDF]; NDF], Vec::new()));
                indices.push(i);
            }
        }
        for (&n, (m, _)) in rest.iter_mut() {
            let sided = joint_sided.get(&n);
            for d in 0..NDF {
                if !sided.is_some_and(|s| s.contains(&d)) {
                    m[d][d] += springs.spring[n][d];
                }
            }
        }
        each_spread(
            model,
            elements.frames,
            elements.shells,
            elements.simplified_walls,
            elements.simplified_slabs,
            |n, k, e, rot, sided, _, _| {
                let law_share = sided.is_some() && !rot && k > 0.0;
                if law_share {
                    return;
                }
                if let Some((m, _)) = rest.get_mut(&n) {
                    let o = if rot { 3 } else { 0 };
                    for r in 0..3 {
                        for c in 0..3 {
                            m[o + r][o + c] += k * e[r] * e[c];
                        }
                    }
                }
            },
        );
        let multilinear = components
            .iter()
            .any(|c| matches!(c.law, Law::Multilinear { .. }));
        let memory = components.iter().any(|c| matches!(c.law, Law::Memory(_)));
        let (joints, joint_components) = rest
            .into_iter()
            .map(|(n, (m, indices))| ((n, m), indices))
            .unzip();
        Some(Laws {
            panels: Panel::group(&components),
            components,
            links,
            link_ranges,
            fiber_link_info,
            joints,
            joint_components,
            multilinear,
            memory,
        })
    }

    /// What results show of the laws with memory at the committed memory `kept` (None for the others).
    pub(crate) fn states(&self, kept: &Kept) -> Vec<Option<ComponentState>> {
        self.states_in(kept, None)
    }

    /// [`Laws::states`], returning `None` for components not present in `present`.
    pub(crate) fn states_in(
        &self,
        kept: &Kept,
        present: Option<&[bool]>,
    ) -> Vec<Option<ComponentState>> {
        self.components
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if present.is_some_and(|p| !p[i]) {
                    return None;
                }
                let Law::Memory(h) = &c.law else {
                    return None;
                };
                let m = kept.memory[i].as_ref().expect("its memory");
                let v = h.measures(m, kept.d[i]);
                let a = h.ahead(m, kept.d[i], m.last_direction());
                Some(ComponentState {
                    deformation: v.deformation,
                    force: v.force,
                    plastic: v.plastic,
                    tangent: a.tangent,
                    branch: a.branch,
                })
            })
            .collect()
    }

    /// The memory of the components before any load (the deformations 0).
    pub(crate) fn fresh(&self) -> Kept {
        Kept {
            free: vec![0.0; self.components.len()],
            memory: self
                .components
                .iter()
                .map(|c| match &c.law {
                    Law::Memory(h) => Some(h.fresh()),
                    _ => None,
                })
                .collect(),
            d: vec![0.0; self.components.len()],
        }
    }

    /// The directions of link `li` that have no law, in order.
    pub(crate) fn free_directions(&self, li: usize) -> Vec<usize> {
        let mut free = [true; NDF];
        for i in self.link_ranges[li].clone() {
            match self.components[i].owner {
                Owner::FiberLink(_) => {
                    // Fiber-frame hinges replace all active (unfixed) directions via their fibers.
                    return Vec::new();
                }
                _ => free[self.components[i].direction] = false,
            }
        }
        (0..NDF).filter(|&d| free[d]).collect()
    }

    /// The stiffness of component `i` on its entry `s` of a set: a law with memory's from `slopes`.
    fn slope_of(&self, i: usize, s: u32, slopes: &[f64]) -> f64 {
        match self.components[i].law {
            Law::Memory(_) => slopes[i],
            ref law => law.slope(s),
        }
    }

    /// Each law link direction's force at `u` (every joint DOF) and each joint's extra spring forces (6 per
    /// joint), summed component by component in their order; the laws with memory's forces from `memory` (by
    /// component).
    pub(crate) fn corrections(&self, u: &[f64], memory: &[f64], free: &[f64]) -> Corrections {
        self.corrections_by(u, None, memory, free, None)
    }

    /// [`Laws::corrections`] inside a construction stage: absent components give zero force, and present
    /// ones take both deformations from `stage`.
    pub(crate) fn corrections_staged(
        &self,
        stage: &dyn StageEval,
        u: &[f64],
        memory: &[f64],
        free: &[f64],
    ) -> Corrections {
        self.corrections_by(u, None, memory, free, Some(stage))
    }

    /// [`Laws::corrections`] of a linear case on a nonlinear case's end tangent: each component on its
    /// segment's slope in the set `set` (a gap or hook k engaged, 0 open; a law with memory its slope in
    /// `slopes`), both ways (a fixed tangent for the new load).
    pub(crate) fn corrections_frozen(&self, u: &[f64], set: &[u32], slopes: &[f64]) -> Corrections {
        self.corrections_by(u, Some((set, slopes)), &[], &[], None)
    }

    /// [`Laws::corrections_frozen`] on a staged end: absent components give zero force, and present
    /// ones take their incremental deformation from `stage`.
    pub(crate) fn corrections_frozen_staged(
        &self,
        stage: &dyn StageEval,
        u: &[f64],
        set: &[u32],
        slopes: &[f64],
    ) -> Corrections {
        self.corrections_by(u, Some((set, slopes)), &[], &[], Some(stage))
    }

    /// The set at the displacements `u`: off a breakpoint as the law says; exactly at one as the base has it
    /// when the base is on one of the two segments meeting there, else the law's choice there (a gap or hook
    /// open). A law with memory: its branch ahead of `kept` (its memory there) in its last direction, its
    /// slope in the second list (none without such laws).
    pub(crate) fn set_at(&self, u: &[f64], kept: Option<&Kept>) -> (Set, Vec<f64>) {
        self.set_at_staged(None, u, kept)
    }

    /// [`Laws::set_at`] with an optional stage view: absent components get branch 0 and slope 0.
    pub(crate) fn set_at_staged(
        &self,
        stage: Option<&dyn StageEval>,
        u: &[f64],
        kept: Option<&Kept>,
    ) -> (Set, Vec<f64>) {
        let base = self.base_set();
        let mut slopes = vec![
            0.0;
            if self.memory {
                self.components.len()
            } else {
                0
            }
        ];
        let set = self
            .components
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if stage.is_some_and(|s| !s.component_present(i)) {
                    return 0;
                }
                if let Law::Memory(h) = &c.law {
                    let kept = kept.expect("a law with memory is read from its memory");
                    let m = kept.memory[i].as_ref().expect("its memory");
                    let dir = match c.at_static_stop(kept.d[i]) {
                        Some((sign, _, _)) => -sign,
                        None => m.last_direction(),
                    };
                    let a = h.ahead(m, kept.d[i], dir);
                    slopes[i] = a.tangent;
                    return a.branch;
                }
                let free = kept.map_or(0.0, |k| k.free[i]);
                let d = match stage {
                    Some(s) => s.component_deformations(i, c, free).own,
                    None => c.deformations(u, free).own,
                };
                match c.law.at_break(d) {
                    Some((lo, hi, other)) => base
                        .as_ref()
                        .map(|b| b[i])
                        .filter(|s| *s == lo || *s == hi)
                        .unwrap_or(other),
                    None => c.law.segment(d),
                }
            })
            .collect();
        (set, slopes)
    }

    fn corrections_by(
        &self,
        u: &[f64],
        frozen: Option<(&[u32], &[f64])>,
        memory: &[f64],
        free: &[f64],
        stage: Option<&dyn StageEval>,
    ) -> Corrections {
        let mut out = Corrections {
            fibers: Default::default(),
            links: Vec::new(),
            joints: vec![0.0; u.len()],
        };
        let mut fiber_link_acc: BTreeMap<usize, (f64, f64, f64)> = BTreeMap::new();
        for (i, c) in self.components.iter().enumerate() {
            if stage.is_some_and(|s| !s.component_present(i)) {
                match c.owner {
                    Owner::Link(li) => out.links.push((li, c.direction, LinkU1::Law(0.0))),
                    Owner::FiberLink(li) => {
                        fiber_link_acc.entry(li).or_insert((0.0, 0.0, 0.0));
                    }
                    Owner::Fiber(a) => out.fibers.entry(a).or_default().push(0.0),
                    Owner::Joint(_, _) => {}
                }
                continue;
            }
            let free_i = free.get(i).copied().unwrap_or_default();
            let Deformation { total: d, own } = match stage {
                Some(s) => s.component_deformations(i, c, free_i),
                None => c.deformations(u, free_i),
            };
            let force = match (frozen, &c.law) {
                (Some((set, slopes)), _) => {
                    let k = self.slope_of(i, set[i], slopes);
                    if k == 0.0 {
                        0.0
                    } else {
                        k * d
                    }
                }
                (None, Law::Memory(_)) => memory[i],
                (None, law) => law.force(own),
            };
            match c.owner {
                Owner::Link(li) => {
                    let u1 = if frozen.is_some() {
                        LinkU1::FrozenCorrection(force - c.k_lin * d)
                    } else {
                        LinkU1::Law(force)
                    };
                    out.links.push((li, c.direction, u1));
                }
                Owner::FiberLink(li) => {
                    if let Some(&(has_m2, has_m3, ref turns)) = self.fiber_link_info.get(&li) {
                        let [r2, r3] = turns[c.direction];
                        let entry = fiber_link_acc.entry(li).or_insert((0.0, 0.0, 0.0));
                        entry.0 += force;
                        if has_m2 {
                            entry.1 += r2 * force;
                        }
                        if has_m3 {
                            entry.2 += r3 * force;
                        }
                    }
                }
                Owner::Fiber(a) => out.fibers.entry(a).or_default().push(force - c.k_lin * d),
                Owner::Joint(_, _) => {
                    let extra = force - c.k_lin * d;
                    for &(dof, coef) in &c.b {
                        out.joints[dof] += extra * coef;
                    }
                }
            }
        }
        let with_fiber_links = !fiber_link_acc.is_empty();
        for (li, (p, m2, m3)) in fiber_link_acc {
            let (has_m2, has_m3, _) = &self.fiber_link_info[&li];
            out.links.push((li, 0, LinkU1::Law(p)));
            if *has_m2 {
                out.links.push((li, 4, LinkU1::Law(m2)));
            }
            if *has_m3 {
                out.links.push((li, 5, LinkU1::Law(m3)));
            }
        }
        // Recovery walks the list in link order, and the fiber links were added after all the others: out of
        // order, a fiber link before another link with a law would be read with its elastic springs' forces.
        if with_fiber_links {
            out.links.sort_by_key(|x| x.0);
        }
        out
    }

    /// Each component's engaged stiffness as a block of its own (k b bᵀ), carried: what a law gives the
    /// diagonal for the automatic restraints.
    pub(crate) fn engaged_blocks(&self, ties: &Ties) -> Vec<Block> {
        self.engaged_blocks_in(ties, None)
    }

    /// [`Laws::engaged_blocks`] restricted to the components present in `present`.
    pub(crate) fn engaged_blocks_in(&self, ties: &Ties, present: Option<&[bool]>) -> Vec<Block> {
        self.components
            .iter()
            .enumerate()
            .filter(|&(i, _)| present.is_none_or(|p| p[i]))
            .map(|(_, c)| c.block(c.law.stiffness(), ties))
            .collect()
    }

    /// The blocks of the links and joints that carry components, for the set `set` (per component; a law with
    /// memory's slope from `slopes`): a link's springs with its law directions on their segment's slope (a gap
    /// or hook: open 0, engaged k), a joint's springs likewise; the links' first (in their order), then the
    /// joints', then one correction per panel with a changed fiber.
    pub(crate) fn blocks(
        &self,
        elements: &Elements,
        ties: &Ties,
        set: &[u32],
        slopes: &[f64],
    ) -> Vec<Block> {
        self.blocks_staged(None, elements, ties, set, slopes)
    }

    /// [`Laws::blocks`] inside a construction stage: absent links give no block at all (not even their
    /// linear directions), joints take the rest stiffness of their present shares only, and absent fibers
    /// are skipped.
    pub(crate) fn blocks_staged(
        &self,
        stage: Option<&dyn StageMask>,
        elements: &Elements,
        ties: &Ties,
        set: &[u32],
        slopes: &[f64],
    ) -> Vec<Block> {
        let mut out = Vec::with_capacity(self.links.len() + self.joints.len());
        for &li in &self.links {
            let l = &elements.links[li];
            if stage.is_some_and(|v| !v.link_present(l.index)) {
                continue;
            }
            // Its directions without a law as the linear cases have them.
            let mut k = l
                .stiffness_in(self.free_directions(li))
                .unwrap_or_else(|| vec![0.0; 144]);
            for i in self.link_ranges[li].clone() {
                if stage.is_some_and(|v| !v.component_present(i)) {
                    continue;
                }
                let c = &self.components[i];
                let kc = self.slope_of(i, set[i], slopes);
                if kc == 0.0 {
                    continue;
                }
                if matches!(c.owner, Owner::FiberLink(_)) {
                    let mut row = [0.0f64; 12];
                    for &(dof, coef) in &c.b {
                        let node = dof / NDF;
                        let local = if node == l.nodes[0] {
                            dof % NDF
                        } else {
                            NDF + dof % NDF
                        };
                        row[local] += coef;
                    }
                    for a in 0..12 {
                        for b in 0..12 {
                            k[a * 12 + b] += kc * row[a] * row[b];
                        }
                    }
                } else {
                    let row = &l.b[c.direction];
                    for a in 0..12 {
                        for b in 0..12 {
                            k[a * 12 + b] += kc * row[a] * row[b];
                        }
                    }
                }
            }
            out.push(Block::carried(&l.nodes, k, ties));
        }
        for ((n, rest), indices) in self.joints.iter().zip(&self.joint_components) {
            let mut m = if let Some(view) = stage {
                let Some(present_rest) = view.joint_rest_stiffness(*n) else {
                    continue;
                };
                present_rest
            } else {
                *rest
            };
            for &i in indices {
                if stage.is_some_and(|v| !v.component_present(i)) {
                    continue;
                }
                let c = &self.components[i];
                let kc = self.slope_of(i, set[i], slopes);
                if kc == 0.0 {
                    continue;
                }
                for &(da, ca) in &c.b {
                    for &(db, cb) in &c.b {
                        m[da % NDF][db % NDF] += kc * ca * cb;
                    }
                }
            }
            out.push(Block::carried(
                &[*n],
                m.iter().flatten().copied().collect(),
                ties,
            ));
        }
        let present: Option<Vec<bool>> = stage.map(|s| {
            (0..self.components.len())
                .map(|i| s.component_present(i))
                .collect()
        });
        out.extend(
            self.panels
                .iter()
                .filter_map(|p| p.block(&self.components, slopes, present.as_deref(), ties)),
        );
        out
    }

    /// The set the base matrix is the tangent of, when it is one: every component's linear stiffness is the
    /// slope of a segment it can start on: a gap or hook engaged (k) or open (0); a multilinear law a segment
    /// meeting at no deformation (the upper one first).
    pub(crate) fn base_set(&self) -> Option<Set> {
        self.base_set_in(None)
    }

    /// [`Laws::base_set`] restricted to the components present in `present` (absent components get 0).
    pub(crate) fn base_set_in(&self, present: Option<&[bool]>) -> Option<Set> {
        // With laws with memory present, the case's first solve makes its own tangent.
        if self.memory && present.is_none() {
            return None;
        }
        self.components
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if present.is_some_and(|p| !p[i]) {
                    return Some(0);
                }
                match &c.law {
                    Law::Multilinear { .. } => {
                        let hi = c.law.segment(0.0);
                        let lo = c.law.at_break(0.0).map(|(lo, _, _)| lo);
                        [Some(hi), lo]
                            .into_iter()
                            .flatten()
                            .find(|&s| c.law.slope(s) == c.k_lin)
                    }
                    Law::Memory(_) => None,
                    law => {
                        if c.k_lin == law.stiffness() {
                            Some(1)
                        } else if c.k_lin == 0.0 {
                            Some(0)
                        } else {
                            None
                        }
                    }
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod hinge_flat_slope_tests {
    use super::{hinge_link_law, LawPool};
    use crate::model::{BeyondLast, HingeDirection, HingeProperty, HingeRelative, Hysteresis};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn f4_frame_hinge_flat_segments_get_small_positive_slope() {
        // A 300 x 700 beam with 24 MPa (EI_eff = 110664.6625 kN*m^2) at L = 3.0 m -> k_flat = 1e-4 * EI_eff / L = 3.688822083333333 kN*m/rad.
        let ei_eff = 110664.6625_f64;
        let len = 3.0_f64;
        let k_flat = 1e-4 * ei_eff / len;
        let flex = len / (50_000.0 * ei_eff);
        let mk_prop = |hysteresis| HingeProperty {
            id: "B1-FLAT".into(),
            kind: None,
            direction: HingeDirection::M3,
            relative: HingeRelative::default(),
            yield_values: None,
            points: vec![
                [0.0, 276.66],
                [0.015, 276.66], // flat B->C
                [0.0155, 82.54], // falling C->D
                [0.025, 82.54],  // flat D->E
            ],
            negative: None,
            beyond_last: BeyondLast::Extrapolate,
            hysteresis,
            pivot: None,
            negative_limit: None,
            limits: BTreeMap::new(),
            ..HingeProperty::default()
        };
        let d_b = flex * 276.66;
        let expected_bc = 276.66 + k_flat * (0.008 - d_b);
        // Kinematic: B->C flat segment gets k_flat on both signs.
        let law_kin = hinge_link_law(
            &mk_prop(Hysteresis::Kinematic),
            None,
            flex,
            Some(k_flat),
            None,
        )
        .unwrap();
        let hyst_kin = LawPool::default().plastic(&law_kin, true);
        let m0 = hyst_kin.fresh();
        let t_bc = hyst_kin.respond(&m0, 0.0, 0.008);
        assert!(
            (t_bc.tangent - k_flat).abs() < 1e-10,
            "B->C tangent {} != k_flat {}",
            t_bc.tangent,
            k_flat
        );
        assert!(
            (t_bc.force - expected_bc).abs() < 1e-10,
            "B->C force {} != {}",
            t_bc.force,
            expected_bc
        );
        let t_neg = hyst_kin.respond(&m0, 0.0, -0.008);
        assert!((t_neg.tangent - k_flat).abs() < 1e-10);
        assert!((t_neg.force + expected_bc).abs() < 1e-10);
        // Isotropic: both B->C and post-drop D->E get k_flat.
        let law_iso = hinge_link_law(
            &mk_prop(Hysteresis::Isotropic),
            None,
            flex,
            Some(k_flat),
            None,
        )
        .unwrap();
        let hyst_iso = LawPool::default().plastic(&law_iso, true);
        let t_de = hyst_iso.respond(&hyst_iso.fresh(), 0.0, 0.020);
        assert!(
            (t_de.tangent - k_flat).abs() < 1e-10,
            "D->E tangent {} != k_flat {}",
            t_de.tangent,
            k_flat
        );
        let expected_de = 82.54 + k_flat * (0.020 - 0.0155);
        assert!(
            (t_de.force - expected_de).abs() < 1e-10,
            "D->E force {} != {}",
            t_de.force,
            expected_de
        );
    }

    #[test]
    fn f6_negative_limit_hand_checks_a_and_b_and_refusals() {
        use crate::model::{Model, StaticStopKind};

        // A 300 x 700 beam with 24 MPa: EI_eff = 110664.6625 kN*m^2, L = 1.0 m.
        let ei_eff = 110664.6625_f64;
        let flex = 1.0 / (50_000.0 * ei_eff);
        let prop = HingeProperty {
            id: "B1".into(),
            kind: None,
            direction: HingeDirection::M3,
            relative: HingeRelative::default(),
            yield_values: None,
            points: vec![
                [0.0, 412.7],
                [0.00697, 453.97],
                [0.00705, 453.97],
                [0.009, 82.54],
                [0.017, 82.54],
            ],
            negative: None,
            beyond_last: BeyondLast::Zero,
            hysteresis: Hysteresis::Isotropic,
            pivot: None,
            negative_limit: None,
            limits: BTreeMap::new(),
            ..HingeProperty::default()
        };

        // Hand Check A: L = 1.0, ratio = 0.1, relative_length = None -> k_neg_max = 11066.46625.
        // R_D' = 0.04061356 > R_E = 0.017 -> D->E collapses; R_0 = 0.04807213; at R_p = +/-0.02, M = +/-310.659.
        let k_a = 0.1 * ei_eff / 1.0;
        let law_a = hinge_link_law(&prop, None, flex, None, Some(k_a)).unwrap();
        let r_d_a = 0.00705 + (453.97 - 82.54) / k_a;
        let r_0_a = r_d_a + 82.54 / k_a;
        assert!((r_d_a - 0.040_613_56).abs() < 1e-7);
        assert!((r_0_a - 0.048_072_13).abs() < 1e-7);
        assert_eq!(law_a.static_stops.len(), 2);
        assert_eq!(law_a.static_stops[0].kind, StaticStopKind::BeyondLastZero);
        assert_eq!(law_a.static_stops[1].kind, StaticStopKind::BeyondLastZero);
        assert!((law_a.static_stops[0].at + r_0_a).abs() < 1e-12);
        assert!((law_a.static_stops[1].at - r_0_a).abs() < 1e-12);
        let hyst_a = LawPool::default().plastic(&law_a, true);
        let t_pos = hyst_a.respond(&hyst_a.fresh(), 0.0, 0.02);
        let t_neg = hyst_a.respond(&hyst_a.fresh(), 0.0, -0.02);
        assert!(
            (t_pos.force - 310.659_26).abs() < 1e-4,
            "M+={}",
            t_pos.force
        );
        assert!(
            (t_neg.force + 310.659_26).abs() < 1e-4,
            "M-={}",
            t_neg.force
        );

        // Hand Check B: L = 1.0, at = 0.02, r = 0.02, ratio = 0.01 -> L_seg = 0.02, k_neg_max = 55332.33125.
        // R_D' = 0.01376271 < R_E = 0.017 -> D->E kept on [R_D', 0.017] at 82.54; R_0 = 0.01849171.
        let k_b = 0.01 * ei_eff / 0.02;
        let law_b = hinge_link_law(&prop, None, flex, None, Some(k_b)).unwrap();
        let r_d_b = 0.00705 + (453.97 - 82.54) / k_b;
        let r_0_b = 0.017 + 82.54 / k_b;
        assert!((r_d_b - 0.013_762_71).abs() < 1e-7);
        assert!((r_0_b - 0.018_491_71).abs() < 1e-7);
        assert!((law_b.static_stops[0].at + r_0_b).abs() < 1e-12);
        assert!((law_b.static_stops[1].at - r_0_b).abs() < 1e-12);
        let hyst_b = LawPool::default().plastic(&law_b, true);
        let t_mid = hyst_b.respond(&hyst_b.fresh(), 0.0, 0.015);
        assert!((t_mid.force - 82.54).abs() < 1e-9, "D->E M={}", t_mid.force);
        let t_mid_neg = hyst_b.respond(&hyst_b.fresh(), 0.0, -0.015);
        assert!((t_mid_neg.force + 82.54).abs() < 1e-9);

        // Refusals: non-bending direction, ratio <= 0, relative_length outside (0, 1].
        let base_json = |dir: &str, nl: &str| {
            format!(
                r#"{{
                    "version": 5,
                    "units": {{"force": "kN", "length": "m"}},
                    "materials": [{{"id": "M", "E": 2.5e7, "nu": 0.2}}],
                    "sections": [{{"id": "S", "A": 0.1, "I22": 1e-3, "I33": 1e-3, "J": 1e-3}}],
                    "nodes": [{{"id": "1"}}, {{"id": "2", "x": 1.0}}],
                    "supports": [{{"node": "1", "fix": "fixed"}}],
                    "hinge_properties": [{{
                        "id": "H", "direction": "{dir}",
                        "points": [[0.0, 100.0], [0.01, 110.0], [0.02, 20.0]],
                        "negative_limit": {nl}
                    }}],
                    "frames": [{{"id": "F1", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "S"}}]
                }}"#
            )
        };
        assert!(Model::from_json(&base_json("P", r#"{"ratio": 0.1}"#)).is_err());
        assert!(Model::from_json(&base_json("M3", r#"{"ratio": 0.0}"#)).is_err());
        assert!(Model::from_json(&base_json("M3", r#"{"ratio": -0.1}"#)).is_err());
        assert!(Model::from_json(&base_json(
            "M3",
            r#"{"ratio": 0.1, "relative_length": 0.0}"#
        ))
        .is_err());
        assert!(Model::from_json(&base_json(
            "M3",
            r#"{"ratio": 0.1, "relative_length": 1.5}"#
        ))
        .is_err());
    }

    #[test]
    fn unsymmetric_fiber_steel_crosses_c_without_past_c_warning() {
        use super::{Component, Kept, Law, Laws, Owner, Rule};
        let mat = crate::model::NonlinearMaterial {
            hysteresis: crate::model::MaterialRule::Kinematic,
            points: vec![
                [-0.050, -55.0],
                [-0.0034, -55.0],
                [-0.0032, -550.0],
                [-0.0030, -550.0],
                [-0.002625, -525.0],
                [0.0, 0.0],
                [0.002625, 525.0],
                [0.050, 650.0],
                [0.090, 650.0],
                [0.095, 65.0],
                [0.100, 65.0],
            ],
            energy_factor: None,
            pivot: None,
            from: None,
            limits: None,
        };
        let hyst = mat.fiber_law(1.0, 1.0).expect("fiber law");
        assert_eq!(hyst.rule, Rule::FiberKinematic);
        let r = hyst.respond(&hyst.fresh(), 0.0, -0.004);
        assert!((r.force + 55.0).abs() < 1e-9);
        let laws = Laws {
            components: vec![Component {
                owner: Owner::Fiber(0),
                direction: 0,
                b: Vec::new(),
                k_lin: 200_000.0,
                law: Law::Memory(Arc::new(hyst)),
                static_stops: Vec::new(),
            }],
            links: Vec::new(),
            link_ranges: Vec::new(),
            fiber_link_info: std::collections::HashMap::new(),
            joints: Vec::new(),
            joint_components: Vec::new(),
            panels: Vec::new(),
            multilinear: false,
            memory: true,
        };
        let kept = Kept {
            free: vec![0.0],
            memory: vec![Some(r.memory)],
            d: vec![-0.004],
        };
        assert!(!laws.past_c(&kept));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sparse::SymMatrix;
    use crate::structure::{blocks::assemble, Structure};

    fn build(model: &Model) -> Structure<'_> {
        Structure::build(
            model,
            &Default::default(),
            &mut Vec::new(),
            &mut Default::default(),
        )
        .unwrap()
        .0
    }

    fn wall() -> Model {
        Model::from_json(r#"{
            "version":5, "materials":[
                {"id":"C","E":30000000,"nu":0.2,"nonlinear":{"hysteresis":"concrete",
                    "points":[[-0.006,-18000],[-0.001,-30000],[0,0],[0.001,0]]}},
                {"id":"S","E":200000000,"nu":0.3,"nonlinear":{"hysteresis":"kinematic",
                    "points":[[-0.01,-410000],[-0.002,-400000],[0,0],[0.002,400000],[0.01,410000]]}}],
            "sections":[], "area_sections":[{"id":"W","type":"shell-thin","material":"C","thickness":0.25,
                "wall_reinforcement":{"vertical":0.01,"concrete":"C","steel":"S"}}],
            "nodes":[{"id":"1"},{"id":"2","x":2},{"id":"3","x":2,"z":3},{"id":"4","z":3},
                     {"id":"5","x":2,"z":6},{"id":"6","z":6}],
            "areas":[{"id":"A","section":"W","nodes":[1,2,3,4]},{"id":"B","section":"W","nodes":[4,3,5,6]}],
            "supports":[{"node":1,"fix":"fixed"},{"node":2,"fix":"fixed"}],
            "load_patterns":[{"id":"G","node_loads":[{"node":5,"fz":-20}]}],
            "load_cases":[{"id":"P","loads":[{"pattern":"G"}],"nonlinear":{}}]
        }"#).unwrap()
    }

    #[test]
    fn fibers_share_only_the_law() {
        let model = wall();
        let laws = build(&model).laws.unwrap();
        let mut kept = laws.fresh();
        let original = kept.clone();
        let mut pairs = 0;
        for (i, c) in laws.components.iter().enumerate() {
            let Law::Memory(a) = &c.law else { panic!() };
            let Some(j) = laws
                .components
                .iter()
                .position(|other| other.owner != c.owner && other.direction == c.direction)
            else {
                panic!()
            };
            let Law::Memory(b) = &laws.components[j].law else {
                panic!()
            };
            assert!(Arc::ptr_eq(a, b));
            if i < j {
                let t = a.respond(kept.memory[i].as_ref().unwrap(), 0., -0.013);
                kept.memory[i] = Some(t.memory);
                assert_ne!(kept.memory[i], original.memory[i]);
                assert_eq!(kept.memory[j], original.memory[j]);
                pairs += 1;
            }
        }
        assert_eq!(pairs * 2, laws.components.len());
        assert!(pairs > 1);
    }

    #[test]
    fn plastic_sharing_checks_rule_and_point_bits() {
        let mut pool = LawPool::default();
        let mut law: LinkLaw = serde_json::from_str(
            r#"{"law":"plastic","hysteresis":"takeda",
            "points":[[-0.01,-20],[0,0],[0.01,20]]}"#,
        )
        .unwrap();
        let first = pool.plastic(&law, false);
        assert!(Arc::ptr_eq(&first, &pool.plastic(&law.clone(), false)));
        law.points[1][0] = -0.;
        assert!(!Arc::ptr_eq(&first, &pool.plastic(&law, false)));
        law.points[1][0] = 0.;
        law.hysteresis = Some(Hysteresis::Kinematic);
        assert!(!Arc::ptr_eq(&first, &pool.plastic(&law, false)));
        // Two isotropic hinges differing only in flat_slope must get two distinct laws,
        // and an isotropic hinge must not share with an isotropic plastic link.
        law.hysteresis = Some(Hysteresis::Isotropic);
        law.stiffness = 3.5;
        let h1 = pool.plastic(&law, true);
        assert!(Arc::ptr_eq(&h1, &pool.plastic(&law.clone(), true)));
        assert!(!Arc::ptr_eq(&h1, &pool.plastic(&law, false)));
        law.stiffness = 4.5;
        let h2 = pool.plastic(&law, true);
        assert!(!Arc::ptr_eq(&h1, &h2));
    }

    // The original correction blocks on a wall model, one per changed fiber.
    fn per_fiber(laws: &Laws, ties: &Ties, slopes: &[f64]) -> Vec<Block> {
        let mut out = Vec::new();
        for (i, c) in laws.components.iter().enumerate() {
            if matches!(c.owner, Owner::Fiber(_)) {
                let dk = slopes[i] - c.k_lin;
                if dk != 0.0 {
                    out.push(c.block(dk, ties));
                }
            }
        }
        out
    }

    fn check_tangent(name: &str, model: &Model) {
        let s = build(model);
        let laws = s.laws.as_ref().unwrap();
        let mut u = vec![0.0; NDF * model.nodes.len()];
        for (i, node) in model.nodes.iter().enumerate() {
            u[i * NDF + 2] = -0.0035 * node.z;
        }
        let mut areas = std::collections::BTreeSet::new();
        let mut slopes = Vec::new();
        let mut set = Vec::new();
        for c in &laws.components {
            let (Owner::Fiber(area), Law::Memory(h)) = (c.owner, &c.law) else {
                panic!("expected only wall fibers");
            };
            let t = h.respond(&h.fresh(), 0.0, c.deformation(&u));
            slopes.push(t.tangent);
            set.push(t.branch);
            if t.tangent != c.k_lin {
                areas.insert(area);
            }
        }
        let distinct: std::collections::HashSet<_> = laws
            .components
            .iter()
            .map(|c| {
                let Law::Memory(h) = &c.law else { panic!() };
                Arc::as_ptr(h)
            })
            .collect();
        eprintln!(
            "{name}: {} fibers, {} distinct laws",
            laws.components.len(),
            distinct.len()
        );
        // Concrete end and interior strips have different areas, plus steel.
        assert_eq!(distinct.len(), 3);
        let old = per_fiber(laws, &s.ties, &slopes);
        let new = laws.blocks(&s.elements(), &s.ties, &set, &slopes);
        assert_eq!(areas.len(), model.areas.len());
        assert_eq!(new.len(), areas.len());
        assert!(old.len() > new.len());
        let matrix = |blocks: &[Block]| {
            let mut k = SymMatrix::new(s.map.pattern.clone());
            assemble(blocks, &s.map, &mut k);
            k
        };
        let (a, b) = (matrix(&old), matrix(&new));
        let peak = a.values().iter().map(|x| x.abs()).fold(0.0, f64::max);
        assert!(peak > 0.0);
        let (mut worst, mut relative) = (0.0_f64, 0.0_f64);
        for (&x, &y) in a.values().iter().zip(b.values()) {
            let diff = (x - y).abs();
            assert!(diff <= 1e-12 * peak, "{name}: {x} vs {y}, peak {peak}");
            worst = worst.max(diff);
            if diff != 0.0 {
                relative = relative.max(diff / x.abs());
            }
        }
        eprintln!(
            "{name}: {} -> {} blocks, max {worst:e}, /peak {:e}, /entry {relative:e}",
            old.len(),
            new.len(),
            worst / peak
        );
    }

    #[test]
    fn wall_tangent_sums_one_block_per_changed_panel() {
        check_tangent("two panels", &wall());
    }

    #[test]
    fn interleaved_panels_keep_first_joint_and_fiber_order() {
        let model = wall();
        let s = build(&model);
        let mut laws = s.laws.unwrap();
        // Area 1 appears first, but its first fiber is unchanged and sees only one joint.
        laws.components
            .sort_by_key(|c| (c.direction, c.owner == Owner::Fiber(0)));
        laws.components[0].b = vec![(5 * NDF + 2, 1.0)];
        laws.panels = Panel::group(&laws.components);
        let mut slopes: Vec<_> = laws.components.iter().map(|c| c.k_lin).collect();
        let blocks = |slopes: &[f64]| {
            laws.panels
                .iter()
                .filter_map(|p| p.block(&laws.components, slopes, None, &s.ties))
                .collect::<Vec<_>>()
        };
        assert!(blocks(&slopes).is_empty());
        slopes[1] = 0.0;
        assert_eq!(blocks(&slopes).len(), 1);
        slopes[2] = 0.0;
        slopes[4] = 0.0;
        let panels = blocks(&slopes);
        assert_eq!(panels.len(), 2);
        assert_eq!(panels[0].nodes, [5, 3, 2, 4]);
        assert_eq!(panels[1].nodes, [0, 1, 2, 3]);
    }

    #[test]
    fn cyclic_response_bits_without_memory() {
        let mut laws = build(&wall()).laws.unwrap();
        laws.components.truncate(3);
        for (i, law) in [
            Law::Compression {
                k: 42.,
                opening: 0.25,
            },
            Law::Tension {
                k: 17.,
                opening: 0.25,
            },
            Law::Multilinear {
                points: vec![[-1., -4.], [0., 0.], [0.5, 1.], [1., 1.25]],
            },
        ]
        .into_iter()
        .enumerate()
        {
            laws.components[i].law = law;
            laws.components[i].b = vec![(0, 1.)];
        }
        let kept = laws.fresh();
        let mut branches = [0; 3];
        let mut hashes = [0xcbf29ce484222325_u64; 3];
        for step in 0..200 {
            let d = f64::from(10 - (step % 40_i32 - 20).abs()) / 8.;
            let trials = laws.evaluate(&[d], &kept, Some(&branches), Resources::default());
            for (i, t) in trials.into_iter().enumerate() {
                assert!(t.memory.is_none());
                branches[i] = t.branch;
                for word in [t.force.to_bits(), t.tangent.to_bits(), u64::from(t.branch)] {
                    hashes[i] = (hashes[i] ^ word).wrapping_mul(0x100000001b3);
                }
            }
        }
        // Gap, hook and multilinear at fab530b4.
        assert_eq!(
            hashes,
            [0x5dd3bc703c9f3cf5, 0xb70a5097974736b5, 0x95a84e48c6d4da4d]
        );
    }

    fn check_cycles(model: &Model) {
        let mut laws = build(model).laws.unwrap();
        // Enough independent copies for four workers at the normal cutoff, with
        // distinct displacements so a piece using local indices will disagree.
        let width = NDF * model.nodes.len();
        let count = laws.components.len();
        let copies = 1025_usize.div_ceil(count);
        for n in 1..copies {
            for i in 0..count {
                let mut c = laws.components[i].clone();
                for (dof, _) in &mut c.b {
                    *dof += n * width;
                }
                laws.components.push(c);
            }
        }
        for threads in [1, 4] {
            let resources = Resources {
                threads: crate::Setting::Value(threads),
                ..Resources::default()
            };
            let mut reference = laws.fresh();
            let mut kept = laws.fresh();
            let mut cached = vec![1; laws.components.len()];
            for step in 0..40 {
                let amplitude = [0., 0.5, 1., 0.5, 0., -0.5, -1., -0.5][step % 8];
                let u: Vec<_> = (0..width * copies)
                    .map(|j| {
                        amplitude
                            * (0.012 + 0.00001 * (j / width) as f64)
                            * (j % width / NDF) as f64
                    })
                    .collect();
                let factor = (step != 8).then_some(cached.as_slice());
                let trials = laws.evaluate(&u, &kept, factor, resources);
                assert_eq!(trials.len(), laws.components.len());
                let mut next = Vec::new();
                for (i, (c, trial)) in laws.components.iter().zip(trials).enumerate() {
                    let d = c.deformation(&u);
                    let (branch, force, slope) = if let Law::Memory(h) = &c.law {
                        let t = h.respond(reference.memory[i].as_ref().unwrap(), reference.d[i], d);
                        reference.memory[i] = Some(t.memory);
                        reference.d[i] = d;
                        kept.memory[i] = trial.memory;
                        kept.d[i] = trial.deformation;
                        assert_eq!(kept.memory[i], reference.memory[i]);
                        (t.branch, t.force, t.tangent)
                    } else {
                        assert!(trial.memory.is_none());
                        let segment = match c.law.at_break(d) {
                            Some((lo, hi, other)) => factor
                                .and_then(|s| s.get(i).copied())
                                .filter(|s| *s == lo || *s == hi)
                                .unwrap_or(other),
                            None => c.law.segment(d),
                        };
                        (segment, c.law.force(d), c.law.slope(segment))
                    };
                    assert_eq!(trial.deformation.to_bits(), d.to_bits());
                    assert_eq!(trial.force.to_bits(), force.to_bits());
                    assert_eq!(trial.tangent.to_bits(), slope.to_bits());
                    assert_eq!(trial.branch, branch);
                    next.push(branch);
                }
                cached = next;
            }
        }
    }

    #[test]
    fn wall_trials_match_serial_cycles() {
        check_cycles(&wall());
    }

    #[test]
    fn link_and_hinge_trials_match_serial_cycles() {
        use serde_json::json;
        let property = serde_json::from_value(json!({
            "id":"H","direction":"M3","points":[[0.002,20],[0.022,30],[0.042,12],[0.102,10]]
        }))
        .unwrap();
        let hinge = hinge_link_law(&property, None, 0.0001, None, None).unwrap();
        let model = json!({
            "version":5, "materials":[], "sections":[],
            "nodes":[{"id":"A"},{"id":"B","x":1}],
            "supports":[{"node":"A","fix":"fixed"}],
            "link_properties":[
                {"id":"P","stiffness":{"U1":2000,"R3":10000},"nonlinear":{
                    "U1":{"law":"plastic","hysteresis":"takeda","points":[[-0.05,-25],[-0.01,-20],[0,0],[0.01,20],[0.05,25]]},
                    "R3":hinge}},
                {"id":"M","nonlinear":{"U1":{"law":"multilinear","points":[[-0.01,-1],[0,0],[0.01,3]]}}}],
            "links":[{"id":"L","type":"linear","nodes":["A","B"],"property":"P"},
                     {"id":"E","type":"linear","nodes":["A","B"],"property":"M"}],
            "springs":[{"node":"B","uz":40,"one_sided":{"uz":"compression"}}],
            "load_patterns":[{"id":"G","node_loads":[{"node":"B","fx":1}]}],
            "load_cases":[{"id":"N","loads":[{"pattern":"G"}],"nonlinear":{}}]
        });
        let model = Model::from_json(&model.to_string()).unwrap();
        let laws = build(&model).laws.unwrap();
        assert_eq!(laws.link_ranges, [0..2, 2..3]);
        assert_eq!(laws.free_directions(0), [1, 2, 3, 4]);
        assert_eq!(laws.free_directions(1), [1, 2, 3, 4, 5]);
        check_cycles(&model);
    }

    #[test]
    fn joint_shares_keep_component_order_across_panels() {
        let mut model = wall();
        model.springs = serde_json::from_str(
            r#"[
            {"node":"4","ux":12.3,"one_sided":{"ux":"tension"}},
            {"node":"3","ux":45.6,"one_sided":{"ux":"compression"}}
        ]"#,
        )
        .unwrap();
        model.area_spring_props = serde_json::from_str(
            r#"[
            {"id":"S","u1":12.7,"one_sided":{"u1":"compression"}}
        ]"#,
        )
        .unwrap();
        for a in &mut model.areas {
            a.area_spring = Some("S".into());
        }
        let s = build(&model);
        let laws = s.laws.as_ref().unwrap();
        let slopes: Vec<_> = laws.components.iter().map(|c| c.k_lin).collect();
        let set = vec![1; slopes.len()];
        let blocks = laws.blocks(&s.elements(), &s.ties, &set, &slopes);
        assert_eq!(blocks.len(), 6);
        assert_eq!(
            laws.joint_components.iter().map(Vec::len).sum::<usize>(),
            10
        );
        for (j, (n, rest)) in laws.joints.iter().enumerate() {
            // The previous scan visited point springs, then shares in area order.
            let mut m = *rest;
            let mut indices = Vec::new();
            for (i, c) in laws.components.iter().enumerate() {
                if matches!(c.owner, Owner::Joint(j, _) if j == *n) {
                    indices.push(i);
                    for &(a, x) in &c.b {
                        for &(b, y) in &c.b {
                            m[a % NDF][b % NDF] += c.law.slope(1) * x * y;
                        }
                    }
                }
            }
            assert_eq!(laws.joint_components[j], indices);
            let expected = Block::carried(&[*n], m.into_iter().flatten().collect(), &s.ties);
            assert_eq!(blocks[j].nodes, expected.nodes);
            assert!(blocks[j]
                .k
                .iter()
                .map(|x| x.to_bits())
                .eq(expected.k.iter().map(|x| x.to_bits())));
        }
    }

    #[test]
    fn link_and_joint_blocks_keep_their_bits() {
        let model = Model::from_json(r#"{
            "version":5, "materials":[], "sections":[],
            "nodes":[{"id":"A"},{"id":"B","x":1}],
            "supports":[{"node":"A","fix":"fixed"}],
            "link_properties":[{"id":"K","stiffness":{"U1":20},"nonlinear":{"U1":{"law":"gap","stiffness":123.4}}}],
            "links":[{"id":"L","type":"linear","nodes":["A","B"],"property":"K"}],
            "springs":[{"node":"B","uz":456.7,"one_sided":{"uz":"compression"}}],
            "load_patterns":[{"id":"G","node_loads":[{"node":"B","fz":-1}]}],
            "load_cases":[{"id":"P","loads":[{"pattern":"G"}],"nonlinear":{}}]
        }"#).unwrap();
        let s = build(&model);
        let laws = s.laws.as_ref().unwrap();
        for set in [[0, 1], [1, 0], [1, 1], [0, 0]] {
            let actual = laws.blocks(&s.elements(), &s.ties, &set, &[]);
            assert_eq!(actual.len(), 2);
            for ((c, segment), got) in laws.components.iter().zip(set).zip(actual) {
                let expected = c.block(c.law.slope(segment), &s.ties);
                assert_eq!(got.nodes, expected.nodes);
                assert!(got
                    .k
                    .iter()
                    .map(|x| x.to_bits())
                    .eq(expected.k.iter().map(|x| x.to_bits())));
            }
        }
    }
}
