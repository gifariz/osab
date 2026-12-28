//! Transfer of a committed state between equation and component numberings.
use super::history::direct::{HistoryRestart, HistoryRestartComponent};
use crate::dof::NDF;
use crate::model::{Id, DOF_NAMES, LINK_DIRECTIONS};
use crate::structure::hysteresis::Memory;
use crate::structure::laws::{Kept, Law, Owner};
use crate::structure::springs::Spring;
use crate::structure::Structure;
use std::collections::BTreeMap;

/// Each vector is in the order of the corresponding restart records.
/// Quoted ids keep separators inside an id distinct from separators between fields.
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Names {
    equations: Vec<String>,
    components: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct State {
    pub(crate) u: Vec<f64>,
    pub(crate) v: Vec<f64>,
    pub(crate) a: Vec<f64>,
    pub(crate) kept: Kept,
    /// Source indices for any extra data that travels with a state.
    pub(crate) equations: Vec<usize>,
    pub(crate) components: Vec<usize>,
}

fn order(old: &[String], new: &[String], errors: &mut Vec<String>) -> Vec<usize> {
    let mut by_name = BTreeMap::new();
    for (i, name) in old.iter().enumerate() {
        if by_name.insert(name, i).is_some() {
            errors.push(format!("duplicate in saved state: {name}"));
        }
    }
    let mut indices = Vec::with_capacity(new.len());
    for name in new {
        match by_name.remove(name) {
            Some(i) => indices.push(i),
            None => errors.push(format!("missing from saved state: {name}")),
        }
    }
    for name in by_name.keys() {
        errors.push(format!("missing from model: {name}"));
    }
    indices
}

impl Names {
    pub(crate) fn new(s: &Structure<'_>, hinges: &BTreeMap<Id, (Id, usize)>) -> Self {
        let model = s.model;
        let mut equations = vec![String::new(); s.map.n_eq];
        for (k, eq) in s.map.eq.iter().enumerate() {
            if let Some(i) = eq {
                equations[*i] = format!(
                    "joint {:?} {}",
                    model.nodes[k / NDF].id.0,
                    DOF_NAMES[k % NDF]
                );
            }
        }
        let components = s
            .laws
            .iter()
            .flat_map(|l| &l.components)
            .map(|c| {
                let d = c.direction;
                match c.owner {
                    Owner::Link(i) | Owner::FiberLink(i) => {
                        let id = &model.links[s.linear_links[i].index].id;
                        let host = match hinges.get(id) {
                            Some((frame, hinge)) => format!("frame {:?} hinge {hinge}", frame.0),
                            None => format!("link {:?}", id.0),
                        };
                        if matches!(c.owner, Owner::FiberLink(_)) {
                            format!("{host} fiber {}", d + 1)
                        } else {
                            format!("{host} {}", LINK_DIRECTIONS[d])
                        }
                    }
                    Owner::Fiber(i) => format!("area {:?} fiber {}", model.areas[i].id.0, d + 1),
                    Owner::Joint(n, source) => {
                        let joint = &model.nodes[n].id.0;
                        match source {
                            Spring::Point => format!("joint {joint:?} spring {}", DOF_NAMES[d]),
                            Spring::Line(i) => format!(
                                "frame {:?} joint {joint:?} spring U{}",
                                model.frames[i].id.0,
                                d + 1
                            ),
                            Spring::Area(i) => format!(
                                "area {:?} joint {joint:?} spring U{}",
                                model.areas[i].id.0,
                                d + 1
                            ),
                        }
                    }
                }
            })
            .collect();
        Self {
            equations,
            components,
        }
    }

    pub(crate) fn read(
        &self,
        target: &Self,
        point: &HistoryRestart,
        s: &Structure<'_>,
    ) -> Result<State, String> {
        let mut errors = Vec::new();
        let equations = order(&self.equations, &target.equations, &mut errors);
        let components = order(&self.components, &target.components, &mut errors);
        if !errors.is_empty() {
            let count = errors.len();
            errors.truncate(5);
            return Err(format!(
                "{count} state name differences: {}",
                errors.join(", ")
            ));
        }
        if [&point.u, &point.v, &point.a]
            .iter()
            .any(|v| v.len() != equations.len())
            || point.components.len() != components.len()
        {
            return Err("saved state lengths disagree with its names".into());
        }
        let values = |v: &[u64]| equations.iter().map(|&i| f64::from_bits(v[i])).collect();
        let mut kept = Kept::default();
        for (j, &i) in components.iter().enumerate() {
            let c = &point.components[i];
            let memory = c.memory.as_deref().map(Memory::decode).transpose()?;
            if memory.is_some()
                != matches!(
                    s.laws.as_ref().expect("component").components[j].law,
                    Law::Memory(_)
                )
            {
                return Err(format!("incompatible law for {}", self.components[i]));
            }
            kept.memory.push(memory);
            kept.d.push(f64::from_bits(c.kept_d));
            kept.free.push(f64::from_bits(c.free));
        }
        Ok(State {
            u: values(&point.u),
            v: values(&point.v),
            a: values(&point.a),
            kept,
            equations,
            components,
        })
    }
}

pub(crate) fn committed(kept: &Kept, i: usize) -> HistoryRestartComponent {
    HistoryRestartComponent {
        kept_d: kept.d[i].to_bits(),
        free: kept.free[i].to_bits(),
        memory: kept.memory[i].as_ref().map(Memory::encode),
        ..Default::default()
    }
}

/// Private case end points are separate from the public history rows.
pub trait EndPointStore: Send + Sync {
    fn load(&self, id: &str) -> Option<HistoryRestart>;
    fn save(&self, id: &str, point: HistoryRestart) -> Result<(), crate::Error>;
}

#[derive(Clone, Copy)]
pub struct EndPoints<'a> {
    pub store: &'a dyn EndPointStore,
    pub hinges: Option<&'a BTreeMap<Id, (Id, usize)>>,
}

pub(crate) struct DirectEnd {
    pub(crate) state: State,
    pub(crate) time: f64,
    pub(crate) stopped: Option<String>,
    pub(crate) branches: (Vec<u32>, Vec<f64>),
}

impl EndPoints<'_> {
    fn read(&self, s: &Structure<'_>, p: &HistoryRestart) -> Option<(State, Option<String>)> {
        let (names, stopped): (Names, Option<String>) = serde_json::from_str(&p.names).ok()?;
        let target = Names::new(s, self.hinges.unwrap_or(&BTreeMap::new()));
        Some((names.read(&target, p, s).ok()?, stopped))
    }

    pub(crate) fn load_static(
        &self,
        s: &Structure<'_>,
        id: &Id,
        level: f64,
    ) -> Option<(Vec<f64>, Option<Kept>)> {
        let p = self.store.load(&id.0)?;
        if p.factor.is_some() || p.time != level.to_bits() {
            return None;
        }
        let (state, _) = self.read(s, &p)?;
        let u = super::history::direct::scatter_displacements(s, &state.u, s.model.nodes.len());
        let kept = (s.laws.as_ref().is_some_and(|l| l.memory)
            || state.kept.free.iter().any(|&x| x != 0.))
        .then_some(state.kept);
        Some((u, kept))
    }

    pub(crate) fn load_direct(&self, s: &Structure<'_>, id: &Id) -> Option<DirectEnd> {
        let p = self.store.load(&id.0)?;
        let (state, stopped) = self.read(s, &p)?;
        let factor = p.factor?;
        let time = f64::from_bits(p.time);
        let n = state.components.len();
        let slopes = if s.laws.as_ref().is_some_and(|l| l.memory) {
            n
        } else {
            0
        };
        if !time.is_finite() || time < 0. {
            return None;
        }
        let branches = if time == 0. && factor.branches.is_empty() && factor.slopes.is_empty() {
            Default::default()
        } else {
            if factor.branches.len() != n || factor.slopes.len() != slopes {
                return None;
            }
            let set = state
                .components
                .iter()
                .map(|&i| factor.branches[i])
                .collect();
            let slopes = state
                .components
                .iter()
                .take(slopes)
                .map(|&i| f64::from_bits(factor.slopes[i]))
                .collect();
            (set, slopes)
        };
        Some(DirectEnd {
            state,
            time,
            stopped,
            branches,
        })
    }

    fn point(
        &self,
        s: &Structure<'_>,
        kept: &Kept,
        time: f64,
        stopped: Option<&str>,
    ) -> HistoryRestart {
        let names = Names::new(s, self.hinges.unwrap_or(&BTreeMap::new()));
        HistoryRestart {
            time: time.to_bits(),
            components: (0..kept.d.len()).map(|i| committed(kept, i)).collect(),
            names: serde_json::to_string(&(names, stopped)).expect("case state names"),
            ..Default::default()
        }
    }

    pub(crate) fn save_static(
        &self,
        s: &Structure<'_>,
        id: &Id,
        end: &super::nonlinear_static::Solved,
    ) -> Result<(), crate::Error> {
        let fresh;
        let kept = match &end.kept {
            Some(k) => k,
            None => {
                fresh = s
                    .laws
                    .as_ref()
                    .map(|l| {
                        let mut k = l.fresh();
                        for (i, c) in l.components.iter().enumerate() {
                            k.d[i] = c.deformations(&end.u, k.free[i]).own;
                        }
                        k
                    })
                    .unwrap_or_default();
                &fresh
            }
        };
        let mut p = self.point(s, kept, end.level, end.stopped.as_deref());
        p.u = vec![0; s.map.n_eq];
        for (k, eq) in s.map.eq.iter().enumerate() {
            if let Some(i) = eq {
                p.u[*i] = end.u[k].to_bits();
            }
        }
        p.v = vec![0; s.map.n_eq];
        p.a = vec![0; s.map.n_eq];
        self.store.save(&id.0, p)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn save_direct(
        &self,
        s: &Structure<'_>,
        id: &Id,
        time: f64,
        stopped: Option<&str>,
        motion: [&[f64]; 3],
        kept: &Kept,
        branches: &(Vec<u32>, Vec<f64>),
    ) -> Result<(), crate::Error> {
        let mut p = self.point(s, kept, time, stopped);
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect();
        [p.u, p.v, p.a] = motion.map(bits);
        p.factor = Some(super::history::direct::HistoryRestartFactor {
            branches: branches.0.clone(),
            slopes: bits(&branches.1),
            ..Default::default()
        });
        self.store.save(&id.0, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use serde_json::json;

    #[test]
    fn named_state_follows_joints_and_laws_and_lists_both_differences() {
        let mut model = Model::from_json(&json!({
            "version":5,"materials":[],"sections":[],
            "nodes":[{"id":"base"},{"id":"east","x":1},{"id":"west","x":-1}],
            "supports":[{"node":"base","fix":"fixed"}],
            "link_properties":[{"id":"P","stiffness":{"U1":2000},"nonlinear":{
            "U1":{"law":"plastic","hysteresis":"kinematic","points":[[-0.02,-20],[-0.01,-15],[0,0],[0.01,15],[0.02,20]]}}}],
            "links":[{"id":"E","type":"linear","nodes":["base","east"],"property":"P"},
                     {"id":"W","type":"linear","nodes":["base","west"],"property":"P"}],
            "springs":[{"node":"east","uz":40,"one_sided":{"uz":"compression"}}],
            "load_patterns":[{"id":"G","node_loads":[{"node":"east","fx":1}]}],
            "load_cases":[{"id":"N","loads":[{"pattern":"G"}],"nonlinear":{}}]
        }).to_string()).unwrap();
        fn build(m: &Model) -> Structure<'_> {
            Structure::build(
                m,
                &Default::default(),
                &mut Vec::new(),
                &mut crate::timing::Clock::new(),
            )
            .unwrap()
            .0
        }
        let s = build(&model);
        let names = Names::new(&s, &Default::default());
        assert!(names.equations.len() >= 2);
        let laws = s.laws.as_ref().unwrap();
        let mut k = laws.fresh();
        for (i, c) in laws.components.iter().enumerate() {
            k.d[i] = (i + 1) as f64 * 0.012;
            k.free[i] = -(i as f64);
            if let Law::Memory(h) = &c.law {
                k.memory[i] = Some(h.respond(k.memory[i].as_ref().unwrap(), 0., k.d[i]).memory);
            }
        }
        let values = |n: u64| (0..s.map.n_eq).map(|i| n + i as u64).collect();
        let point = HistoryRestart {
            u: values(0),
            v: values(40),
            a: values(80),
            components: (0..k.d.len()).map(|i| committed(&k, i)).collect(),
            ..Default::default()
        };
        let names: Names = serde_json::from_slice(&serde_json::to_vec(&names).unwrap()).unwrap();
        model.nodes.reverse();
        model.links.reverse();
        let mut next = build(&model);
        // Exercise a different equation order even if the ordering selected the same joints.
        let n = next.map.n_eq;
        for e in next.map.eq.iter_mut().flatten() {
            *e = n - 1 - *e;
        }
        let target = Names::new(&next, &Default::default());
        let state = names.read(&target, &point, &next).unwrap();
        for (j, name) in target.equations.iter().enumerate() {
            let i = names.equations.iter().position(|x| x == name).unwrap();
            assert_eq!(
                [
                    state.u[j].to_bits(),
                    state.v[j].to_bits(),
                    state.a[j].to_bits()
                ],
                [point.u[i], point.v[i], point.a[i]]
            );
        }
        assert_eq!(state.components, [1, 0, 2]);
        for (j, &i) in state.components.iter().enumerate() {
            assert_eq!(committed(&state.kept, j), point.components[i]);
        }
        let mut changed = target;
        let old = std::mem::replace(&mut changed.components[0], "added component".into());
        let eq = std::mem::replace(&mut changed.equations[0], "added equation".into());
        let why = names.read(&changed, &point, &next).unwrap_err();
        for name in [&old[..], &eq, "added component", "added equation"] {
            assert!(why.contains(name), "{why}");
        }
    }
}
