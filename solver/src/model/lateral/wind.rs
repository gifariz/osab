use crate::model::Id;
use serde::{Deserialize, Serialize};

/// The code edition: set from the pattern's `auto` when its loads go into a case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindStandard {
    #[default]
    #[serde(rename = "asce7-16")]
    Asce716,
    #[serde(rename = "asce7-22")]
    Asce722,
    #[serde(rename = "kds41-12-00")]
    Kds41,
}

impl WindStandard {
    pub(crate) fn name(self) -> &'static str {
        match self {
            WindStandard::Asce716 => "ASCE 7-16",
            WindStandard::Asce722 => "ASCE 7-22",
            WindStandard::Kds41 => "KDS 41 12 00:2022",
        }
    }
}

fn is_716(s: &WindStandard) -> bool {
    *s == WindStandard::Asce716
}

/// Exposure category (ASCE 7 section 26.7: B, C, D); KDS 41 12 00 terrain category (Table 5.5-1: A to D).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exposure {
    A,
    B,
    #[default]
    C,
    D,
}

/// What the wind acts on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExposureFrom {
    /// The diaphragms' extents at each story level.
    #[default]
    Diaphragms,
    /// The areas given pressure coefficients (`area_cp`).
    Areas,
    /// KDS 41 12 00: the frame objects (open structures, `solidity`).
    Frames,
    /// KDS 41 12 00: the areas of `area_cp` and the frame objects, their loads added.
    AreasAndFrames,
}

impl ExposureFrom {
    /// Whether the areas of `area_cp` take wind.
    pub fn areas(self) -> bool {
        matches!(self, ExposureFrom::Areas | ExposureFrom::AreasAndFrames)
    }

    /// Whether the frame objects take wind.
    pub fn frames(self) -> bool {
        matches!(self, ExposureFrom::Frames | ExposureFrom::AreasAndFrames)
    }
}

/// Which pressure an area takes: q at the height of each of its corners, or qh all over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Face {
    #[default]
    Windward,
    Leeward,
}

/// A pressure coefficient on an area (exposure from areas).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreaCp {
    pub area: Id,
    pub cp: f64,
    #[serde(default, skip_serializing_if = "is_windward")]
    pub face: Face,
}

fn is_windward(f: &Face) -> bool {
    *f == Face::Windward
}

fn is_diaphragms(e: &ExposureFrom) -> bool {
    *e == ExposureFrom::Diaphragms
}

/// A user exposure width: the width and depth of `diaphragm` at `story` for the wind, and the point the
/// force acts at.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExposureWidth {
    pub story: Id,
    pub diaphragm: Id,
    pub width: f64,
    pub depth: f64,
    pub x: f64,
    pub y: f64,
}

/// One step of a wind pattern: an ASCE load case (1 to 4) at an angle with its eccentricities; KDS 41 12 00: the
/// signs of its across-wind load (along the angle - 90 degrees) and torsional load (0: none).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindStep {
    pub case: u8,
    pub angle: f64,
    pub e1: f64,
    pub e2: f64,
    pub across: f64,
    pub torsion: f64,
}

fn one() -> f64 {
    1.0
}
fn one_u8() -> u8 {
    1
}
fn e015() -> f64 {
    0.15
}
fn g085() -> f64 {
    0.85
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn d001() -> f64 {
    0.01
}
fn is_d001(v: &f64) -> bool {
    *v == 0.01
}

/// An automatic wind load pattern's settings (`"auto": "asce7-16"` on a Wind pattern).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindCode {
    /// Wind direction, degrees counterclockwise from +X (0: blowing towards +X).
    #[serde(default)]
    pub angle: f64,
    /// ASCE load case 1 to 4 (Figure 27.3-8).
    #[serde(default = "one_u8")]
    pub case: u8,
    /// Eccentricity ratios of cases 2 and 4 (`e1` for the wind at `angle`, `e2` at `angle` − 90°).
    #[serde(default = "e015")]
    pub e1: f64,
    #[serde(default = "e015")]
    pub e2: f64,
    /// All four cases as one multi-step pattern of twelve steps (`angle` and `angle` + 90°, ± e).
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_cases: bool,
    /// Basic wind speed V (mph; KDS: V0 in m/s).
    pub speed: f64,
    #[serde(default)]
    pub exposure: Exposure,
    #[serde(default = "one")]
    pub kzt: f64,
    /// Ground elevation factor Ke.
    #[serde(default = "one")]
    pub ke: f64,
    /// Gust effect factor G.
    #[serde(default = "g085")]
    pub gust: f64,
    /// Directionality factor Kd (KDS: KD; give it, its default is ASCE's).
    #[serde(default = "g085")]
    pub kd: f64,
    /// KDS: the importance factor Iw (Table 5.5-5).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub importance: f64,
    /// KDS: a flexible building (wind-sensitive): the gust factor of Eqn. 5.6-1 from the modal case.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flexible: bool,
    /// KDS, flexible: the damping ratio of the along-wind mode.
    #[serde(default = "d001", skip_serializing_if = "is_d001")]
    pub damping: f64,
    /// KDS: a high-rise building (its across-wind and torsional loads by 5.9 and 5.10 when asked for).
    #[serde(default, skip_serializing_if = "is_false")]
    pub high_rise: bool,
    /// KDS: the across-wind load (5.9; a low to mid-rise building's: gamma WD by 5.13.1) and the torsional load
    /// (5.10, high-rise only), as steps of the pattern with both signs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub across: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub torsion: bool,
    /// KDS: the damping ratios of the across-wind and torsional modes.
    #[serde(default = "d001", skip_serializing_if = "is_d001")]
    pub damping_across: f64,
    #[serde(default = "d001", skip_serializing_if = "is_d001")]
    pub damping_torsion: f64,
    /// KDS: the wind response for serviceability (5.14: peak displacements and accelerations per story).
    #[serde(default, skip_serializing_if = "is_false")]
    pub response: bool,
    /// KDS, the wind response: the damping ratios for the peak accelerations along the wind, across it and in
    /// torsion (the displacements take `damping`, `damping_across` and `damping_torsion`).
    #[serde(default = "d001", skip_serializing_if = "is_d001")]
    pub damping_accel: f64,
    #[serde(default = "d001", skip_serializing_if = "is_d001")]
    pub damping_accel_across: f64,
    #[serde(default = "d001", skip_serializing_if = "is_d001")]
    pub damping_accel_torsion: f64,
    /// KDS, exposure from frames: the solid / gross area ratio of the open structure (Table 5.7-10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solidity: Option<f64>,
    /// KDS, high-rise: the scale factors of the along-wind, across-wind and torsional loads.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale_along: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale_across: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale_torsion: f64,
    /// KDS: the simplified procedure (5.15) and its environment factor Ce.
    #[serde(default, skip_serializing_if = "is_false")]
    pub simplified: bool,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub ce: f64,
    /// KDS: the user's gust factor GD and mode shape exponent beta (missing: worked out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta: Option<f64>,
    /// KDS: the user's building height H, width B across the wind and depth D along it (missing: from the stories
    /// and diaphragms). They enter the coefficients; the loaded widths stay the diaphragms'.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// KDS: the user's natural frequencies (Hz) of the modes along X and along Y (missing: the modal case's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency_x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency_y: Option<f64>,
    /// Story range (missing: the top story, and the base).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_story: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_story: Option<Id>,
    /// Parapet height above the top story (0: none).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub parapet: f64,
    /// User pressure coefficients (both, or neither: 0.8 and the leeward one from L/B). The leeward one
    /// is a suction; its size counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp_windward: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp_leeward: Option<f64>,
    /// User pressure coefficients of the second wind (at the angle − 90° in cases 3 and 4; the steps at the
    /// angle + 90° of all cases take them for their own wind and the first pair for their second wind);
    /// missing: the first pair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp_windward_second: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp_leeward_second: Option<f64>,
    /// User exposure widths (missing: from each diaphragm's joints; given: only these get wind).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widths: Vec<ExposureWidth>,
    /// What the wind acts on: the diaphragms (missing) or the areas of `area_cp`.
    #[serde(default, skip_serializing_if = "is_diaphragms")]
    pub exposure_from: ExposureFrom,
    /// The areas' pressure coefficients, with exposure from areas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_cp: Vec<AreaCp>,
    /// The edition (from the pattern's `auto`).
    #[serde(default, skip_serializing_if = "is_716")]
    pub standard: WindStandard,
}

/// One automatic wind load of a load case: the pattern's settings times a scale factor, for one step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindAutoLoad {
    pub pattern: Id,
    pub code: WindCode,
    pub scale: f64,
    /// The step (0-based): one of the twelve of `all_cases`.
    #[serde(default, skip_serializing_if = "is_zero_u")]
    pub step: usize,
    /// Exposure from areas: the forces at the areas' corner joints for scale 1, worked out from the area
    /// objects when the patterns go into the cases ([`resolve_areas`]; the mesh step replaces the objects by
    /// their elements).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corners: Vec<CornerLoad>,
}

/// A force (global X, Y, Z) at a joint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CornerLoad {
    pub node: Id,
    pub f: [f64; 3],
}

fn is_zero_u(v: &usize) -> bool {
    *v == 0
}

impl Default for WindCode {
    /// The model file's defaults (a wind speed of 0: give one).
    fn default() -> Self {
        WindCode {
            angle: 0.0,
            case: 1,
            e1: 0.15,
            e2: 0.15,
            all_cases: false,
            speed: 0.0,
            exposure: Exposure::default(),
            kzt: 1.0,
            ke: 1.0,
            gust: 0.85,
            kd: 0.85,
            importance: 1.0,
            flexible: false,
            damping: 0.01,
            high_rise: false,
            across: false,
            torsion: false,
            damping_across: 0.01,
            damping_torsion: 0.01,
            scale_along: 1.0,
            scale_across: 1.0,
            scale_torsion: 1.0,
            simplified: false,
            ce: 1.0,
            gd: None,
            beta: None,
            height: None,
            width: None,
            depth: None,
            frequency_x: None,
            frequency_y: None,
            top_story: None,
            bottom_story: None,
            parapet: 0.0,
            cp_windward: None,
            cp_leeward: None,
            cp_windward_second: None,
            cp_leeward_second: None,
            widths: Vec::new(),
            exposure_from: ExposureFrom::default(),
            area_cp: Vec::new(),
            standard: WindStandard::default(),
            solidity: None,
            response: false,
            damping_accel: 0.01,
            damping_accel_across: 0.01,
            damping_accel_torsion: 0.01,
        }
    }
}
