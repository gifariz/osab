use crate::model::Id;
use serde::{Deserialize, Serialize};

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
    /// along its height, times the factor `RIGID_VERTICAL` (1000, in
    /// `engine/src/cracked_floors/rigid_vertical.rs`), so that they do not shorten; missing = as modelled.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rigid_vertical: bool,
    /// Depth of a beam's top and bottom bar centres from those faces where its section gives no `beam_bars`;
    /// missing = 60 mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_cover_top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_cover_bottom: Option<f64>,
    /// Floors with designed bars: each floor element's bars at least those its slab design requires (see
    /// the concrete design rules); missing = the given bars and the least ratio only.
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
    /// Pattern live load factor of the beam design; missing = 0.75.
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

impl Default for CrackedCase {
    fn default() -> Self {
        Self {
            tolerance: default_tolerance(),
            max_iterations: default_max_iterations(),
            by_story: false,
            strict: false,
            stay_cracked: false,
        }
    }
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
