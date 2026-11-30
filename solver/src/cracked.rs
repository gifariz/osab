//! Short-term cracked floors: load cases whose floor slabs lose bending stiffness where they crack.
//!
//! A cracked case is solved as a sequence of linear analyses. Every floor shell element carries two bending
//! factors, one per local direction, starting at 1. After each analysis each factor moves 30% of the way
//! towards the cracked-section value given by the element's moment in that analysis; the case stops when the
//! largest vertical displacement changes by less than the tolerance (relative), or after the most analyses
//! allowed. The case's results are those of its last analysis (docs/phases/CRACKED_FLOOR_STUDY.md; the rules
//! and where they come from are listed in docs/SOURCES.md).
//!
//! The cracked-section value of one direction, per unit width, with h the thickness, d the depth of the bars
//! in tension (bottom bars for a positive moment, top bars for a negative one), As their area (at least the
//! minimum ratio x h) and n = Es / Ec:
//! - the uncracked transformed section counts the bars as (n - 1) As; its inertia I_ut and the distance y_t
//!   from its centroid to the tension face give the cracking moment Mcr = fr I_ut / y_t;
//! - the cracked section (concrete in compression, bars as n As) has inertia I_cr;
//! - |M| <= Mcr: factor 1 (the gross section);
//! - |M| > Mcr: zeta = 1 - (Mcr / M)^2, 1 / I_e = zeta / I_cr + (1 - zeta) / I_ut, factor min(1, I_e / I_g).
//!
//! M is the average of the element's corner moments M11 (direction 1) or M22 (direction 2); the twisting
//! moment plays no part. The section counts as cracked when |M| + N I_ut / (y_t A_ut) > Mcr, N the average
//! in-plane force per unit width in that direction (tension positive) and A_ut the uncracked transformed
//! section's area: its tension-face stress M y_t / I_ut + N / A_ut reaching fr; the cracked value then
//! follows M alone. The element is analysed with m11 and m22 times these factors and m12 times their
//! mean. Direction 1 bars are the outer layer (d = h - cover - bar / 2), direction 2 bars the inner one
//! (d = h - cover - 3 bar / 2), unless the settings swap them. With designed bars, the other face's designed
//! bars of the same direction count as compression bars at their layer's depth: (n - 1) A's in the uncracked
//! and in the cracked transformed section (given bars on the other face do not count).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Condvar, Mutex};

use serde::{Deserialize, Serialize};

use crate::model::OutputStations;
use crate::model::{ComboType, Id, LoadCase, LoadCombination, Model, ShellType};
use crate::results::{CaseResults, Results};
use crate::Error;

/// How much of the way to the new value a factor moves after each analysis.
pub const STEP: f64 = 0.3;
/// The lowest bending factor a cracked section gets.
pub const MIN_FACTOR: f64 = 0.01;

/// The model's cracking settings: the bars and their depths for every cracked case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cracking {
    /// Smallest bar area in tension as a ratio of the gross section (As >= ratio x h per unit width).
    #[serde(default = "default_min_tension")]
    pub min_tension_ratio: f64,
    /// Concrete cover to the top and to the bottom bars.
    pub cover_top: f64,
    pub cover_bottom: f64,
    /// Bar diameter used for the bars' depths.
    pub bar_diameter: f64,
    /// Which local direction has the inner bars (missing = 2).
    #[serde(default, skip_serializing_if = "InnerLayer::is_default")]
    pub inner: InnerLayer,
    /// Modulus of elasticity of the bars (stress); missing = 29,000 ksi.
    #[serde(rename = "rebar_E", default, skip_serializing_if = "Option::is_none")]
    pub rebar_e: Option<f64>,
    /// Bars everywhere at the top and at the bottom, in both directions; missing = none (the minimum ratio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<Bars>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Bars>,
    /// Convergence by story for every cracked case (as each case's own `by_story`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub by_story: bool,
    /// Strict convergence for every cracked case (as each case's own `strict`; it wins over `by_story`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub strict: bool,
    /// Once cracked, stays cracked, in every cracked case (as each case's own `stay_cracked`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub stay_cracked: bool,
    /// A floor triangle's moments averaged as a 4-node element's with its third corner repeated (that corner
    /// counts twice); missing = the three corners alike.
    #[serde(default, skip_serializing_if = "is_false")]
    pub triangles_as_quads: bool,
    /// Concrete beams crack too: each horizontal rectangular concrete frame element's I33 times a factor
    /// (see the module notes); missing = floors only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub crack_beams: bool,
    /// Rigid vertical elements: in cracked cases and their slab design, every frame that is not a beam
    /// (columns and braces, sloping ones too) has its axial stiffness, and every wall its in-plane stiffness
    /// along its height, times [`RIGID_VERTICAL`], so that they do not shorten; missing = as modelled.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rigid_vertical: bool,
    /// Depth of a beam's top and bottom bar centres from those faces where its section gives no `beam_bars`;
    /// missing = 60 mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_cover_top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_cover_bottom: Option<f64>,
    /// Floors with designed bars: each floor element's bars at least those its slab design requires (see
    /// [`crate::slab_design`]); missing = the given bars and the least ratio only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub designed: Option<SlabDesign>,
}

/// The slab design that gives the floors' designed bars.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlabDesign {
    /// The design combinations (Linear Add, of linear load cases) or load cases.
    pub combos: Vec<Id>,
    /// Yield strength of the bars (stress).
    pub fy: f64,
    /// Strength reduction factor for flexure; missing = 0.9.
    #[serde(default = "default_phi")]
    pub phi: f64,
    /// Axial compression that would lower the bars left out; missing = counted.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignore_beneficial_axial: bool,
    /// Pattern live load factor of the beam design (see [`pattern_variant`]); missing = 0.75.
    #[serde(
        default = "default_pattern_live",
        skip_serializing_if = "is_default_pattern_live"
    )]
    pub pattern_live_factor: f64,
}

fn default_phi() -> f64 {
    0.9
}

fn default_pattern_live() -> f64 {
    0.75
}

fn is_default_pattern_live(x: &f64) -> bool {
    *x == default_pattern_live()
}

/// The load pattern types the beam design patterns: live and reducible live.
fn is_live(kind: crate::model::PatternType) -> bool {
    matches!(
        kind,
        crate::model::PatternType::Live | crate::model::PatternType::ReducibleLive
    )
}

/// The live part of a design combination or load case: each live load pattern with its total factor (the
/// combination's factors times the cases' scale factors, through combinations of combinations). Loads a case
/// holds itself (files from before load patterns) have no type and count as not live.
fn live_factors(model: &Model, id: &Id, scale: f64, out: &mut Vec<(Id, f64)>, depth: usize) {
    if depth > 32 {
        return;
    }
    if let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) {
        for i in &c.items {
            if let Some(x) = i.case.as_ref().or(i.combo.as_ref()) {
                live_factors(model, x, scale * i.scale, out, depth + 1);
            }
        }
    } else if let Some(c) = model.load_cases.iter().find(|c| &c.id == id) {
        for l in &c.loads {
            let Some(p) = model.load_patterns.iter().find(|p| p.id == l.pattern) else {
                continue;
            };
            if !is_live(p.kind) {
                continue;
            }
            let f = scale * l.scale;
            match out.iter_mut().find(|(q, _)| q == &p.id) {
                Some((_, g)) => *g += f,
                None => out.push((p.id.clone(), f)),
            }
        }
    }
}

/// The name of the load case holding a design combination's live part (made by [`live_part_cases`]).
fn live_part_id(combo: &Id) -> Id {
    Id(format!("{LIVE_PART}{combo}"))
}

/// Start of the names of the live part cases; such cases are run by the beam design only.
const LIVE_PART: &str = "~live part of ";

/// Whether a load case is a live part case of the beam design.
pub fn is_live_part(id: &Id) -> bool {
    id.0.starts_with(LIVE_PART)
}

/// For a model whose cracked cases design their beams: each design combination's live part (its live load
/// patterns times their factors) as a load case of its own, for [`crate::model::Model::with_patterns`] to write
/// out with the other cases while the patterns' types are still known. The cracked cases run them for the beam
/// design only.
pub fn live_part_cases(model: &Model) -> Vec<LoadCase> {
    let Some(settings) = &model.cracking else {
        return Vec::new();
    };
    let Some(d) = &settings.designed else {
        return Vec::new();
    };
    if !settings.crack_beams || !has_cracked(model) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for id in &d.combos {
        let mut live = Vec::new();
        live_factors(model, id, 1.0, &mut live, 0);
        live.retain(|(_, f)| *f != 0.0);
        if live.is_empty() || out.iter().any(|c: &LoadCase| c.id == live_part_id(id)) {
            continue;
        }
        out.push(LoadCase {
            id: live_part_id(id),
            loads: live
                .into_iter()
                .map(|(pattern, scale)| crate::model::PatternLoad { pattern, scale })
                .collect(),
            ..Default::default()
        });
    }
    out
}

/// A frame object as the analysis has it: its pieces (frames of the model, in order from the object's end
/// i, each pointing the same way) with the distance of each piece's end i from the object's and the piece's
/// length, the object's length, and whether one of its ends is free (nothing else at that joint: no other
/// element, support or spring).
struct FrameObject {
    pieces: Vec<(usize, f64, f64)>,
    length: f64,
    free_end: bool,
}

/// The frame objects of the model's frames: a frame the mesh step split, from its pieces (`object`); any
/// other frame on its own. Keyed by each piece's index.
fn frame_objects(model: &Model) -> HashMap<usize, std::rc::Rc<FrameObject>> {
    let nodes: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let length = |f: &crate::model::Frame| match (nodes.get(&f.nodes[0]), nodes.get(&f.nodes[1])) {
        (Some(a), Some(b)) => {
            ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()
        }
        _ => 0.0,
    };
    // How many elements, supports and springs each joint has.
    let mut uses: HashMap<&Id, usize> = HashMap::new();
    let joints = model
        .frames
        .iter()
        .flat_map(|f| f.nodes.iter())
        .chain(model.areas.iter().flat_map(|a| a.nodes.iter()))
        .chain(model.links.iter().flat_map(|l| l.nodes.iter()))
        .chain(model.supports.iter().map(|s| &s.node))
        .chain(model.springs.iter().map(|s| &s.node));
    for n in joints {
        *uses.entry(n).or_default() += 1;
    }
    let mut groups: Vec<(Id, Vec<usize>)> = Vec::new();
    let mut at: HashMap<Id, usize> = HashMap::new();
    for (i, f) in model.frames.iter().enumerate() {
        let key = f.object.clone().unwrap_or_else(|| f.id.clone());
        match at.get(&key) {
            Some(&g) => groups[g].1.push(i),
            None => {
                at.insert(key.clone(), groups.len());
                groups.push((key, vec![i]));
            }
        }
    }
    let mut out = HashMap::new();
    for (_, list) in groups {
        let mut s = 0.0;
        let mut pieces = Vec::new();
        for &i in &list {
            let len = length(&model.frames[i]);
            pieces.push((i, s, len));
            s += len;
        }
        let (first, last) = (&model.frames[list[0]], &model.frames[list[list.len() - 1]]);
        let free_end = [&first.nodes[0], &last.nodes[1]]
            .iter()
            .any(|n| uses.get(*n).copied().unwrap_or(0) <= 1);
        let o = std::rc::Rc::new(FrameObject {
            pieces,
            length: s,
            free_end,
        });
        for &i in &list {
            out.insert(i, o.clone());
        }
    }
    out
}

/// A piece's results at `s` from the piece's own end i (results run from the analysed end i).
fn piece_forces(f: &crate::model::Frame, r: &crate::results::ElementResults, s: f64) -> [f64; 6] {
    if r.nodes[0] == f.nodes[0] {
        r.forces_at(s)
    } else {
        r.forces_at(r.length - s)
    }
}

/// The pattern live load variant's M3 for the piece `frame` at `x` (its results' station) of a design
/// combination with moment `m3` there: `None` where the combination's live part (`live`, by frame) does not bend
/// the frame object the hogging way at both ends of its clear length; otherwise `m3` less the live part's moment
/// plus the pattern live load factor `plf` times the live part's moment less a straight line (the live part as on
/// a simply supported span: the adjacent spans unloaded). The line runs over a group of the object's pieces,
/// between the live part's values where the group starts and ends: a group ends at the object's end and after
/// each piece whose live part hogs at its end, falls along it, and does not fall further into the next piece (an
/// equal value, as across a joint with nothing else on it, ends the group too). An object with a free end (a
/// cantilever) has no simply supported part: its variant is `m3` less the live part's moment.
#[allow(clippy::too_many_arguments)]
fn pattern_variant(
    model: &Model,
    object: &FrameObject,
    frame: usize,
    r: &crate::results::ElementResults,
    x: f64,
    m3: f64,
    live: &HashMap<&Id, &crate::results::ElementResults>,
    plf: f64,
) -> Option<f64> {
    let f = &model.frames[frame];
    let mine = live.get(&f.id)?;
    // The clear length's ends along the object (from its end i): the end offsets of its first and last piece.
    let own_offsets = |i: usize| -> Option<[f64; 2]> {
        let g = &model.frames[i];
        let q = live.get(&g.id)?;
        Some(if q.nodes[0] == g.nodes[0] {
            q.offsets
        } else {
            [q.offsets[1], q.offsets[0]]
        })
    };
    let (&(first, _, _), &(last, _, _)) = (object.pieces.first()?, object.pieces.last()?);
    let start = own_offsets(first)?[0];
    let end = object.length - own_offsets(last)?[1];
    let tiny = 1e-9 * object.length.max(1.0);
    if end <= start + tiny {
        return None;
    }
    // Each piece's part of the clear length along the object and the live part's M3 at its two ends.
    let mut parts = Vec::with_capacity(object.pieces.len());
    for &(i, p0, len) in &object.pieces {
        let (s0, s1) = (p0.max(start), (p0 + len).min(end));
        if s1 <= s0 + tiny {
            continue;
        }
        let g = &model.frames[i];
        let q = live.get(&g.id)?;
        parts.push((
            i,
            s0,
            s1,
            piece_forces(g, q, s0 - p0)[5],
            piece_forces(g, q, s1 - p0)[5],
        ));
    }
    let (ma, mb) = (parts.first()?.3, parts.last()?.4);
    // Rounding, on the scale of the live part's moments along the object.
    let eps = 1e-9
        * parts
            .iter()
            .fold(0.0f64, |a, p| a.max(p.3.abs()).max(p.4.abs()));
    // Hogging at both ends: at most a rounding error above zero (a free or pinned end has none).
    if ma > eps || mb > eps {
        return None;
    }
    let ml = mine.forces_at(x)[5];
    if object.free_end {
        return Some(m3 - ml);
    }
    // The design station along the object.
    let p0 = object.pieces.iter().find(|(i, _, _)| *i == frame)?.1;
    let own = if r.nodes[0] == f.nodes[0] {
        x
    } else {
        r.length - x
    };
    let s = p0 + own;
    // The group holding the piece, and the line over it.
    let (mut from, mut held) = ((parts[0].1, ma), false);
    for (k, &(i, _, s1, m0, m1)) in parts.iter().enumerate() {
        held |= i == frame;
        let closes = parts
            .get(k + 1)
            .is_none_or(|next| m1 <= eps && m1 < m0 - eps && next.3 >= m1 - eps);
        if !closes {
            continue;
        }
        if held {
            let (s0, v0) = from;
            let line = v0 + (m1 - v0) * ((s - s0) / (s1 - s0)).clamp(0.0, 1.0);
            return Some(m3 - ml + plf * (ml - line));
        }
        from = (s1, m1);
    }
    None
}

/// Where a beam element is designed and where its cracking takes its moment (along it from its end i): both at
/// the middle of its clear part; for an element partly inside an end offset whose frame has output stations,
/// the bars from the output station nearest the element's own middle and the moment at the element's middle,
/// inside the offset if it falls there. Two stations equally near the middle: the clear part's middle.
fn beam_points(length: f64, offsets: [f64; 2], stations: Option<OutputStations>) -> (f64, f64) {
    let (a, b) = (offsets[0], length - offsets[1]);
    let clear_middle = offsets[0] + (length - offsets[0] - offsets[1]) / 2.0;
    let tol = 1e-9 * length.max(1.0);
    let partly = offsets[0] > tol || offsets[1] > tol;
    let Some(st) = stations.filter(|_| partly && b - a > tol) else {
        return (clear_middle, clear_middle);
    };
    let middle = length / 2.0;
    let mut best = (a, (a - middle).abs());
    let mut tie = false;
    for x in st.stations(a, b).into_iter().skip(1) {
        let d = (x - middle).abs();
        if d < best.1 - tol {
            best = (x, d);
            tie = false;
        } else if d <= best.1 + tol {
            tie = true;
        }
    }
    if tie {
        return (clear_middle, clear_middle);
    }
    (best.0, middle)
}

/// Whether a frame's end offsets cover all of it (no clear length).
fn no_clear_length(r: &crate::results::ElementResults) -> bool {
    r.length - r.offsets[0] - r.offsets[1] <= 1e-9 * r.length.max(1.0)
}

/// The bar area of a beam face that has none of its own, as a ratio of the gross section (b h).
pub const BEAM_FACE_RATIO: f64 = 0.0033;

/// The stiffness factor of rigid vertical elements (`rigid_vertical`): their shortening a thousandth of its
/// own.
pub const RIGID_VERTICAL: f64 = 1000.0;

/// The model with its vertical elements made rigid along their height (`rigid_vertical`): every frame that is
/// not a beam by the angle limits gets its axial (A) modifier times [`RIGID_VERTICAL`]; every area that is not
/// a floor (a wall) its in-plane modifier along the in-plane axis nearer the vertical (f22 unless the area's
/// axes were turned), its bending and shear left as they are.
fn rigid_vertical(model: &Model) -> Model {
    let mut m = model.clone();
    let beams: Vec<bool> = m.frames.iter().map(|f| model.is_beam(f)).collect();
    for (f, beam) in m.frames.iter_mut().zip(beams) {
        if !beam {
            f.modifiers.A *= RIGID_VERTICAL;
        }
    }
    let nodes: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (&n.id, crate::model::coords(n)))
        .collect();
    let limit = model.angle_limits().beam_floor;
    for a in m.areas.iter_mut() {
        let Some(p) = a
            .nodes
            .iter()
            .map(|id| nodes.get(id).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if p.len() < 3 {
            continue;
        }
        let axes = crate::axes::area_axes(&p, a.angle);
        // A floor: its normal within the floor angle of vertical.
        let n = axes[2];
        if n[2].abs().acos().to_degrees() <= limit + 1e-9 {
            continue;
        }
        if axes[1][2].abs() >= axes[0][2].abs() {
            a.modifiers.f22 *= RIGID_VERTICAL;
        } else {
            a.modifiers.f11 *= RIGID_VERTICAL;
        }
    }
    m
}

fn default_min_tension() -> f64 {
    0.0018
}

/// Which local direction of a floor has the inner layer of bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InnerLayer {
    #[serde(rename = "1")]
    One,
    #[default]
    #[serde(rename = "2")]
    Two,
}

impl InnerLayer {
    fn is_default(&self) -> bool {
        *self == InnerLayer::Two
    }
}

/// Uniform bars: one bar's area and the spacing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bars {
    pub bar_area: f64,
    pub spacing: f64,
}

/// A concrete beam section's bars in cracked load cases: the depths of the top and bottom bars' centres
/// from the section's top (+2) and bottom (-2) faces, and their areas (missing or 0: `BEAM_FACE_RATIO` x b x h).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeamBars {
    pub cover_top: f64,
    pub cover_bottom: f64,
    #[serde(default)]
    pub top: f64,
    #[serde(default)]
    pub bottom: f64,
}

/// A load case's cracked option: short term, with its convergence settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CrackedCase {
    /// Relative change of the largest vertical displacement below which the case has converged.
    #[serde(default = "default_tolerance")]
    pub tolerance: f64,
    /// The most analyses made.
    #[serde(default = "default_max_iterations")]
    pub max_iterations: usize,
    /// Convergence by story: each story's floors stop changing once that story's own deflection has
    /// settled (as separate floor-by-floor runs would); missing = one check on the whole model.
    #[serde(default, skip_serializing_if = "is_false")]
    pub by_story: bool,
    /// Strict convergence: the case has converged when both no floor element's factor would change by
    /// `tolerance` or more after the analysis (an absolute change: factors have no units) and no joint's
    /// vertical displacement changed by more than `tolerance` times the largest vertical displacement from
    /// the analysis before (wins over `by_story`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub strict: bool,
    /// Once cracked, stays cracked: a floor element's direction never moves toward a stiffer value than the
    /// most cracked one it has had (its targets only go down, so the factors settle: no cycle between states).
    #[serde(default, skip_serializing_if = "is_false")]
    pub stay_cracked: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn default_tolerance() -> f64 {
    0.005
}

fn default_max_iterations() -> usize {
    30
}

/// The bending factors a cracked case ends with, per floor shell element (local directions 1 and 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrackedFactors {
    pub element: Id,
    pub m11: f64,
    pub m22: f64,
}

/// The bending factor (on I33) a cracked case ends with, per beam frame element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrackedBeam {
    pub element: Id,
    pub i33: f64,
}

/// Section values of one direction and one face (per unit width).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    /// Gross, uncracked transformed and cracked inertia.
    pub ig: f64,
    pub iut: f64,
    pub icr: f64,
    /// Cracking moment.
    pub mcr: f64,
    /// The moment that gives the tension face the same stress as a unit in-plane force, on the uncracked
    /// transformed section: I_ut / (y_t A_ut) (N adds N / A_ut there, M adds M y_t / I_ut).
    pub n_lever: f64,
    /// The axial tension that alone cracks the section (fr A_ut; beams only, floors: infinite).
    pub n_alone: f64,
}

impl Section {
    /// Thickness `h`, bar depth `d`, bar area per unit width `as_` (already at least the minimum),
    /// modular ratio `n` = Es / Ec, modulus of rupture `fr`.
    pub fn new(h: f64, d: f64, as_: f64, n: f64, fr: f64) -> Section {
        let ig = h.powi(3) / 12.0;
        // Uncracked transformed section, the bars as (n - 1) As; y from the compression face.
        let k = n - 1.0;
        let area = h + k * as_;
        let y = (h * h / 2.0 + k * as_ * d) / area;
        let iut = ig + h * (y - h / 2.0).powi(2) + k * as_ * (d - y).powi(2);
        let mcr = fr * iut / (h - y);
        // Cracked transformed section: neutral axis kd from the compression face.
        let nr = n * as_ / d;
        let kd = ((2.0 * nr + nr * nr).sqrt() - nr) * d;
        let icr = kd.powi(3) / 3.0 + n * as_ * (d - kd).powi(2);
        let n_lever = iut / ((h - y) * area);
        Section {
            ig,
            iut,
            icr,
            mcr,
            n_lever,
            n_alone: fr * area,
        }
    }

    /// A rectangular beam `b` x `h` with tension bars `as_` at depth `d` and compression bars `asc` at depth
    /// `dc` (both from the compression face), modular ratio `n`, modulus of rupture `fr`: the uncracked
    /// transformed section counts both layers as (n - 1) A; the cracked section counts the tension bars as
    /// n As and the compression bars as (n - 1) A's. An axial force enters as for floors (see
    /// [`Section::factor_axial`]). Bars above the centre of the section (covers at or beyond its depth) are
    /// taken as they are.
    #[allow(clippy::too_many_arguments)]
    pub fn beam(b: f64, h: f64, as_: f64, d: f64, asc: f64, dc: f64, n: f64, fr: f64) -> Section {
        let ig = b * h.powi(3) / 12.0;
        let k = n - 1.0;
        let area = b * h + k * (as_ + asc);
        let y = (b * h * h / 2.0 + k * (as_ * d + asc * dc)) / area;
        let iut = ig
            + b * h * (y - h / 2.0).powi(2)
            + k * as_ * (d - y).powi(2)
            + k * asc * (dc - y).powi(2);
        let mcr = fr * iut / (h - y);
        // Neutral axis x from the compression face: b x^2 / 2 + (n - 1) A's (x - dc) = n As (d - x).
        let (qa, qb, qc) = (b / 2.0, k * asc + n * as_, -(k * asc * dc + n * as_ * d));
        let x = ((-qb + (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).max(0.0);
        let icr = b * x.powi(3) / 3.0 + k * asc * (x - dc).powi(2) + n * as_ * (d - x).powi(2);
        Section {
            ig,
            iut,
            icr,
            mcr,
            n_lever: iut / ((h - y) * area),
            n_alone: fr * area,
        }
    }

    /// The factor for the moment `m` and the axial or in-plane force `n` (per unit width for a floor, tension
    /// positive): a tension that alone reaches fr A_ut gives the lowest factor; otherwise the section cracks
    /// when |M| + N I_ut / (y_t A_ut) > Mcr and the cracked value follows the moment alone.
    pub fn factor_axial(&self, m: f64, n: f64) -> f64 {
        if n >= self.n_alone {
            return MIN_FACTOR;
        }
        self.factor_with(m, n * self.n_lever)
    }

    /// The bending factor for a moment of size `m`.
    pub fn factor(&self, m: f64) -> f64 {
        self.factor_with(m, 0.0)
    }

    /// The bending factor for a moment of size `m` with an in-plane force whose moment equivalent is `n_m`
    /// (the force per unit width, tension positive, times [`Section::n_lever`]): the section cracks when
    /// |M| + n_m > Mcr (the uncracked transformed section's tension-face stress reaching fr); the cracked
    /// value then follows the moment alone.
    pub fn factor_with(&self, m: f64, n_m: f64) -> f64 {
        let m = m.abs();
        if m + n_m <= self.mcr {
            return 1.0;
        }
        // Cracked by the decision: the law with zeta as it comes, negative too when the in-plane tension cracks
        // the section while |M| < Mcr. 1/Ie at or below zero gives the lowest factor; the factor stays in
        // [MIN_FACTOR, 1].
        let zeta = if m > 0.0 {
            1.0 - (self.mcr / m).powi(2)
        } else {
            f64::NEG_INFINITY
        };
        let inv = zeta / self.icr + (1.0 - zeta) / self.iut;
        if !(inv > 0.0) {
            return MIN_FACTOR;
        }
        (1.0 / inv / self.ig).clamp(MIN_FACTOR, 1.0)
    }
}

/// A cracking element: a floor shell element with two factors (local directions 1 and 2) or a beam frame
/// element with one (on I33; both entries of its factor pair carry it).
#[derive(Debug, Clone, Copy)]
enum Element {
    /// Index into the model's areas, and the four sections: (direction 1, direction 2) x (bottom bars,
    /// top bars).
    Floor {
        area: usize,
        bottom: [Section; 2],
        top: [Section; 2],
    },
    /// Index into the model's frames, and the sections with the bottom (-2 face) and with the top (+2 face)
    /// bars in tension.
    Beam {
        frame: usize,
        bottom: Section,
        top: Section,
    },
}

/// The factors of a floor element's sections for the average moments and in-plane forces (per unit width) of
/// directions 1 and 2.
fn floor_factors(bottom: &[Section; 2], top: &[Section; 2], m: [f64; 2], n: [f64; 2]) -> [f64; 2] {
    let f = |dir: usize| {
        let s = if m[dir] >= 0.0 {
            &bottom[dir]
        } else {
            &top[dir]
        };
        s.factor_axial(m[dir], n[dir])
    };
    [f(0), f(1)]
}

impl Element {
    /// The element's id (an area's or a frame's).
    fn id<'a>(&self, model: &'a Model) -> &'a Id {
        match self {
            Element::Floor { area, .. } => &model.areas[*area].id,
            Element::Beam { frame, .. } => &model.frames[*frame].id,
        }
    }

    /// The element's joints.
    fn nodes<'a>(&self, model: &'a Model) -> &'a [Id] {
        match self {
            Element::Floor { area, .. } => &model.areas[*area].nodes,
            Element::Beam { frame, .. } => &model.frames[*frame].nodes,
        }
    }
}

/// Pascals per psi.
const PSI: f64 = 6894.757293168361;

/// The slab design of the floor elements (see [`crate::slab_design`]): the design combinations analysed in a
/// model of their own (the linear cases they use, every result made at the run), then each floor element's
/// bars from its corners' forces.
fn design_floors(
    model: &Model,
    settings: &Cracking,
    d: &SlabDesign,
    floors: &[Element],
) -> Result<
    (
        Vec<crate::slab_design::DesignedSteel>,
        Vec<crate::slab_design::DesignedBeam>,
    ),
    Error,
> {
    // The combinations (and the combinations they use) and the load cases under them.
    let mut combos: Vec<&LoadCombination> = Vec::new();
    let mut cases: HashSet<&Id> = HashSet::new();
    let mut todo: Vec<&Id> = d.combos.iter().collect();
    while let Some(id) = todo.pop() {
        if let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) {
            if c.kind != ComboType::LinearAdd {
                return Err(Error::Invalid(format!(
                    "slab design: combination {id} must be Linear Add"
                )));
            }
            if !combos.iter().any(|x| x.id == c.id) {
                combos.push(c);
                for i in &c.items {
                    if let Some(x) = &i.case {
                        todo.push(x);
                    }
                    if let Some(x) = &i.combo {
                        todo.push(x);
                    }
                }
            }
        } else if model.load_cases.iter().any(|c| &c.id == id) {
            cases.insert(id);
        } else {
            return Err(Error::Invalid(format!(
                "slab design: no load case or combination {id}"
            )));
        }
    }
    // The beam design's pattern live load: each design combination's live part, a load case of its own made
    // when the patterns were written into the cases (`live_part_cases`).
    let live_parts: HashMap<&Id, Id> = if settings.crack_beams {
        d.combos
            .iter()
            .map(|id| (id, live_part_id(id)))
            .filter(|(_, case)| model.load_cases.iter().any(|c| &c.id == case))
            .collect()
    } else {
        HashMap::new()
    };
    let mut m = model.clone();
    m.load_cases
        .retain(|c| cases.contains(&c.id) || live_parts.values().any(|x| x == &c.id));
    if let Some(c) = m.load_cases.iter().find(|c| c.cracked.is_some()) {
        return Err(Error::Invalid(format!(
            "slab design: load case {} is cracked; the design uses linear cases",
            c.id
        )));
    }
    m.load_combinations = combos.into_iter().cloned().collect();
    m.spectrum_cases.clear();
    m.modal = None;
    m.not_run.clear();
    let at_run = crate::later::at_run();
    crate::later::reset_at_run();
    let mut shells: HashMap<Id, Vec<crate::results::ShellResults>> = HashMap::new();
    let mut frames: HashMap<Id, Vec<crate::results::ElementResults>> = HashMap::new();
    let mut wanted: HashSet<&Id> = d.combos.iter().collect();
    wanted.extend(live_parts.values());
    let run = crate::analysis::analyze_each(&m, &mut |c| {
        if c.step.is_none() && wanted.contains(&c.id) {
            shells.insert(c.id.clone(), c.shells);
            frames.insert(c.id.clone(), c.frames);
        }
        Ok(())
    });
    crate::later::set_at_run(&at_run);
    run?;
    let unit = stress_unit(model);
    let psi = PSI / unit;
    let es = settings.rebar_e.unwrap_or(29.0e6 * PSI / unit);
    let index: HashMap<&Id, usize> = floors
        .iter()
        .enumerate()
        .map(|(k, e)| (e.id(model), k))
        .collect();
    let mut out: Vec<crate::slab_design::DesignedSteel> = floors
        .iter()
        .map(|e| crate::slab_design::DesignedSteel {
            element: e.id(model).clone(),
            bottom: [0.0; 2],
            top: [0.0; 2],
            as_compression: [[0.0; 2]; 2],
        })
        .collect();
    for id in &d.combos {
        let Some(list) = shells.get(id) else {
            return Err(Error::Invalid(format!(
                "slab design: combination {id} gave no shell forces"
            )));
        };
        for sh in list {
            let Some(&k) = index.get(&sh.element) else {
                continue;
            };
            let Element::Floor { area, .. } = floors[k] else {
                continue;
            };
            let a = &model.areas[area];
            let Some(sec) = model.area_section(&a.section) else {
                continue;
            };
            let (mat_id, h) = sec.analysed();
            let Some(mat) = model.material(mat_id) else {
                continue;
            };
            let Some(fc) = mat.fc else {
                continue;
            };
            let db = settings.bar_diameter;
            let inner = |dir: usize| match settings.inner {
                InnerLayer::One => dir == 0,
                InnerLayer::Two => dir == 1,
            };
            let depth =
                |cover: f64, dir: usize| h - cover - db / 2.0 - if inner(dir) { db } else { 0.0 };
            let flex = |top: bool, dir: usize| {
                let (cover, other) = if top {
                    (settings.cover_top, settings.cover_bottom)
                } else {
                    (settings.cover_bottom, settings.cover_top)
                };
                crate::slab_design::Flexure {
                    b: 1.0,
                    h,
                    d: depth(cover, dir),
                    // The compression bars: the other face's bars of the same direction, at their own layer.
                    dc: h - depth(other, dir),
                    fc,
                    fy: d.fy,
                    es,
                    phi: d.phi,
                    psi,
                }
            };
            // Each corner once (a triangle's three corners equally, unlike the cracking's element moment). A
            // corner's face steel: its own tension bars or the compression bars the other face's design needs
            // there, the larger.
            let wsum = (sh.corners.len() as f64).max(1.0);
            let mut sum = [[0.0f64; 2]; 2];
            let mut sum_c = [[0.0f64; 2]; 2];
            for c in &sh.corners {
                let (bot, top) = crate::slab_design::wood_armer(c.M11, c.M22, c.M12);
                let axial = crate::slab_design::axial_forces(c.F11, c.F22, c.F12);
                for dir in 0..2 {
                    // The corner's axial design force in this direction (tension positive) as the axial force
                    // (compression positive), beneficial compression left out when asked.
                    let mut pu = -axial[dir];
                    if d.ignore_beneficial_axial && pu > 0.0 {
                        pu = 0.0;
                    }
                    let (fb, ft) = (flex(false, dir), flex(true, dir));
                    let (b_t, b_c) = fb.bars(bot[dir], pu);
                    let (t_t, t_c) = ft.bars(top[dir], pu);
                    // Bars for an in-plane tension without a compression block do not count as the other
                    // face's compression bars.
                    let no_block = |f: &crate::slab_design::Flexure, mu: f64| {
                        pu < 0.0 && mu + pu * (f.d - f.h / 2.0) <= 0.0
                    };
                    let b_k = if no_block(&fb, bot[dir]) { 0.0 } else { b_t };
                    let t_k = if no_block(&ft, top[dir]) { 0.0 } else { t_t };
                    sum[0][dir] += b_t.max(t_c);
                    sum[1][dir] += t_t.max(b_c);
                    sum_c[0][dir] += b_k.max(t_c);
                    sum_c[1][dir] += t_k.max(b_c);
                }
            }
            for dir in 0..2 {
                out[k].bottom[dir] = out[k].bottom[dir].max(sum[0][dir] / wsum);
                out[k].top[dir] = out[k].top[dir].max(sum[1][dir] / wsum);
                for f in 0..2 {
                    out[k].as_compression[f][dir] =
                        out[k].as_compression[f][dir].max(sum_c[f][dir] / wsum);
                }
            }
        }
    }
    // The beams: designed at the middle of the clear length (where their cracking takes the moment; an element
    // partly inside an end offset with output stations: see `beam_points`), each face
    // the largest over the combinations the section can carry (a combination it cannot is left out and named).
    let objects = frame_objects(model);
    // Each live part case's results by frame.
    let live_cases: HashMap<&Id, HashMap<&Id, &crate::results::ElementResults>> = live_parts
        .iter()
        .filter_map(|(combo, case)| {
            let by_frame = frames.get(case)?.iter().map(|r| (&r.element, r)).collect();
            Some((*combo, by_frame))
        })
        .collect();
    let mut beams = Vec::new();
    for e in floors {
        let Element::Beam { frame, .. } = e else {
            continue;
        };
        let f = &model.frames[*frame];
        let Some((b, h, cover_top, cover_bottom, fc)) = beam_geometry(model, settings, f) else {
            continue;
        };
        let flex = crate::slab_design::BeamFlexure {
            b,
            h,
            cover_top,
            cover_bottom,
            fc,
            fy: d.fy,
            es,
            phi: d.phi,
            psi,
        };
        // A piece wholly inside its end offsets has no clear length: nothing to design there.
        let without = d.combos.iter().find_map(|id| {
            frames
                .get(id)
                .and_then(|list| list.iter().find(|r| r.element == f.id))
        });
        if without.is_some_and(no_clear_length) {
            continue;
        }
        let mut top = 0.0f64;
        let mut bottom = 0.0f64;
        let mut failed = None;
        for id in &d.combos {
            let Some(r) = frames
                .get(id)
                .and_then(|list| list.iter().find(|r| r.element == f.id))
            else {
                continue;
            };
            let x = beam_points(r.length, r.offsets, f.output_stations).0;
            let forces = r.forces_at(x);
            let mut moments = vec![forces[5]];
            // Pattern live load: where the combination's live part bends the frame object the hogging way at both
            // ends of its clear length, the beam is also designed for the combination with that live part replaced
            // by the pattern live load factor times its moment as on a simply supported span (the axial force stays
            // the combination's).
            if let (Some(live), Some(object)) = (live_cases.get(id), objects.get(frame)) {
                if let Some(m3) = pattern_variant(
                    model,
                    object,
                    *frame,
                    r,
                    x,
                    forces[5],
                    live,
                    d.pattern_live_factor,
                ) {
                    moments.push(m3);
                }
            }
            for m3 in moments {
                match flex.bars(m3, forces[0]) {
                    Ok([t, bo]) => {
                        top = top.max(t);
                        bottom = bottom.max(bo);
                    }
                    Err(why) => failed = failed.or(Some(why)),
                }
            }
        }
        beams.push(crate::slab_design::DesignedBeam {
            element: f.id.clone(),
            top,
            bottom,
            failed,
        });
    }
    out.retain(|s| {
        index
            .get(&s.element)
            .is_some_and(|&k| matches!(floors[k], Element::Floor { .. }))
    });
    Ok((out, beams))
}

/// A cracking beam's width, depth, covers to its top and bottom bars and f'c (as [`elements`] takes them).
fn beam_geometry(
    model: &Model,
    settings: &Cracking,
    f: &crate::model::Frame,
) -> Option<(f64, f64, f64, f64, f64)> {
    let sec = model.section(&f.section)?;
    let fc = model.material(&f.material)?.fc?;
    let s = sec.shape.as_ref()?;
    if s.get("type")?.as_str()? != "rectangle" {
        return None;
    }
    let (b, h) = (s.get("width")?.as_f64()?, s.get("depth")?.as_f64()?);
    let default_cover = 0.06 / model.units.metres();
    let (ct, cb) = match &sec.beam_bars {
        Some(x) => (x.cover_top, x.cover_bottom),
        None => (
            settings.beam_cover_top.unwrap_or(default_cover),
            settings.beam_cover_bottom.unwrap_or(default_cover),
        ),
    };
    Some((b, h, ct, cb, fc))
}

/// The model's stress unit in pascals.
fn stress_unit(model: &Model) -> f64 {
    model.units.newtons() / model.units.metres().powi(2)
}

/// What [`elements`] gives: the cracking elements, the materials of floors and beams left out for having no
/// concrete type or no f'c, and the sections of beams left out (not a rectangle).
type Elements = (Vec<Element>, Vec<String>, Vec<String>);

/// The elements that crack: horizontal (within the floor angle limit) Shell-Thin or Shell-Thick areas of a
/// concrete section with f'c, other than Stiff ones, their section values from `settings`; with
/// `crack_beams`, also horizontal frames of a concrete material with f'c and a rectangular section, their
/// bars from the section's `beam_bars` or the settings' beam covers, a face without an area of its own with
/// `BEAM_FACE_RATIO` x b x h.
fn elements(
    model: &Model,
    settings: &Cracking,
    designed: Option<&HashMap<Id, crate::slab_design::DesignedSteel>>,
    designed_beams: Option<&HashMap<Id, crate::slab_design::DesignedBeam>>,
) -> Result<Elements, Error> {
    let unit = stress_unit(model);
    let es = settings.rebar_e.unwrap_or(29.0e6 * PSI / unit);
    let nodes: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let limit = model.angle_limits().beam_floor;
    let mut out = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    for (i, a) in model.areas.iter().enumerate() {
        if a.cracking == Some(false) {
            continue;
        }
        let Some(sec) = model.area_section(&a.section) else {
            continue;
        };
        if !matches!(sec.kind, ShellType::ShellThin | ShellType::ShellThick)
            || sec.slab_kind() == crate::model::SlabType::Stiff
            || sec.deck.is_some()
        {
            continue;
        }
        let (mat_id, h) = sec.analysed();
        let Some(mat) = model.material(mat_id) else {
            continue;
        };
        // Steel or other materials never crack; concrete (or a material of no type) without f'c is
        // reported, since its floors then keep their full stiffness.
        if matches!(
            mat.kind,
            Some(crate::model::MaterialType::Steel) | Some(crate::model::MaterialType::Other)
        ) {
            continue;
        }
        // Slope of the area's plane from its first three corners.
        let p: Vec<[f64; 3]> = a
            .nodes
            .iter()
            .filter_map(|n| nodes.get(n).copied())
            .collect();
        if p.len() < 3 {
            continue;
        }
        let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let nrm = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let horiz = (nrm[0] * nrm[0] + nrm[1] * nrm[1]).sqrt();
        if horiz.atan2(nrm[2].abs()).to_degrees() > limit + 1e-9 {
            continue;
        }
        // Orthotropic materials do not crack: their floors keep their stiffness (noted).
        if mat.orthotropic.is_some() {
            let tag = format!("{} (orthotropic)", mat.id);
            if !left_out.contains(&tag) {
                left_out.push(tag);
            }
            continue;
        }
        let (Some(crate::model::MaterialType::Concrete), Some(fc)) = (mat.kind, mat.fc) else {
            if !left_out.contains(&mat.id.to_string()) {
                left_out.push(mat.id.to_string());
            }
            continue;
        };
        let fr = mat
            .fr
            .unwrap_or_else(|| 4.0 * (fc * unit / PSI).sqrt() * PSI / unit);
        let n = es / mat.e;
        let min_as = settings.min_tension_ratio * h;
        let area_of = |b: &Option<Bars>| b.map_or(0.0, |b| b.bar_area / b.spacing).max(min_as);
        let db = settings.bar_diameter;
        // Depth from the compression face of the outer and inner layer.
        let depth = |cover: f64, inner: bool| h - cover - db / 2.0 - if inner { db } else { 0.0 };
        let inner = |dir: usize| match settings.inner {
            InnerLayer::One => dir == 0,
            InnerLayer::Two => dir == 1,
        };
        // A face's bars per direction: the given bars and the least ratio, or more where the slab design asks.
        // The other face's designed bars of the same direction count as compression bars, at their own layer
        // (given bars do not).
        let own = designed.and_then(|d| d.get(&a.id));
        let make = |cover: f64, other_cover: f64, bars: &Option<Bars>, top: bool| {
            let as_ = area_of(bars);
            [0, 1].map(|dir| {
                let need = own.map_or(0.0, |d| if top { d.top[dir] } else { d.bottom[dir] });
                let comp = own.map_or(0.0, |d| d.as_compression[if top { 0 } else { 1 }][dir]);
                let d = depth(cover, inner(dir));
                if comp > 0.0 {
                    let dc = h - depth(other_cover, inner(dir));
                    Section::beam(1.0, h, as_.max(need), d, comp, dc, n, fr)
                } else {
                    Section::new(h, d, as_.max(need), n, fr)
                }
            })
        };
        if h <= 0.0 || db < 0.0 {
            return Err(Error::Invalid(format!(
                "cracking: area {} has no thickness for its bars",
                a.id
            )));
        }
        out.push(Element::Floor {
            area: i,
            bottom: make(
                settings.cover_bottom,
                settings.cover_top,
                &settings.bottom,
                false,
            ),
            top: make(
                settings.cover_top,
                settings.cover_bottom,
                &settings.top,
                true,
            ),
        });
    }
    let mut beams_left_out: Vec<String> = Vec::new();
    if settings.crack_beams {
        for (i, f) in model.frames.iter().enumerate() {
            if f.cracking == Some(false) || f.kind != crate::model::FrameKind::Frame {
                continue;
            }
            let Some(sec) = model.section(&f.section) else {
                continue;
            };
            let Some(mat) = model.material(&f.material) else {
                continue;
            };
            if matches!(
                mat.kind,
                Some(crate::model::MaterialType::Steel) | Some(crate::model::MaterialType::Other)
            ) {
                continue;
            }
            // Horizontal: the line between its joints within the floor angle limit.
            let (Some(a), Some(b)) = (nodes.get(&f.nodes[0]), nodes.get(&f.nodes[1])) else {
                continue;
            };
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let run = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if d[2].abs().atan2(run).to_degrees() > limit + 1e-9 {
                continue;
            }
            if mat.orthotropic.is_some() {
                let tag = format!("{} (orthotropic)", mat.id);
                if !left_out.contains(&tag) {
                    left_out.push(tag);
                }
                continue;
            }
            let (Some(crate::model::MaterialType::Concrete), Some(fc)) = (mat.kind, mat.fc) else {
                if !left_out.contains(&mat.id.to_string()) {
                    left_out.push(mat.id.to_string());
                }
                continue;
            };
            let rect = sec.shape.as_ref().and_then(|s| {
                (s.get("type")?.as_str()? == "rectangle")
                    .then(|| Some((s.get("width")?.as_f64()?, s.get("depth")?.as_f64()?)))?
            });
            // 60 mm in the model's length unit.
            let default_cover = 0.06 / model.units.metres();
            let bars = sec.beam_bars.unwrap_or(BeamBars {
                cover_top: settings.beam_cover_top.unwrap_or(default_cover),
                cover_bottom: settings.beam_cover_bottom.unwrap_or(default_cover),
                top: 0.0,
                bottom: 0.0,
            });
            let Some((b, h)) = rect else {
                if !beams_left_out.contains(&sec.id.to_string()) {
                    beams_left_out.push(sec.id.to_string());
                }
                continue;
            };
            if b <= 0.0 || h <= 0.0 {
                return Err(Error::Invalid(format!(
                    "cracking: section {} has no size",
                    sec.id
                )));
            }
            let fr = mat
                .fr
                .unwrap_or_else(|| 4.0 * (fc * unit / PSI).sqrt() * PSI / unit);
            let n = es / mat.e;
            // A face's bars: with designed beams the design's (the given bars play no part), otherwise the given
            // bars; a face left without bars has BEAM_FACE_RATIO x b h. Tension bars at least the least ratio of
            // the gross section; the other face's bars in compression.
            let face = |a: f64| if a > 0.0 { a } else { BEAM_FACE_RATIO * b * h };
            let (top_as, bottom_as) = match designed_beams {
                Some(d) => {
                    let own = d.get(&f.id);
                    (
                        face(own.map_or(0.0, |x| x.top)),
                        face(own.map_or(0.0, |x| x.bottom)),
                    )
                }
                None => (face(bars.top), face(bars.bottom)),
            };
            let min_as = settings.min_tension_ratio * b * h;
            out.push(Element::Beam {
                frame: i,
                bottom: Section::beam(
                    b,
                    h,
                    bottom_as.max(min_as),
                    h - bars.cover_bottom,
                    top_as,
                    bars.cover_top,
                    n,
                    fr,
                ),
                top: Section::beam(
                    b,
                    h,
                    top_as.max(min_as),
                    h - bars.cover_top,
                    bottom_as,
                    bars.cover_bottom,
                    n,
                    fr,
                ),
            });
        }
    }
    Ok((out, left_out, beams_left_out))
}

/// The model with only load case `case` (as a plain linear case), each cracking element's bending
/// modifiers times its factors (a beam's I33).
fn one_case(model: &Model, case: &LoadCase, elems: &[Element], factors: &[[f64; 2]]) -> Model {
    let mut m = model.clone();
    let mut c = case.clone();
    c.cracked = None;
    m.load_cases = vec![c];
    m.load_combinations.clear();
    m.spectrum_cases.clear();
    m.modal = None;
    m.not_run.clear();
    for (e, f) in elems.iter().zip(factors) {
        match e {
            Element::Floor { area, .. } => {
                let md = &mut m.areas[*area].modifiers;
                md.m11 *= f[0];
                md.m22 *= f[1];
                md.m12 *= (f[0] + f[1]) / 2.0;
            }
            Element::Beam { frame, .. } => m.frames[*frame].modifiers.I33 *= f[0],
        }
    }
    m
}

/// Largest vertical displacement of any joint.
fn largest_uz(r: &CaseResults) -> f64 {
    r.displacements
        .iter()
        .map(|d| d.values.uz.abs())
        .fold(0.0, f64::max)
}

/// A solved cracked case: its last analysis's results, the factors that analysis used, the number of
/// analyses, whether it converged, and (by story) each story's analyses until it settled.
type Solved = (
    CaseResults,
    Vec<[f64; 2]>,
    usize,
    bool,
    Vec<(String, Option<usize>)>,
    Option<(usize, f64, Id)>,
);

/// The story of each cracking element (by story convergence): the story whose level lies nearest the
/// element's mean height; without stories, its height to the millimetre. Returns the stories' names and
/// each element's index into them.
fn story_groups(model: &Model, elems: &[Element]) -> (Vec<String>, Vec<usize>) {
    let z: HashMap<&Id, f64> = model.nodes.iter().map(|n| (&n.id, n.z)).collect();
    let mut names: Vec<String> = Vec::new();
    let mut of = Vec::with_capacity(elems.len());
    for e in elems {
        let zs: Vec<f64> = e
            .nodes(model)
            .iter()
            .filter_map(|n| z.get(n).copied())
            .collect();
        let zm = zs.iter().sum::<f64>() / zs.len().max(1) as f64;
        let name = model
            .stories
            .iter()
            .min_by(|p, q| (p.z - zm).abs().total_cmp(&(q.z - zm).abs()))
            .map(|st| st.id.to_string())
            .unwrap_or_else(|| format!("z = {:.3}", zm));
        let k = match names.iter().position(|x| *x == name) {
            Some(k) => k,
            None => {
                names.push(name);
                names.len() - 1
            }
        };
        of.push(k);
    }
    (names, of)
}

/// Solves one cracked case.
fn solve_case(
    model: &Model,
    case: &LoadCase,
    opts: &CrackedCase,
    elems: &[Element],
) -> Result<Solved, Error> {
    // Floor elements by their shell element's id, beams by their frame element's (the two may share ids).
    let index: HashMap<&Id, usize> = elems
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Element::Floor { .. }))
        .map(|(k, e)| (e.id(model), k))
        .collect();
    let beam_index: HashMap<&Id, usize> = elems
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Element::Beam { .. }))
        .map(|(k, e)| (e.id(model), k))
        .collect();
    // One group (the whole model) or one per story; a group's measure is its largest vertical
    // displacement (whole model), or the spread of vertical displacement over its floors' joints (a
    // story: its floors' own sag, free of the shortening of the columns and walls below).
    let (names, group) = if opts.by_story {
        story_groups(model, elems)
    } else {
        (vec![String::new()], vec![0; elems.len()])
    };
    let mut group_nodes: Vec<HashSet<&Id>> = vec![HashSet::new(); names.len()];
    for (e, &g) in elems.iter().zip(&group) {
        group_nodes[g].extend(e.nodes(model).iter());
    }
    let measure = |r: &CaseResults| -> Vec<f64> {
        if !opts.by_story {
            return vec![largest_uz(r)];
        }
        let mut lo = vec![f64::INFINITY; names.len()];
        let mut hi = vec![f64::NEG_INFINITY; names.len()];
        for d in &r.displacements {
            for (g, nodes) in group_nodes.iter().enumerate() {
                if nodes.contains(&d.node) {
                    lo[g] = lo[g].min(d.values.uz);
                    hi[g] = hi[g].max(d.values.uz);
                }
            }
        }
        lo.iter()
            .zip(&hi)
            .map(|(l, h)| if h >= l { h - l } else { 0.0 })
            .collect()
    };
    // Each element's factors after an analysis: part of the way to the values from its moments (`keep`:
    // elements whose factors stay as they are).
    let tri_quads = model
        .cracking
        .as_ref()
        .is_some_and(|c| c.triangles_as_quads);
    // Once cracked, stays cracked: each direction's most cracked value so far (1: not cracked yet).
    let lowest = std::cell::RefCell::new(vec![[1.0f64; 2]; elems.len()]);
    let next_factors = |r: &CaseResults, factors: &[[f64; 2]], keep: &dyn Fn(usize) -> bool| {
        let mut next = factors.to_vec();
        let mut lowest = lowest.borrow_mut();
        // Each factor moves part of the way to its target.
        let mut step = |e: usize, t: [f64; 2]| {
            for dir in 0..2 {
                // A direction that has cracked never goes back to a stiffer value than its most cracked one: the
                // targets only go down, so the factors settle (no cycle between two states).
                let target = if opts.stay_cracked {
                    lowest[e][dir] = lowest[e][dir].min(t[dir]);
                    lowest[e][dir]
                } else {
                    t[dir]
                };
                next[e][dir] += STEP * (target - next[e][dir]);
            }
        };
        for sh in &r.shells {
            let Some(&e) = index.get(&sh.element) else {
                continue;
            };
            if keep(e) {
                continue;
            }
            let Element::Floor { bottom, top, .. } = &elems[e] else {
                continue;
            };
            // A triangle as a 4-node element with its third corner repeated (`triangles_as_quads`): that
            // corner counts twice in the average.
            let w: Vec<f64> = (0..sh.corners.len())
                .map(|k| {
                    if tri_quads && sh.corners.len() == 3 && k == 2 {
                        2.0
                    } else {
                        1.0
                    }
                })
                .collect();
            let n: f64 = w.iter().sum::<f64>().max(1.0);
            let avg = |f: fn(&crate::results::ShellCorner) -> f64| {
                sh.corners
                    .iter()
                    .zip(&w)
                    .map(|(c, w)| w * f(c))
                    .sum::<f64>()
                    / n
            };
            let t = floor_factors(
                bottom,
                top,
                [avg(|c| c.M11), avg(|c| c.M22)],
                [avg(|c| c.F11), avg(|c| c.F22)],
            );
            step(e, t);
        }
        // A beam: M3 at the middle of its clear length (an element partly inside an end offset with output
        // stations: at its own middle, `beam_points`); a positive M3 puts its bottom (-2) face in tension. A
        // piece wholly inside its end offsets has no clear length and keeps its stiffness.
        for fr in &r.frames {
            let Some(&e) = beam_index.get(&fr.element) else {
                continue;
            };
            if keep(e) || no_clear_length(fr) {
                continue;
            }
            let Element::Beam {
                frame, bottom, top, ..
            } = &elems[e]
            else {
                continue;
            };
            let x = beam_points(fr.length, fr.offsets, model.frames[*frame].output_stations).1;
            let forces = fr.forces_at(x);
            let m3 = forces[5];
            let t = if m3 >= 0.0 { bottom } else { top }.factor_axial(m3, forces[0]);
            step(e, [t, t]);
        }
        next
    };
    // After the last analysis: how many floor elements would still change by the tolerance or more, and the
    // largest change with its element (for the note of a case that did not converge).
    let still_moving = |r: &CaseResults, factors: &[[f64; 2]]| -> (usize, f64, Id) {
        let next = next_factors(r, factors, &|_| false);
        let mut n = 0;
        let mut worst = (0.0f64, 0usize);
        for (e, (a, b)) in next.iter().zip(factors).enumerate() {
            let d = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
            if d >= opts.tolerance {
                n += 1;
            }
            if d > worst.0 {
                worst = (d, e);
            }
        }
        (n, worst.0, elems[worst.1].id(model).clone())
    };
    // The analyses differ only in the floors' stiffness values: their equation order is made once.
    let _orders = crate::dof::reuse_orders();
    let mut factors = vec![[1.0, 1.0]; elems.len()];
    let mut previous: Option<Vec<f64>> = None;
    let mut previous_uz: Option<Vec<f64>> = None;
    let mut settled: Vec<Option<usize>> = vec![None; names.len()];
    let max = opts.max_iterations.max(1);
    for k in 1..=max {
        let m = one_case(model, case, elems, &factors);
        let mut got = None;
        crate::analysis::analyze_each(&m, &mut |c| {
            if c.id == case.id {
                got = Some(c);
            }
            Ok(())
        })?;
        let r = got.ok_or_else(|| {
            Error::Invalid(format!(
                "cracked case {}: the analysis gave no results",
                case.id
            ))
        })?;
        // Strict convergence: no floor element's factor would change by `tolerance` or more after this
        // analysis (factors have no units: an absolute change), and no joint's vertical displacement changed
        // by more than the tolerance times the largest vertical displacement since the analysis before.
        if opts.strict {
            let next = next_factors(&r, &factors, &|_| false);
            let change = next
                .iter()
                .zip(&factors)
                .flat_map(|(a, b)| [(a[0] - b[0]).abs(), (a[1] - b[1]).abs()])
                .fold(0.0, f64::max);
            let uz: Vec<f64> = r.displacements.iter().map(|d| d.values.uz).collect();
            let joints = previous_uz.as_ref().is_some_and(|p| {
                let largest = uz.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let change = uz
                    .iter()
                    .zip(p)
                    .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
                change <= opts.tolerance * largest
            });
            let converged = change < opts.tolerance && joints;
            if converged || k == max {
                let moving = (!converged).then(|| still_moving(&r, &factors));
                return Ok((r, factors, k, converged, Vec::new(), moving));
            }
            previous_uz = Some(uz);
            factors = next;
            continue;
        }
        let d = measure(&r);
        if let Some(p) = &previous {
            for g in 0..names.len() {
                if settled[g].is_none() {
                    let ok = if p[g] == 0.0 {
                        d[g] == 0.0
                    } else {
                        (d[g] - p[g]).abs() < opts.tolerance * p[g]
                    };
                    if ok {
                        settled[g] = Some(k);
                    }
                }
            }
        }
        let converged = settled.iter().all(Option::is_some);
        if converged || k == max {
            let stories = if opts.by_story {
                names.iter().cloned().zip(settled.iter().copied()).collect()
            } else {
                Vec::new()
            };
            let moving = (!converged).then(|| still_moving(&r, &factors));
            return Ok((r, factors, k, converged, stories, moving));
        }
        previous = Some(d);
        // A settled story's factors stay as they are.
        factors = next_factors(&r, &factors, &|e| settled[group[e]].is_some());
    }
    unreachable!("the loop returns at its last analysis")
}

/// True when the model has a cracked load case that runs.
pub fn has_cracked(model: &Model) -> bool {
    model
        .load_cases
        .iter()
        .any(|c| c.cracked.is_some() && !model.not_run.contains(&c.id))
}

/// Combinations that use a cracked case, directly or through other combinations.
fn cracked_combos<'a>(model: &'a Model, cracked: &HashSet<&Id>) -> Vec<&'a LoadCombination> {
    let mut uses: HashSet<&Id> = HashSet::new();
    loop {
        let before = uses.len();
        for c in &model.load_combinations {
            if uses.contains(&c.id) {
                continue;
            }
            let hit = c.items.iter().any(|i| {
                i.case.as_ref().is_some_and(|id| cracked.contains(id))
                    || i.combo.as_ref().is_some_and(|id| uses.contains(id))
            });
            if hit {
                uses.insert(&c.id);
            }
        }
        if uses.len() == before {
            break;
        }
    }
    model
        .load_combinations
        .iter()
        .filter(|c| uses.contains(&c.id))
        .collect()
}

/// The id of the empty case the run of the other cases gets when only cracked cases run.
const CRACKED_ONLY: &str = "~cracked-only";

/// The model of the run of the other cases of a model with cracked cases (`model` with its patterns
/// written into the cases; `cases`: its cracked cases): the cracked cases solved apart (`run_apart`: left
/// out, with the combinations using them, but not named in the run's note), the beam design's live part cases left out, and, when nothing else runs,
/// an empty case of its own (`CRACKED_ONLY`) for its notes, mesh and set-up, whose results are not handed on.
fn others_run(model: &Model, cases: &[&LoadCase]) -> Model {
    let mut rest = model.clone();
    // The live part cases are the beam design's alone.
    rest.load_cases.retain(|c| !is_live_part(&c.id));
    // Solved apart: left out of this run without a note (they get their results there).
    for c in cases {
        rest.run_apart.push(c.id.clone());
    }
    let off: HashSet<&Id> = rest.not_run.iter().chain(&rest.run_apart).collect();
    let others = rest.load_cases.iter().any(|c| !off.contains(&c.id))
        || rest.spectrum_cases.iter().any(|c| !off.contains(&c.id))
        || rest.modal.as_ref().is_some_and(|m| !off.contains(&m.id));
    if !others {
        rest.load_cases.push(LoadCase {
            id: Id(CRACKED_ONLY.to_string()),
            ..Default::default()
        });
    }
    rest
}

/// Makes one kind of results of a model's cases again from what its run stored
/// ([`crate::analysis::replay`]). A model with cracked cases replays the run of its other cases, which come
/// first in the run's order: a cracked case's results, and those of the combinations using it, are all
/// made at the run (with its cracked stiffness) and never replayed.
pub fn replay(
    model: &Model,
    replay: crate::later::Replay,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    if !has_cracked(model) {
        return crate::analysis::replay(model, replay, out);
    }
    let expanded = model.with_patterns()?;
    let model = &*expanded;
    let cases: Vec<&LoadCase> = model
        .load_cases
        .iter()
        .filter(|c| c.cracked.is_some() && !model.not_run.contains(&c.id))
        .collect();
    let rest = others_run(model, &cases);
    crate::analysis::replay(&rest, replay, &mut |c| {
        if c.id.0 == CRACKED_ONLY {
            Ok(())
        } else {
            out(c)
        }
    })
}

/// The analysis of a model with cracked cases (see the module notes); the same as
/// [`crate::analysis::analyze_each`] when it has none. The other cases are analysed as usual, with the
/// cracked cases and the combinations using them set not to run; each cracked case is then solved, and
/// the combinations using it are worked out from their parts' results (Linear Add only).
pub fn analyze_each(
    model: &Model,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    if !has_cracked(model) {
        return crate::analysis::analyze_each(model, out);
    }
    // The patterns written into the cases (with the beam design's live part cases, see `live_part_cases`).
    let expanded = model.with_patterns()?;
    let model = &*expanded;
    let settings = model.cracking.clone().ok_or_else(|| {
        Error::Invalid(
            "a cracked load case needs the model's cracking settings (`cracking`: covers and bar size)"
                .into(),
        )
    })?;
    let cases: Vec<&LoadCase> = model
        .load_cases
        .iter()
        .filter(|c| c.cracked.is_some() && !model.not_run.contains(&c.id))
        .collect();
    let cracked: HashSet<&Id> = cases.iter().map(|c| &c.id).collect();
    let combos = cracked_combos(model, &cracked);
    for c in &combos {
        if c.kind != ComboType::LinearAdd {
            return Err(Error::Invalid(format!(
                "combination {}: a combination using a cracked case must be Linear Add",
                c.id
            )));
        }
    }
    // Results the combinations need, kept from the run of the other cases.
    let mut needed: HashSet<Id> = HashSet::new();
    for c in &combos {
        for i in &c.items {
            if let Some(id) = i.case.as_ref().or(i.combo.as_ref()) {
                needed.insert(id.clone());
            }
        }
    }
    let mut kept: HashMap<Id, CaseResults> = HashMap::new();
    let rest = others_run(model, &cases);
    let empty = Id(CRACKED_ONLY.to_string());
    let mut results = crate::analysis::analyze_each(&rest, &mut |c| {
        if c.id == empty {
            return Ok(());
        }
        if c.step.is_none() && needed.contains(&c.id) {
            kept.insert(c.id.clone(), c.clone());
        }
        out(c)
    })?;
    // Rigid vertical elements: the cracked cases and their slab design on a model whose columns, braces and
    // walls do not shorten (the other cases ran as modelled).
    let stiffened;
    let model = if settings.rigid_vertical {
        stiffened = rigid_vertical(model);
        &stiffened
    } else {
        model
    };
    // Designed bars: the slab design of the floors first (its own analysis of the design combinations).
    let (designed, designed_beams) = match &settings.designed {
        Some(d) => {
            let (floors, _, _) = elements(model, &settings, None, None)?;
            let (steel, beams) = design_floors(model, &settings, d, &floors)?;
            let combos = d
                .combos
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            results.notes.push(format!(
                "Cracked cases: floor bars from the slab design ({} floor elements, combinations {combos})",
                steel.len(),
            ));
            if !beams.is_empty() {
                results.notes.push(format!(
                    "Cracked cases: beam bars from the beam design at the middle of each beam element's clear part, or at the output station nearest the middle of an element partly inside an end offset when its frame has output stations ({} beam elements, combinations {combos}; pattern live load factor {})",
                    beams.len(),
                    d.pattern_live_factor,
                ));
                let failed: Vec<String> = beams
                    .iter()
                    .filter_map(|b| b.failed.as_ref().map(|w| format!("{} ({w})", b.element)))
                    .collect();
                if !failed.is_empty() {
                    results.notes.push(format!(
                        "Warning: cracked cases: {} beam element{} cannot carry the forces of every design combination (bars from the others; a face left without bars cracks with {} x b x h): {}{}",
                        failed.len(),
                        if failed.len() == 1 { "" } else { "s" },
                        BEAM_FACE_RATIO,
                        failed.iter().take(20).cloned().collect::<Vec<_>>().join(", "),
                        if failed.len() > 20 {
                            format!(" and {} more", failed.len() - 20)
                        } else {
                            String::new()
                        }
                    ));
                }
            }
            results.slab_design = steel.clone();
            results.beam_design = beams.clone();
            (
                Some(
                    steel
                        .into_iter()
                        .map(|s| (s.element.clone(), s))
                        .collect::<HashMap<_, _>>(),
                ),
                Some(
                    beams
                        .into_iter()
                        .map(|b| (b.element.clone(), b))
                        .collect::<HashMap<_, _>>(),
                ),
            )
        }
        None => (None, None),
    };
    let (elems, left_out, beams_left_out) =
        elements(model, &settings, designed.as_ref(), designed_beams.as_ref())?;
    if elems.is_empty() {
        return Err(Error::Invalid(format!(
            "cracked cases: no floor or beam can crack (cracking needs horizontal concrete shell floors, or with crack_beams horizontal rectangular concrete beams, whose material has type concrete and f'c){}",
            if left_out.is_empty() {
                String::new()
            } else {
                format!("; materials without them: {}", left_out.join(", "))
            }
        )));
    }
    if !left_out.is_empty() {
        results.notes.push(format!(
            "Warning: floors{} of material {} keep their full stiffness in cracked cases (no concrete type or no f'c; orthotropic materials do not crack)",
            if settings.crack_beams { " and beams" } else { "" },
            left_out.join(", ")
        ));
    }
    if !beams_left_out.is_empty() {
        results.notes.push(format!(
            "Warning: beams of section {} keep their full stiffness in cracked cases (not a rectangle)",
            beams_left_out.join(", ")
        ));
    }
    // The factors need each analysis's shell forces, and results worked out later from displacements
    // would use the uncracked stiffness: a cracked case's results are all made at the run.
    let at_run = crate::later::at_run();
    crate::later::reset_at_run();
    let solved = solve_all(
        model,
        &cases,
        &elems,
        &settings,
        &needed,
        &mut kept,
        &mut results,
        out,
    );
    crate::later::set_at_run(&at_run);
    solved?;
    // Combinations using cracked cases, each after the combinations it uses (model order otherwise).
    let mut done: HashSet<Id> = HashSet::new();
    while done.len() < combos.len() {
        let before = done.len();
        for c in &combos {
            if done.contains(&c.id) {
                continue;
            }
            let ready = c.items.iter().all(|i| match (&i.case, &i.combo) {
                (_, Some(id)) => !combos.iter().any(|x| &x.id == id) || done.contains(id),
                _ => true,
            });
            if !ready {
                continue;
            }
            let r = linear_add(c, &kept)?;
            kept.insert(c.id.clone(), r.clone());
            done.insert(c.id.clone());
            out(r)?;
        }
        if done.len() == before {
            return Err(Error::Invalid(
                "combinations using cracked cases refer to each other in a loop".into(),
            ));
        }
    }
    Ok(results)
}

static SIDE_BY_SIDE: AtomicUsize = AtomicUsize::new(0);

/// Gives how many cracked cases are solved side by side (`None`: as many as the memory allows). Results do
/// not depend on it.
pub fn set_side_by_side(cases: Option<usize>) {
    SIDE_BY_SIDE.store(cases.unwrap_or(0), Ordering::Relaxed);
}

/// How many cracked cases to solve side by side, and the free memory each plans with (`None`: the whole,
/// one at a time). Each case is its own analyses (its own stiffness and factorization; one case's one-thread
/// phases leave cores to the others): as many as fit in what may be used of the free memory with all threads
/// each (the estimate errs on the large side: each gets its share of the threads), at most one per thread and
/// one per case. Unknown free memory, one thread, or one case that would not fit with all threads: one at a
/// time, as planned by the analysis itself.
fn side_by_side(model: &Model, cases: &[&LoadCase], elems: &[Element]) -> (usize, Option<u64>) {
    let threads = crate::parallel::threads();
    let given = SIDE_BY_SIDE.load(Ordering::Relaxed);
    if cases.len() < 2 || threads < 2 || given == 1 {
        return (1, None);
    }
    let Some(free) = crate::memory::available() else {
        return (if given > 0 { given.min(cases.len()) } else { 1 }, None);
    };
    let ones = vec![[1.0, 1.0]; elems.len()];
    let Ok(e) = crate::analysis::estimate(&one_case(model, cases[0], elems, &ones)) else {
        return (1, None);
    };
    if e.plan != e.fastest && given == 0 {
        return (1, None);
    }
    let each = e.need.total().max(1);
    let n = if given > 0 {
        given
    } else {
        (crate::memory::usable(free) / each) as usize
    }
    .min(cases.len())
    .min(threads)
    .max(1);
    if n == 1 {
        return (1, None);
    }
    let share = crate::memory::usable(free) / n as u64;
    (n, Some(crate::memory::free_for_usable(share)))
}

/// A cracked case's options: its own, with convergence by story or strict and once cracked stays cracked
/// from the cracking settings. Strict wins over by story.
fn options_of(case: &LoadCase, settings: &Cracking) -> CrackedCase {
    let mut opts = case.cracked.unwrap_or(CrackedCase {
        tolerance: default_tolerance(),
        max_iterations: default_max_iterations(),
        by_story: false,
        strict: false,
        stay_cracked: false,
    });
    opts.by_story |= settings.by_story;
    opts.strict |= settings.strict;
    opts.stay_cracked |= settings.stay_cracked;
    if opts.strict {
        opts.by_story = false;
    }
    opts
}

/// Solves the cases on `n` threads, each case planning with `share` of free memory and using its share of
/// the solver's threads, and hands each one's
/// result to `done` in the cases' order (a case is started only while it is fewer than `n` places ahead of
/// the next to hand on, so that few finished results wait). Stops starting cases at the first error handed on.
fn solve_together(
    model: &Model,
    cases: &[&LoadCase],
    opts: &[CrackedCase],
    elems: &[Element],
    n: usize,
    share: Option<u64>,
    done: &mut dyn FnMut(usize, Solved) -> Result<(), Error>,
) -> Result<(), Error> {
    struct Window {
        next: usize,
        handed: usize,
        stop: bool,
    }
    let window = Mutex::new(Window {
        next: 0,
        handed: 0,
        stop: false,
    });
    let wake = Condvar::new();
    let lock = || window.lock().unwrap_or_else(|e| e.into_inner());
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel::<(usize, Result<Solved, Error>)>();
        // Each case gets its share of the threads: all of them each oversubscribes the cores (measured a
        // little slower, with more CPU time).
        let each = crate::parallel::threads().div_ceil(n);
        for _ in 0..n {
            let tx = tx.clone();
            let (window, wake) = (&window, &wake);
            s.spawn(move || {
                let _share = share.map(crate::memory::share_free);
                let _threads = crate::parallel::share_threads(each);
                loop {
                    let i = {
                        let mut w = window.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if w.stop || w.next >= cases.len() {
                                return;
                            }
                            if w.next < w.handed + n {
                                break;
                            }
                            w = wake.wait(w).unwrap_or_else(|e| e.into_inner());
                        }
                        w.next += 1;
                        w.next - 1
                    };
                    let r = solve_case(model, cases[i], &opts[i], elems);
                    if tx.send((i, r)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        let mut waiting: BTreeMap<usize, Result<Solved, Error>> = BTreeMap::new();
        let mut next = 0;
        let mut outcome = Ok(());
        'all: for (i, r) in rx.iter() {
            waiting.insert(i, r);
            while let Some(r) = waiting.remove(&next) {
                let handed = r.and_then(|solved| done(next, solved));
                next += 1;
                lock().handed = next;
                wake.notify_all();
                if let Err(e) = handed {
                    outcome = Err(e);
                    break 'all;
                }
            }
        }
        lock().stop = true;
        wake.notify_all();
        outcome
    })
}

/// Solves each cracked case and hands its results on (in the cases' order, also when several are solved
/// side by side).
#[allow(clippy::too_many_arguments)]
fn solve_all(
    model: &Model,
    cases: &[&LoadCase],
    elems: &[Element],
    settings: &Cracking,
    needed: &HashSet<Id>,
    kept: &mut HashMap<Id, CaseResults>,
    results: &mut Results,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    let opts: Vec<CrackedCase> = cases.iter().map(|c| options_of(c, settings)).collect();
    let (n, share) = side_by_side(model, cases, elems);
    if n > 1 {
        results.notes.push(format!(
            "Cracked cases: {n} solved side by side{}",
            share.map_or(String::new(), |s| format!(
                " (memory: each planned with {:.1} GB free)",
                s as f64 / (1u64 << 30) as f64
            ))
        ));
        return solve_together(model, cases, &opts, elems, n, share, &mut |i, solved| {
            hand_on(
                model, cases[i], &opts[i], elems, solved, needed, kept, results, out,
            )
        });
    }
    for (case, opts) in cases.iter().zip(&opts) {
        let solved = solve_case(model, case, opts, elems)?;
        hand_on(model, case, opts, elems, solved, needed, kept, results, out)?;
    }
    Ok(())
}

/// A solved cracked case: its factors and its note, kept for the combinations that use it, handed on.
#[allow(clippy::too_many_arguments)]
fn hand_on(
    model: &Model,
    case: &LoadCase,
    opts: &CrackedCase,
    elems: &[Element],
    solved: Solved,
    needed: &HashSet<Id>,
    kept: &mut HashMap<Id, CaseResults>,
    results: &mut Results,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    {
        let (mut r, factors, n, converged, stories, moving) = solved;
        for (e, f) in elems.iter().zip(&factors) {
            match e {
                Element::Floor { .. } => r.cracked.push(CrackedFactors {
                    element: e.id(model).clone(),
                    m11: f[0],
                    m22: f[1],
                }),
                Element::Beam { .. } => r.cracked_beams.push(CrackedBeam {
                    element: e.id(model).clone(),
                    i33: f[0],
                }),
            }
        }
        let by_story = if opts.strict {
            " (strict: no floor or beam element's factor changing by the tolerance or more, and no joint's \
             vertical displacement changing by more than the tolerance of the largest)"
                .to_string()
        } else if stories.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = stories
                .iter()
                .map(|(name, k)| match k {
                    Some(k) => format!("{name} {k}"),
                    None => format!("{name} not settled"),
                })
                .collect();
            format!(
                " (by story, analyses until each settled: {})",
                list.join(", ")
            )
        };
        let by_story = if opts.stay_cracked {
            format!("{by_story}; once cracked, stays cracked")
        } else {
            by_story
        };
        // A case that did not converge: the floor and beam elements still changing.
        let moving = moving.map_or(String::new(), |(count, largest, element)| {
            format!("; {count} elements still changing by the tolerance or more (the largest change {largest:.3}, element {element})")
        });
        results.notes.push(if converged {
            format!(
                "Cracked case {}: converged after {n} analyses{by_story}",
                case.id
            )
        } else {
            format!(
                "Warning: cracked case {} did not converge in {n} analyses (tolerance {}): its results are \
                 those of the last analysis{by_story}{moving}",
                case.id, opts.tolerance
            )
        });
        if needed.contains(&case.id) {
            kept.insert(case.id.clone(), r.clone());
        }
        out(r)?;
    }
    Ok(())
}

/// A Linear Add combination worked out from its parts' results.
fn linear_add(c: &LoadCombination, kept: &HashMap<Id, CaseResults>) -> Result<CaseResults, Error> {
    let mut sum: Option<(CaseResults, Vec<f64>)> = None;
    for item in &c.items {
        let id = item.case.as_ref().or(item.combo.as_ref()).ok_or_else(|| {
            Error::Invalid(format!("combination {}: an item names nothing", c.id))
        })?;
        let r = kept.get(id).ok_or_else(|| {
            Error::Invalid(format!(
                "combination {}: {} has no single set of results to add",
                c.id, id
            ))
        })?;
        let v = crate::combine::values(r);
        match &mut sum {
            None => {
                let s = v.iter().map(|x| x * item.scale).collect();
                sum = Some((crate::combine::envelope_template(r), s));
            }
            Some((_, s)) => {
                if s.len() != v.len() {
                    return Err(Error::Invalid(format!(
                        "combination {}: its parts' results do not line up (frame stations differ)",
                        c.id
                    )));
                }
                for (a, b) in s.iter_mut().zip(&v) {
                    *a += b * item.scale;
                }
            }
        }
    }
    let (template, s) =
        sum.ok_or_else(|| Error::Invalid(format!("combination {}: it has no items", c.id)))?;
    let mut r = crate::combine::with_values(&template, &s);
    r.id = c.id.clone();
    r.combination = Some(ComboType::LinearAdd);
    r.step = None;
    r.cracked.clear();
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 in slab, f'c 4000 psi (Ec = 57,000 sqrt(f'c)), bottom bars 0.31 in^2 at 12 in, d = 6.875 in
    /// (probe p1 of the study).
    fn p1() -> Section {
        let fc: f64 = 4000.0;
        let n = 29.0e6 / (57000.0 * fc.sqrt());
        Section::new(8.0, 6.875, 0.31 / 12.0, n, 4.0 * fc.sqrt())
    }

    #[test]
    fn beam_points_of_elements_partly_inside_an_end_offset() {
        // No spacing, or no offset: the clear part's middle for both.
        assert_eq!(beam_points(24.0, [12.0, 0.0], None), (18.0, 18.0));
        assert_eq!(
            beam_points(24.0, [0.0, 0.0], Some(OutputStations::MaxSpacing(10.0))),
            (12.0, 12.0)
        );
        // Probe g3b, S1-1: stations 12 and 24; the element's middle is the station at 12.
        assert_eq!(
            beam_points(24.0, [12.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (12.0, 12.0)
        );
        // g3d, S2b-1 (offset 6): stations 6, 15, 24: bars at 15, moment at 12; S2c-1 (offset 18): stations 18
        // and 24: bars at 18, moment at 12, inside the offset.
        assert_eq!(
            beam_points(24.0, [6.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (15.0, 12.0)
        );
        assert_eq!(
            beam_points(24.0, [18.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (18.0, 12.0)
        );
        // g3e, S2b-1 at 5: stations 6, 10.5, 15, 19.5, 24: bars at 10.5.
        let (x, m) = beam_points(24.0, [6.0, 0.0], Some(OutputStations::MaxSpacing(5.0)));
        assert!((x - 10.5).abs() < 1e-12 && m == 12.0);
        // The same at end j (an element drawn the other way).
        let (x, m) = beam_points(24.0, [0.0, 6.0], Some(OutputStations::MaxSpacing(5.0)));
        assert!((x - 13.5).abs() < 1e-12 && m == 12.0);
        // Two stations equally near the middle (offsets 3 and 3 at spacing 6: stations 3, 9, 15, 21): the clear
        // part's middle for both.
        assert_eq!(
            beam_points(24.0, [3.0, 3.0], Some(OutputStations::MaxSpacing(6.0))),
            (12.0, 12.0)
        );
        // A clear part shorter than the spacing: its two ends are the stations.
        assert_eq!(
            beam_points(24.0, [20.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (20.0, 12.0)
        );
        // At least 4 stations: S2b-1's clear part 6..24 gives 6, 12, 18, 24: the element's middle is one.
        assert_eq!(
            beam_points(24.0, [6.0, 0.0], Some(OutputStations::MinNumber(4))),
            (12.0, 12.0)
        );
    }

    #[test]
    fn output_stations_divide_the_clear_part() {
        let s = OutputStations::MaxSpacing(5.0).stations(6.0, 24.0);
        assert_eq!(s.len(), 5);
        assert!((s[1] - 10.5).abs() < 1e-12 && s[4] == 24.0);
        assert_eq!(
            OutputStations::MaxSpacing(12.0).stations(0.0, 24.0),
            [0.0, 12.0, 24.0]
        );
        assert_eq!(
            OutputStations::MaxSpacing(30.0).stations(0.0, 24.0),
            [0.0, 24.0]
        );
        assert_eq!(
            OutputStations::MinNumber(3).stations(0.0, 24.0),
            [0.0, 12.0, 24.0]
        );
        assert_eq!(
            OutputStations::MinNumber(1).stations(0.0, 24.0),
            [0.0, 24.0]
        );
    }

    #[test]
    fn section_values_of_the_strip_probe() {
        let s = p1();
        assert!((s.icr / s.ig - 0.167082).abs() < 1e-6, "{}", s.icr / s.ig);
        assert!((s.iut / s.ig - 1.03447).abs() < 1e-5, "{}", s.iut / s.ig);
        assert!((s.mcr - 2836.84).abs() < 0.01, "{}", s.mcr);
    }

    #[test]
    fn in_plane_force_moves_the_cracking_check_not_the_value() {
        let s = p1();
        let m = 2.0 * s.mcr;
        // Compression large enough keeps it uncracked; the value otherwise follows the moment alone.
        assert_eq!(s.factor_with(m, -1.5 * s.mcr), 1.0);
        assert_eq!(s.factor_with(m, -0.5 * s.mcr), s.factor(m));
        // Tension cracks it below Mcr: zeta = 1 - (Mcr/M)² < 0, and 1/Ie comes out negative here (probe p14),
        // so the section takes the lowest factor.
        assert_eq!(s.factor_with(0.9 * s.mcr, 0.2 * s.mcr), MIN_FACTOR);
        // Just below Mcr, 1/Ie stays positive with Ie above I_ut: cut to 1.
        assert_eq!(s.factor_with(0.999 * s.mcr, 0.01 * s.mcr), 1.0);
        // No moment at all, cracked by tension alone: the lowest factor.
        assert_eq!(s.factor_with(0.0, 1.5 * s.mcr), MIN_FACTOR);
    }

    #[test]
    fn beam_section_counts_both_bar_layers() {
        // A 12 x 24 in beam, f'c 4000 psi (fr = 4 sqrt(f'c), n = 29e6 / 57000 sqrt(4000)), 0.5184 in2 at 21.8125 in
        // and 0.33 in2 at 2.1875 in: Icr and (1/Icr - 1/Iut) Mcr^2 fitted to the stored beam factors (lb, in).
        let n = 29.0e6 / 3604996.5325919525;
        let fr = 4.0 * 4000f64.sqrt();
        let s = Section::beam(12.0, 24.0, 0.5184, 21.8125, 0.33, 2.1875, n, fr);
        assert!((s.icr - 1573.98).abs() < 0.02, "{}", s.icr);
        let slope = (1.0 / s.icr - 1.0 / s.iut) * s.mcr * s.mcr;
        assert!((slope / 5.25306e7 - 1.0).abs() < 1e-5, "{slope}");
        // Without compression bars the cracked section is the plain one (n As only).
        let plain = Section::beam(12.0, 24.0, 0.5184, 21.8125, 0.0, 2.1875, n, fr);
        let r = 0.5184 / (12.0 * 21.8125);
        let k = ((2.0 * n * r + (n * r).powi(2)).sqrt() - n * r) * 21.8125;
        let icr = 12.0 * k.powi(3) / 3.0 + n * 0.5184 * (21.8125 - k).powi(2);
        assert!((plain.icr - icr).abs() < 1e-9 * icr);
    }

    #[test]
    fn in_plane_force_counts_on_the_transformed_section() {
        // The in-plane force's moment equivalent is I_ut / (y_t A_ut), not the gross section's h / 6: the
        // bars move the centroid toward the tension face and add area.
        let s = p1();
        let fc: f64 = 4000.0;
        let n = 29.0e6 / (57000.0 * fc.sqrt());
        let (h, d, as_) = (8.0, 6.875, 0.31 / 12.0);
        let area = h + (n - 1.0) * as_;
        let y = (h * h / 2.0 + (n - 1.0) * as_ * d) / area;
        assert!((s.n_lever - s.iut / ((h - y) * area)).abs() < 1e-12);
        assert!((s.n_lever / (h / 6.0) - 1.0).abs() > 1e-3, "{}", s.n_lever);
        // A moment 2% above Mcr with compression between the two terms: the gross term would leave it
        // uncracked, the transformed one cracks it (the decision the reference makes).
        let m = 1.02 * s.mcr;
        let c = 0.02 * s.mcr / (0.5 * (s.n_lever + h / 6.0));
        let (gross, transformed) = (-c * h / 6.0, -c * s.n_lever);
        assert_eq!(s.factor_with(m, gross.min(transformed)), 1.0);
        assert!(s.factor_with(m, gross.max(transformed)) <= 1.0);
        assert_ne!(
            m + gross.min(transformed) > s.mcr,
            m + gross.max(transformed) > s.mcr
        );
    }

    #[test]
    fn factor_below_at_and_above_cracking() {
        let s = p1();
        assert_eq!(s.factor(2828.7), 1.0);
        // Just above Mcr the law gives more than 1 (I_ut > I_g): cut to 1.
        assert_eq!(s.factor(2841.5), 1.0);
        // Probe p1, mid-span element under D + SDL + L, iteration lag removed.
        let t = s.factor(13571.8);
        let c = 0.7f64.powi(17);
        assert!(((t + c * (1.0 - t)) - 0.175358).abs() < 1e-6, "{t}");
        assert_eq!(s.factor(-13571.8), t);
    }
}
