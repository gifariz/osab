use crate::model::Id;
use serde::{Deserialize, Serialize};

/// Load direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeismicDir {
    #[default]
    X,
    Y,
}

/// How the building period is found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PeriodKind {
    /// `t` as given.
    #[default]
    User,
    /// Ta = Ct hn^x.
    Approximate,
    /// The modes' period in the load direction, at most Cu Ta.
    Program,
}

fn default_ecc() -> f64 {
    0.05
}

fn is_zero_i(v: &i8) -> bool {
    *v == 0
}

/// An eccentricity overwrite: at `story`, diaphragm `diaphragm`'s eccentricity is `distance` (a length)
/// instead of the ratio times its width.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EccOverride {
    pub story: Id,
    pub diaphragm: Id,
    pub distance: f64,
}

/// One direction of a seismic pattern with several (one step each).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SeismicDirection {
    pub dir: SeismicDir,
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub eccentricity: i8,
}

/// An automatic seismic load pattern's settings (`"auto": "asce7-16"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeismicCode {
    /// The direction (with `eccentricity`), when `directions` is empty.
    #[serde(default)]
    pub dir: SeismicDir,
    /// Eccentricity: 1 (+), -1 (-) or 0 (none).
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub eccentricity: i8,
    /// Several directions: a multi-step pattern, one step per direction in this order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<SeismicDirection>,
    /// Eccentricity as a ratio of the diaphragm's width (default 0.05).
    #[serde(default = "default_ecc")]
    pub ecc_ratio: f64,
    /// Eccentricity overwrites per story and diaphragm (distances).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ecc_overrides: Vec<EccOverride>,
    #[serde(default)]
    pub period: PeriodKind,
    /// The period of `"period": "user"` (s).
    #[serde(default)]
    pub t: f64,
    /// Ct and x of the approximate period (Ct for hn in feet).
    #[serde(default)]
    pub ct: f64,
    #[serde(default)]
    pub x: f64,
    pub ss: f64,
    pub s1: f64,
    pub tl: f64,
    /// Site class A to E (Fa and Fv from the code's tables), or missing with `fa`, `fv` given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fv: Option<f64>,
    pub r: f64,
    /// Kept for design (Ω0 and Cd do not change the loads).
    #[serde(default)]
    pub omega: f64,
    #[serde(default)]
    pub cd: f64,
    pub ie: f64,
    /// Story range (missing: the top story, and the base).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_story: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_story: Option<Id>,
}

/// One seismic load of a load case: the pattern's settings times a scale factor, for one of its steps.
/// `code` (ASCE 7-16) or `spectrum` (ASCE 7-22, KDS 41 17 00).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeismicLoad {
    pub pattern: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<SeismicCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrum: Option<SpectrumSeismic>,
    pub scale: f64,
    /// The step (0-based): which of the pattern's `directions`.
    #[serde(default, skip_serializing_if = "is_zero_u")]
    pub step: usize,
}

fn is_zero_u(v: &usize) -> bool {
    *v == 0
}

/// The code of a [`SpectrumSeismic`] pattern: set from the pattern's `auto`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpectrumCode {
    #[default]
    #[serde(rename = "asce7-22")]
    Asce722,
    #[serde(rename = "kds41-17-00")]
    Kds,
}

fn is_asce722(c: &SpectrumCode) -> bool {
    *c == SpectrumCode::Asce722
}

fn two() -> u8 {
    2
}

fn is_two(v: &u8) -> bool {
    *v == 2
}

/// Settings of `"auto": "asce7-22"` and `"auto": "kds41-17-00"` on a Seismic pattern (`seismic_spectrum`):
/// the equivalent lateral force procedure from the design spectrum's SDS and SD1 (ASCE 7-22 Method 2; KDS
/// with them given, or from the zone and site class), or from a spectrum (ASCE 7-22 Method 1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectrumSeismic {
    #[serde(default)]
    pub dir: SeismicDir,
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub eccentricity: i8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<SeismicDirection>,
    #[serde(default = "default_ecc")]
    pub ecc_ratio: f64,
    /// Eccentricity overwrites per story and diaphragm (distances).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ecc_overrides: Vec<EccOverride>,
    #[serde(default)]
    pub period: PeriodKind,
    #[serde(default)]
    pub t: f64,
    /// Ct and x of the approximate period (ASCE 7-22: Ct for hn in feet; KDS: in metres).
    #[serde(default)]
    pub ct: f64,
    #[serde(default)]
    pub x: f64,
    /// ASCE 7-22: 2 (SDS and SD1 given) or 1 (`spectrum`).
    #[serde(default = "two", skip_serializing_if = "is_two")]
    pub method: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd1: Option<f64>,
    /// ASCE 7-22: the mapped S1 (site class BC) for the minimum where it is 0.6 g or more.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub s1: f64,
    /// The long-period transition period (s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tl: Option<f64>,
    /// ASCE 7-22 Method 1: the design spectrum's points (T in s, Sa in g).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum: Vec<[f64; 2]>,
    /// KDS: the seismic zone ("I", "II", or "User" with `s`) and site class ("S1" to "S5") instead of SDS and SD1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// KDS: the effective ground acceleration S of the zone "User" (g).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// KDS: a site deeper than 20 m to rock with a shear wave velocity of 360 m/s or more: Fv times 0.8.
    #[serde(default, skip_serializing_if = "is_false")]
    pub deep_stiff_site: bool,
    pub r: f64,
    pub ie: f64,
    /// Kept for design.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omega: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_story: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_story: Option<Id>,
    /// The code (from the pattern's `auto`).
    #[serde(default, skip_serializing_if = "is_asce722")]
    pub code: SpectrumCode,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
