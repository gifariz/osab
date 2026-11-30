//! Automatic wind loads by a building code (docs/phases/AUTO_WIND_STUDY.md): ASCE 7-16 wind on the vertical
//! projected area of the building, exposure from the extents of its diaphragms, turned into joint loads.
//!
//! Velocity pressure qz = 0.00256 Kz Kzt Kd Ke V² psf (V in mph; section 26.10), Kz = 2.01 (z / zg)^(2/α)
//! with z at least 15 ft (zg and α by exposure category B, C, D, Table 26.11-1), z measured from the bottom
//! story. Wall pressures (section 27.3): windward q(z) G Cp, leeward qh G Cp (qh at the top story); Cp
//! windward 0.8, leeward from L/B (Figure 27.3-1: -0.5 up to 1, -0.3 at 2, -0.2 from 4, linear between),
//! L/B the smallest depth / width of the diaphragms in the story range, or both given.
//!
//! Each story level gets, for each of its diaphragms, the diaphragm's width at right angles to the wind
//! times: the windward pressure of the story below as on a simple span between the two levels (its top
//! reaction, ∫ q(z) (z − zb) / h dz, in 20 slices by the midpoint rule) and of the story above likewise (its
//! bottom reaction), and the leeward
//! pressure over half of each story. The bottom story's level gets only the story above it, the top story's
//! only the story below it, plus a parapet: windward 1.5 ∫ q dz over the parapet and leeward 1.0 qp hp, qp
//! at the top of the parapet (section 27.3.4).
//!
//! The four load cases of Figure 27.3-8, for the wind at angle θ (Px) and at θ − 90° (Py): 1, Px; 2, 0.75
//! Px with a moment 0.75 e1 B Px; 3, 0.75 (Px + Py); 4, 0.563 (Px + Py) with 0.563 (e1 Bx Px + e2 By Py)
//! (B the width at right angles to each). All twelve as one pattern: one step each, in a fixed order.
//!
//! A rigid diaphragm takes its force at the middle of its joints' extents across and along the wind
//! through the constraint. A semi-rigid diaphragm's force goes to some of its joints: the width across the
//! wind is cut into m = min(n - 1, 9) equal steps (n the diaphragm's joints of the model: the mesh step's
//! joints neither count nor take wind), m + 1 slots from one extreme
//! to the other; each joint goes to its nearest slot (on the edge between two, the lower one) and each
//! slot's most windward joint is loaded (so joints on one line along the wind load only the most windward
//! one). The loaded joints, in order across the wind, get half the distance to their neighbours on both
//! sides, the outermost half the distance to their one neighbour; when the line through the middle of the
//! extents is a slot edge (m odd), its most windward and its most leeward joint each take half the
//! distance to one neighbouring loaded joint. The force acts at the middle of the loaded joints across the wind (the
//! centre of those shares), and the moment is added as forces along the wind in proportion to the share
//! times the distance across the wind from that centre. Joints in no diaphragm get no wind.
//!
//! Exposure from areas instead: every area given a pressure coefficient Cp takes p = q G Cp normal to it,
//! along its local 3 (a positive Cp pushes along +3), as forces at its own corner joints (also when it is
//! meshed): each corner gets p at that corner times its share of the area (a triangle's corners a third
//! each; a quad's the integral of the corner's bilinear shape function). Windward areas take q at the
//! corner's height above the bottom story, leeward ones qh at the top story; a corner below the bottom
//! story takes none. The angle and the load cases play no part.
//!
//! ASCE 7-22 (docs/phases/AUTO_WIND_722_STUDY.md): the same rules with Kd moved from qz to the pressures
//! (sections 26.10, 27.3: the same product), Kz = 2.41 (z / zg)^(2/α) with 7-22's α and zg (Table 26.11-1),
//! and a second pair of user pressure coefficients for the second wind (at the angle − 90° in cases 3 and 4;
//! in all cases, the steps at the angle + 90° take it for their own wind and the first pair for theirs).
//!
//! KDS 41 12 00:2022 (docs/phases/AUTO_WIND_KDS_STUDY.md; rigid buildings, the general procedure, exposure from
//! the diaphragms; the reference program's results where they differ from the code): V0 in m/s, VH = V0 KD
//! Kzr(H) Kzt Iw, qH = ½ 1.225 VH² N/m² (Eqns. 5.5-1, 5.5-2; Kzr of Tables 5.5-2, 5.5-3 by terrain A to D), H
//! the height of the story range. Gust factor GD = 1 + 4 γD √BD (Eqn. 5.6-2) with the turbulence intensity
//! 0.1 (H/zg)^(−α−0.05) at H also under zb (the code: at zb there) and B the width across the wind at the top
//! level. Wall pressures qH GD Cpe (Eqn. 5.2-2): windward 0.8 kz (+0.05 when D/B > 1), kz by height (Table
//! 5.7-1), leeward 0.5 (0.35 when D/B > 1), D/B the smallest of the diaphragms in range; on the same simple
//! spans as above. Parapet: qH GD (Cpe1 at the top + 1.0) times its area (the code: qp (+1.5, −1.0) without
//! GD). Terrain D with H above zb: the leeward terms times (0.97 / 0.98)² (the code: none).

use serde::{Deserialize, Serialize};

use crate::model::{Id, Model};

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
    fn name(self) -> &'static str {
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

impl Exposure {
    /// α and zg (ft) of Table 26.11-1 of the edition.
    fn alpha_zg(self, standard: WindStandard) -> (f64, f64) {
        match (standard, self) {
            // Never used: the check refuses terrain A for ASCE 7, and KDS has its own profile.
            (_, Exposure::A) | (WindStandard::Kds41, _) => (7.0, 1200.0),
            (WindStandard::Asce716, Exposure::B) => (7.0, 1200.0),
            (WindStandard::Asce716, Exposure::C) => (9.5, 900.0),
            (WindStandard::Asce716, Exposure::D) => (11.5, 700.0),
            (WindStandard::Asce722, Exposure::B) => (7.5, 3280.0),
            (WindStandard::Asce722, Exposure::C) => (9.8, 2460.0),
            (WindStandard::Asce722, Exposure::D) => (11.5, 1935.0),
        }
    }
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

/// psf in N/m².
const PSF: f64 = 47.880_258_980_335_84;

impl WindCode {
    pub fn steps(&self) -> usize {
        if self.standard == WindStandard::Kds41 {
            let torsion = self.torsion && self.high_rise;
            return 1 << (usize::from(self.across) + usize::from(torsion));
        }
        if self.all_cases {
            12
        } else {
            1
        }
    }

    /// Step k: the pattern's own case, or the k-th of the twelve.
    pub fn step(&self, k: usize) -> WindStep {
        let s = |case, angle, e1, e2| WindStep {
            case,
            angle,
            e1,
            e2,
            across: 0.0,
            torsion: 0.0,
        };
        let (a, b, e1, e2) = (self.angle, self.angle + 90.0, self.e1, self.e2);
        if self.standard == WindStandard::Kds41 {
            // The reference program's order: the across-wind load's sign first, then the torsion's (5.13.2).
            let sign = |bit: usize| if k & bit == 0 { 1.0 } else { -1.0 };
            let torsion = self.torsion && self.high_rise;
            let (across, torsion) = match (self.across, torsion) {
                (true, true) => (sign(1), sign(2)),
                (true, false) => (sign(1), 0.0),
                (false, true) => (0.0, sign(1)),
                (false, false) => (0.0, 0.0),
            };
            return WindStep {
                across,
                torsion,
                ..s(1, a, 0.0, 0.0)
            };
        }
        if !self.all_cases {
            return s(self.case, a, e1, e2);
        }
        match k.min(11) {
            0 => s(1, a, 0.0, 0.0),
            1 => s(1, b, 0.0, 0.0),
            2 => s(2, a, e1, 0.0),
            3 => s(2, a, -e1, 0.0),
            4 => s(2, b, e2, 0.0),
            5 => s(2, b, -e2, 0.0),
            6 => s(3, a, 0.0, 0.0),
            7 => s(3, b, 0.0, 0.0),
            8 => s(4, a, e1, e2),
            9 => s(4, a, -e1, -e2),
            10 => s(4, b, e2, e1),
            _ => s(4, b, -e2, -e1),
        }
    }

    /// The story levels from the bottom story to the top story, as (index into `model.stories`, height
    /// above the bottom story). `None` when a named story is missing or there are no stories.
    pub fn range(&self, model: &Model) -> Option<Vec<(usize, f64)>> {
        let find = |id: &Option<Id>, dflt: usize| -> Option<usize> {
            match id {
                Some(s) => model.stories.iter().position(|x| &x.id == s),
                None => Some(dflt),
            }
        };
        let n = model.stories.len();
        if n < 2 {
            return None;
        }
        let top = find(&self.top_story, n - 1)?;
        let bottom = find(&self.bottom_story, 0)?;
        let zb = model.stories[bottom].z;
        Some(
            (bottom..=top)
                .map(|s| (s, model.stories[s].z - zb))
                .collect(),
        )
    }

    /// Checks the settings; `what` names the pattern.
    pub fn check(&self, model: &Model, what: &str) -> Result<(), String> {
        let positive = |v: f64, name: &str| -> Result<(), String> {
            if v.is_finite() && v > 0.0 {
                Ok(())
            } else {
                Err(format!("{what}: {name} must be more than 0"))
            }
        };
        positive(self.speed, "the wind speed")?;
        positive(self.kzt, "Kzt")?;
        positive(self.ke, "Ke")?;
        positive(self.gust, "the gust factor")?;
        positive(self.kd, "Kd")?;
        positive(self.importance, "the importance factor")?;
        positive(self.damping, "the damping ratio")?;
        positive(self.damping_across, "the across-wind damping ratio")?;
        positive(self.damping_torsion, "the torsional damping ratio")?;
        for (v, name) in [
            (self.scale_along, "the along-wind scale factor"),
            (self.scale_across, "the across-wind scale factor"),
            (self.scale_torsion, "the torsional scale factor"),
        ] {
            if !(v.is_finite() && v >= 0.0) {
                return Err(format!("{what}: {name} must be 0 or more"));
            }
        }
        positive(self.ce, "Ce")?;
        for (v, name) in [
            (self.gd, "the gust factor GD"),
            (self.beta, "the mode shape exponent"),
            (self.height, "the building height"),
            (self.width, "the building width"),
            (self.depth, "the building depth"),
            (self.frequency_x, "the frequency along X"),
            (self.frequency_y, "the frequency along Y"),
        ] {
            if let Some(v) = v {
                positive(v, name)?;
            }
        }
        let kds_only = self.high_rise
            || self.across
            || self.torsion
            || self.simplified
            || self.gd.is_some()
            || self.beta.is_some()
            || self.height.is_some()
            || self.width.is_some()
            || self.depth.is_some()
            || self.frequency_x.is_some()
            || self.frequency_y.is_some();
        if kds_only && self.standard != WindStandard::Kds41 {
            return Err(format!(
                "{what}: high-rise, across-wind, torsional, simplified and user GD, beta, height and widths are for \
                 KDS 41 12 00 wind loads"
            ));
        }
        if self.torsion && !self.high_rise {
            return Err(format!(
                "{what}: the torsional wind load is for a high-rise building"
            ));
        }
        if self.simplified && (self.flexible || self.high_rise || self.across || self.gd.is_some())
        {
            return Err(format!(
                "{what}: the simplified procedure takes no flexible building, high-rise class, across-wind load or \
                 gust factor"
            ));
        }
        if self.response {
            if self.standard != WindStandard::Kds41
                || self.simplified
                || self.exposure_from != ExposureFrom::Diaphragms
            {
                return Err(format!(
                    "{what}: the wind response is for KDS 41 12 00 wind loads by the general procedure with                      exposure from the diaphragms"
                ));
            }
            if model.modal.is_none() {
                return Err(format!("{what}: the wind response needs a modal case"));
            }
        }
        for (v, name) in [
            (
                self.damping_accel,
                "the damping ratio for the peak acceleration along the wind",
            ),
            (
                self.damping_accel_across,
                "the damping ratio for the peak acceleration across the wind",
            ),
            (
                self.damping_accel_torsion,
                "the damping ratio for the peak torsional acceleration",
            ),
        ] {
            positive(v, name)?;
        }
        if self.high_rise && (self.across || self.torsion) && model.modal.is_none() {
            return Err(format!(
                "{what}: a high-rise building's across-wind and torsional loads need a modal case"
            ));
        }
        if self.flexible && self.standard != WindStandard::Kds41 {
            return Err(format!(
                "{what}: a flexible building's gust factor is for KDS 41 12 00 wind loads"
            ));
        }
        if self.flexible && self.gd.is_none() && model.modal.is_none() {
            return Err(format!(
                "{what}: a flexible building's gust factor needs a modal case"
            ));
        }
        if self.standard == WindStandard::Kds41 {
            let used = [
                (self.case != 1 || self.all_cases, "ASCE load cases"),
                (self.ke != 1.0, "Ke"),
                (
                    self.cp_windward.is_some() || self.cp_windward_second.is_some(),
                    "user pressure coefficients",
                ),
            ];
            if let Some((_, name)) = used.iter().find(|u| u.0) {
                return Err(format!("{what}: KDS 41 12 00 wind loads take no {name}"));
            }
            if self.exposure_from != ExposureFrom::Diaphragms {
                let used = [
                    (self.simplified, "the simplified procedure"),
                    (
                        self.flexible && self.gd.is_none(),
                        "a flexible building's gust factor (give the gust factor)",
                    ),
                    (
                        self.high_rise && (self.across || self.torsion),
                        "across-wind or torsional loads",
                    ),
                ];
                if let Some((_, name)) = used.iter().find(|u| u.0) {
                    return Err(format!(
                        "{what}: KDS 41 12 00 wind with exposure from areas or frames takes no {name}"
                    ));
                }
            }
        } else {
            if self.exposure == Exposure::A {
                return Err(format!("{what}: ASCE 7 has exposure B, C or D"));
            }
            if self.importance != 1.0 {
                return Err(format!(
                    "{what}: an importance factor is for KDS 41 12 00 wind loads"
                ));
            }
        }
        if !(1..=4).contains(&self.case) {
            return Err(format!("{what}: the wind load case must be 1, 2, 3 or 4"));
        }
        if !(self.angle.is_finite() && self.e1.is_finite() && self.e2.is_finite()) {
            return Err(format!(
                "{what}: the angle and eccentricities must be numbers"
            ));
        }
        if !(self.parapet.is_finite() && self.parapet >= 0.0) {
            return Err(format!("{what}: the parapet height must be 0 or more"));
        }
        match (self.cp_windward, self.cp_leeward) {
            (None, None) => {}
            (Some(w), Some(l)) if w.is_finite() && l.is_finite() => {}
            _ => {
                return Err(format!(
                    "{what}: give both pressure coefficients (windward and leeward), or neither"
                ))
            }
        }
        match (self.cp_windward_second, self.cp_leeward_second) {
            (None, None) => {}
            (Some(w), Some(l)) if w.is_finite() && l.is_finite() && self.cp_windward.is_some() => {}
            _ => {
                return Err(format!(
                    "{what}: give both pressure coefficients of the second wind (windward and leeward) with \
                     the first pair, or neither"
                ))
            }
        }
        if self.exposure_from != ExposureFrom::Diaphragms {
            let used = [
                (self.case != 1, "a load case other than 1"),
                (self.all_cases, "all cases"),
                (self.parapet > 0.0, "a parapet"),
                (
                    self.cp_windward.is_some(),
                    "the pattern's own pressure coefficients",
                ),
                (!self.widths.is_empty(), "exposure widths"),
            ];
            if let Some((_, name)) = used.iter().find(|u| u.0) {
                return Err(format!(
                    "{what}: {name} cannot be used with exposure from areas"
                ));
            }
            for c in &self.area_cp {
                match model.areas.iter().find(|a| a.id == c.area) {
                    None => {
                        return Err(format!(
                            "{what}: pressure coefficient on unknown area {}",
                            c.area
                        ))
                    }
                    Some(a) if a.opening => {
                        return Err(format!(
                            "{what}: pressure coefficient on opening {} (an opening takes no load)",
                            c.area
                        ))
                    }
                    Some(_) => {}
                }
                if !c.cp.is_finite() {
                    return Err(format!(
                        "{what}: the pressure coefficient of area {} must be a number",
                        c.area
                    ));
                }
            }
        }
        if !self.exposure_from.areas() && !self.area_cp.is_empty() {
            return Err(format!(
                "{what}: area pressure coefficients need \"exposure_from\": \"areas\""
            ));
        }
        if self.exposure_from.frames() {
            if self.standard != WindStandard::Kds41 {
                return Err(format!(
                    "{what}: exposure from frames is for KDS 41 12 00 wind loads"
                ));
            }
            match self.solidity {
                Some(v) if v > 0.0 && v <= 0.7 => {}
                _ => {
                    return Err(format!(
                        "{what}: exposure from frames needs the solid / gross area ratio, more than 0 and at                          most 0.7 (Table 5.7-10)"
                    ))
                }
            }
        } else if self.solidity.is_some() {
            return Err(format!(
                "{what}: the solid / gross area ratio is for exposure from frames"
            ));
        }
        for w in &self.widths {
            if !model.stories.iter().any(|s| s.id == w.story) {
                return Err(format!(
                    "{what}: exposure width at unknown story {}",
                    w.story
                ));
            }
            if !model.diaphragms.iter().any(|d| d.id == w.diaphragm) {
                return Err(format!(
                    "{what}: exposure width on unknown diaphragm {}",
                    w.diaphragm
                ));
            }
            if ![w.width, w.depth, w.x, w.y].iter().all(|v| v.is_finite())
                || w.width < 0.0
                || w.depth < 0.0
            {
                return Err(format!(
                    "{what}: exposure width at {} {}: width and depth must be 0 or more",
                    w.story, w.diaphragm
                ));
            }
        }
        match self.range(model) {
            Some(levels) if levels.len() >= 2 => Ok(()),
            Some(_) => Err(format!("{what}: the top story must be above the bottom story")),
            None => Err(format!(
                "{what}: automatic wind loads need stories (and the top and bottom stories named there)"
            )),
        }
    }
}

/// Leeward Cp of Figure 27.3-1 by L/B (its size).
fn leeward_cp(lb: f64) -> f64 {
    if lb <= 1.0 {
        0.5
    } else if lb <= 2.0 {
        0.5 - 0.2 * (lb - 1.0)
    } else if lb <= 4.0 {
        0.3 - 0.05 * (lb - 2.0)
    } else {
        0.2
    }
}

/// The velocity pressure profile: q(z) = c max(z, z15)^p, z in the model's length unit above the bottom
/// story, q in the model's force per length².
struct Profile {
    c: f64,
    p: f64,
    z15: f64,
}

impl Profile {
    /// q times Kd (7-16: Kd is in qz; 7-22: in the pressures, the same product).
    fn new(code: &WindCode, model: &Model) -> Profile {
        let (alpha, zg) = code.exposure.alpha_zg(code.standard);
        let kz = match code.standard {
            // KDS wind never takes this profile (its own in kds_story_forces and kds_area_pressures).
            WindStandard::Asce716 | WindStandard::Kds41 => 2.01,
            WindStandard::Asce722 => 2.41,
        };
        let p = 2.0 / alpha;
        let foot = 0.3048 / model.units.metres(); // model length units per foot
        let pressure = PSF * model.units.metres().powi(2) / model.units.newtons();
        // q Kd = 0.00256 Kzt Kd Ke V² kz (zft / zg)^p psf, zft = z / foot.
        let c = 0.00256 * code.kzt * code.kd * code.ke * code.speed.powi(2) * kz * pressure
            / (zg * foot).powf(p);
        Profile {
            c,
            p,
            z15: 15.0 * foot,
        }
    }

    fn q(&self, z: f64) -> f64 {
        self.c * z.max(self.z15).powf(self.p)
    }

    /// The windward pressure of a height from a to b in 20 equal slices, each slice's force (q at its
    /// middle times its height) going to the two ends as on a simple span: the (bottom, top) shares per unit
    /// width and per unit Cp G. Their sum is the integral by the midpoint rule.
    fn reactions(&self, a: f64, b: f64) -> (f64, f64) {
        reactions(|z| self.q(z), a, b)
    }
}

/// A pressure p(z) over a height from a to b in 20 equal slices, each slice's force (p at its middle times its
/// height) going to the two ends as on a simple span: the (bottom, top) shares per unit width.
fn reactions(p: impl Fn(f64) -> f64, a: f64, b: f64) -> (f64, f64) {
    const SLICES: usize = 20;
    let h = b - a;
    let dz = h / SLICES as f64;
    let (mut bottom, mut top) = (0.0, 0.0);
    for k in 0..SLICES {
        let z = a + (k as f64 + 0.5) * dz;
        let f = p(z) * dz;
        bottom += f * (b - z) / h;
        top += f * (z - a) / h;
    }
    (bottom, top)
}

/// KDS 41 12 00:2022 by terrain A to D: α, zb, zg (m), Kzr up to zb, and the factor of z^α above (Tables 5.5-2,
/// 5.5-3).
fn kds_terrain(t: Exposure) -> (f64, f64, f64, f64, f64) {
    match t {
        Exposure::A => (0.33, 20.0, 550.0, 0.58, 0.22),
        Exposure::B => (0.22, 15.0, 450.0, 0.81, 0.45),
        Exposure::C => (0.15, 10.0, 350.0, 1.0, 0.71),
        Exposure::D => (0.10, 5.0, 250.0, 1.13, 0.98),
    }
}

/// The KDS rigid building's gust factor GD (Eqn. 5.6-2 with 5.6-1.c to 1.e), H and B in m: the turbulence
/// intensity at H also under zb, as the reference program takes it (the code: at zb there).
pub fn kds_gust_rigid(t: Exposure, h: f64, b: f64) -> f64 {
    let (alpha, _, zg, _, _) = kds_terrain(t);
    let ih = 0.1 * (h / zg).powf(-alpha - 0.05);
    let gamma = (3.0 + 3.0 * alpha) / (2.0 + alpha) * ih;
    let lh = if h <= 30.0 {
        100.0
    } else {
        100.0 * (h / 30.0).sqrt()
    };
    let k = if h >= b { 0.33 } else { -0.33 };
    let bd = 1.0 - 1.0 / (1.0 + 5.1 * (lh / (h * b).sqrt()).powf(1.3) * (b / h).powf(k)).cbrt();
    1.0 + 4.0 * gamma * bd.sqrt()
}

/// The KDS flexible building's gust factor GD (Eqn. 5.6-1), H, B in m, n the along-wind mode's frequency (Hz), beta
/// its shape's exponent, `mass_ratio` M / M*, `zeta` its damping ratio, `vh` the design wind speed (m/s): the peak
/// factor sqrt(2 ln(600 nu) + 1.2), the turbulence intensity at H also under zb (as the reference program takes it).
#[allow(clippy::too_many_arguments)]
pub fn kds_gust_flexible(
    t: Exposure,
    h: f64,
    b: f64,
    n: f64,
    beta: f64,
    mass_ratio: f64,
    zeta: f64,
    vh: f64,
) -> f64 {
    let (alpha, _, zg, _, _) = kds_terrain(t);
    let ih = 0.1 * (h / zg).powf(-alpha - 0.05);
    let gamma = (3.0 + 3.0 * alpha) / (2.0 + alpha) * ih;
    let lh = if h <= 30.0 {
        100.0
    } else {
        100.0 * (h / 30.0).sqrt()
    };
    let k = if h >= b { 0.33 } else { -0.33 };
    let bd = 1.0 - 1.0 / (1.0 + 5.1 * (lh / (h * b).sqrt()).powf(1.3) * (b / h).powf(k)).cbrt();
    let sd = 1.0 / ((1.0 + 4.0 * n * b / vh) * (1.0 + 2.3 * n * h / vh));
    let x = n * lh / vh;
    let fd = 4.0 * x / (1.0 + 71.0 * x * x).powf(5.0 / 6.0);
    let rd = std::f64::consts::PI / (4.0 * zeta) * sd * fd;
    let lambda = 1.0 - 0.4 * beta.ln();
    let phi = mass_ratio / (2.0 + beta) * lambda;
    let nu = n * (rd / (bd + rd)).sqrt();
    1.0 + kds_peak(nu) * gamma * (bd + phi * phi * rd).sqrt()
}

/// The modal case's part in a flexible building's wind: the modes and the joints' assembled masses.
pub struct Dynamics<'a> {
    pub modes: &'a [DynMode],
    pub masses: &'a [[f64; 6]],
}

/// One mode for a flexible building's wind: its frequency (Hz), participation factors and the X, Y motion of every
/// joint of the analysis model.
pub struct DynMode {
    pub frequency: f64,
    pub participation: [f64; 6],
    pub shape: Vec<[f64; 2]>,
}

/// Whether a model's wind loads need the modes (a flexible building by KDS 41 12 00): its patterns' or, once the
/// patterns are made into the cases' loads (the analysis model has no patterns left), its load sets'.
pub fn needs_modes(model: &Model) -> bool {
    model
        .load_patterns
        .iter()
        .any(|p| p.wind.as_ref().is_some_and(WindCode::needs_modes))
        || model
            .load_sets()
            .any(|c| c.auto_wind.iter().any(|w| w.code.needs_modes()))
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

impl WindCode {
    /// The user's frequency of the mode along a direction (degrees): along X or along Y, whichever is nearer.
    fn user_frequency(&self, angle: f64) -> Option<f64> {
        let (s, c) = angle.to_radians().sin_cos();
        if s.abs() > c.abs() {
            self.frequency_y
        } else {
            self.frequency_x
        }
    }

    /// A flexible building's gust factor, or a high-rise building's across-wind or torsional load.
    fn needs_modes(&self) -> bool {
        (self.flexible && self.gd.is_none())
            || (self.high_rise && (self.across || self.torsion))
            || self.response
    }
}

/// What the notes print of one wind: qh (model units), the leeward Cp, the gust factor.
struct WindNotes {
    qh: f64,
    cpl: f64,
    gust: f64,
    /// A flexible building whose modes give no along-wind mode: the rigid gust factor was used.
    rigid_fallback: bool,
}

/// A diaphragm level's exposure for one wind direction: width, depth, and the point the force acts at.
#[derive(Clone, Copy)]
struct Exposed {
    width: f64,
    depth: f64,
    x: f64,
    y: f64,
}

fn exposed(
    model: &Model,
    code: &WindCode,
    g: &crate::diaphragm::Level,
    angle: f64,
) -> Option<Exposed> {
    if !code.widths.is_empty() {
        return code
            .widths
            .iter()
            .find(|w| w.diaphragm == g.diaphragm && w.story.0 == g.story)
            .map(|w| Exposed {
                width: w.width,
                depth: w.depth,
                x: w.x,
                y: w.y,
            });
    }
    if g.joints.is_empty() {
        return None;
    }
    let (sn, cs) = angle.to_radians().sin_cos();
    let mut b = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for &j in &g.joints {
        let n = &model.nodes[j];
        let s = -n.x * sn + n.y * cs;
        let t = n.x * cs + n.y * sn;
        b = [b[0].min(s), b[1].max(s), b[2].min(t), b[3].max(t)];
    }
    // The middle of the extents across and along the wind, back in X and Y.
    let (s, t) = ((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0);
    Some(Exposed {
        width: b[1] - b[0],
        depth: b[3] - b[2],
        x: t * cs - s * sn,
        y: t * sn + s * cs,
    })
}

/// The story forces of the wind at `angle` (case 1, along the wind) on each diaphragm level in range:
/// (group index, force, width), and qh and the leeward Cp for the notes. `cp`: the user pressure
/// coefficients (windward, leeward) of this wind, if given.
fn story_forces(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
    cp: Option<(f64, f64)>,
    dynamics: Option<&Dynamics>,
) -> (Vec<(usize, f64, Exposed)>, WindNotes) {
    let top = levels.len() - 1;
    let at = exposures(model, groups, code, levels, angle);
    if code.standard == WindStandard::Kds41 {
        return kds_story_forces(model, groups, code, levels, at, angle, dynamics);
    }
    let prof = Profile::new(code, model);
    let h = levels[top].1;
    let qh = prof.q(h);
    let (cpw, cpl) = match cp {
        Some((w, l)) => (w, l.abs()),
        _ => {
            let lb = at
                .iter()
                .filter(|a| a.2.width > 0.0)
                .map(|a| a.2.depth / a.2.width)
                .fold(f64::INFINITY, f64::min);
            (0.8, if lb.is_finite() { leeward_cp(lb) } else { 0.5 })
        }
    };
    let g = code.gust;
    let out = at
        .into_iter()
        .map(|(li, gi, e)| {
            let z = levels[li].1;
            let mut windward = 0.0;
            let mut tributary = 0.0;
            if li > 0 {
                let a = levels[li - 1].1;
                windward += prof.reactions(a, z).1;
                tributary += (z - a) / 2.0;
            }
            if li < top {
                let b = levels[li + 1].1;
                windward += prof.reactions(z, b).0;
                tributary += (b - z) / 2.0;
            }
            let mut f = e.width * g * (cpw * windward + cpl * qh * tributary);
            if li == top && code.parapet > 0.0 {
                let hp = code.parapet;
                let (lo, hi) = prof.reactions(z, z + hp);
                f += e.width * (1.5 * (lo + hi) + 1.0 * prof.q(z + hp) * hp);
            }
            (gi, f, e)
        })
        .collect();
    (
        out,
        WindNotes {
            qh,
            cpl,
            gust: g,
            rigid_fallback: false,
        },
    )
}

/// The diaphragm levels in range with their exposure to the wind at `angle`: (level, group, exposure).
fn exposures(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
) -> Vec<(usize, usize, Exposed)> {
    let mut at = Vec::new();
    for (li, &(s, _)) in levels.iter().enumerate() {
        let name = &model.stories[s].id.0;
        for (gi, g) in groups.iter().enumerate() {
            if &g.story == name {
                if let Some(e) = exposed(model, code, g, angle) {
                    at.push((li, gi, e));
                }
            }
        }
    }
    at
}

/// The exposures as the diaphragms give them, the user's exposure widths left out.
fn auto_exposures(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
) -> Vec<(usize, usize, Exposed)> {
    if code.widths.is_empty() {
        return exposures(model, groups, code, levels, angle);
    }
    let mut c = code.clone();
    c.widths.clear();
    exposures(model, groups, &c, levels, angle)
}

/// KDS 41 12 00: the exposure whose width and depth are the building's B and D (for GD and for Cpe's D/B), as the
/// reference program takes them: the lowest level in range with an exposure, its diaphragm defined last (probe sh:
/// six towers; the code: the building's).
fn kds_pick(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    at: &[(usize, usize, Exposed)],
) -> Option<Exposed> {
    let rank = |gi: usize| {
        groups.get(gi).and_then(|g| {
            model
                .diaphragms
                .iter()
                .position(|d| d.id.0 == g.diaphragm.0)
        })
    };
    at.iter()
        .min_by(|a, b| a.0.cmp(&b.0).then(rank(b.1).cmp(&rank(a.1))))
        .map(|a| a.2)
}

/// KDS 41 12 00 wind: the height H of the pattern's story range, and the building's width B across the wind and
/// depth D along it as its story forces take them (model units); `None` without the stories or an exposed level.
/// For the text formats that keep them (the converter). Every diaphragm level, as the analysis gives the wind loads.
pub fn kds_dimensions(model: &Model, code: &WindCode) -> Option<(f64, f64, f64)> {
    let groups = crate::diaphragm::groups(model).ok()?;
    let levels = code.range(model)?;
    let at = auto_exposures(model, &groups, code, &levels, code.angle);
    let e = kds_pick(model, &groups, &at)?;
    Some((levels.last()?.1, e.width, e.depth))
}

/// [`story_forces`] by KDS 41 12 00:2022 (the module's notes), for the diaphragm levels in range `at` (level,
/// group, exposure).
fn kds_story_forces(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    at: Vec<(usize, usize, Exposed)>,
    angle: f64,
    dynamics: Option<&Dynamics>,
) -> (Vec<(usize, f64, Exposed)>, WindNotes) {
    let metre = model.units.metres(); // metres per model length unit
    let pressure = metre.powi(2) / model.units.newtons(); // N/m² in the model's force per length²
    let top = levels.len() - 1;
    let h = levels[top].1 * metre;
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    let kzr = |z: f64| if z <= zb { low } else { c * z.powf(alpha) };
    let vh = code.speed * code.kd * kzr(h) * code.kzt * code.importance;
    let qh = 0.5 * 1.225 * vh * vh * pressure;
    // The building's width and depth: the user's, or the diaphragms' (the loaded widths are each level's, a user
    // exposure width's when given).
    let pick = if code.widths.is_empty() {
        kds_pick(model, groups, &at)
    } else {
        kds_pick(
            model,
            groups,
            &auto_exposures(model, groups, code, levels, angle),
        )
    };
    let b = code.width.unwrap_or(pick.map_or(0.0, |e| e.width)) * metre;
    let d = code.depth.unwrap_or(pick.map_or(0.0, |e| e.depth)) * metre;
    if code.simplified {
        return kds_simplified(model, code, levels, at, h);
    }
    // Modes given (the analysis has the modal case's) but none along the wind: the rigid factor, with a note.
    let mut rigid_fallback = false;
    let gust = match (b > 0.0 && h > 0.0, code.flexible, dynamics) {
        (false, ..) => 0.0,
        _ if code.gd.is_some() => code.gd.unwrap_or(0.0),
        (true, true, Some(d)) => {
            // Terrain D above zb: the reference program's speed here with 0.97 z^0.10.
            let kzr_g = if code.exposure == Exposure::D && h > zb {
                0.97 * h.powf(alpha)
            } else {
                kzr(h)
            };
            let vh_g = code.speed * code.kd * kzr_g * code.kzt * code.importance;
            match flexible_mode(model, groups, levels, angle, d) {
                Some((n, beta, ratio, _)) => kds_gust_flexible(
                    code.exposure,
                    h,
                    b,
                    code.user_frequency(angle).unwrap_or(n),
                    code.beta.unwrap_or(beta),
                    ratio,
                    code.damping,
                    vh_g,
                ),
                None => {
                    rigid_fallback = true;
                    kds_gust_rigid(code.exposure, h, b)
                }
            }
        }
        _ => kds_gust_rigid(code.exposure, h, b),
    };
    let over = b > 0.0 && d / b > 1.0;
    let add = if over { 0.05 } else { 0.0 };
    // Terrain D above zb: the reference program scales the leeward terms (the code has 0.98 throughout).
    let lee_scale = if code.exposure == Exposure::D && h > zb {
        (0.97f64 / 0.98).powi(2)
    } else {
        1.0
    };
    let cpl = if over { 0.35 } else { 0.5 } * lee_scale;
    let kz = |z: f64| {
        if h <= zb {
            1.0
        } else if z <= zb {
            (zb / h).powf(2.0 * alpha)
        } else {
            (z.min(0.8 * h) / h).powf(2.0 * alpha)
        }
    };
    let q = qh * gust;
    let windward = |z: f64| q * (0.8 * kz(z * metre) + add);
    let out = at
        .into_iter()
        .map(|(li, gi, e)| {
            let z = levels[li].1;
            let mut ww = 0.0;
            let mut tributary = 0.0;
            if li > 0 {
                let a = levels[li - 1].1;
                ww += reactions(windward, a, z).1;
                tributary += (z - a) / 2.0;
            }
            if li < top {
                let b = levels[li + 1].1;
                ww += reactions(windward, z, b).0;
                tributary += (b - z) / 2.0;
            }
            let mut f = e.width * (ww + q * cpl * tributary);
            if li == top && code.parapet > 0.0 {
                f += e.width * q * (0.8 * kz(h) + add + lee_scale) * code.parapet;
            }
            (gi, f, e)
        })
        .collect();
    (
        out,
        WindNotes {
            qh,
            cpl,
            gust,
            rigid_fallback,
        },
    )
}

/// The peak factor sqrt(2 ln(600 nu) + 1.2) (Eqns. 5.6-1.a, 5.9-1.a, 5.10-1.a).
fn kds_peak(nu: f64) -> f64 {
    (2.0 * (600.0 * nu).ln() + 1.2).max(0.0).sqrt()
}

/// KDS 41 12 00, the simplified procedure (5.15): W = 0.25 V0^2 H^0.44 Ce Cf A (N), uniform over the height, Cf
/// 1.3, H the story range's height (m), A the diaphragm's width times the tributary height.
fn kds_simplified(
    model: &Model,
    code: &WindCode,
    levels: &[(usize, f64)],
    at: Vec<(usize, usize, Exposed)>,
    h: f64,
) -> (Vec<(usize, f64, Exposed)>, WindNotes) {
    let metre = model.units.metres();
    let pressure = metre.powi(2) / model.units.newtons();
    let p = 0.25 * code.speed * code.speed * h.powf(0.44) * code.ce * 1.3 * pressure;
    let top = levels.len() - 1;
    let out = at
        .into_iter()
        .map(|(li, gi, e)| {
            let mut tributary = 0.0;
            if li > 0 {
                tributary += (levels[li].1 - levels[li - 1].1) / 2.0;
            }
            if li < top {
                tributary += (levels[li + 1].1 - levels[li].1) / 2.0;
            }
            (gi, e.width * p * tributary, e)
        })
        .collect();
    (
        out,
        WindNotes {
            qh: p,
            cpl: 0.0,
            gust: 0.0,
            rigid_fallback: false,
        },
    )
}

/// KDS 41 12 00: per diaphragm level in range, the across-wind force (along the angle - 90 degrees) and the
/// torsional moment of the pattern (model units, before the steps' signs and scale factors), and what the modes
/// could not give. A low to mid-rise building's across-wind load is gamma WD (5.13.1, gamma = 0.35 D/B, at least
/// 0.2) of the along-wind forces `along`; a high-rise building's is Eqn. 5.9-1 and its torsion Eqn. 5.10-1 as the
/// reference program applies them (docs/phases/AUTO_WIND_KDS_STUDY.md): the peak factors of [`kds_peak`]; the
/// coefficients on the user's or the diaphragm's B and D taken as for a wind along X (B the Y extent); the across-wind
/// load on the diaphragm's depth with (z / H)^beta from the user's height; the torsion uniform over the height,
/// 1.8 gT C'T qH B^2 per unit height with B the diaphragm's width across the wind, C'T on B / D, times its resonant
/// part sqrt(1 + x(z)) of [`kds_torsion_resonance`] with the mode of [`torsion_mode`], made into the levels' loads
/// after the square root. Without modes (loads made before the modal case) a placeholder mode of 1 Hz and no
/// resonant part.
#[allow(clippy::too_many_arguments)]
fn kds_across_torsion(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
    dynamics: Option<&Dynamics>,
    along: &[(usize, f64, Exposed)],
) -> (Vec<(usize, f64, f64)>, Vec<&'static str>) {
    let mut missing = Vec::new();
    let at = exposures(model, groups, code, levels, angle);
    let auto = auto_exposures(model, groups, code, levels, angle);
    let Some(pick) = kds_pick(model, groups, &auto) else {
        return (Vec::new(), missing);
    };
    let metre = model.units.metres();
    let newtons = model.units.newtons();
    let wb = code.width.unwrap_or(pick.width) * metre;
    let wd = code.depth.unwrap_or(pick.depth) * metre;
    if !code.high_rise {
        let gamma = if wb > 0.0 {
            (0.35 * wd / wb).max(0.2)
        } else {
            0.0
        };
        let out = along
            .iter()
            .map(|&(gi, f, _)| (gi, if code.across { gamma * f } else { 0.0 }, 0.0))
            .collect();
        return (out, missing);
    }
    let top = levels.len() - 1;
    let z: Vec<f64> = levels.iter().map(|l| l.1 * metre).collect();
    let h = z[top];
    let ht = code.height.map_or(h, |v| v * metre);
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    let kzr = if h <= zb { low } else { c * h.powf(alpha) };
    let vh = code.speed * code.kd * kzr * code.kzt * code.importance;
    let qh = 0.5 * 1.225 * vh * vh;
    // The coefficients' B and D as for a wind along X.
    let (sn, cs) = angle.to_radians().sin_cos();
    let (bx, dx) = if sn.abs() > cs.abs() {
        (wd, wb)
    } else {
        (wb, wd)
    };
    // Per unit height (N/m, N m/m) at height z (m) above the range's bottom.
    let mut across: Option<Box<dyn Fn(f64) -> f64>> = None;
    if code.across && bx > 0.0 && dx > 0.0 && ht > 0.0 {
        let mode = match dynamics {
            Some(d) => {
                flexible_mode(model, groups, levels, angle - 90.0, d).map(|m| (m.0, m.1, m.2))
            }
            None => Some((1.0, 1.0, 1.0)),
        };
        match mode {
            None => missing.push("across-wind"),
            Some((n, beta, ratio)) => {
                let beta = code.beta.unwrap_or(beta);
                let n = code.user_frequency(angle - 90.0).unwrap_or(n);
                let r = dx / bx;
                let cm = 0.0073 * r.powi(3) - 0.0629 * r * r + 0.1959 * r;
                let phi1 = ratio / 3.0 * (1.0 - 0.4 * beta.ln());
                let b1 = (3.41 * r.powi(4) - 12.69 * r.powi(3) + 14.13 * r * r - 7.01 * r + 1.41)
                    / (3.83 * r.powi(4) - 11.45 * r.powi(3) + 7.56 * r * r - 2.98 * r + 1.0);
                let mut terms = vec![(1.0, b1, 0.11 / (1.0 + 0.39 * r * r).powf(0.8) * vh / bx)];
                if r >= 3.0 {
                    terms.push((0.01, 0.31 * r.powf(-0.41), 0.61 * r.powf(-0.89) * vh / bx));
                }
                let fl: f64 = terms
                    .iter()
                    .map(|&(k, bj, nj)| {
                        let x2 = (n / nj).powi(2);
                        4.0 * k * (1.0 + 0.5 * bj) * bj / std::f64::consts::PI * x2
                            / ((1.0 - x2).powi(2) + 4.0 * bj * bj * x2)
                    })
                    .sum();
                let rl = std::f64::consts::PI * fl / (4.0 * code.damping_across);
                let g = kds_peak(n);
                let depth = pick.depth * metre;
                across = Some(Box::new(move |z: f64| {
                    let phi = (z / ht).powf(beta - 1.0) * phi1;
                    3.0 * g * cm * qh * depth * (z / ht) * (1.0 + phi * phi * rl).sqrt()
                }));
            }
        }
    }
    let mut torsion: Option<Box<dyn Fn(f64) -> f64>> = None;
    if code.torsion && bx > 0.0 && dx > 0.0 && ht > 0.0 {
        let mode = match dynamics {
            Some(d) => torsion_mode(model, groups, levels, d).map(Some),
            None => Some(None),
        };
        match mode {
            None => missing.push("torsional"),
            Some(mode) => {
                let r = bx / dx;
                let ct = 0.04 * r * r + 0.02;
                let b = pick.width * metre;
                let n = mode.map_or(1.0, |m| m.0);
                let m0 = 1.8 * kds_peak(n) * ct * qh * b * b * h / ht;
                // The resonant part (5.10-1): sqrt(1 + x(z)), x = phiT² pi FT / (4 zetaT); none with the
                // placeholder mode.
                let resonant = mode.map(|(n, beta, itot, istar)| {
                    let (_, _, zg, _, _) = kds_terrain(code.exposure);
                    let zeta = code.damping_torsion;
                    move |z: f64| {
                        kds_torsion_resonance(
                            r,
                            n * dx / vh,
                            beta,
                            itot / istar,
                            z,
                            ht,
                            zb,
                            zg,
                            alpha,
                            zeta,
                        )
                    }
                });
                torsion = Some(Box::new(move |z: f64| {
                    m0 * resonant.as_ref().map_or(1.0, |x| (1.0 + x(z)).sqrt())
                }));
            }
        }
    }
    let spans = |w: &dyn Fn(f64) -> f64, li: usize| {
        let mut f = 0.0;
        if li > 0 {
            f += reactions(w, z[li - 1], z[li]).1;
        }
        if li < top {
            f += reactions(w, z[li], z[li + 1]).0;
        }
        f
    };
    // Each level's own exposure (a user exposure width's when given): the across-wind load times its depth over the
    // building's D, the torsion times the square of its width over the building's B (study S7: setbacks and user
    // widths alike).
    let ratio = |e: &Exposed| {
        let r = |u: f64, v: f64| if v > 0.0 { u / v } else { 1.0 };
        (r(e.depth, pick.depth), r(e.width, pick.width))
    };
    let out = at
        .iter()
        .map(|&(li, gi, ref e)| {
            let (rd, rb) = ratio(e);
            let a = across.as_ref().map_or(0.0, |w| spans(w.as_ref(), li)) * rd;
            let t = torsion.as_ref().map_or(0.0, |w| spans(w.as_ref(), li)) * rb * rb;
            (gi, a / newtons, t / (newtons * metre))
        })
        .collect();
    (out, missing)
}

/// The wind response's inputs at the top (KDS 41 12 00 5.14), SI units: the terrain, V0 (m/s), Kzt, H, B across the
/// wind and D along it (m), the along-wind mode (frequency Hz, shape exponent beta, generalized mass M* kg), the
/// across-wind mode (frequency, M*) and the torsional mode (frequency, IT* kg m²) when asked for, the damping
/// ratios for displacements and accelerations (along, across, torsion).
pub struct ResponseInputs {
    pub terrain: Exposure,
    pub v0: f64,
    pub kzt: f64,
    pub h: f64,
    pub b: f64,
    pub d: f64,
    pub along: (f64, f64, f64),
    pub across: Option<(f64, f64)>,
    pub torsion: Option<(f64, f64)>,
    pub damping: [f64; 3],
    pub damping_accel: [f64; 3],
}

/// The peak values at the top by KDS 41 12 00 5.14.3 (the code text): along-wind displacement (m) and acceleration
/// (m/s²) by Eqns. 5.14-2.a and 5.14-6.a, across-wind ones by 5.14-3.a and 5.14-7.a (the spectrum of 5.9 with its
/// first peak's exponent 0.8), the torsional rotation (rad) and angular acceleration (rad/s²) by 5.14-4.a and
/// 5.14-8.a. Displacements at U = 0.8 V0 Kzr(H) Kzt (50 years), accelerations at 0.5 V0 Kzr(H) Kzt (1 year), qH =
/// 1/2 1.225 U²; the turbulence intensity at H; lambda = 1 - 0.4 ln beta of Eqn. 5.6-1.i with the along-wind beta
/// for the translations and the torsion alike (the code's text; the reference results take betaT for the torsion); B and D the wind's own, C'M,L and C'T on D / B; RT with Table 5.10-1's
/// FT at the reduced frequency nT B / U.
pub fn kds_response(i: &ResponseInputs) -> [Option<f64>; 6] {
    use std::f64::consts::PI;
    let (alpha, zb, zg, low, c) = kds_terrain(i.terrain);
    let (h, b, d) = (i.h, i.b, i.d);
    let kzr = if h <= zb { low } else { c * h.powf(alpha) };
    let speed = |f: f64| f * i.v0 * kzr * i.kzt;
    let q = |u: f64| 0.5 * 1.225 * u * u;
    let iz = 0.1 * (h / zg).powf(-alpha - 0.05);
    let (nd, beta, md) = i.along;
    let lambda = 1.0 - 0.4 * beta.ln();
    let lh = if h <= 30.0 {
        100.0
    } else {
        100.0 * (h / 30.0).sqrt()
    };
    let k = if h >= b { 0.33 } else { -0.33 };
    let bd = 1.0 - 1.0 / (1.0 + 5.1 * (lh / (h * b).sqrt()).powf(1.3) * (b / h).powf(k)).cbrt();
    let rd = |u: f64, zeta: f64| {
        let sd = 1.0 / ((1.0 + 4.0 * nd * b / u) * (1.0 + 2.3 * nd * h / u));
        let x = nd * lh / u;
        PI / (4.0 * zeta) * sd * 4.0 * x / (1.0 + 71.0 * x * x).powf(5.0 / 6.0)
    };
    let gd = kds_peak(nd);
    let (ud, ua) = (speed(0.8), speed(0.5));
    let pd = |u: f64| 1.2 * q(u) * b * h / md;
    let w2 = |n: f64| (2.0 * PI * n).powi(2);
    let xd = pd(ud) / w2(nd)
        * (1.0 / (2.0 * alpha + 2.0)
            + 1.5 * gd * iz * (bd + lambda * lambda * rd(ud, i.damping[0])).sqrt() / (alpha + 2.0));
    let ad = 1.5 * pd(ua) * gd * iz * lambda * rd(ua, i.damping_accel[0]).sqrt() / (alpha + 2.0);
    let r = d / b;
    let (mut yl, mut al) = (None, None);
    if let Some((nl, ml)) = i.across {
        let cm = 0.0073 * r.powi(3) - 0.0629 * r * r + 0.1959 * r;
        let b1 = (3.41 * r.powi(4) - 12.69 * r.powi(3) + 14.13 * r * r - 7.01 * r + 1.41)
            / (3.83 * r.powi(4) - 11.45 * r.powi(3) + 7.56 * r * r - 2.98 * r + 1.0);
        let rl = |u: f64, zeta: f64| {
            let mut terms = vec![(1.0, b1, 0.11 / (1.0 + 0.39 * r * r).powf(0.8) * u / b)];
            if r >= 3.0 {
                terms.push((0.01, 0.31 * r.powf(-0.41), 0.61 * r.powf(-0.89) * u / b));
            }
            let fl: f64 = terms
                .iter()
                .map(|&(kj, bj, nj)| {
                    let x2 = (nl / nj).powi(2);
                    4.0 * kj * (1.0 + 0.5 * bj) * bj / PI * x2
                        / ((1.0 - x2).powi(2) + 4.0 * bj * bj * x2)
                })
                .sum();
            PI * fl / (4.0 * zeta)
        };
        let gl = kds_peak(nl);
        let pl = |u: f64| gl * cm * q(u) * b * h / ml;
        yl = Some(pl(ud) / w2(nl) * (1.0 + lambda * lambda * rl(ud, i.damping[1])).sqrt());
        al = Some(pl(ua) * lambda * rl(ua, i.damping_accel[1]).sqrt());
    }
    let (mut th, mut at) = (None, None);
    if let Some((nt, it)) = i.torsion {
        let ct = 0.04 * r * r + 0.02;
        let lt = lambda;
        let rt = |u: f64, zeta: f64| PI * kds_torsion_ft(r, nt * b / u, iz) / (4.0 * zeta);
        let gt = kds_peak(nt);
        let pt = |u: f64| 0.6 * gt * ct * q(u) * b * b * h / it;
        th = Some(pt(ud) / w2(nt) * (1.0 + lt * lt * rt(ud, i.damping[2])).sqrt());
        at = Some(pt(ua) * lt * rt(ua, i.damping_accel[2]).sqrt());
    }
    [Some(xd), Some(ad), yl, al, th, at]
}

/// The wind response of `load` (KDS 41 12 00 with `response`) per story above the bottom one: the peak values at the
/// top of [`kds_response`] times the mode shape mu at the story, (z / H)^beta for the translations (beta the
/// along-wind mode's) and z / H for the torsion (5.14-2.b to 5.14-8.b), in model units. The modes are the ones the
/// flexible building's gust factor and the high-rise loads take; B and D as the story forces take them.
pub fn response(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    load: &WindAutoLoad,
    dynamics: Option<&Dynamics>,
) -> Result<Vec<crate::results::WindResponse>, crate::Error> {
    let code = &load.code;
    if !code.response || load.step != 0 {
        return Ok(Vec::new());
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: &str| crate::Error::Invalid(format!("{what}: the wind response {m}"));
    let Some(d) = dynamics else {
        return Err(bad("needs a modal case"));
    };
    let levels = code
        .range(model)
        .ok_or_else(|| bad("needs the story range"))?;
    let metre = model.units.metres();
    let kg = model.units.newtons() / metre; // kg per model mass unit
    let h = levels[levels.len() - 1].1 * metre;
    let at = auto_exposures(model, groups, code, &levels, code.angle);
    let pick = kds_pick(model, groups, &at);
    let b = code.width.or(pick.map(|e| e.width)).unwrap_or(0.0) * metre;
    let dd = code.depth.or(pick.map(|e| e.depth)).unwrap_or(0.0) * metre;
    if b <= 0.0 || dd <= 0.0 || h <= 0.0 {
        return Err(bad(
            "needs the building's width and depth (a diaphragm in the range or the typed ones)",
        ));
    }
    let along = flexible_mode(model, groups, &levels, code.angle, d)
        .ok_or_else(|| bad("needs a mode along the wind"))?;
    let beta = code.beta.unwrap_or(along.1);
    let n_along = code.user_frequency(code.angle).unwrap_or(along.0);
    let across = if code.high_rise && code.across {
        let m = flexible_mode(model, groups, &levels, code.angle - 90.0, d)
            .ok_or_else(|| bad("needs a mode across the wind"))?;
        Some((
            code.user_frequency(code.angle - 90.0).unwrap_or(m.0),
            m.3 * kg,
        ))
    } else {
        None
    };
    let torsion = if code.high_rise && code.torsion {
        let m =
            torsion_mode(model, groups, &levels, d).ok_or_else(|| bad("needs a torsional mode"))?;
        Some((m.0, m.3 * kg * metre * metre))
    } else {
        None
    };
    let top = kds_response(&ResponseInputs {
        terrain: code.exposure,
        v0: code.speed,
        kzt: code.kzt,
        h,
        b,
        d: dd,
        along: (n_along, beta, along.3 * kg),
        across,
        torsion,
        damping: [code.damping, code.damping_across, code.damping_torsion],
        damping_accel: [
            code.damping_accel,
            code.damping_accel_across,
            code.damping_accel_torsion,
        ],
    });
    let length = |v: Option<f64>, mu: f64| v.map(|x| x * mu / metre);
    Ok(levels
        .iter()
        .skip(1)
        .map(|&(st, z)| {
            let s = z * metre / h;
            let mu = s.powf(beta);
            crate::results::WindResponse {
                pattern: load.pattern.clone(),
                story: model.stories[st].id.clone(),
                along_disp: length(top[0], mu).unwrap_or(0.0),
                along_accel: length(top[1], mu).unwrap_or(0.0),
                across_disp: length(top[2], mu),
                across_accel: length(top[3], mu),
                rotation: top[4].map(|x| x * s),
                rotation_accel: top[5].map(|x| x * s),
            }
        })
        .collect())
}

/// The x of the torsional load's resonant part, sqrt(1 + x), at height z (m) above the range's bottom (KDS 41 12 00
/// Eqn. 5.10-1 and Table 5.10-1): x = phiT² pi FT / (4 zetaT), phiT = (Itot / IT*) / 36 (1 - 0.4 ln betaT)
/// (z / H)^(betaT - 1) (`ratio` Itot / IT*, H the user's or the range's height `ht`), FT = 0.8 FB plus
/// v1 L(ns; v2, v3) plus w1 L(nm; w2, w3) with L(a; s, c) the log-normal shape, FB = 18 nm / (1 + 0.46 (18 nm)^1.8)^2.3, `nm` the
/// reduced frequency nT D / VH (D along a wind along X), ns = 8.3 nm (1 + 0.38 r^1.5)^0.89 and r = B / D (B across
/// a wind along X), the turbulence intensity 0.1 (max(z, zb) / zg)^(-alpha - 0.05) at z.
#[allow(clippy::too_many_arguments)]
fn kds_torsion_resonance(
    r: f64,
    nm: f64,
    beta: f64,
    ratio: f64,
    z: f64,
    ht: f64,
    zb: f64,
    zg: f64,
    alpha: f64,
    zeta: f64,
) -> f64 {
    let iz = 0.1 * (z.max(zb) / zg).powf(-alpha - 0.05);
    let ft = kds_torsion_ft(r, nm, iz);
    let phi = ratio / 36.0 * (1.0 - 0.4 * beta.ln()) * (z / ht).powf(beta - 1.0);
    phi * phi * std::f64::consts::PI * ft / (4.0 * zeta)
}

/// FT of KDS 41 12 00 Table 5.10-1 (the torsional load's spectrum) for r = B / D, the reduced frequency `nm` and the
/// turbulence intensity `iz`.
fn kds_torsion_ft(r: f64, nm: f64, iz: f64) -> f64 {
    let lognormal = |a: f64, s: f64, c: f64| {
        (-0.5 * (((a / c).ln() + 0.5 * s * s) / s).powi(2)).exp()
            / (s * (2.0 * std::f64::consts::PI).sqrt())
    };
    let ns = 8.3 * nm * (1.0 + 0.38 * r.powf(1.5)).powf(0.89);
    let fb = 18.0 * nm / (1.0 + 0.46 * (18.0 * nm).powf(1.8)).powf(2.3);
    let (v1, v2, w1, w2) = if r <= 0.9 {
        (
            2.0 * (r - r * r),
            0.56 * iz / r,
            0.04 / r.sqrt(),
            1.75 * iz.sqrt(),
        )
    } else {
        (0.1 / r, 2.0 * iz * r.sqrt(), 0.06, 0.7 * iz.sqrt())
    };
    let v3 = if r <= 1.0 {
        0.8 * r.powf(-0.2)
    } else {
        0.18 * r
    };
    let w3 = 0.24 * r.powf(-0.4);
    0.8 * fb + v1 * lognormal(ns, v2, v3) + w1 * lognormal(nm, w2, w3)
}

/// A diaphragm's motion in a mode over the top's below which it does not move (another tower beside the one the mode
/// moves): left out of the fit of the shape's exponent (its logarithm would decide the fit).
const STILL: f64 = 1e-9;

/// The motion at the top of a mode's rows (z, mass or inertia, motion; z rising): the top story's rows' mean weighted
/// by their mass or inertia (one diaphragm: its motion). `None` when the top does not move.
fn at_top(rows: &[(f64, f64, f64)]) -> Option<f64> {
    let z = rows.last()?.0;
    let (w, wu) = rows
        .iter()
        .filter(|r| r.0 == z)
        .fold((0.0, 0.0), |(a, b), r| (a + r.1, b + r.1 * r.2));
    let top = wu / w;
    (top != 0.0 && top.is_finite()).then_some(top)
}

/// The torsional mode of a high-rise building: its frequency, the exponent betaT of its shape (the least-squares fit
/// through the origin of ln |a| against ln (z / H) over the diaphragms above the bottom story that turn, a the
/// diaphragm's rotation, 1 at the top), Itot = the diaphragms' moments of inertia about their own centres of mass and
/// IT* = sum I a², each diaphragm a row of its own (two at one story alike). The mode is the one with the largest
/// participation about Z. A diaphragm's rotation is the rigid-body fit of its joints' motion (exact on a rigid
/// diaphragm). `None` when the modes do not give one (no rotation at the top).
fn torsion_mode(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    levels: &[(usize, f64)],
    d: &Dynamics,
) -> Option<(f64, f64, f64, f64)> {
    let mode = d
        .modes
        .iter()
        .filter(|m| m.frequency > 0.0)
        .max_by(|a, b| {
            a.participation[5]
                .powi(2)
                .total_cmp(&b.participation[5].powi(2))
        })?;
    let h = levels.last()?.1;
    // One row per diaphragm (two at one story: each its inertia about its own centre of mass and its rotation).
    let mut rows = Vec::new(); // (z, I, rotation)
    let rows_of = |&(st, z): &(usize, f64)| {
        let name = &model.stories[st].id.0;
        groups
            .iter()
            .filter(move |g| &g.story == name)
            .map(move |g| {
                (
                    z,
                    g.joints
                        .iter()
                        .chain(&g.mass_only)
                        .copied()
                        .collect::<Vec<_>>(),
                )
            })
    };
    for (z, joints) in levels.iter().skip(1).flat_map(rows_of) {
        let at = |j: usize| model.nodes.get(j).map(|n| (n.x, n.y));
        // The centre of mass and the moment of inertia about it.
        let (mut m, mut mx, mut my) = (0.0, 0.0, 0.0);
        for &j in &joints {
            if let (Some(w), Some((x, y))) = (d.masses.get(j), at(j)) {
                m += w[0];
                mx += w[0] * x;
                my += w[0] * y;
            }
        }
        if m <= 0.0 {
            continue;
        }
        let (xc, yc) = (mx / m, my / m);
        let inertia: f64 = joints
            .iter()
            .filter_map(|&j| {
                let (w, (x, y)) = (d.masses.get(j)?, at(j)?);
                Some(w[0] * ((x - xc).powi(2) + (y - yc).powi(2)) + w[5])
            })
            .sum();
        // The rotation: the joints' motion about their own centroid.
        let moving: Vec<(f64, f64, [f64; 2])> = joints
            .iter()
            .filter_map(|&j| {
                let (x, y) = at(j)?;
                Some((x, y, *mode.shape.get(j)?))
            })
            .collect();
        if moving.len() < 2 {
            continue;
        }
        let k = moving.len() as f64;
        let gx = moving.iter().map(|p| p.0).sum::<f64>() / k;
        let gy = moving.iter().map(|p| p.1).sum::<f64>() / k;
        let (mut num, mut den) = (0.0, 0.0);
        for &(x, y, u) in &moving {
            let (dx, dy) = (x - gx, y - gy);
            num += dx * u[1] - dy * u[0];
            den += dx * dx + dy * dy;
        }
        if den > 0.0 {
            rows.push((z, inertia, num / den));
        }
    }
    let top = at_top(&rows)?;
    let (mut num, mut den, mut total, mut star) = (0.0, 0.0, 0.0, 0.0);
    for &(z, i, rz) in &rows {
        let a = rz / top;
        total += i;
        star += i * a * a;
        if a.abs() > STILL && z < h {
            let lz = (z / h).ln();
            num += a.abs().ln() * lz;
            den += lz * lz;
        }
    }
    (den > 0.0 && star > 0.0).then(|| (mode.frequency, num / den, total, star))
}

/// The along-wind mode of a flexible building: its frequency, the exponent beta of its shape mu = (z / H)^beta (the
/// least-squares fit of ln mu against ln (z / H) over the diaphragms that move, mu a diaphragm's centre of mass
/// moving along the wind, 1 at the top) and M / M* (M the diaphragms' masses above the bottom story, M* = sum m mu²),
/// each diaphragm a row of its own (two at one story alike: a second tower's that the mode does not move counts in M
/// only). The mode is the one with the largest mass ratio along the wind, and M*. `None` when the modes do not give
/// one.
fn flexible_mode(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    levels: &[(usize, f64)],
    angle: f64,
    d: &Dynamics,
) -> Option<(f64, f64, f64, f64)> {
    let (s, c) = angle.to_radians().sin_cos();
    // The along-wind mode: the largest participation along the wind (as the mass ratios).
    let mode = d
        .modes
        .iter()
        .filter(|m| m.frequency > 0.0)
        .max_by(|a, b| {
            let r = |m: &DynMode| {
                let (px, py) = (m.participation[0], m.participation[1]);
                px * px * c * c + py * py * s * s
            };
            r(a).total_cmp(&r(b))
        })?;
    let h = levels.last()?.1;
    // One row per diaphragm (two at one story: each at its own centre of mass's motion).
    let mut rows = Vec::new(); // (z, mass, centre-of-mass motion along the wind)
    for &(st, z) in levels.iter().skip(1) {
        let name = &model.stories[st].id.0;
        for g in groups.iter().filter(|g| &g.story == name) {
            let (mut m, mut mu) = (0.0, 0.0);
            for &j in g.joints.iter().chain(&g.mass_only) {
                let mj = d.masses.get(j).map_or(0.0, |w| w[0] * c * c + w[1] * s * s);
                if let Some(u) = mode.shape.get(j) {
                    mu += mj * (u[0] * c + u[1] * s);
                }
                m += mj;
            }
            if m > 0.0 {
                rows.push((z, m, mu / m));
            }
        }
    }
    let top = at_top(&rows)?;
    let (mut num, mut den, mut total, mut star) = (0.0, 0.0, 0.0, 0.0);
    for &(z, m, u) in &rows {
        let mu = u / top;
        total += m;
        star += m * mu * mu;
        if mu > STILL && z < h {
            let lz = (z / h).ln();
            num += mu.ln() * lz;
            den += lz * lz;
        }
    }
    (den > 0.0 && star > 0.0).then(|| (mode.frequency, num / den, total / star, star))
}

/// The joint loads of one automatic wind load, and a line for the notes.
pub fn joint_loads(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    load: &WindAutoLoad,
) -> Result<(crate::seismic::JointLoads, String), crate::Error> {
    joint_loads_and_rows(model, groups, load, None).map(|(l, s, ..)| (l, s))
}

/// [`joint_loads`], a warning for the notes (a flexible building given the rigid gust factor), and the forces per
/// story and diaphragm for the results (none with exposure from areas).
pub fn joint_loads_and_rows(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    load: &WindAutoLoad,
    dynamics: Option<&Dynamics>,
) -> Result<
    (
        crate::seismic::JointLoads,
        String,
        Option<String>,
        Vec<crate::results::LateralLoad>,
    ),
    crate::Error,
> {
    let code = &load.code;
    if code.exposure_from != ExposureFrom::Diaphragms {
        // The frames' loads are frame loads of the case ([`frame_loads`]).
        return corner_joint_loads(model, load).map(|(l, s)| (l, s, None, Vec::new()));
    }
    let step = code.step(load.step);
    let levels = code.range(model).ok_or_else(|| {
        crate::Error::Invalid(format!(
            "load pattern {}: its stories are missing",
            load.pattern
        ))
    })?;
    let dir = |a: f64| {
        let (s, c) = a.to_radians().sin_cos();
        (c, s)
    };
    // The user pressure coefficients: the first pair for the wind at the pattern's angle, the second (if
    // given) for its second wind; a step of all cases at the angle + 90° the other way round.
    let pair = |w: Option<f64>, l: Option<f64>| w.zip(l);
    let first = pair(code.cp_windward, code.cp_leeward);
    let second = pair(code.cp_windward_second, code.cp_leeward_second).or(first);
    let turned = code.all_cases && (step.angle - code.angle - 90.0).abs() < 1e-9;
    let (cp_main, cp_other) = if turned {
        (second, first)
    } else {
        (first, second)
    };
    let (main, notes) = story_forces(model, groups, code, &levels, step.angle, cp_main, dynamics);
    let other = if step.case >= 3 {
        Some(
            story_forces(
                model,
                groups,
                code,
                &levels,
                step.angle - 90.0,
                cp_other,
                dynamics,
            )
            .0,
        )
    } else {
        None
    };
    let (ux, uy) = dir(step.angle);
    let (vx, vy) = dir(step.angle - 90.0);
    // KDS 41 12 00: the across-wind and torsional loads of this step, and the high-rise scale factors.
    let kds = code.standard == WindStandard::Kds41 && !code.simplified;
    let (extra, missing) = if kds && (step.across != 0.0 || step.torsion != 0.0) {
        kds_across_torsion(model, groups, code, &levels, step.angle, dynamics, &main)
    } else {
        (Vec::new(), Vec::new())
    };
    let (sd, sl, st) = if kds && code.high_rise {
        (code.scale_along, code.scale_across, code.scale_torsion)
    } else {
        (1.0, 1.0, 1.0)
    };
    // Per diaphragm level: Fx, Fy, Mz and where they act.
    let mut forces: Vec<(usize, f64, f64, f64, Exposed)> = Vec::new();
    for &(gi, f, e) in &main {
        let (fx, fy, mz) = match step.case {
            1 if kds => {
                let (a, t) = extra
                    .iter()
                    .find(|x| x.0 == gi)
                    .map_or((0.0, 0.0), |x| (x.1, x.2));
                let a = a * step.across * sl;
                (
                    f * sd * ux + a * vx,
                    f * sd * uy + a * vy,
                    t * step.torsion * st,
                )
            }
            1 => (f * ux, f * uy, 0.0),
            2 => (0.75 * f * ux, 0.75 * f * uy, 0.75 * step.e1 * e.width * f),
            _ => {
                let (p, e2) = other
                    .iter()
                    .flatten()
                    .find(|o| o.0 == gi)
                    .map_or((0.0, e), |o| (o.1, o.2));
                let k = if step.case == 3 { 0.75 } else { 0.563 };
                let mz = if step.case == 4 {
                    k * (step.e1 * e.width * f + step.e2 * e2.width * p)
                } else {
                    0.0
                };
                (k * (f * ux + p * vx), k * (f * uy + p * vy), mz)
            }
        };
        forces.push((gi, fx * load.scale, fy * load.scale, mz * load.scale, e));
    }
    let mut out: crate::seismic::JointLoads = Vec::new();
    let (mut sx, mut sy) = (0.0, 0.0);
    for &(gi, fx, fy, mz, e) in &forces {
        sx += fx;
        sy += fy;
        let g = &groups[gi];
        if g.joints.is_empty() {
            continue;
        }
        if !g.semi_rigid {
            let m = g.joints[0];
            let n = &model.nodes[m];
            out.push((
                m,
                [
                    fx,
                    fy,
                    0.0,
                    0.0,
                    0.0,
                    mz + (e.x - n.x) * fy - (e.y - n.y) * fx,
                ],
            ));
        } else {
            // Only the model's own joints take wind: the mesh step's joints in the floor (ids "~n") neither
            // count for the slots nor are loaded (probe wm: meshed floors load as unmeshed ones).
            let own: Vec<usize> = g
                .joints
                .iter()
                .copied()
                .filter(|&j| !model.nodes[j].id.0.starts_with('~'))
                .collect();
            let joints = if own.is_empty() { &g.joints } else { &own };
            out.extend(spread(model, joints, (e.x, e.y), fx, fy, mz));
        }
    }
    // qh as the code writes it (7-22: without Kd).
    let qh = match code.standard {
        WindStandard::Asce722 => notes.qh / code.kd,
        _ => notes.qh,
    };
    let line = if code.standard == WindStandard::Kds41 {
        format!(
            "Wind loads of {} ({}, at {}°): qH {:.6}, GD {:.6}, leeward Cpe {:.6}, Fx {:.4}, Fy {:.4}",
            load.pattern,
            code.standard.name(),
            step.angle,
            qh,
            notes.gust,
            notes.cpl,
            sx,
            sy
        )
    } else {
        format!(
            "Wind loads of {} ({}, step {}: case {} at {}°): qh {:.6}, leeward Cp {:.4}, Fx {:.4}, Fy {:.4}",
            load.pattern,
            code.standard.name(),
            load.step + 1,
            step.case,
            step.angle,
            qh,
            notes.cpl,
            sx,
            sy
        )
    };
    let rows = forces
        .iter()
        .map(|&(gi, fx, fy, mz, e)| crate::results::LateralLoad {
            pattern: load.pattern.clone(),
            story: Id(groups[gi].story.clone()),
            diaphragm: Some(groups[gi].diaphragm.clone()),
            fx,
            fy,
            mz,
            x: e.x,
            y: e.y,
        })
        .collect();
    let mut warning = notes.rigid_fallback.then(|| {
        format!(
            "Warning: wind loads of {}: a flexible building, but the modal case gives no mode along the wind; the rigid building's gust factor GD {:.6} was used",
            load.pattern, notes.gust
        )
    });
    if !missing.is_empty() {
        let w = format!(
            "Warning: wind loads of {}: the modal case gives no mode for the {} load; it is left out",
            load.pattern,
            missing.join(" and ")
        );
        warning = Some(warning.map_or(w.clone(), |x| format!("{x}. {w}")));
    }
    Ok((out, line, warning, rows))
}

/// The unit normal of an area by its corner order (local 3) and each corner's share of its area: a
/// triangle a third each; a quad the integral of its bilinear shape function over the area (in the plane
/// through the lines joining the midpoints of opposite sides); more corners an equal share each. `None`
/// for an area of no size.
fn corner_shares(p: &[[f64; 3]]) -> Option<([f64; 3], Vec<f64>)> {
    use crate::axes::{cross, dot, scale, sub};
    let n = p.len();
    let normal = match n {
        0..=2 => return None,
        3 => cross(sub(p[1], p[0]), sub(p[2], p[0])),
        4 => cross(sub(p[2], p[0]), sub(p[3], p[1])),
        _ => (0..n).fold([0.0; 3], |s, k| {
            let c = cross(p[k], p[(k + 1) % n]);
            [s[0] + c[0], s[1] + c[1], s[2] + c[2]]
        }),
    };
    let len = dot(normal, normal).sqrt();
    if !(len > 0.0) {
        return None;
    }
    let e3 = scale(normal, 1.0 / len);
    if n != 4 {
        // |normal| is twice the area for a triangle and for the polygon sum.
        let area = len / 2.0;
        return Some((e3, vec![area / n as f64; n]));
    }
    // The quad in its plane: axes e1 along the first side, e2 = e3 x e1.
    let d = sub(p[1], p[0]);
    let d = sub(d, scale(e3, dot(d, e3)));
    let e1 = scale(d, 1.0 / dot(d, d).sqrt());
    let e2 = cross(e3, e1);
    let xy: Vec<(f64, f64)> = p
        .iter()
        .map(|&q| (dot(sub(q, p[0]), e1), dot(sub(q, p[0]), e2)))
        .collect();
    const CORNERS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let g = 1.0 / 3f64.sqrt();
    let mut share = vec![0.0; 4];
    // 2 x 2 Gauss points: exact for the shape function times the Jacobian.
    for xi in [-g, g] {
        for eta in [-g, g] {
            let (mut jx, mut jy) = ([0.0; 2], [0.0; 2]);
            for (k, &(a, b)) in CORNERS.iter().enumerate() {
                let (dxi, deta) = (0.25 * a * (1.0 + b * eta), 0.25 * b * (1.0 + a * xi));
                jx[0] += dxi * xy[k].0;
                jx[1] += deta * xy[k].0;
                jy[0] += dxi * xy[k].1;
                jy[1] += deta * xy[k].1;
            }
            let det = jx[0] * jy[1] - jx[1] * jy[0];
            for (k, &(a, b)) in CORNERS.iter().enumerate() {
                share[k] += 0.25 * (1.0 + a * xi) * (1.0 + b * eta) * det;
            }
        }
    }
    Some((e3, share))
}

/// KDS 41 12 00 exposure from areas: qH GD (model force per length²), the height profile's terms and the
/// windward and leeward factors, as the diaphragms' story forces take them ([`kds_story_forces`]): H the story
/// range's height (a typed height is not used), B and D the user's or the diaphragms', GD the user's or the rigid
/// building's (Eqn. 5.6-2).
struct KdsAreaPressures {
    q: f64,
    h: f64,
    zb: f64,
    alpha: f64,
    add: f64,
    lee_scale: f64,
    metre: f64,
}

impl KdsAreaPressures {
    /// The pressure on area `c` at a corner z (model units) above the bottom story, positive along its local 3:
    /// windward qH GD (0.8 kz + 0.05 when D/B > 1) whatever the area's coefficient, leeward qH GD Cp (signed).
    fn pressure(&self, c: &AreaCp, z: f64) -> f64 {
        match c.face {
            Face::Windward => {
                let z = z * self.metre;
                let kz = if self.h <= self.zb {
                    1.0
                } else if z <= self.zb {
                    (self.zb / self.h).powf(2.0 * self.alpha)
                } else {
                    (z.min(0.8 * self.h) / self.h).powf(2.0 * self.alpha)
                };
                self.q * (0.8 * kz + self.add)
            }
            Face::Leeward => self.q * c.cp * self.lee_scale,
        }
    }
}

fn kds_area_pressures(
    model: &Model,
    code: &WindCode,
    levels: &[(usize, f64)],
) -> Result<KdsAreaPressures, String> {
    let metre = model.units.metres();
    let h = levels[levels.len() - 1].1 * metre;
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    let kzr = if h <= zb { low } else { c * h.powf(alpha) };
    let vh = code.speed * code.kd * kzr * code.kzt * code.importance;
    let qh = 0.5 * 1.225 * vh * vh * metre.powi(2) / model.units.newtons();
    let pick = crate::diaphragm::groups(model).ok().and_then(|groups| {
        let at = exposures(model, &groups, code, levels, code.angle);
        kds_pick(model, &groups, &at)
    });
    let b = code.width.or(pick.map(|e| e.width)).unwrap_or(0.0) * metre;
    let d = code.depth.or(pick.map(|e| e.depth)).unwrap_or(0.0) * metre;
    if b <= 0.0 || h <= 0.0 {
        return Err(
            "exposure from areas needs a diaphragm in the story range or the building's width and depth".into(),
        );
    }
    let gust = code
        .gd
        .unwrap_or_else(|| kds_gust_rigid(code.exposure, h, b));
    Ok(KdsAreaPressures {
        q: qh * gust,
        h,
        zb,
        alpha,
        add: if d / b > 1.0 { 0.05 } else { 0.0 },
        lee_scale: if code.exposure == Exposure::D && h > zb {
            (0.97f64 / 0.98).powi(2)
        } else {
            1.0
        },
        metre,
    })
}

/// KDS 41 12 00 Table 5.7-10: the force coefficient CD of an open structure's members by the solid / gross area
/// ratio `phi`: members of flat faces, or round members by d sqrt(qz) up to 5.3 or above (d in m, qz in N/m²).
fn kds_frame_cd(phi: f64, round: bool, d_sqrt_qz: f64) -> f64 {
    let row = if phi < 0.1 {
        [2.0, 1.2, 0.8]
    } else if phi < 0.3 {
        [1.8, 1.3, 0.9]
    } else {
        [1.6, 1.5, 1.1]
    };
    if !round {
        row[0]
    } else if d_sqrt_qz <= 5.3 {
        row[1]
    } else {
        row[2]
    }
}

/// KDS 41 12 00 exposure from frames (an open structure, Eqn. 5.2-3): the wind loads of the frame objects of
/// `model` (before the mesh step) for `load`, as distributed loads along global X and Y, scale 1: per unit length
/// kz qH GD CD b along the wind (the pattern's angle), kz of Table 5.7-1 at the height above the bottom story (as
/// for walls), qH and GD as for areas ([`kds_area_pressures`]), CD of [`kds_frame_cd`] (a round member's qz at the
/// height), b the member's width across the wind: t2 |c2| + t3 |c3| (c2, c3 the wind's parts along local 2 and 3;
/// t3 the section's depth, t2 its width), a round member's diameter sqrt(c2² + c3²), kz qH GD CD at least 650 N/m²
/// (the code's least design wind load of open structures, times the effective area). The part of a member between
/// the bottom and top stories takes wind, in straight stretches between the heights where kz changes its rule,
/// each at most a fortieth of the range's height (kz's curve made into chords; CD at each stretch's middle).
pub fn frame_loads(
    model: &Model,
    load: &WindAutoLoad,
) -> Result<Vec<crate::model::FrameLoad>, crate::Error> {
    use crate::model::{FrameLoad, LoadDir};
    let code = &load.code;
    if !code.exposure_from.frames() {
        return Ok(Vec::new());
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let levels = code
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let p = kds_area_pressures(model, code, &levels).map_err(|m| bad(format!("{what}: {m}")))?;
    let phi = code.solidity.unwrap_or(0.0);
    let metre = model.units.metres();
    let z0 = model.stories[levels[0].0].z;
    let top = levels[levels.len() - 1].1; // model units above the bottom story
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    // qz (N/m²) at z (m) above the bottom story, for a round member's CD.
    let qz = |z: f64| {
        let kzr = if z <= zb { low } else { c * z.powf(alpha) };
        let v = code.speed * code.kd * kzr * code.kzt * code.importance;
        0.5 * 1.225 * v * v
    };
    // kz qH GD at z (model units above the bottom story), model force per length².
    let windward = |z: f64| {
        let w = AreaCp {
            area: Id(String::new()),
            cp: 0.0,
            face: Face::Windward,
        };
        (p.pressure(&w, z) - p.q * p.add) / 0.8
    };
    // The least design wind load of other structures (open structures): 650 N/m² of the effective area.
    let least = 650.0 * metre.powi(2) / model.units.newtons();
    let (sn, cs) = code.angle.to_radians().sin_cos();
    let wind = [cs, sn, 0.0];
    let nodes: std::collections::HashMap<&Id, &crate::model::Node> =
        model.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut out = Vec::new();
    for f in &model.frames {
        let (Some(a), Some(b)) = (nodes.get(&f.nodes[0]), nodes.get(&f.nodes[1])) else {
            continue;
        };
        let (za, zb_) = (a.z - z0, b.z - z0);
        let (lo, hi) = (za.min(zb_).max(0.0), za.max(zb_).min(top));
        if lo > hi + crate::diaphragm::tolerance(model) || (za.max(zb_) < 0.0) || za.min(zb_) > top
        {
            continue;
        }
        let sec = model.sections.iter().find(|s| s.id == f.section);
        let shape = sec.and_then(|s| s.shape.as_ref());
        let field = |k: &str| shape.and_then(|v| v.get(k)).and_then(|v| v.as_f64());
        let kind = shape
            .and_then(|v| v.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let round = matches!(kind, "circle" | "pipe" | "filled_pipe" | "encased_circle");
        let depth = sec
            .and_then(|s| s.depth)
            .or_else(|| field("depth"))
            .or_else(|| field("diameter"));
        let width = sec
            .and_then(|s| s.width)
            .or_else(|| field("width"))
            .or_else(|| field("diameter"));
        let (Some(t3), Some(t2)) = (depth, width) else {
            return Err(bad(format!(
                "{what}: frame {} takes wind from frames, but its section {} has no depth and width",
                f.id, f.section
            )));
        };
        let ax = crate::axes::local_axes([a.x, a.y, a.z], [b.x, b.y, b.z], f.angle);
        let dot = |e: [f64; 3]| e[0] * wind[0] + e[1] * wind[1] + e[2] * wind[2];
        let (c2, c3) = (dot(ax[1]), dot(ax[2]));
        let breadth = if round {
            t3 * (c2 * c2 + c3 * c3).sqrt()
        } else {
            t2 * c2.abs() + t3 * c3.abs()
        };
        if breadth <= 0.0 {
            continue;
        }
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt();
        // Distance from end i at height z (model units above the bottom story).
        let at = |z: f64| {
            if (zb_ - za).abs() > 0.0 {
                (z - za) / (zb_ - za) * len
            } else {
                0.0
            }
        };
        let w_at = |z: f64, zm: f64| {
            let cd = kds_frame_cd(phi, round, t3 * metre * qz(zm * metre).sqrt());
            (windward(z) * cd).max(least) * breadth
        };
        let mut push = |s: f64, e: f64, w1: f64, w2: f64| {
            let (s, e, w1, w2) = if s <= e {
                (s, e, w1, w2)
            } else {
                (e, s, w2, w1)
            };
            if e - s <= 0.0 {
                return;
            }
            for (dir, k) in [(LoadDir::X, cs), (LoadDir::Y, sn)] {
                if k.abs() > 1e-12 {
                    out.push(FrameLoad::Trapezoidal {
                        frame: f.id.clone(),
                        dir,
                        w1: w1 * k,
                        w2: w2 * k,
                        from: Some(s),
                        to: Some(e),
                    });
                }
            }
        };
        if (zb_ - za).abs() <= crate::diaphragm::tolerance(model) {
            // Level: one pressure all along.
            let w = w_at(za, za);
            push(0.0, len, w, w);
            continue;
        }
        // Heights where kz changes its rule, and stretches of at most a fortieth of the range.
        let mut cuts = vec![lo, hi];
        for zc in [zb / metre, 0.8 * top] {
            if zc > lo && zc < hi {
                cuts.push(zc);
            }
        }
        cuts.sort_by(f64::total_cmp);
        let most = top / 40.0;
        for pair in cuts.windows(2) {
            let (z1, z2) = (pair[0], pair[1]);
            let n = (((z2 - z1) / most).ceil() as usize).max(1);
            for k in 0..n {
                let s = z1 + (z2 - z1) * k as f64 / n as f64;
                let e = z1 + (z2 - z1) * (k + 1) as f64 / n as f64;
                let m = 0.5 * (s + e);
                push(at(s), at(e), w_at(s, m), w_at(e, m));
            }
        }
    }
    Ok(out)
}

/// Exposure from areas: works out `load`'s corner forces from the area objects of `model` (before the
/// mesh step), unless done already. Each area with a pressure coefficient takes, at each corner, the
/// pressure q G Cp times the corner's share of the area along its local 3 (+Cp pushes along +3): windward
/// q at the corner's height above the bottom story (at least 15 ft), leeward qh at the top story; a
/// corner below the bottom story takes none. KDS 41 12 00: the pressures of [`KdsAreaPressures`], none at or
/// below the bottom story (a corner above the top story is loaded).
pub fn resolve_areas(model: &Model, load: &mut WindAutoLoad) -> Result<(), crate::Error> {
    let code = &load.code;
    if !code.exposure_from.areas() || !load.corners.is_empty() {
        return Ok(());
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let levels = code
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let zb = model.stories[levels[0].0].z;
    let prof = Profile::new(code, model);
    let qh = prof.q(levels[levels.len() - 1].1);
    let tol = crate::diaphragm::tolerance(model);
    let kds = if code.standard == WindStandard::Kds41 {
        Some(kds_area_pressures(model, code, &levels).map_err(|m| bad(format!("{what}: {m}")))?)
    } else {
        None
    };
    let nodes: std::collections::HashMap<&Id, &crate::model::Node> =
        model.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut corners: Vec<CornerLoad> = Vec::new();
    for c in &code.area_cp {
        let a = model.areas.iter().find(|a| a.id == c.area).ok_or_else(|| {
            bad(format!(
                "{what}: pressure coefficient on unknown area {}",
                c.area
            ))
        })?;
        let pts: Vec<(&Id, [f64; 3])> = a
            .nodes
            .iter()
            .map(|id| {
                nodes
                    .get(id)
                    .map(|n| (id, [n.x, n.y, n.z]))
                    .ok_or_else(|| bad(format!("area {}: unknown node {id}", a.id)))
            })
            .collect::<Result<_, _>>()?;
        let xyz: Vec<[f64; 3]> = pts.iter().map(|p| p.1).collect();
        let (e3, share) =
            corner_shares(&xyz).ok_or_else(|| bad(format!("{what}: area {} has no size", a.id)))?;
        for (k, &(id, q)) in pts.iter().enumerate() {
            let z = q[2] - zb;
            let f = match &kds {
                // KDS: nothing at or below the bottom story.
                Some(_) if z <= tol => continue,
                Some(p) => p.pressure(c, z) * share[k],
                None if z < -tol => continue,
                None => {
                    let qz = match c.face {
                        Face::Windward => prof.q(z),
                        Face::Leeward => qh,
                    };
                    qz * code.gust * c.cp * share[k]
                }
            };
            corners.push(CornerLoad {
                node: id.clone(),
                f: [f * e3[0], f * e3[1], f * e3[2]],
            });
        }
    }
    load.corners = corners;
    Ok(())
}

/// Exposure from areas: the corner forces times the scale, and a line for the notes.
fn corner_joint_loads(
    model: &Model,
    load: &WindAutoLoad,
) -> Result<(crate::seismic::JointLoads, String), crate::Error> {
    let index: std::collections::HashMap<&Id, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let mut out: crate::seismic::JointLoads = Vec::new();
    let mut total = [0.0; 3];
    for c in &load.corners {
        let j = *index.get(&c.node).ok_or_else(|| {
            crate::Error::Invalid(format!(
                "load pattern {}: wind on an area corner at unknown node {}",
                load.pattern, c.node
            ))
        })?;
        let f = c.f.map(|v| v * load.scale);
        for k in 0..3 {
            total[k] += f[k];
        }
        out.push((j, [f[0], f[1], f[2], 0.0, 0.0, 0.0]));
    }
    let line = format!(
        "Wind loads of {} ({}, exposure from areas: {} areas): Fx {:.4}, Fy {:.4}, Fz {:.4}",
        load.pattern,
        load.code.standard.name(),
        load.code.area_cp.len(),
        total[0],
        total[1],
        total[2]
    );
    Ok((out, line))
}

/// A semi-rigid diaphragm's force (fx, fy) and moment mz spread over its joints by their spacing across
/// the force (see the module notes); `c` is the point the force acts at.
fn spread(
    model: &Model,
    joints: &[usize],
    c: (f64, f64),
    fx: f64,
    fy: f64,
    mz: f64,
) -> crate::seismic::JointLoads {
    let f = fx.hypot(fy);
    if f == 0.0 {
        return Vec::new();
    }
    let (ux, uy) = (fx / f, fy / f);
    let tol = crate::diaphragm::tolerance(model);
    // (joint, across, along) relative to the point.
    let mut p: Vec<(usize, f64, f64)> = joints
        .iter()
        .map(|&j| {
            let (dx, dy) = (model.nodes[j].x - c.0, model.nodes[j].y - c.1);
            (j, -dx * uy + dy * ux, dx * ux + dy * uy)
        })
        .collect();
    p.sort_by(|a, b| a.1.total_cmp(&b.1));
    // Joints on one line along the force (the same position across it) take the line's first position.
    let mut i = 0;
    while i < p.len() {
        let mut k = i + 1;
        while k < p.len() && p[k].1 - p[i].1 <= tol {
            k += 1;
        }
        let s = p[i].1;
        for q in p[i..k].iter_mut() {
            q.1 = s;
        }
        i = k;
    }
    let (lo, hi) = (p[0].1, p[p.len() - 1].1);
    if hi - lo <= tol {
        // All on one line along the force: the most windward joint takes it.
        let w = p
            .iter()
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map_or(joints[0], |q| q.0);
        return vec![(w, [fx, fy, 0.0, 0.0, 0.0, mz])];
    }
    // The width across the force in m = min(n - 1, 9) equal steps: m + 1 slots from one extreme to the
    // other. Each joint goes to its nearest slot (on the edge between two, the lower one), each slot keeps
    // its most windward joint. The line through the middle of the extents (the point, unless exposure
    // widths are given) is an edge when m is odd: its most leeward joint goes to the slot above it, so the
    // line's most windward joint takes the half distance to the line before, the most leeward the half to
    // the line after.
    let m = (p.len() - 1).min(9);
    let step = (hi - lo) / m as f64;
    let slot_of = |s: f64| -> usize {
        let e = (s - lo) / step + 0.5;
        let k = e.floor();
        let k = if k > 0.0 && (e - k) * step <= tol {
            k - 1.0
        } else {
            k
        };
        k.clamp(0.0, m as f64) as usize
    };
    let mut slot: Vec<usize> = p.iter().map(|q| slot_of(q.1)).collect();
    if m % 2 == 1 {
        let mid = (lo + hi) / 2.0;
        let on: Vec<usize> = (0..p.len())
            .filter(|&k| (p[k].1 - mid).abs() <= tol)
            .collect();
        if on.len() > 1 {
            if let Some(&lee) = on.iter().max_by(|&&a, &&b| p[a].2.total_cmp(&p[b].2)) {
                slot[lee] = m.div_ceil(2);
            }
        }
    }
    let mut best: Vec<Option<usize>> = vec![None; m + 1];
    for (k, q) in p.iter().enumerate() {
        let b = &mut best[slot[k]];
        if b.is_none_or(|w| q.2 < p[w].2) {
            *b = Some(k);
        }
    }
    let p: Vec<(usize, f64, f64)> = best.into_iter().flatten().map(|k| p[k]).collect();
    let n = p.len();
    let width = p[n - 1].1 - p[0].1;
    let share: Vec<f64> = (0..n)
        .map(|k| {
            let lo = if k > 0 { p[k - 1].1 } else { p[k].1 };
            let hi = if k + 1 < n { p[k + 1].1 } else { p[k].1 };
            (hi - lo) / 2.0
        })
        .collect();
    let sc: f64 = (0..n).map(|k| share[k] * p[k].1).sum::<f64>() / width;
    let den: f64 = (0..n).map(|k| share[k] * (p[k].1 - sc).powi(2)).sum();
    (0..n)
        .filter(|&k| share[k] != 0.0)
        .map(|k| {
            let mut v = f * share[k] / width;
            if den > 0.0 {
                v -= mz * share[k] * (p[k].1 - sc) / den;
            }
            (p[k].0, [v * ux, v * uy, 0.0, 0.0, 0.0, 0.0])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leeward_cp_follows_figure_27_3_1() {
        for (lb, cp) in [
            (0.5, 0.5),
            (1.0, 0.5),
            (1.2, 0.46),
            (2.0, 0.3),
            (3.0, 0.25),
            (4.0, 0.2),
            (9.0, 0.2),
        ] {
            assert!((leeward_cp(lb) - cp).abs() < 1e-12, "L/B {lb}");
        }
    }

    /// Probe wa's walls: a trapezoid (5 m at the bottom, 3 m at the top, 3 m high) gives its bottom corners
    /// 3.25 m² each and its top corners 2.75 m²; a triangle a third each; a rectangle drawn the other way
    /// round a quarter each, its normal turned.
    #[test]
    fn corner_shares_match_the_probe() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
        let (n, s) = corner_shares(&[
            [26.0, 0.0, 3.5],
            [26.0, 5.0, 3.5],
            [26.0, 5.0, 6.5],
            [26.0, 2.0, 6.5],
        ])
        .unwrap();
        assert!(close(n[0], 1.0), "{n:?}");
        for (got, want) in s.iter().zip([3.25, 3.25, 2.75, 2.75]) {
            assert!(close(*got, want), "{s:?}");
        }
        let (n, s) =
            corner_shares(&[[26.0, 0.0, 0.0], [26.0, 5.0, 0.0], [26.0, 5.0, 3.5]]).unwrap();
        assert!(
            close(n[0], 1.0) && s.iter().all(|v| close(*v, 8.75 / 3.0)),
            "{s:?}"
        );
        let (n, s) = corner_shares(&[
            [20.0, 0.0, 0.0],
            [20.0, 0.0, 3.5],
            [20.0, 5.0, 3.5],
            [20.0, 5.0, 0.0],
        ])
        .unwrap();
        assert!(
            close(n[0], -1.0) && s.iter().all(|v| close(*v, 4.375)),
            "{s:?}"
        );
        assert!(corner_shares(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).is_none());
    }

    /// ASCE 7-22: Kz at 15 ft is 2.41 (15 / zg)^(2/α) (C 0.851, D 1.035; Table 26.10-1 rounds to 0.85 and 1.03),
    /// and probe w22's roof force of the 5 m wide floor (V0: L/B 1.2, leeward Cp 0.46) is 11.4405 kN.
    #[test]
    fn asce722_kz_and_story_force_match_the_probe() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": []}"#,
        )
        .unwrap();
        let base = 0.00256 * 0.85 * 115f64.powi(2) * PSF / 1000.0; // Kd V² in kN/m², Kz 1
        for (exposure, kz) in [("C", 0.85115), ("D", 1.03505)] {
            let code: WindCode = serde_json::from_str(&format!(
                r#"{{"speed": 115, "exposure": "{exposure}", "standard": "asce7-22"}}"#
            ))
            .unwrap();
            let prof = Profile::new(&code, &model);
            assert!((prof.q(1.0) / base - kz).abs() < 1e-5, "{exposure}");
        }
        let code: WindCode =
            serde_json::from_str(r#"{"speed": 115, "standard": "asce7-22"}"#).unwrap();
        let prof = Profile::new(&code, &model);
        let f = 5.0 * 0.85 * (0.8 * prof.reactions(9.5, 12.5).1 + 0.46 * prof.q(12.5) * 1.5);
        assert!((f - 11.4405).abs() < 5e-5, "{f}");
    }

    /// A 12 x 5 floor of two areas, the wind along +Y (lines x 0, 6, 12 across it; m = 5, so the middle line
    /// x 6 is a slot edge) with the force point given off the middle, on the line x 0 (exposure widths): the
    /// middle line still splits (its windward and leeward joint a quarter each) and the line x 0 gives its
    /// share to its windward joint only.
    #[test]
    fn slots_split_the_middle_line_with_the_point_off_the_middle() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "frames": [], "supports": [],
                "nodes": [{"id": "A", "x": 0, "y": 0, "z": 3}, {"id": "B", "x": 6, "y": 0, "z": 3},
                          {"id": "C", "x": 12, "y": 0, "z": 3}, {"id": "D", "x": 0, "y": 5, "z": 3},
                          {"id": "E", "x": 6, "y": 5, "z": 3}, {"id": "F", "x": 12, "y": 5, "z": 3}]}"#,
        )
        .unwrap();
        let loads = spread(&model, &[0, 1, 2, 3, 4, 5], (0.0, 2.5), 0.0, 10.0, 0.0);
        let got = |j: usize| {
            loads
                .iter()
                .filter(|l| l.0 == j)
                .map(|l| l.1[1])
                .sum::<f64>()
        };
        for (j, want) in [(0, 2.5), (1, 2.5), (2, 2.5), (3, 0.0), (4, 2.5), (5, 0.0)] {
            assert!(
                (got(j) - want).abs() < 1e-12,
                "joint {j}: {} against {want}",
                got(j)
            );
        }
    }

    #[test]
    fn story_force_matches_the_probe() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": []}"#,
        )
        .unwrap();
        let code: WindCode = serde_json::from_str(r#"{"speed": 115}"#).unwrap();
        let prof = Profile::new(&code, &model);
        // 15 ft = 4.572 m: constant below.
        assert!((prof.q(1.0) - prof.q(4.572)).abs() < 1e-12);
        // A constant pressure: half to each end.
        let (bot, top) = prof.reactions(0.0, 3.0);
        assert!((bot - 1.5 * prof.q(0.0)).abs() < 1e-12 && (top - bot).abs() < 1e-12);
        // Exposure C, V 115 mph, Kd 0.85 at 12.5 m: 1.4455 kN/m² (probe w, leeward share).
        let qh = prof.q(12.5);
        assert!((qh - 1.44550).abs() < 1e-5, "{qh}");
        // Probe w, W0: the roof of a 5 m wide floor, 3 m story below (L/B 1.2, leeward Cp 0.46): 11.4802 kN.
        let top = prof.reactions(9.5, 12.5).1;
        let f = 5.0 * 0.85 * (0.8 * top + 0.46 * qh * 1.5);
        assert!((f - 11.4802).abs() < 5e-5, "{f}");
    }

    /// KDS 41 12 00 gust factors as the reference program reported them (probes kx, kt; 7 digits): under zb the
    /// turbulence at H (terrain A at 12.5 m: 3.559173; the code's, at zb, would be 3.1406), k = −0.33 when H < B
    /// (Y wind, B 12 m on a 32 m building: k stays 0.33; 12.5 m with B 12: 0.33), LH above 30 m.
    #[test]
    fn kds_gust_factor_matches_the_reference() {
        for (t, h, b, gd) in [
            (Exposure::A, 12.5, 5.0, 3.559173),
            (Exposure::B, 12.5, 5.0, 2.539219),
            (Exposure::C, 12.5, 5.0, 2.10862),
            (Exposure::D, 12.5, 5.0, 1.873816),
            (Exposure::B, 6.0, 5.0, 2.929714),
            (Exposure::D, 3.5, 5.0, 2.097742),
            (Exposure::B, 32.0, 5.0, 2.138763),
            (Exposure::B, 32.0, 12.0, 2.116996),
            (Exposure::C, 20.0, 5.0, 1.986504),
        ] {
            let g = kds_gust_rigid(t, h, b);
            assert!((g - gd).abs() < 1e-6, "{t:?} H {h} B {b}: {g}");
        }
    }

    /// The KDS flexible gust factor (probe kf, the 32 m tower) gives the program's GD (terrain B, X wind: the X mode
    /// 0.8204 Hz, beta 0.955097, M 400.871 t, M* 194.276 t, damping 0.01: 2.316197 read back).
    #[test]
    fn kds_flexible_gust_factor_is_near_the_reference() {
        let vh = 30.0 * 0.45 * 32f64.powf(0.22);
        let g = kds_gust_flexible(
            Exposure::B,
            32.0,
            5.0,
            0.820392,
            0.955097,
            400.8708 / 194.27564,
            0.01,
            vh,
        );
        assert!((g - 2.316197).abs() < 5e-6, "{g}");
    }

    /// KDS 41 12 00 on probe kx's tower (12 x 5 m, stories 3.5, 3, 3, 3 m), wind along X, terrain B, V0 30: qH =
    /// ½ 1.225 (30 × 0.81)² = 361.675 N/m², GD 2.539219, D/B 2.4 so 0.85 and 0.35; the roof's force 8.265 kN
    /// (pattern XB, 7.5 m² of wall at 0.8277 kN/m²).
    #[test]
    fn kds_story_force_matches_the_probe() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": [],
                "stories": [{"id": "Base", "z": 0}, {"id": "S1", "z": 3.5}, {"id": "S2", "z": 6.5}, {"id": "S3", "z": 9.5},
                            {"id": "S4", "z": 12.5}]}"#,
        )
        .unwrap();
        let code: WindCode = serde_json::from_str(
            r#"{"speed": 30, "exposure": "B", "kd": 1, "standard": "kds41-12-00"}"#,
        )
        .unwrap();
        let levels = code.range(&model).unwrap();
        let at = (1..5)
            .map(|li| {
                let e = Exposed {
                    width: 5.0,
                    depth: 12.0,
                    x: 6.0,
                    y: 2.5,
                };
                (li, li - 1, e)
            })
            .collect();
        let (out, notes) = kds_story_forces(&model, &[], &code, &levels, at, 0.0, None);
        assert!((notes.qh - 0.361675).abs() < 1e-6, "{}", notes.qh);
        assert!((notes.gust - 2.539219).abs() < 1e-6 && notes.cpl == 0.35);
        let roof = out.last().unwrap().1;
        assert!((roof - 8.265351).abs() < 1e-5, "{roof}");
    }

    /// The torsional load with its resonant part against the reference results' generated moments (study S2,
    /// sweep probe: a 32 m tower of eight 4 m stories, 5 m wide across an X wind, mode nT 0.9069 Hz, betaT 0.94798,
    /// Itot / IT* = 10646.2042 / 5163.2233): the moments at the roof, at 16 m and at 4 m (kN m) of four patterns,
    /// terrains A to C, B / D 0.42 to 1.43 (both branches of Table 5.10-1), V0 26 and 37 m/s, typed heights 32 and
    /// 46 m.
    #[test]
    fn kds_torsion_resonance_matches_the_reference() {
        let (n, beta, ratio) = (0.9069104190552456, 0.94798158914, 10646.2042 / 5163.2232895);
        let hs: f64 = 32.0;
        // (terrain, V0, typed height, B, D, moments at 32, 16 and 4 m)
        let cases = [
            (
                Exposure::B,
                26.0,
                32.0,
                5.0,
                12.0,
                [3.484798299533227, 6.969501605786149, 6.974106247399746],
            ),
            (
                Exposure::B,
                26.0,
                32.0,
                5.0,
                3.5,
                [13.388610578252923, 26.830707323820327, 26.941416122641495],
            ),
            (
                Exposure::A,
                26.0,
                32.0,
                5.0,
                12.0,
                [1.7820112668425627, 3.5641490935438465, 3.565544598315687],
            ),
            (
                Exposure::C,
                37.0,
                46.0,
                4.0,
                6.0,
                [10.834196782170416, 21.84346292140503, 22.100393159710897],
            ),
        ];
        for (t, v0, ht, b, d, want) in cases {
            let (alpha, zb, zg, _, c) = kds_terrain(t);
            let vh = v0 * c * hs.powf(alpha);
            let qh = 0.5 * 1.225 * vh * vh;
            let r = b / d;
            let m0 = 1.8 * kds_peak(n) * (0.04 * r * r + 0.02) * qh * 25.0 * hs / ht / 1000.0;
            let m = |z: f64| {
                m0 * (1.0
                    + kds_torsion_resonance(r, n * d / vh, beta, ratio, z, ht, zb, zg, alpha, 0.01))
                .sqrt()
            };
            let at = |level: f64| {
                let mut f = reactions(m, level - 4.0, level).1;
                if level < hs {
                    f += reactions(m, level, level + 4.0).0;
                }
                f
            };
            for (z, w) in [32.0, 16.0, 4.0].into_iter().zip(want) {
                let got = at(z);
                assert!(
                    ((got - w) / w).abs() < 1e-9,
                    "{t:?} {b} x {d}, {z} m: {got} against {w}"
                );
            }
        }
    }

    /// The wind response at the top (5.14, the code text) on study S4's base model: probe HT's 32 m tower, 5 m
    /// across and 12 m along an X wind, V0 30 m/s, terrain B, its modes (along X 0.82039 Hz, M* 194.2756 t, beta
    /// 0.955097; across 0.79021 Hz, 183.0417 t; torsion 0.90691 Hz, betaT 0.94798, IT* 5163.2233 t m²), damping 0.01
    /// for the displacements and 0.015, 0.02, 0.025 for the accelerations. The along-wind values and the across-wind
    /// acceleration are the reference program's (they agree with the code); the across-wind displacement is the code
    /// text (the spectrum's exponent 0.8) and the torsional ones too (the code's size and lambda of the along-wind
    /// beta), both worked out by the study from the same inputs (the program: 2.872718e-6 rad, 1.005030e-5 rad/s²).
    #[test]
    fn kds_wind_response_matches_the_code() {
        let got = kds_response(&ResponseInputs {
            terrain: Exposure::B,
            v0: 30.0,
            kzt: 1.0,
            h: 32.0,
            b: 5.0,
            d: 12.0,
            along: (0.8203925344707395, 0.955097, 194.2756e3),
            across: Some((0.7902075604614877, 183.0417e3)),
            torsion: Some((0.9069104190552233, 5163.2233e3)),
            damping: [0.01; 3],
            damping_accel: [0.015, 0.02, 0.025],
        });
        let want = [
            0.012227041711002964,
            0.026852125632372586,
            0.022317619774671928,
            0.08619374511571899,
            0.0028650854007815207,
            0.010020871420641782,
        ];
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            let g = g.expect("a value");
            assert!(((g - w) / w).abs() < 1e-6, "value {k}: {g} against {w}");
        }
    }
}
