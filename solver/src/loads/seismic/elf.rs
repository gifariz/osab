//! The equivalent lateral force procedure shared by the codes (`Elf`), and the entry points that make one
//! seismic load's joint loads: ASCE 7-16 here, a design spectrum (ASCE 7-22, KDS) in `spectrum_static.rs`.

use super::asce::asce716_cu;
use super::spectrum_static::spectrum_joint_loads;
use super::{EccOverride, JointLoads, PeriodKind, SeismicDir, SeismicDirection, SeismicLoad};
use crate::model::{Id, Model};

/// The equivalent lateral force procedure's part shared by the codes: the story levels, their weights, the
/// vertical distribution (w h^k), the sharing over each level's joints and the eccentricity moments.
pub(super) struct Elf<'a> {
    model: &'a Model,
    /// The direction's index (0 X, 1 Y).
    d: usize,
    /// The story levels the loads act on, bottom up: (index into `model.stories`, height above the
    /// bottom story).
    levels: Vec<(usize, f64)>,
    /// The joints with mass in the direction at each level.
    at_level: Vec<Vec<usize>>,
    /// Each level's weight: its joints' masses in the direction times g.
    weight: Vec<f64>,
    /// The weight W of all the levels.
    pub(super) total: f64,
}

impl<'a> Elf<'a> {
    /// The levels' joints and weights for a load in `dir`; an error naming `what` when they have no mass.
    pub(super) fn new(
        model: &'a Model,
        masses: &[[f64; 6]],
        levels: Vec<(usize, f64)>,
        dir: SeismicDir,
        what: &str,
    ) -> Result<Self, crate::Error> {
        let d = match dir {
            SeismicDir::X => 0,
            SeismicDir::Y => 1,
        };
        // Joints at a story level: within 1e-6 of the structure's size (not of its distance from the origin).
        let tol = 1e3 * crate::diaphragm::tolerance(model);
        let g = model.units.gravity();
        let at_level: Vec<Vec<usize>> = levels
            .iter()
            .map(|&(s, _)| {
                let z = model.stories[s].z;
                (0..model.nodes.len())
                    .filter(|&j| masses[j][d] > 0.0 && (model.nodes[j].z - z).abs() <= tol)
                    .collect()
            })
            .collect();
        let weight: Vec<f64> = at_level
            .iter()
            .map(|js| js.iter().map(|&j| masses[j][d] * g).sum())
            .collect();
        let total: f64 = weight.iter().sum();
        if total <= 0.0 {
            return Err(crate::Error::Invalid(format!(
                "{what}: no mass at its story levels (the mass source gives the weight W)"
            )));
        }
        Ok(Elf {
            model,
            d,
            levels,
            at_level,
            weight,
            total,
        })
    }

    /// The height of the top level above the bottom story.
    pub(super) fn hn(&self) -> f64 {
        self.levels.last().map_or(0.0, |l| l.1)
    }

    /// The period of the mode with the largest participation in the direction.
    pub(super) fn modal_period(
        &self,
        periods: &[(f64, [f64; 6])],
        what: &str,
    ) -> Result<f64, crate::Error> {
        periods
            .iter()
            .filter(|(p, _)| *p > 0.0)
            .max_by(|a, b| a.1[self.d].abs().total_cmp(&b.1[self.d].abs()))
            .map(|m| m.0)
            .ok_or_else(|| {
                crate::Error::Invalid(format!(
                    "{what}: the period from the modes needs a modal case"
                ))
            })
    }

    /// The joint loads of base shear `v`, Fx = V wx hx^k / Σ wi hi^k, shared over each level's joints by
    /// mass; `step`'s eccentricity moment ∓ `ecc_ratio` × the diaphragm's width × its share (an overwrite's
    /// distance instead, where one is given). Also the loads per story and diaphragm (the shares summed, at
    /// their centroid, with the eccentricity moment).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn joint_loads(
        &self,
        groups: &[crate::diaphragm::Level],
        masses: &[[f64; 6]],
        v: f64,
        k: f64,
        step: SeismicDirection,
        ecc_ratio: f64,
        overrides: &[EccOverride],
        pattern: &Id,
    ) -> (JointLoads, Vec<crate::results::LateralLoad>) {
        let (model, d) = (self.model, self.d);
        let g = model.units.gravity();
        let sum: f64 = self
            .levels
            .iter()
            .zip(&self.weight)
            .map(|(&(_, h), w)| w * h.powf(k))
            .sum();
        // Each joint's diaphragm level at its story: (group index, tied to it). A joint that only lends
        // the diaphragm its mass is not tied.
        let mut level_of: std::collections::HashMap<usize, (usize, bool)> =
            std::collections::HashMap::new();
        for (gi, group) in groups.iter().enumerate() {
            for &j in &group.joints {
                level_of.insert(j, (gi, true));
            }
            for &j in &group.mass_only {
                level_of.entry(j).or_insert((gi, false));
            }
        }
        // The eccentricity moment per unit force on a level: ∓ ratio × its width at right angles to the load.
        let unit_moment = |group: &crate::diaphragm::Level| -> f64 {
            if step.eccentricity == 0 || group.joints.is_empty() {
                return 0.0;
            }
            let across = 1 - d;
            let (lo, hi) =
                group
                    .joints
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &j| {
                        let n = &model.nodes[j];
                        let v = [n.x, n.y][across];
                        (lo.min(v), hi.max(v))
                    });
            let size = overrides
                .iter()
                .find(|o| o.story.0 == group.story && o.diaphragm == group.diaphragm)
                .map_or(ecc_ratio * (hi - lo), |o| o.distance);
            let e = size * f64::from(step.eccentricity);
            if d == 0 {
                -e
            } else {
                e
            }
        };
        let mut out: Vec<(usize, [f64; 6])> = Vec::new();
        // Each rigid diaphragm's total force, for its eccentricity moment at the master.
        let mut rigid_force: std::collections::HashMap<usize, f64> =
            std::collections::HashMap::new();
        // Per (level, diaphragm level or none): the force, its moments about the origin's axes, the moment.
        let mut rows: Vec<(LevelKey, [f64; 4])> = Vec::new();
        for (li, ((&(_, h), js), w)) in self
            .levels
            .iter()
            .zip(&self.at_level)
            .zip(&self.weight)
            .enumerate()
        {
            if *w <= 0.0 {
                continue;
            }
            // The level's share of V, then each joint's share of it by mass.
            let force = v * w * h.powf(k) / sum;
            for &j in js {
                let f = force * masses[j][d] * g / w;
                let gi = level_of.get(&j).map(|l| l.0);
                let mz = gi.map_or(0.0, |gi| unit_moment(&groups[gi]) * f);
                let n = &model.nodes[j];
                let add = [f, f * n.x, f * n.y, mz];
                match rows.iter_mut().find(|r| r.0 == (li, gi)) {
                    Some(r) => (0..4).for_each(|c| r.1[c] += add[c]),
                    None => rows.push(((li, gi), add)),
                }
                let mut load = [0.0; 6];
                load[d] = f;
                match level_of.get(&j) {
                    Some(&(gi, tied)) if !groups[gi].semi_rigid => {
                        *rigid_force.entry(gi).or_insert(0.0) += f;
                        if tied {
                            out.push((j, load));
                        } else {
                            // Its mass is the floor's: the force acts on the floor, moved to its master.
                            let master = groups[gi].joints[0];
                            let (a, b) = (&model.nodes[j], &model.nodes[master]);
                            load[5] = if d == 0 {
                                -(a.y - b.y) * f
                            } else {
                                (a.x - b.x) * f
                            };
                            out.push((master, load));
                        }
                    }
                    // A semi-rigid diaphragm: the eccentricity moment at each joint, by its share.
                    Some(&(gi, _)) => {
                        load[5] = unit_moment(&groups[gi]) * f;
                        out.push((j, load));
                    }
                    None => out.push((j, load)),
                }
            }
        }
        // A rigid diaphragm's eccentricity moment acts at its master.
        for (gi, f) in rigid_force {
            let mz = unit_moment(&groups[gi]) * f;
            if mz != 0.0 {
                out.push((groups[gi].joints[0], [0.0, 0.0, 0.0, 0.0, 0.0, mz]));
            }
        }
        let rows = rows
            .into_iter()
            .filter(|r| r.1[0] != 0.0)
            .map(
                |((li, gi), [f, fxx, fyy, mz])| crate::results::LateralLoad {
                    pattern: pattern.clone(),
                    story: model.stories[self.levels[li].0].id.clone(),
                    diaphragm: gi.map(|gi| groups[gi].diaphragm.clone()),
                    fx: if d == 0 { f } else { 0.0 },
                    fy: if d == 1 { f } else { 0.0 },
                    mz,
                    x: fxx / f,
                    y: fyy / f,
                },
            )
            .collect();
        (out, rows)
    }
}

/// A story level (its index among the levels) and the diaphragm level there, if any.
type LevelKey = (usize, Option<usize>);

/// k of the vertical distribution: 1 up to T = 0.5 s, 2 from 2.5 s, linear between.
pub(super) fn k_of(t: f64) -> f64 {
    if t <= 0.5 {
        1.0
    } else if t >= 2.5 {
        2.0
    } else {
        1.0 + (t - 0.5) / 2.0
    }
}

/// The step's name in the note line: its direction, and "+ e" or "- e" for its eccentricity.
pub(super) fn step_name(step: SeismicDirection) -> String {
    format!(
        "{}{}",
        if step.dir == SeismicDir::X { "X" } else { "Y" },
        match step.eccentricity {
            1 => " + e",
            -1 => " - e",
            _ => "",
        }
    )
}

/// The joint loads of one seismic load, and a line for the notes.
/// `periods` gives each mode's period and participation factors (UX UY ...) for `"period": "program"`.
pub fn joint_loads(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    masses: &[[f64; 6]],
    periods: &[(f64, [f64; 6])],
    load: &SeismicLoad,
) -> Result<(JointLoads, String), crate::Error> {
    joint_loads_and_rows(model, groups, masses, periods, load).map(|(l, s, _)| (l, s))
}

/// [`joint_loads`], and the loads per story and diaphragm for the results.
pub fn joint_loads_and_rows(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    masses: &[[f64; 6]],
    periods: &[(f64, [f64; 6])],
    load: &SeismicLoad,
) -> Result<(JointLoads, String, Vec<crate::results::LateralLoad>), crate::Error> {
    if let Some(sp) = &load.spectrum {
        return spectrum_joint_loads(model, groups, masses, periods, load, sp);
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let code = load
        .code
        .as_ref()
        .ok_or_else(|| bad(format!("{what}: no seismic settings")))?;
    let step = code.direction(load.step);
    let (levels, _) = code
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let elf = Elf::new(model, masses, levels, step.dir, &what)?;
    let hn = elf.hn();
    let t = match code.period {
        PeriodKind::User => code.t,
        PeriodKind::Approximate => code.approximate_period(model, hn),
        PeriodKind::Program => {
            let ta = code.approximate_period(model, hn);
            let modal = elf.modal_period(periods, &what)?;
            let sd1 = code.coefficients(1.0).sd1;
            modal.min(asce716_cu(sd1) * ta)
        }
    };
    let c = code.coefficients(t);
    let v = c.cs * elf.total * load.scale;
    let (out, rows) = elf.joint_loads(
        groups,
        masses,
        v,
        c.k,
        step,
        code.ecc_ratio,
        &code.ecc_overrides,
        &load.pattern,
    );
    let line = format!(
        "Seismic loads of {} (ASCE 7-16, {}): T {:.4} s, k {:.4}, Fa {:.4}, Fv {:.4}, SDS {:.4}, SD1 {:.4}, \
         Cs {:.6}, W {:.4}, V {:.4}",
        load.pattern,
        step_name(step),
        c.t,
        c.k,
        c.fa,
        c.fv,
        c.sds,
        c.sd1,
        c.cs,
        elf.total,
        c.cs * elf.total
    );
    Ok((out, line, rows))
}
