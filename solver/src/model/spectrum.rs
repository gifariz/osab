use crate::model::Id;
use serde::{Deserialize, Serialize};

fn five_percent() -> f64 {
    0.05
}

fn one() -> f64 {
    1.0
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// A spectrum function: a value (no units: the case's scale factor carries them) against the period
/// (s), for damping ratio `damping`; a table of points or a code's design spectrum (ASCE 7-16, ASCE 7-22,
/// KDS 41 17 00).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpectrumFunction {
    pub id: Id,
    #[serde(default = "five_percent")]
    pub damping: f64,
    /// [period, value] pairs, periods increasing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f64; 2]>,
    /// The ASCE 7-16 design spectrum (section 11.4) instead of a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asce7_16: Option<Asce716>,
    /// The ASCE 7-22 two-period spectrum (design or MCER) instead of a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asce7_22: Option<Asce722>,
    /// The KDS 41 17 00 design spectrum instead of a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kds41_17_00: Option<Kds41>,
}

/// Site class of ASCE 7-16 section 20.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteClass {
    A,
    B,
    C,
    D,
    E,
    F,
}

/// The ASCE 7-16 design spectrum from the mapped accelerations `ss` (0.2 s) and `s1` (1 s), in g, the
/// long-period transition `tl` (s) and the site class; `fa` and `fv` replace the site coefficients of
/// Tables 11.4-1 and 11.4-2 (needed for class F and where the tables ask for a site study).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asce716 {
    pub ss: f64,
    pub s1: f64,
    pub tl: f64,
    pub site_class: SiteClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fv: Option<f64>,
}

/// The ASCE 7-22 two-period spectrum (section 11.4.5.2): the design spectrum from `sds` and `sd1`, or the
/// MCER spectrum from `sms` and `sm1` (section 11.4.4), in g, with the long-period transition `tl` (s). A
/// multi-period spectrum is a table of points. `site_class` (A, B, BC, C, CD, D, DE, E) is kept with the
/// function and changes nothing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Asce722 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd1: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sm1: Option<f64>,
    pub tl: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_class: Option<String>,
}

fn five() -> f64 {
    5.0
}

fn is_five(v: &f64) -> bool {
    *v == 5.0
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// The KDS 41 17 00:2022 design spectrum: SDS = 2/3 × 2.5 Fa S and SD1 = 2/3 Fv S from the effective ground
/// acceleration S (`s`, or the seismic `zone` "I" 0.22, "II" 0.14) and the site class `site` ("S1" to "S5"),
/// Fa and Fv from the site table as for the seismic loads (`crate::seismic::kds_site`), Fv times 0.8 on a
/// deep stiff site; or `sds` and `sd1` given. `tl` the long-period transition (missing: 5 s,
/// docs/SOURCES.md).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kds41 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deep_stiff_site: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd1: Option<f64>,
    #[serde(default = "five", skip_serializing_if = "is_five")]
    pub tl: f64,
}

impl Default for Kds41 {
    fn default() -> Kds41 {
        Kds41 {
            zone: None,
            s: None,
            site: None,
            deep_stiff_site: false,
            sds: None,
            sd1: None,
            tl: 5.0,
        }
    }
}

/// Direction of a ground acceleration: X and Y horizontal, turned by the load's angle about Z; Z
/// vertical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accel {
    X,
    Y,
    Z,
}

/// One ground acceleration of a spectrum case: `function` times `scale` (acceleration units of the
/// model) along `dir`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectrumLoad {
    pub dir: Accel,
    pub function: Id,
    pub scale: f64,
    /// Degrees about Z from the global axes (X and Y only).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
}

/// How the modes' responses to one acceleration are combined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModalCombination {
    /// Complete quadratic combination with the case's damping.
    #[default]
    Cqc,
    /// Square root of the sum of squares.
    Srss,
    /// Sum of the sizes.
    Absolute,
}

/// How the responses to the case's accelerations are combined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DirectionalCombination {
    /// Square root of the sum of squares.
    #[default]
    Srss,
    /// The largest of R_k + f x (sum of the others) (f = `abs_factor`; 0.3 gives the 100/30 rule).
    Absolute,
    /// The largest response over every direction of the horizontal pair (two horizontal loads with
    /// scale factors S and g S); the vertical load adds by squares.
    Cqc3,
}

/// A linear response spectrum case on a modal case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectrumCase {
    pub id: Id,
    pub loads: Vec<SpectrumLoad>,
    /// Modal damping ratio, the same for every mode.
    #[serde(default = "five_percent")]
    pub damping: f64,
    #[serde(default)]
    pub modal_combination: ModalCombination,
    #[serde(default)]
    pub directional_combination: DirectionalCombination,
    /// The factor of the absolute directional combination (missing: 1, the plain sum).
    #[serde(default = "one")]
    pub abs_factor: f64,
    /// Diaphragm eccentricity as a ratio of the diaphragm's width.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub eccentricity: f64,
    /// The modal case whose modes it combines; missing = the first modal case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<Id>,
}
