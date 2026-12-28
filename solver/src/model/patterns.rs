use crate::model::{
    is_default, is_false, is_one_u, is_zero, AreaLoad, FrameLoad, Id, LoadDir, NodeLoad,
};
use serde::{Deserialize, Serialize};

/// Load pattern types. The type does not change the analysis; it is kept for automatic combinations,
/// live load reduction and design.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PatternType {
    Dead,
    SuperDead,
    Live,
    ReducibleLive,
    RoofLive,
    Snow,
    Seismic,
    Wind,
    Temperature,
    Hydrostatic,
    Construction,
    Notional,
    #[default]
    Other,
}

/// Loads a pattern makes by itself from its settings (automatic lateral loads).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AutoLoad {
    /// Story forces given per story and diaphragm (`wind_loads`), e.g. from a wind tunnel.
    UserWind,
    /// Story forces given per story and diaphragm (`wind_loads`) on a Seismic pattern, each with an
    /// eccentricity ratio when it acts at the centre of mass.
    UserSeismic,
    /// ASCE 7-16: on a Seismic pattern the equivalent lateral forces (`seismic`; [`crate::seismic`]), on a
    /// Wind pattern the wind loads (`wind`; [`crate::wind`]).
    #[serde(rename = "asce7-16")]
    Asce716,
    /// ASCE 7-22: on a Wind pattern the wind loads (`wind`; [`crate::wind`]), on a Seismic pattern the
    /// equivalent lateral forces (`seismic_spectrum`; [`crate::seismic::SpectrumSeismic`]).
    #[serde(rename = "asce7-22")]
    Asce722,
    /// KDS 41 17 00:2022 on a Seismic pattern (`seismic_spectrum`).
    #[serde(rename = "kds41-17-00")]
    Kds,
    /// KDS 41 12 00:2022 on a Wind pattern (`wind`: V0 in m/s as `speed`, the terrain A to D as `exposure`,
    /// `kd`, `kzt`, `importance`; [`crate::wind`]).
    #[serde(rename = "kds41-12-00")]
    KdsWind,
}

impl AutoLoad {
    /// The wind code edition of a Wind pattern's `auto`.
    pub fn wind_standard(self) -> crate::model::lateral::wind::WindStandard {
        match self {
            AutoLoad::Asce722 => crate::model::lateral::wind::WindStandard::Asce722,
            AutoLoad::KdsWind => crate::model::lateral::wind::WindStandard::Kds41,
            _ => crate::model::lateral::wind::WindStandard::Asce716,
        }
    }
}

/// Where a user wind load acts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindPoint {
    /// At its diaphragm's centre of mass at that story (from the mass source, in the same run).
    #[default]
    CentreOfMass,
    /// At the row's (x, y).
    Coordinates,
}

/// How a user wind load reaches a semi-rigid diaphragm (on a rigid one it acts through the constraint).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindSemiRigid {
    /// Into the floor element under the point, by its shape functions.
    #[default]
    Floor,
    /// Spread over the diaphragm's joints at that story as a rigid floor's inertia forces.
    Mass,
    /// Tied in plane to the diaphragm's joint object nearest its centre of mass.
    NearestJoint,
    /// Spread over the diaphragm's joints at that story by mass, the moment about the centre of mass as
    /// joint moments in proportion to each joint's share of the force (as automatic seismic loads reach a
    /// semi-rigid floor).
    MassMoments,
}

/// A user wind load: Fx, Fy and Mz on the floor of `diaphragm` at `story`, at its centre of mass or at
/// (`x`, `y`) (`point`); on a semi-rigid diaphragm as `semi_rigid` says. The analysis turns it into joint
/// loads ([`crate::diaphragm`]); no joint is added.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WindLoad {
    pub story: Id,
    pub diaphragm: Id,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fx: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fy: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mz: f64,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// Set from the pattern's `wind_point` when its loads go into a case.
    #[serde(default, skip_serializing_if = "is_default")]
    pub point: WindPoint,
    /// Set from the pattern's `wind_semi_rigid` when its loads go into a case.
    #[serde(default, skip_serializing_if = "is_default")]
    pub semi_rigid: WindSemiRigid,
    /// A user seismic load at the centre of mass: the eccentricity as a ratio of the diaphragm's width at
    /// right angles to each force (+: towards +Y for Fx, +X for Fy).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ecc_ratio: f64,
    /// The load set (1, 2, ...; missing = 1): a pattern with several sets has one step per set.
    #[serde(default, skip_serializing_if = "is_one_u")]
    pub set: usize,
}

/// A load pattern: joint, frame and area loads and a self-weight multiplier, under one name.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadPattern {
    pub id: Id,
    #[serde(rename = "type", default)]
    pub kind: PatternType,
    /// Automatic loads of the pattern (a Wind pattern's `"user-wind"`); missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoLoad>,
    /// The loads of `"auto": "user-wind"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wind_loads: Vec<WindLoad>,
    /// Where the user wind loads act (missing = their diaphragm's centre of mass).
    #[serde(default, skip_serializing_if = "is_default")]
    pub wind_point: WindPoint,
    /// How the user wind loads reach a semi-rigid diaphragm (missing = into the floor).
    #[serde(default, skip_serializing_if = "is_default")]
    pub wind_semi_rigid: WindSemiRigid,
    /// The settings of `"auto": "asce7-16"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seismic: Option<crate::model::lateral::seismic::SeismicCode>,
    /// The settings of `"auto": "asce7-16"`, `"asce7-22"` or `"kds41-12-00"` on a Wind pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<crate::model::lateral::wind::WindCode>,
    /// The settings of `"auto": "asce7-22"` or `"kds41-17-00"` on a Seismic pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seismic_spectrum: Option<crate::model::lateral::seismic::SpectrumSeismic>,
    /// Whether the loads may act reversed (kept for automatic combinations; no effect now).
    #[serde(default, skip_serializing_if = "is_false")]
    pub reversible: bool,
    /// Self-weight multiplier (usually 1 for Dead); missing = 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub self_weight: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_loads: Vec<NodeLoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frame_loads: Vec<FrameLoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_loads: Vec<AreaLoad>,
    /// A notional load: `ratio` times the vertical part of another pattern's loads (its self-weight too), in
    /// global X or Y at the same places, added to this pattern's own loads; missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notional: Option<Notional>,
}

/// The notional load of a pattern ([`LoadPattern::notional`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notional {
    /// The pattern whose loads it follows (not a notional one).
    pub pattern: Id,
    pub ratio: f64,
    /// X or Y.
    pub dir: LoadDir,
}

impl LoadPattern {
    /// Whether this pattern's automatic loads take their periods from the modes.
    pub fn needs_modes(&self) -> bool {
        use crate::model::lateral::seismic::PeriodKind;
        self.seismic
            .as_ref()
            .is_some_and(|s| s.period == PeriodKind::Program)
            || self
                .seismic_spectrum
                .as_ref()
                .is_some_and(|s| s.period == PeriodKind::Program)
            || self.wind.as_ref().is_some_and(|w| {
                (w.flexible && w.gd.is_none())
                    || (w.high_rise && (w.across || w.torsion))
                    || w.response
            })
    }
}
