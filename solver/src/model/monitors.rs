//! Monitors: named measures of the structure's response, for the
//! results that follow one value along a case's steps. Each picks exactly one measure: a joint's displacement,
//! a story's drift, a base reaction component, a link's deformation or force, a strain gauge between two
//! joints, or a sum of joint displacements times factors. They change no result.

use crate::model::{is_one, one, Id};
use serde::{Deserialize, Serialize};

/// A monitor: its name (unique among monitors) and one measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub id: Id,
    /// With `dof`: a joint's displacement in global axes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dof: Option<JointDof>,
    /// A story's largest joint drift in a direction (as the story drifts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_drift: Option<StoryDriftMonitor>,
    /// A base reaction component, about the origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BaseComponent>,
    /// With `measure`: a link's deformation, plastic deformation or force.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Id>,
    /// Wall element bearing the monitored fiber section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<Id>,
    /// With `hinge` and `measure`: a frame hinge's force, deformation or plastic deformation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<LinkMeasure>,
    /// A strain gauge: the change in distance between two joints over their distance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strain: Option<StrainGauge>,
    /// A generalized displacement: the sum of joint displacements times factors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<Vec<MonitorTerm>>,
}

/// A joint direction in global axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointDof {
    UX,
    UY,
    UZ,
    RX,
    RY,
    RZ,
}

/// A story drift monitor's story and direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoryDriftMonitor {
    pub story: Id,
    pub direction: PlanDirection,
}

/// A direction in plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanDirection {
    X,
    Y,
}

/// A base reaction component (forces, then moments about the origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaseComponent {
    FX,
    FY,
    FZ,
    MX,
    MY,
    MZ,
}

/// A link's deformation (U1 to R3) or force (P V2 V3 T M2 M3) in its local axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkMeasure {
    #[serde(rename = "deformation.U1")]
    DeformationU1,
    #[serde(rename = "deformation.U2")]
    DeformationU2,
    #[serde(rename = "deformation.U3")]
    DeformationU3,
    #[serde(rename = "deformation.R1")]
    DeformationR1,
    #[serde(rename = "deformation.R2")]
    DeformationR2,
    #[serde(rename = "deformation.R3")]
    DeformationR3,
    #[serde(rename = "force.P")]
    ForceP,
    #[serde(rename = "force.V2")]
    ForceV2,
    #[serde(rename = "force.V3")]
    ForceV3,
    #[serde(rename = "force.T")]
    ForceT,
    #[serde(rename = "force.M2")]
    ForceM2,
    #[serde(rename = "force.M3")]
    ForceM3,
    #[serde(rename = "plastic.U1")]
    PlasticU1,
    #[serde(rename = "plastic.U2")]
    PlasticU2,
    #[serde(rename = "plastic.U3")]
    PlasticU3,
    #[serde(rename = "plastic.R1")]
    PlasticR1,
    #[serde(rename = "plastic.R2")]
    PlasticR2,
    #[serde(rename = "plastic.R3")]
    PlasticR3,
    #[serde(rename = "fiber.concrete_compression")]
    ConcreteCompression,
    #[serde(rename = "fiber.concrete_tension")]
    ConcreteTension,
    #[serde(rename = "fiber.steel_compression")]
    SteelCompression,
    #[serde(rename = "fiber.steel_tension")]
    SteelTension,
    #[serde(rename = "velocity")]
    Velocity,
    #[serde(rename = "acceleration")]
    Acceleration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiberMeasure {
    ConcreteCompression,
    ConcreteTension,
    SteelCompression,
    SteelTension,
}

impl LinkMeasure {
    fn fiber(self) -> Option<FiberMeasure> {
        match self {
            Self::ConcreteCompression => Some(FiberMeasure::ConcreteCompression),
            Self::ConcreteTension => Some(FiberMeasure::ConcreteTension),
            Self::SteelCompression => Some(FiberMeasure::SteelCompression),
            Self::SteelTension => Some(FiberMeasure::SteelTension),
            _ => None,
        }
    }

    pub fn is_joint_kinematics(self) -> bool {
        matches!(self, Self::Velocity | Self::Acceleration)
    }
}

impl FiberMeasure {
    pub(crate) fn steel(self) -> bool {
        matches!(self, Self::SteelCompression | Self::SteelTension)
    }
    pub(crate) fn compression(self) -> bool {
        matches!(self, Self::SteelCompression | Self::ConcreteCompression)
    }
}

/// A strain gauge's two joints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrainGauge {
    pub joints: [Id; 2],
}

/// A term of a generalized displacement: a joint's displacement times `factor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorTerm {
    pub joint: Id,
    pub dof: JointDof,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub factor: f64,
}

/// The measure a monitor picks, once checked to be exactly one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measure<'a> {
    Joint(&'a Id, JointDof),
    JointVelocity(&'a Id, JointDof),
    JointAcceleration(&'a Id, JointDof),
    StoryDrift(&'a StoryDriftMonitor),
    Base(BaseComponent),
    Link(&'a Id, LinkMeasure),
    Fiber(&'a Id, FiberMeasure),
    Hinge(&'a Id, usize, LinkMeasure),
    Strain(&'a StrainGauge),
    Terms(&'a [MonitorTerm]),
}

impl Monitor {
    /// Its measure, or why it has none or more than one (a message without the monitor's name).
    pub fn measure(&self) -> Result<Measure<'_>, String> {
        let mut found = Vec::new();
        let joint_consumed_measure = match (&self.joint, self.dof) {
            (Some(j), Some(d)) => match self.measure {
                None => {
                    found.push(Measure::Joint(j, d));
                    false
                }
                Some(LinkMeasure::Velocity) => {
                    found.push(Measure::JointVelocity(j, d));
                    true
                }
                Some(LinkMeasure::Acceleration) => {
                    found.push(Measure::JointAcceleration(j, d));
                    true
                }
                Some(_) if self.link.is_none() && self.wall.is_none() && self.frame.is_none() => {
                    return Err(
                        "a joint monitor takes no measure, or velocity / acceleration".into(),
                    );
                }
                Some(_) => {
                    found.push(Measure::Joint(j, d));
                    false
                }
            },
            (None, None) => false,
            _ => return Err("a joint needs its dof (UX, UY, UZ, RX, RY or RZ)".into()),
        };
        if let Some(s) = &self.story_drift {
            found.push(Measure::StoryDrift(s));
        }
        if let Some(b) = self.base {
            found.push(Measure::Base(b));
        }
        let other_measure = if joint_consumed_measure {
            None
        } else {
            self.measure
        };
        if let Some(wall) = &self.wall {
            let Some(m) = other_measure.and_then(LinkMeasure::fiber) else {
                return Err("a wall needs a fiber strain measure".into());
            };
            if self.link.is_some() || self.frame.is_some() || self.hinge.is_some() {
                return Err("give only one measure".into());
            }
            found.push(Measure::Fiber(wall, m));
        } else {
            if other_measure.and_then(LinkMeasure::fiber).is_some() {
                return Err("a fiber measure needs a wall".into());
            }
            if other_measure.is_some_and(LinkMeasure::is_joint_kinematics) {
                return Err("velocity and acceleration monitors need joint and dof".into());
            }
            match (&self.link, &self.frame, self.hinge, other_measure) {
                (Some(l), None, None, Some(m)) => found.push(Measure::Link(l, m)),
                (None, Some(f), Some(h), Some(m)) => found.push(Measure::Hinge(f, h, m)),
                (None, None, None, None) => {}
                (Some(_), Some(_), _, _) => {
                    return Err("give either link or frame and hinge, not both".into())
                }
                (Some(_), _, _, None) => {
                    return Err(
                        "a link needs its measure (deformation.U1 to R3, force.P to M3)".into(),
                    )
                }
                (None, Some(_), _, _) | (None, None, Some(_), _) => {
                    return Err(
                        "a hinge monitor needs frame, hinge (0-based index) and measure".into(),
                    )
                }
                (None, None, None, Some(_)) => {
                    return Err("a measure needs link, or frame and hinge".into())
                }
                _ => return Err("give only one measure".into()),
            }
        }
        if let Some(s) = &self.strain {
            found.push(Measure::Strain(s));
        }
        if let Some(t) = &self.terms {
            found.push(Measure::Terms(t));
        }
        match found.len() {
            1 => Ok(found[0]),
            0 => Err("give one measure: joint and dof, story_drift, base, link and measure, strain or terms".into()),
            _ => Err("give only one measure".into()),
        }
    }

    /// True if this monitor records a joint velocity or acceleration (available only on
    /// direct-integration history cases).
    pub fn is_kinematic(&self) -> bool {
        matches!(
            self.measure(),
            Ok(Measure::JointVelocity(_, _) | Measure::JointAcceleration(_, _))
        )
    }
}
