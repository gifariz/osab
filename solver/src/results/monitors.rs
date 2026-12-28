//! The histories' columns: one column per monitor of the model, in the
//! model's order, and each monitor's value at a saved step, read from that step's results.
//!
//! - a joint's displacement: the step's displacement of the joint in the global direction;
//! - a story drift: the story's largest joint drift in the direction, by size (as `story_drifts`; the step's
//!   results must hold the stories kind);
//! - a base reaction component: the step's base reaction, about the origin;
//! - a link's deformation: the step's `link_deformations` row (links with a law); a link's force: its first
//!   station (end i: P, V2, V3, T are constant along a link, M2 and M3 taken there);
//! - a strain gauge: (u_j - u_i) · e / L, e the unit vector from joint i to joint j and L their distance (small
//!   displacements, as the analysis);
//! - a generalized displacement: the sum of its terms' displacements times their factors.

use crate::model::monitors::{
    BaseComponent, JointDof, LinkMeasure, Measure, Monitor, PlanDirection,
};
use crate::model::{Id, LawKind, Model, LINK_DIRECTIONS};
use crate::results::{CaseResults, HistoryColumn};

/// True if `m` is a joint velocity or acceleration monitor (recorded only on direct-integration
/// history cases; omitted on modal history and nonlinear static stepped cases).
pub fn is_kinematic(m: &Monitor) -> bool {
    matches!(
        m.measure(),
        Ok(Measure::JointVelocity(_, _) | Measure::JointAcceleration(_, _))
    )
}

/// One run-log note per joint velocity or acceleration monitor omitted from a non-direct case.
pub fn omitted_kinematic_notes(model: &Model, case_kind: &str, case_id: &Id) -> Vec<String> {
    model
        .monitors
        .iter()
        .filter(|m| is_kinematic(m))
        .map(|m| {
            format!(
                "{case_kind} {case_id}: monitor {} omitted (joint velocity and acceleration monitors are only recorded on direct-integration history cases)",
                m.id
            )
        })
        .collect()
}

fn monitor_column(m: &Monitor) -> HistoryColumn {
    let mut definition = serde_json::to_value(m).expect("a monitor serializes");
    if let Some(o) = definition.as_object_mut() {
        o.remove("id");
    }
    HistoryColumn {
        monitor: m.id.0.clone(),
        definition,
    }
}

/// The histories' columns of a case: one per monitor, its id and its definition as the model gives it.
pub fn history_columns(model: &Model) -> Vec<HistoryColumn> {
    model.monitors.iter().map(monitor_column).collect()
}

/// The histories' columns of a non-direct case (modal history or nonlinear static with steps):
/// omits joint velocity and acceleration monitors.
pub fn history_columns_without_kinematics(model: &Model) -> Vec<HistoryColumn> {
    model
        .monitors
        .iter()
        .filter(|m| !is_kinematic(m))
        .map(monitor_column)
        .collect()
}

fn dof(d: JointDof) -> usize {
    match d {
        JointDof::UX => 0,
        JointDof::UY => 1,
        JointDof::UZ => 2,
        JointDof::RX => 3,
        JointDof::RY => 4,
        JointDof::RZ => 5,
    }
}

/// Each monitor's value at a step whose results are `c`, in the order of [`history_columns`].
pub fn monitor_values(model: &Model, c: &CaseResults) -> Result<Vec<f64>, String> {
    monitor_values_with_kinematics(model, c, None, None)
}

/// Each non-kinematic monitor's value at a step whose results are `c`, in the order of
/// [`history_columns_without_kinematics`].
pub fn monitor_values_without_kinematics(
    model: &Model,
    c: &CaseResults,
) -> Result<Vec<f64>, String> {
    model
        .monitors
        .iter()
        .filter(|m| !is_kinematic(m))
        .map(|m| monitor_value_with_kinematics(model, m, c, None, None))
        .collect()
}

/// Each monitor's value at a direct-integration step, with optional scattered relative velocity
/// and acceleration vectors (`n_nodes * 6`, matching `model.nodes` order).
pub fn monitor_values_with_kinematics(
    model: &Model,
    c: &CaseResults,
    velocity: Option<&[f64]>,
    acceleration: Option<&[f64]>,
) -> Result<Vec<f64>, String> {
    model
        .monitors
        .iter()
        .map(|m| monitor_value_with_kinematics(model, m, c, velocity, acceleration))
        .collect()
}

/// One monitor's value at a step whose results are `c`.
pub fn monitor_value(model: &Model, m: &Monitor, c: &CaseResults) -> Result<f64, String> {
    monitor_value_with_kinematics(model, m, c, None, None)
}

fn monitor_value_with_kinematics(
    model: &Model,
    m: &Monitor,
    c: &CaseResults,
    velocity: Option<&[f64]>,
    acceleration: Option<&[f64]>,
) -> Result<f64, String> {
    let disp = |joint: &Id| -> Result<[f64; 6], String> {
        c.displacements
            .iter()
            .find(|d| &d.node == joint)
            .map(|d| d.values.as_array())
            .ok_or_else(|| format!("joint {joint} has no displacement in case {}", c.id))
    };
    let point = |joint: &Id| -> Result<[f64; 3], String> {
        model
            .nodes
            .iter()
            .find(|n| &n.id == joint)
            .map(|n| [n.x, n.y, n.z])
            .ok_or_else(|| format!("no joint {joint}"))
    };
    let named = |e: String| format!("monitor {}: {e}", m.id);
    let v = match m.measure().map_err(named)? {
        Measure::Joint(j, d) => disp(j)?[dof(d)],
        Measure::JointVelocity(j, d) => {
            let vec = velocity.ok_or_else(|| {
                named(
                    "joint velocity monitors are only available on direct-integration history cases"
                        .into(),
                )
            })?;
            let idx = model
                .nodes
                .iter()
                .position(|n| &n.id == j)
                .ok_or_else(|| named(format!("no joint {j}")))?;
            vec.get(idx * 6 + dof(d))
                .copied()
                .ok_or_else(|| named(format!("joint {j} has no velocity in case {}", c.id)))?
        }
        Measure::JointAcceleration(j, d) => {
            let vec = acceleration.ok_or_else(|| {
                named(
                    "joint acceleration monitors are only available on direct-integration history cases"
                        .into(),
                )
            })?;
            let idx = model
                .nodes
                .iter()
                .position(|n| &n.id == j)
                .ok_or_else(|| named(format!("no joint {j}")))?;
            vec.get(idx * 6 + dof(d))
                .copied()
                .ok_or_else(|| named(format!("joint {j} has no acceleration in case {}", c.id)))?
        }
        Measure::StoryDrift(s) => {
            let dir = match s.direction {
                PlanDirection::X => "X",
                PlanDirection::Y => "Y",
            };
            c.story_drifts
                .iter()
                .find(|r| r.story == s.story.0 && r.dir == dir)
                .map(|r| r.drift)
                .ok_or_else(|| named(format!("story {} has no drift in case {}", s.story, c.id)))?
        }
        Measure::Base(b) => {
            let k = match b {
                BaseComponent::FX => 0,
                BaseComponent::FY => 1,
                BaseComponent::FZ => 2,
                BaseComponent::MX => 3,
                BaseComponent::MY => 4,
                BaseComponent::MZ => 5,
            };
            c.base_reaction
                .ok_or_else(|| named(format!("case {} has no base reaction", c.id)))?[k]
        }
        Measure::Fiber(w, m) => {
            let row = c
                .fiber_walls
                .iter()
                .find(|x| &x.element == w)
                .ok_or_else(|| named(format!("no fiber strains for wall {w} in case {}", c.id)))?;
            use crate::model::monitors::FiberMeasure::*;
            match m {
                ConcreteCompression => row.concrete_compression,
                ConcreteTension => row.concrete_tension,
                SteelCompression => row.steel_compression,
                SteelTension => row.steel_tension,
            }
        }
        Measure::Link(l, measure) => {
            let deformation = |d: usize| {
                c.link_deformations
                    .iter()
                    .find(|r| &r.element == l)
                    .map(|r| r.u[d])
                    .ok_or_else(|| {
                        named(format!(
                            "link {l} has no deformation in case {} (only links with a law)",
                            c.id
                        ))
                    })
            };
            let station = || {
                c.links
                    .iter()
                    .find(|r| &r.element == l)
                    .and_then(|r| r.stations.first())
                    .ok_or_else(|| named(format!("link {l} has no forces in case {}", c.id)))
            };
            let plastic = |d: usize, force: f64| -> Result<f64, String> {
                let dir_name = LINK_DIRECTIONS[d];
                if let Some(comp) = c
                    .components
                    .iter()
                    .find(|r| &r.element == l && r.direction == dir_name)
                {
                    return Ok(comp.plastic);
                }
                let def = deformation(d)?;
                if force == 0.0 {
                    return Ok(def);
                }
                let prop = model
                    .link(l)
                    .and_then(|lk| lk.property.as_ref())
                    .and_then(|pid| model.link_property(pid));
                let k0 = prop
                    .and_then(|p| {
                        p.nonlinear
                            .get(dir_name)
                            .filter(|law| law.law == LawKind::Plastic)
                            .and_then(|law| {
                                let zero = law
                                    .points
                                    .iter()
                                    .position(|pt| pt[0] == 0.0 && pt[1] == 0.0)?;
                                let pt = if force >= 0.0 {
                                    law.points.get(zero + 1)
                                } else {
                                    zero.checked_sub(1).and_then(|i| law.points.get(i))
                                }?;
                                (pt[0] != 0.0).then_some(pt[1] / pt[0])
                            })
                            .or_else(|| p.stiffness.get(dir_name).copied())
                    })
                    .unwrap_or(0.0);
                if k0 > 0.0 && k0.is_finite() {
                    Ok(def - force / k0)
                } else {
                    Ok(def)
                }
            };
            match measure {
                LinkMeasure::ConcreteCompression
                | LinkMeasure::ConcreteTension
                | LinkMeasure::SteelCompression
                | LinkMeasure::SteelTension
                | LinkMeasure::Velocity
                | LinkMeasure::Acceleration => unreachable!("checked non-link measure"),
                LinkMeasure::DeformationU1 => deformation(0)?,
                LinkMeasure::DeformationU2 => deformation(1)?,
                LinkMeasure::DeformationU3 => deformation(2)?,
                LinkMeasure::DeformationR1 => deformation(3)?,
                LinkMeasure::DeformationR2 => deformation(4)?,
                LinkMeasure::DeformationR3 => deformation(5)?,
                LinkMeasure::ForceP => station()?.P,
                LinkMeasure::ForceV2 => station()?.V2,
                LinkMeasure::ForceV3 => station()?.V3,
                LinkMeasure::ForceT => station()?.T,
                LinkMeasure::ForceM2 => station()?.M2,
                LinkMeasure::ForceM3 => station()?.M3,
                LinkMeasure::PlasticU1 => plastic(0, station()?.P)?,
                LinkMeasure::PlasticU2 => plastic(1, station()?.V2)?,
                LinkMeasure::PlasticU3 => plastic(2, station()?.V3)?,
                LinkMeasure::PlasticR1 => plastic(3, station()?.T)?,
                LinkMeasure::PlasticR2 => plastic(4, station()?.M2)?,
                LinkMeasure::PlasticR3 => plastic(5, station()?.M3)?,
            }
        }
        Measure::Hinge(f, h, _) => {
            return Err(named(format!(
                "hinge {h} on frame {f} must be meshed before reading monitor values"
            )));
        }
        Measure::Strain(g) => {
            let [a, b] = &g.joints;
            let (pa, pb) = (point(a).map_err(named)?, point(b).map_err(named)?);
            let d: [f64; 3] = std::array::from_fn(|k| pb[k] - pa[k]);
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let (ua, ub) = (disp(a)?, disp(b)?);
            (0..3).map(|k| (ub[k] - ua[k]) * d[k]).sum::<f64>() / (l * l)
        }
        Measure::Terms(terms) => {
            let mut sum = 0.0;
            for t in terms {
                sum += t.factor * disp(&t.joint)?[dof(t.dof)];
            }
            sum
        }
    };
    Ok(v)
}
