use crate::model::{
    is_default, is_zero, is_zero_usize, one, AreaLoad, FrameLoad, Id, MassLoad, NodeLoad, WindLoad,
};
use serde::{Deserialize, Serialize};

/// P-Delta options: a geometric stiffness added to the stiffness of every case (load cases, the modal
/// case and so spectrum cases, combinations).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PDelta {
    #[serde(default)]
    pub method: PDeltaMethod,
    /// The P-Delta load of the `loads` method: load patterns (in files without patterns, load cases)
    /// times scale factors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<MassLoad>,
}

/// What the analysis does when the structure is unstable (a direction without stiffness: a part not
/// held, a mechanism).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnInstability {
    /// A tiny stiffness is put in each such direction and the analysis goes on; the directions are
    /// listed with the results, which are not reliable at and near them.
    #[default]
    Continue,
    /// The analysis stops with the first such joint and direction.
    Stop,
}

impl OnInstability {
    pub(super) fn is_default(&self) -> bool {
        *self == OnInstability::Continue
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PDeltaMethod {
    /// No P-Delta.
    #[default]
    None,
    /// Non-iterative, from the mass: every joint with mass pulls sideways by its weight over its height
    /// above the base, as a negative spring to the ground (UX, UY).
    Mass,
    /// Iterative, from loads: the axial forces of the P-Delta load (solved with P-Delta) give the frames
    /// and shells their geometric stiffness.
    Loads,
}

/// A modal case: `modes` Eigen vectors (default 12; fewer when the model has fewer mass DOFs), or with
/// `"type": "ritz"` that many load-dependent Ritz vectors from the starting loads `starts`
/// (docs/phases/RITZ_PLAN.md).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModalCase {
    #[serde(default = "modal_id")]
    pub id: Id,
    #[serde(default = "twelve")]
    pub modes: usize,
    #[serde(rename = "type", default, skip_serializing_if = "is_default")]
    pub kind: ModalType,
    /// Ritz starting loads, in order (the order matters when the modes run out mid-cycle).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starts: Vec<RitzStart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModalType {
    #[default]
    Eigen,
    Ritz,
}

/// One starting load of a Ritz case: a ground acceleration (its load is the mass times a unit
/// acceleration in that direction) or a load pattern's loads. `cycles` limits the vectors it
/// generates (the first static solve is cycle 1); 0 or missing = no limit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RitzStart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accel: Option<Accel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Id>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub cycles: usize,
    /// The pattern's loads, written here by [`Model::with_patterns`] (the mesh step then treats them
    /// like a load case's). Not for input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<Box<LoadCase>>,
}

/// A ground acceleration direction of a Ritz starting load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accel {
    UX,
    UY,
    UZ,
    RX,
    RY,
    RZ,
}

impl Accel {
    /// The global direction: 0 to 5 (UX UY UZ RX RY RZ).
    pub fn dir(self) -> usize {
        self as usize
    }
}

impl RitzStart {
    /// The name of this start in results: the direction or the pattern.
    pub fn name(&self) -> String {
        match (&self.accel, &self.pattern) {
            (Some(a), _) => format!("{a:?}"),
            (None, Some(p)) => p.to_string(),
            _ => String::new(),
        }
    }
}

fn modal_id() -> Id {
    Id("Modal".into())
}

fn twelve() -> usize {
    12
}

/// One part of a load case: a load pattern times `scale`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternLoad {
    pub pattern: Id,
    #[serde(default = "one")]
    pub scale: f64,
}

/// A linear static load case: the load patterns in `loads` times their scale factors, plus loads of its
/// own (files written before load patterns keep their loads on the case).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LoadCase {
    pub id: Id,
    /// Load patterns and scale factors; [`Model::with_patterns`] writes them into the case's own lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<PatternLoad>,
    #[serde(default)]
    pub node_loads: Vec<NodeLoad>,
    /// Loads on frames. Older files call this list `member_loads`.
    #[serde(default, alias = "member_loads")]
    pub frame_loads: Vec<FrameLoad>,
    /// Uniform loads on areas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_loads: Vec<AreaLoad>,
    /// User wind loads (from the case's patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wind_loads: Vec<WindLoad>,
    /// Automatic seismic loads (from the case's patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seismic_loads: Vec<crate::model::lateral::seismic::SeismicLoad>,
    /// Automatic wind loads (from the case's patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_wind: Vec<crate::model::lateral::wind::WindAutoLoad>,
    /// Self-weight multiplier of the load case (usually 1 for Dead); missing = 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub self_weight: f64,
    /// Set by the mesh step when the case loads a Membrane floor: the same loads as a mass source counts
    /// them. Their mass is taken at the floor's element corners, like element mass, not after the load
    /// transfer to the beams (probe 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_loads: Option<Box<LoadCase>>,
    /// Short-term cracked floors (see [`crate::cracked`]); missing = a linear case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cracked: Option<crate::model::cracking::CrackedCase>,
}

/// Load combination types in common use (Absolute Add and Range Add are left out).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComboType {
    /// Sum of scaled results.
    LinearAdd,
    /// Largest and smallest of the scaled results.
    Envelope,
    /// Square root of the sum of the squared scaled results, as a maximum (+) and a minimum (-). A part
    /// with a maximum and a minimum counts with the larger of their sizes.
    Srss,
}

/// One part of a combination: a load case or another combination, times `scale`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComboItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combo: Option<Id>,
    pub scale: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadCombination {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: ComboType,
    pub items: Vec<ComboItem>,
}

/// Marks a step of a multi-step case or combination in the id it runs under (`step_id`), and a combination
/// made only to work others out (never handed on).
pub const STEP_MARK: char = '\u{1f}';

/// The id step `n` (1-based) of a multi-step case or combination runs under.
pub fn step_id(id: &Id, n: usize) -> Id {
    Id(format!("{}{STEP_MARK}{n}", id.0))
}

/// The id and step a result is shown with: (`id`, None) for an id with no step; None for a combination
/// made only to work others out.
pub fn shown_id(id: &Id) -> Option<(Id, Option<usize>)> {
    if id.0.starts_with(STEP_MARK) {
        return None;
    }
    match id.0.rsplit_once(STEP_MARK) {
        Some((base, n)) => Some((Id(base.to_string()), n.parse().ok())),
        None => Some((id.clone(), None)),
    }
}

impl LoadCase {
    /// The same loads times `s`.
    pub fn scaled(&self, s: f64) -> LoadCase {
        let mut c = self.clone();
        c.self_weight *= s;
        for l in &mut c.node_loads {
            for v in [
                &mut l.fx, &mut l.fy, &mut l.fz, &mut l.mx, &mut l.my, &mut l.mz,
            ] {
                *v *= s;
            }
        }
        for l in &mut c.frame_loads {
            match l {
                FrameLoad::Uniform { w, .. } => *w *= s,
                FrameLoad::Trapezoidal { w1, w2, .. } => {
                    *w1 *= s;
                    *w2 *= s;
                }
                FrameLoad::Point { p, .. } => *p *= s,
            }
        }
        for l in &mut c.area_loads {
            l.q *= s;
        }
        for l in &mut c.wind_loads {
            l.fx *= s;
            l.fy *= s;
            l.mz *= s;
        }
        for l in &mut c.seismic_loads {
            l.scale *= s;
        }
        for l in &mut c.auto_wind {
            l.scale *= s;
        }
        c
    }

    /// Adds `other`'s loads and self-weight multiplier times `s` to this case.
    pub fn add(&mut self, other: &LoadCase, s: f64) {
        let part = other.scaled(s);
        self.node_loads.extend(part.node_loads);
        self.frame_loads.extend(part.frame_loads);
        self.area_loads.extend(part.area_loads);
        self.wind_loads.extend(part.wind_loads);
        self.seismic_loads.extend(part.seismic_loads);
        self.auto_wind.extend(part.auto_wind);
        self.self_weight += part.self_weight;
    }
}
