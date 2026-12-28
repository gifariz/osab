//! Response spectrum cases and the static response to their eccentricity torques.

pub mod rule;

use super::modal::OtherModal;
use super::{Cases, Displacements};
use crate::combine;
use crate::dof::NDF;
use crate::model::Id;
use crate::results::{ModalResults, Mode};
use crate::spectrum;
use crate::Error;

impl Cases<'_> {
    // Response spectrum cases: every mode's results at unit amplitude, then each case's rules value by
    // value. Their frames have stations at both sides of every load case's point loads too, so each
    // combination finds its own stations among them.
    pub(crate) fn spectrum(
        &mut self,
        first: Option<&OtherModal>,
        others: &[OtherModal],
        modal_failed: &mut Option<Id>,
        torques: &mut Vec<(Id, Vec<f64>)>,
    ) -> Result<(), Error> {
        let structure = self.recover.structure;
        let model = structure.model;
        let cases = &model.spectrum_cases;
        // The cases in runs of the same modal case, in the model's order (one run when every case is on the
        // first modal case, as in a model with one).
        let mut from = 0;
        while from < cases.len() {
            let id = model.modal_of(&cases[from]).map(|mc| &mc.id);
            let mut to = from + 1;
            while to < cases.len() && model.modal_of(&cases[to]).map(|mc| &mc.id) == id {
                to += 1;
            }
            let run = if id == model.first_modal().map(|mc| &mc.id) {
                first
            } else {
                others.iter().find(|o| Some(&o.id) == id)
            };
            let (results, masses, plan) = match run {
                Some(o) => (
                    o.results.as_ref(),
                    o.masses(structure),
                    o.cm_plan(structure),
                ),
                None => (None, &structure.masses[..], &structure.cm_plan),
            };
            self.spectrum_group(
                &cases[from..to],
                results,
                id,
                masses,
                plan,
                modal_failed,
                torques,
            )?;
            from = to;
        }
        Ok(())
    }

    /// Spectrum cases `cases` on one modal case (`modal`, named `modal_id`, with its joint masses and the
    /// motion plan of its diaphragms' centres of mass).
    #[allow(clippy::too_many_arguments)]
    fn spectrum_group(
        &mut self,
        cases: &[crate::model::spectrum::SpectrumCase],
        modal: Option<&ModalResults>,
        modal_id: Option<&Id>,
        masses: &[[f64; NDF]],
        cm_plan: &crate::diaphragm::MotionPlan,
        modal_failed: &mut Option<Id>,
        torques: &mut Vec<(Id, Vec<f64>)>,
    ) -> Result<(), Error> {
        let recover = self.recover;
        let structure = recover.structure;
        let model = structure.model;
        let n_nodes = self.n_nodes;
        if !cases.is_empty() {
            // Response spectrum cases without modes to work on: the modal case's failure (see
            // `analyze_each`; nothing has been handed on yet).
            let Some(modal) = modal else {
                *modal_failed = modal_id.cloned();
                return Err(Error::Invalid(
                "spectrum cases: the modal case has no modes (the model has no mass where it can move)"
                    .into(),
            ));
            };
            // Static modes of a Ritz case carry no mass: the spectrum uses the finite modes only.
            let finite;
            let modal = if modal.modes.iter().any(|md| md.static_mode) {
                finite = ModalResults {
                    id: modal.id.clone(),
                    modes: modal
                        .modes
                        .iter()
                        .filter(|md| !md.static_mode)
                        .cloned()
                        .collect(),
                    masses: Vec::new(),
                    free_mass: modal.free_mass,
                    centre_of_mass: modal.centre_of_mass,
                    load_participation: Vec::new(),
                };
                &finite
            } else {
                modal
            };
            if modal.modes.is_empty() {
                *modal_failed = modal_id.cloned();
                return Err(Error::Invalid(
                    "spectrum cases: the modal case has only static modes".into(),
                ));
            }
            // The diaphragm eccentricity takes the story shears from the modes' story forces: worked out with
            // the modes whatever kinds the run makes, and left out of the cases when not asked for.
            let eccentric = cases.iter().any(|c| c.eccentricity > 0.0);
            let need_every = cases.iter().any(|c| self.order.every_kind(&c.id));
            let all_recover = need_every.then(|| recover.every_kind());
            let unit_recover = all_recover.as_ref().unwrap_or(recover);
            let crate::cases::unit_modes::UnitModes {
                template,
                by_value,
                m,
            } = crate::cases::unit_modes::unit_modes(
                unit_recover,
                modal,
                eccentric,
                n_nodes,
                masses,
            );
            let data: Vec<spectrum::ModeData> = modal
                .modes
                .iter()
                .map(|md| spectrum::ModeData {
                    period: md.period,
                    participation: [
                        md.participation[0],
                        md.participation[1],
                        md.participation[2],
                    ],
                })
                .collect();
            // Diaphragm eccentricity, per story: each mode's story shear in X and Y at unit amplitude (with
            // story levels, the story forces VX, VY at the story's bottom cut: the mass above it, outside the
            // diaphragms too, and nothing through a rigid link; without them, the inertial forces of the
            // diaphragm joints at and above the story); per diaphragm at the story, its extent in X and Y, its
            // share of the story's mass and its joints' shares of its own.
            struct Floor {
                extent: [f64; 2],
                share: f64,
                joints: Vec<(usize, f64)>,
            }
            struct Story {
                shear: [Vec<f64>; 2],
                floors: Vec<Floor>,
            }
            let mut stories: Vec<Story> = Vec::new();
            if cases.iter().any(|c| c.eccentricity > 0.0) {
                // A level's height: its highest joint (a joint between two levels belongs to the one above).
                let height = |g: &crate::diaphragm::Level| {
                    g.joints
                        .iter()
                        .map(|&n| model.nodes[n].z)
                        .fold(f64::NEG_INFINITY, f64::max)
                };
                let mut names: Vec<(&str, f64)> = Vec::new();
                for g in &structure.groups {
                    match names.iter_mut().find(|(n, _)| *n == g.story) {
                        Some((_, z)) => *z = z.max(height(g)),
                        None => names.push((&g.story, height(g))),
                    }
                }
                names.sort_by(|a, b| a.1.total_cmp(&b.1));
                let at = |name: &str| names.iter().position(|(n, _)| *n == name).unwrap();
                let force = |g: &crate::diaphragm::Level, d: usize| -> Vec<f64> {
                    modal
                        .modes
                        .iter()
                        .map(|md| {
                            g.mass_joints()
                                .map(|n| {
                                    md.eigenvalue * masses[n][d] * md.shape[n].values.as_array()[d]
                                })
                                .sum()
                        })
                        .collect()
                };
                let mass = |g: &crate::diaphragm::Level| -> f64 {
                    g.mass_joints().map(|n| masses[n][0]).sum()
                };
                // With story levels: every story, bottom first, its name, its share of the values (the
                // story forces come last, 12 per story: top, then bottom P VX VY T MX MY) and its mass.
                let levels = &model.stories;
                let cut = by_value.len() / m - 12 * template.story_forces.len();
                let tol = 1e-6 * levels.iter().fold(1.0f64, |a, l| a.max(l.z.abs()));
                let story_mass = |s: usize| -> f64 {
                    (0..n_nodes)
                        .filter(|&n| {
                            let z = model.nodes[n].z;
                            z > levels[s].z + tol && z <= levels[s + 1].z + tol
                        })
                        .map(|n| masses[n][0])
                        .sum()
                };
                let order: Vec<String> = if template.story_forces.is_empty() {
                    names.iter().map(|(n, _)| n.to_string()).collect()
                } else {
                    template
                        .story_forces
                        .iter()
                        .map(|f| f.story.clone())
                        .collect()
                };
                for (i, name) in order.iter().enumerate() {
                    let mut shear = [vec![0.0; m], vec![0.0; m]];
                    if template.story_forces.is_empty() {
                        for g in structure.groups.iter().filter(|g| at(&g.story) >= i) {
                            for (d, sd) in shear.iter_mut().enumerate() {
                                for (s, f) in sd.iter_mut().zip(force(g, d)) {
                                    *s += f;
                                }
                            }
                        }
                    } else {
                        for (d, sd) in shear.iter_mut().enumerate() {
                            let at = (cut + 12 * i + 7 + d) * m;
                            sd.copy_from_slice(&by_value[at..at + m]);
                        }
                    }
                    let here: Vec<&crate::diaphragm::Level> = structure
                        .groups
                        .iter()
                        .filter(|g| g.story == *name)
                        .collect();
                    let total: f64 = if template.story_forces.is_empty() {
                        here.iter().map(|g| mass(g)).sum()
                    } else {
                        story_mass(i)
                    };
                    let floors = here
                        .iter()
                        .filter(|g| mass(g) > 0.0)
                        .map(|g| {
                            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                            for n in g.mass_joints() {
                                let p = [model.nodes[n].x, model.nodes[n].y];
                                for a in 0..2 {
                                    lo[a] = lo[a].min(p[a]);
                                    hi[a] = hi[a].max(p[a]);
                                }
                            }
                            let own = mass(g);
                            Floor {
                                extent: [hi[0] - lo[0], hi[1] - lo[1]],
                                share: own / total,
                                joints: g
                                    .mass_joints()
                                    .filter(|&n| masses[n][0] > 0.0)
                                    .map(|n| (n, masses[n][0] / own))
                                    .collect(),
                            }
                        })
                        .collect();
                    stories.push(Story { shear, floors });
                }
            }
            self.clock.lap("spectrum: modes' results");
            for sc in cases {
                // Modes with a negative eigenvalue (they buckle under the P-Delta load): say which, how much of the
                // mass they hold in the case's directions, and how they enter, so the engineer can judge.
                let buckled: Vec<&Mode> = modal.modes.iter().filter(|md| md.period < 0.0).collect();
                if !buckled.is_empty() {
                    let dirs: Vec<usize> = (0..3)
                        .filter(|&a| sc.loads.iter().any(|l| l.direction()[a] != 0.0))
                        .collect();
                    let share = |a: usize| buckled.iter().map(|md| md.mass_ratio[a]).sum::<f64>();
                    let shares: Vec<String> = dirs
                        .iter()
                        .map(|&a| {
                            format!(
                                "{:.0}% of the mass in {}",
                                100.0 * share(a),
                                ["X", "Y", "Z"][a]
                            )
                        })
                        .collect();
                    let names: Vec<String> = buckled.iter().map(|md| md.mode.to_string()).collect();
                    let large = dirs.iter().any(|&a| share(a) >= 0.1);
                    self.notes.push(format!(
                    "Warning: spectrum case {}: mode(s) {} have a negative eigenvalue: the structure buckles in \
                     them under the P-Delta load and does not vibrate. They enter the case at the function's \
                     value at period 0, uncorrelated with the other modes, and hold {}. {}",
                    sc.id,
                    names.join(", "),
                    shares.join(", "),
                    if large {
                        "That is a large part of the structure: the case's results are not a design result; \
                         reduce the P-Delta load or stiffen the parts that buckle"
                    } else {
                        "Their part of the case's results is small"
                    }
                ));
                }
                let rule = spectrum::Rule::new(sc, &model.spectrum_functions, &data);
                let mut scratch = Vec::with_capacity(m);
                let mut v: Vec<f64> = by_value
                    .chunks(m)
                    .map(|col| rule.combine(col, &mut scratch))
                    .collect();
                // The torques: the story's forces in X and Y, the sizes of the differences of the case's
                // combined story shears; on each diaphragm the larger of ratio x By x FX and ratio x Bx x FY
                // times its share of the story's mass, as moments at its joints by their mass; their static
                // response added as a size.
                if sc.eccentricity > 0.0 && !stories.is_empty() {
                    let shears: Vec<[f64; 2]> = stories
                        .iter()
                        .map(|st| st.shear.clone().map(|sd| rule.combine(&sd, &mut scratch)))
                        .collect();
                    let mut nodal = vec![0.0f64; n_nodes * NDF];
                    let mut rhs = vec![0.0f64; structure.map.n_eq];
                    for (i, st) in stories.iter().enumerate() {
                        let up = shears.get(i + 1).copied().unwrap_or([0.0; 2]);
                        let (fx, fy) = ((shears[i][0] - up[0]).abs(), (shears[i][1] - up[1]).abs());
                        for f in &st.floors {
                            let t = sc.eccentricity
                                * f.share
                                * (f.extent[1] * fx).max(f.extent[0] * fy);
                            for &(n, part) in &f.joints {
                                nodal[n * NDF + 5] += t * part;
                                let mut load = [0.0; NDF];
                                load[5] = t * part;
                                for (c, fc) in structure.ties.carried(n, &load) {
                                    for (d, x) in fc.iter().enumerate() {
                                        if let Some(e) = structure.map.eq[c * NDF + d] {
                                            rhs[e] += x;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let u = match self.displacements {
                        Displacements::Solve(k) => {
                            k.solve(&mut rhs);
                            let mut u = vec![0.0f64; n_nodes * NDF];
                            for (kk, e) in structure.map.eq.iter().enumerate() {
                                if let Some(e) = e {
                                    u[kk] = rhs[*e];
                                }
                            }
                            structure.ties.place(&mut u);
                            structure.followers.place(&mut u);
                            torques.push((sc.id.clone(), u.clone()));
                            u
                        }
                        Displacements::Stored(r) => r
                            .torques
                            .iter()
                            .find(|(id, _)| *id == sc.id)
                            .map(|(_, u)| u.clone())
                            .ok_or_else(|| {
                                Error::Invalid(format!(
                                "{}: the displacements under its eccentricity torques are needed",
                                sc.id
                            ))
                            })?,
                    };
                    let torque = unit_recover.case(
                        sc.id.clone(),
                        None,
                        u,
                        nodal,
                        vec![[0.0; 12]; structure.frames.len()],
                        vec![Vec::new(); structure.frames.len()],
                        vec![Vec::new(); structure.model.areas.len()],
                        Vec::new(),
                        eccentric,
                        false,
                    );
                    for (x, t) in v.iter_mut().zip(combine::values(&torque)) {
                        *x += t.abs();
                    }
                }
                let mut r = combine::with_values(&template, &v);
                r.id = sc.id.clone();
                r.spectrum = true;
                let stories_at_run = recover.at_run.contains(&crate::later::Kind::Stories);
                if stories_at_run || need_every {
                    // Each joint's acceleration: the modes' ω² φ combined by the case's rules.
                    r.diaphragm_accelerations = cm_plan.accelerations(&mut |j, d| {
                        let unit: Vec<f64> = modal
                            .modes
                            .iter()
                            .map(|md| md.eigenvalue * md.shape[j].values.as_array()[d])
                            .collect();
                        rule.combine(&unit, &mut scratch)
                    });
                }
                if need_every {
                    let full = self.order.every_kind(&sc.id).then(|| r.clone());
                    recover.keep_run_kinds(&mut r, false);
                    if !stories_at_run {
                        r.diaphragm_accelerations.clear();
                    }
                    self.clock.lap("spectrum: cases");
                    self.order.push_full(r, full.as_ref(), self.out)?;
                    self.clock.lap("spectrum: combinations and output");
                } else {
                    if !stories_at_run {
                        r.joint_drifts.clear();
                        r.story_drifts.clear();
                        r.story_forces.clear();
                        r.diaphragm_cm.clear();
                    }
                    self.clock.lap("spectrum: cases");
                    self.order.push(r, self.out)?;
                    self.clock.lap("spectrum: combinations and output");
                }
            }
        }
        Ok(())
    }
}
