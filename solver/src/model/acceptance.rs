use crate::model::Id;
use serde::{Deserialize, Serialize};

/// A named limit state in the model's ordered list (`limit_states`). Not analysis input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitState {
    pub id: Id,
}

/// Acceptance checks over record sets (`acceptance`). Not analysis input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Acceptance {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<AcceptanceCheck>,
}

impl Acceptance {
    pub fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }
}

/// What an acceptance check measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceQuantity {
    StoryDrift,
    Components,
    Force,
    Capacity,
}

/// Where or when an acceptance check is read:
/// - `end`: residual story drift at the last step (`story_drift` only);
/// - `top` / `bottom`: pier cut location at a story (`force` with `piers` only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceAt {
    End,
    Top,
    Bottom,
}

/// How demands across the records of a record set are reduced before dividing by the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceStatistic {
    Mean,
    Max,
}

/// What `gamma` multiplies in a force-controlled acceptance check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactorOn {
    /// `gamma` multiplies the seismic increment `F_u - F_g` (per sign):
    /// `max(|F_g + gamma E+|, |F_g - gamma E-|)`.
    #[default]
    Earthquake,
    /// `gamma` multiplies the total peak demand: `gamma * stat(max(|Max_r|, |Min_r|))`.
    Total,
}

/// Nominal capacity of a force-controlled target: a positive number in force units, or a
/// deferred source object (`{"from": "rebar"}` / `{"from": "design"}`) refused by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CapacitySpec {
    Value(f64),
    From { from: String },
}

impl CapacitySpec {
    /// Returns the numeric capacity if specified as a literal number.
    pub fn as_value(&self) -> Option<f64> {
        match self {
            CapacitySpec::Value(v) => Some(*v),
            CapacitySpec::From { .. } => None,
        }
    }
}

/// One row of a force-controlled check's `piers` capacity list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PierCapacity {
    pub pier: Id,
    pub story: String,
    pub capacity: CapacitySpec,
}

/// One explicit target of a force-controlled check (`targets`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ForceTarget {
    Link {
        link: Id,
        direction: String,
        capacity: CapacitySpec,
    },
    Frame {
        frame: Id,
        station: usize,
        force: String,
        capacity: CapacitySpec,
    },
    Wall {
        wall: Id,
        force: String,
        capacity: CapacitySpec,
    },
}

/// One acceptance check over a record set's `mean` combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcceptanceCheck {
    pub id: Id,
    pub quantity: AcceptanceQuantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<AcceptanceAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_state: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamma: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factor_on: Option<FactorOn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub piers: Vec<PierCapacity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<ForceTarget>,
    pub over: Id,
    pub statistic: AcceptanceStatistic,
}
