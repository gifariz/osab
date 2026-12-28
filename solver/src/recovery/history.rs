//! Direct-history output. Monitor inputs are temporary. A new peak, like a timed
//! snapshot, completes the sample before the envelope selection is applied.
use super::Recover;
use crate::loads::Loaded;
use crate::model::history::HistoryCase;
use crate::model::monitors::{LinkMeasure::*, Measure};
use crate::results::{CaseResults, ComponentValues};
use crate::structure::laws::{Kept, Law, Owner};
use crate::Error;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kinds {
    pub primary: bool,
    pub frames: bool,
    pub shells: bool,
    pub stories: bool,
    pub piers: bool,
    pub components: bool,
}

impl Kinds {
    pub const ALL: Self = Self {
        primary: true,
        frames: true,
        shells: true,
        stories: true,
        piers: true,
        components: true,
    };

    pub fn envelopes(case: &HistoryCase) -> Self {
        let Some(names) = case.output.as_ref().and_then(|o| o.envelopes.as_ref()) else {
            return Self::ALL;
        };
        let has = |name| names.iter().any(|s| s == name);
        Self {
            primary: has("primary"),
            frames: has("frames"),
            shells: has("shells"),
            stories: has("stories"),
            piers: has("piers"),
            components: has("components"),
        }
    }

    /// A combination retains the five numeric kinds. Its parts must have
    /// matching layouts. Individual component records never enter the sums.
    pub fn for_run(case: &HistoryCase, order: &crate::combine::Order<'_>) -> Self {
        let selected = Self::envelopes(case);
        if selected != Self::ALL && order.every_kind(&case.id) {
            Self {
                components: selected.components,
                ..Self::ALL
            }
        } else {
            selected
        }
    }

    /// Remove snapshot-only fields and temporary monitor inputs before bounding.
    pub fn retain(self, r: &mut CaseResults) {
        if !self.primary {
            r.displacements.clear();
            r.reactions.clear();
            r.links.clear();
            r.link_deformations.clear();
            r.soil_pressures.clear();
            r.base_reaction = None;
            r.equilibrium = None;
            r.fiber_walls.clear();
        }
        if !self.components {
            r.components.clear();
        }
        if !self.frames {
            r.frames.clear();
        }
        if !self.shells {
            r.shells.clear();
        }
        if !self.stories {
            r.joint_drifts.clear();
            r.story_drifts.clear();
            r.story_forces.clear();
            r.diaphragm_cm.clear();
        }
        if !self.piers {
            r.pier_forces.clear();
            r.spandrel_forces.clear();
        }
    }

    pub fn count(self) -> usize {
        [
            self.primary,
            self.frames,
            self.shells,
            self.stories,
            self.piers,
            self.components,
        ]
        .into_iter()
        .filter(|x| *x)
        .count()
    }
}

#[derive(Default)]
pub(crate) struct MonitorNeeds {
    pub reactions: bool,
    displacement: bool,
    drift: bool,
    walls: bool,
    plastic: Vec<(crate::model::Id, usize)>,
    pub kinematics: bool,
}

impl MonitorNeeds {
    pub fn new(model: &crate::Model) -> Self {
        let mut needs = Self::default();
        for m in &model.monitors {
            match m.measure().expect("checked monitor") {
                Measure::Joint(..) | Measure::Strain(_) | Measure::Terms(_) => {
                    needs.displacement = true
                }
                Measure::JointVelocity(..) | Measure::JointAcceleration(..) => {
                    needs.kinematics = true
                }
                Measure::StoryDrift(_) => needs.drift = true,
                Measure::Fiber(..) => needs.walls = true,
                Measure::Base(_) => needs.reactions = true,
                Measure::Link(id, measure) => {
                    needs.reactions = true;
                    if let Some(i) = [
                        PlasticU1, PlasticU2, PlasticU3, PlasticR1, PlasticR2, PlasticR3,
                    ]
                    .iter()
                    .position(|m| *m == measure)
                    {
                        needs.plastic.push((id.clone(), i));
                    }
                }
                Measure::Hinge(..) => {} // Reported by the monitor reader on an unmeshed input.
            }
        }
        needs
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static COUNTS: std::cell::RefCell<Option<Vec<usize>>> = const { std::cell::RefCell::new(None) };
}

impl Recover<'_> {
    /// Read just the committed plastic measures requested by monitors. In particular
    /// a plastic rotation must use its law's initial slope, even for a meshed hinge.
    fn plastic_monitors(&self, needs: &MonitorNeeds, kept: &Kept, r: &mut CaseResults) {
        if needs.plastic.is_empty() {
            return;
        }
        let s = self.structure;
        let Some(laws) = &s.laws else { return };
        for (i, c) in laws.components.iter().enumerate() {
            let (Owner::Link(li), Law::Memory(h)) = (c.owner, &c.law) else {
                continue;
            };
            let id = &s.model.links[s.linear_links[li].index].id;
            if needs
                .plastic
                .iter()
                .any(|(l, d)| l == id && *d == c.direction)
            {
                let z = h.measures(kept.memory[i].as_ref().expect("link memory"), kept.d[i]);
                r.components.push(ComponentValues {
                    element: id.clone(),
                    direction: crate::model::LINK_DIRECTIONS[c.direction].to_owned(),
                    plastic: z.plastic,
                    deformation: z.deformation,
                    force: z.force,
                    branch: 0,
                    tangent: 0.,
                    steps: None,
                });
            }
        }
    }

    /// Resolve peak requests from the monitor values before making the remaining
    /// kinds. A case without a selection takes the ordinary all-kinds path.
    pub(crate) fn sample(
        &self,
        u: Vec<f64>,
        loads: Loaded,
        kept: Option<&Kept>,
        mut kinds: Kinds,
        needs: &MonitorNeeds,
        read: impl FnOnce(&CaseResults) -> Result<(Vec<f64>, bool), Error>,
    ) -> Result<(CaseResults, Vec<f64>), Error> {
        let s = self.structure;
        #[cfg(test)]
        COUNTS.with_borrow_mut(|log| {
            if let Some(v) = log {
                v.push(0)
            }
        });
        let states = || {
            kept.and_then(|k| {
                s.laws
                    .as_ref()
                    .filter(|l| l.memory)
                    .map(|l| match self.stage {
                        Some((v, _)) => l.states_in(k, Some(&v.components)),
                        None => l.states(k),
                    })
            })
        };
        let Loaded {
            id,
            combination,
            nodal,
            fixed,
            elem_loads,
            shell_loads,
            applied_member,
            ..
        } = loads;
        // Selected envelopes also need the stage's component corrections and
        // joint zeros. The recorder retains the requested fields after recovery.
        if kinds == Kinds::ALL || self.stage.is_some() {
            let memory = states();
            let with =
                kept.map(|k| self.with_components(memory.as_deref().unwrap_or_default(), &k.free));
            let r = with.as_ref().unwrap_or(self).case(
                id,
                combination,
                u,
                nodal,
                fixed,
                elem_loads,
                shell_loads,
                applied_member,
                needs.drift,
                kept.is_some(),
            );
            let (values, _) = read(&r)?;
            return Ok((r, values));
        }
        // Forces for reactions and cuts use committed forces directly. Construct
        // detailed component states only when their rows will be kept.
        let cache = std::cell::OnceCell::new();
        let mut member = Some(elem_loads);
        let mut forces = || {
            cache.get_or_init(|| {
                let corrections = kept.and_then(|k| {
                    s.laws.as_ref().map(|laws| {
                        let memory: Vec<_> = k
                            .memory
                            .iter()
                            .map(|m| m.as_ref().map_or(0., |m| m.force))
                            .collect();
                        laws.corrections(&u, &memory, &k.free)
                    })
                });
                (
                    self.element_forces(
                        &u,
                        &fixed,
                        member.take().expect("once"),
                        corrections.as_ref(),
                    ),
                    corrections,
                )
            })
        };
        let mut primary = || {
            let (f, corrections) = forces();
            self.primary_fields(
                id.clone(),
                combination,
                f,
                &u,
                &nodal,
                &applied_member,
                corrections.as_ref(),
            )
        };
        let made_primary = kinds.primary || needs.reactions;
        let mut r = if made_primary {
            primary()
        } else {
            let mut r = CaseResults::empty(id.clone(), combination);
            if needs.displacement {
                r.displacements = self.displacements(&u);
            }
            r
        };
        if needs.drift {
            if let Some(st) = &self.plan.stories {
                r.story_drifts = super::stories::story_drifts(&st.drifts(s.model, &u));
            }
        }
        if needs.walls {
            r.fiber_walls = self.fiber_results(&u, None, kept.filter(|k| !k.memory.is_empty()));
        }
        if let Some(k) = kept {
            self.plastic_monitors(needs, k, &mut r);
        }
        let (values, peak) = read(&r)?;
        if peak {
            kinds = Kinds::ALL;
            if !made_primary {
                r = primary();
            }
        }
        if kinds.components {
            let memory = states();
            let with =
                kept.map(|k| self.with_components(memory.as_deref().unwrap_or_default(), &k.free));
            let rec = with.as_ref().unwrap_or(self);
            r.components = rec.link_components();
            r.fiber_walls = rec.fiber_results(&u, Some(&mut r.components), None);
        } else if kinds.primary && !needs.walls {
            r.fiber_walls = self.fiber_results(&u, None, kept.filter(|k| !k.memory.is_empty()));
        }
        if kinds.frames {
            r.frames = self.frame_results(&forces().0);
        }
        if kinds.shells {
            r.shells = self.shell_results(&u);
        }
        if kinds.stories {
            (r.joint_drifts, r.story_drifts, r.story_forces) =
                self.story_results(&forces().0, &u, &shell_loads);
            r.diaphragm_cm = s.cm_plan.motion(s.model, &u);
        }
        if kinds.piers {
            (r.pier_forces, r.spandrel_forces) = self.pier_results(&forces().0, &shell_loads);
        }
        Ok((r, values))
    }
}

/// Count actual entries to the six recovery routines in a watched sample.
#[cfg(test)]
pub(super) fn count_kind() {
    COUNTS.with_borrow_mut(|log| {
        if let Some(n) = log.as_mut().and_then(|v| v.last_mut()) {
            *n += 1;
        }
    });
}
