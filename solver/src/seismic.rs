//! Automatic seismic loads by a building code (docs/phases/AUTO_LATERAL_STUDY.md): the equivalent lateral
//! force procedure turned into joint loads.
//!
//! ASCE 7-16 (section 12.8): SDS = 2/3 Fa Ss, SD1 = 2/3 Fv S1 (Fa, Fv from Tables 11.4-1 and 11.4-2, linear
//! between the columns, or given); Cs = SDS / (R / Ie), not more than SD1 / (T R / Ie) (T ≤ TL) or
//! SD1 TL / (T² R / Ie) (T > TL); for Site Class D with S1 ≥ 0.2 (section 11.4.8, exception 2) SDS / (R / Ie)
//! up to T = 1.5 Ts and 1.5 times the other two beyond (Ts = SD1 / SDS); never less than 0.044 SDS Ie
//! (and 0.01), nor 0.5 S1 / (R / Ie) where S1 ≥ 0.6. V = Cs W, W the weight of the story levels in range
//! (the mass source's masses at their heights times g); Fx = V wx hx^k / Σ wi hi^k, h from the bottom story,
//! k = 1 up to T = 0.5 s, 2 from 2.5 s, linear between. The bottom story gets no force.
//!
//! The period: given, approximate Ta = Ct hn^x (Ct for hn in feet, hn from the bottom story to the top
//! story), or from the modes: the period of the mode with the largest participation in the load
//! direction, at most Cu Ta (Cu from Table 12.8-1 by SD1, linear between).
//!
//! A story force goes to the joints at that story level by their mass in the load direction; a rigid
//! diaphragm's joints that only lend it their mass act at its master as part of the floor. A diaphragm's
//! eccentricity moment, ± ratio times its width at right angles to the load (the extent of its joints)
//! times its share of the force (+ moves the centre of mass towards +Y for an X load, +X for a Y load), acts
//! at a rigid diaphragm's master, and on a semi-rigid one at its joints by their share. Joints in no
//! diaphragm get no moment. An eccentricity overwrite of a story and diaphragm gives the distance itself
//! instead of ratio times width (the same sign rule; no effect on a pattern without eccentricity).
//!
//! ASCE 7-22 (docs/phases/AUTO_SEISMIC_722_STUDY.md) and KDS 41 17 00:2022 (AUTO_SEISMIC_KDS_STUDY.md): the
//! same procedure from the design spectrum. Method 2 and KDS: SDS and SD1 given (KDS: or 2/3 x 2.5 Fa S and
//! 2/3 Fv S from the zone's S and the site class's Fa, Fv), Cs as above without site class D's exception;
//! Method 1: Cs = Sa(T) / (R / Ie) from a spectrum (linear in T, its peak below the peak's period), the same
//! minimums with the given SDS. The period's upper limit Cu Ta with Cu by SD1 (Table 12.8-1); KDS's Ta with
//! hn in metres.

use serde::{Deserialize, Serialize};

use crate::model::{Id, Model};

/// Load direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeismicDir {
    #[default]
    X,
    Y,
}

/// How the building period is found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PeriodKind {
    /// `t` as given.
    #[default]
    User,
    /// Ta = Ct hn^x.
    Approximate,
    /// The modes' period in the load direction, at most Cu Ta.
    Program,
}

fn default_ecc() -> f64 {
    0.05
}

fn is_zero_i(v: &i8) -> bool {
    *v == 0
}

/// An eccentricity overwrite: at `story`, diaphragm `diaphragm`'s eccentricity is `distance` (a length)
/// instead of the ratio times its width.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EccOverride {
    pub story: Id,
    pub diaphragm: Id,
    pub distance: f64,
}

/// Checks a pattern's eccentricity overwrites: lengths of 0 or more, one per story and diaphragm, each naming a
/// story and a diaphragm of the model.
fn check_overrides(list: &[EccOverride], model: &Model, what: &str) -> Result<(), String> {
    for (k, o) in list.iter().enumerate() {
        if !model.stories.iter().any(|s| s.id == o.story) {
            return Err(format!(
                "{what}: the eccentricity overwrite names story {}, which the model does not have",
                o.story
            ));
        }
        let known = model.diaphragms.iter().any(|d| d.id == o.diaphragm)
            || model
                .areas
                .iter()
                .any(|a| a.diaphragm.as_ref() == Some(&o.diaphragm))
            || model
                .nodes
                .iter()
                .any(|n| n.diaphragm.as_ref() == Some(&o.diaphragm));
        if !known {
            return Err(format!(
                "{what}: the eccentricity overwrite names diaphragm {}, which the model does not have",
                o.diaphragm
            ));
        }
        if !(o.distance.is_finite() && o.distance >= 0.0) {
            return Err(format!(
                "{what}: the eccentricity overwrite of {} at {} must be a length of 0 or more",
                o.diaphragm, o.story
            ));
        }
        if list[..k]
            .iter()
            .any(|p| p.story == o.story && p.diaphragm == o.diaphragm)
        {
            return Err(format!(
                "{what}: two eccentricity overwrites of {} at {}",
                o.diaphragm, o.story
            ));
        }
    }
    Ok(())
}

/// One direction of a seismic pattern with several (one step each).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SeismicDirection {
    pub dir: SeismicDir,
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub eccentricity: i8,
}

/// An automatic seismic load pattern's settings (`"auto": "asce7-16"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeismicCode {
    /// The direction (with `eccentricity`), when `directions` is empty.
    #[serde(default)]
    pub dir: SeismicDir,
    /// Eccentricity: 1 (+), -1 (-) or 0 (none).
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub eccentricity: i8,
    /// Several directions: a multi-step pattern, one step per direction in this order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<SeismicDirection>,
    /// Eccentricity as a ratio of the diaphragm's width (default 0.05).
    #[serde(default = "default_ecc")]
    pub ecc_ratio: f64,
    /// Eccentricity overwrites per story and diaphragm (distances).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ecc_overrides: Vec<EccOverride>,
    #[serde(default)]
    pub period: PeriodKind,
    /// The period of `"period": "user"` (s).
    #[serde(default)]
    pub t: f64,
    /// Ct and x of the approximate period (Ct for hn in feet).
    #[serde(default)]
    pub ct: f64,
    #[serde(default)]
    pub x: f64,
    pub ss: f64,
    pub s1: f64,
    pub tl: f64,
    /// Site class A to E (Fa and Fv from the code's tables), or missing with `fa`, `fv` given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fv: Option<f64>,
    pub r: f64,
    /// Kept for design (Ω0 and Cd do not change the loads).
    #[serde(default)]
    pub omega: f64,
    #[serde(default)]
    pub cd: f64,
    pub ie: f64,
    /// Story range (missing: the top story, and the base).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_story: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_story: Option<Id>,
}

/// One seismic load of a load case: the pattern's settings times a scale factor, for one of its steps.
/// `code` (ASCE 7-16) or `spectrum` (ASCE 7-22, KDS 41 17 00).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeismicLoad {
    pub pattern: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<SeismicCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrum: Option<SpectrumSeismic>,
    pub scale: f64,
    /// The step (0-based): which of the pattern's `directions`.
    #[serde(default, skip_serializing_if = "is_zero_u")]
    pub step: usize,
}

fn is_zero_u(v: &usize) -> bool {
    *v == 0
}

/// What the code gives for one load: T, k, Cs, Fa, Fv, SDS, SD1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    pub t: f64,
    pub k: f64,
    pub cs: f64,
    pub fa: f64,
    pub fv: f64,
    pub sds: f64,
    pub sd1: f64,
}

/// Linear in a table row over its columns, the end values outside them.
fn interpolate(cols: &[f64], vals: &[f64], v: f64) -> f64 {
    if v <= cols[0] {
        return vals[0];
    }
    for k in 1..cols.len() {
        if v <= cols[k] {
            let t = (v - cols[k - 1]) / (cols[k] - cols[k - 1]);
            return vals[k - 1] + t * (vals[k] - vals[k - 1]);
        }
    }
    vals[vals.len() - 1]
}

/// ASCE 7-16 Tables 11.4-1 (Fa by Ss) and 11.4-2 (Fv by S1). Site Class E where the table refers to
/// section 11.4.8 (site-specific analysis): 1.0.
pub fn asce716_site(site: &str, ss: f64, s1: f64) -> Option<(f64, f64)> {
    let ss_cols = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5];
    let s1_cols = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6];
    let (fa, fv): ([f64; 6], [f64; 6]) = match site {
        "A" => ([0.8; 6], [0.8; 6]),
        "B" => ([0.9; 6], [0.8; 6]),
        "C" => (
            [1.3, 1.3, 1.2, 1.2, 1.2, 1.2],
            [1.5, 1.5, 1.5, 1.5, 1.5, 1.4],
        ),
        "D" => (
            [1.6, 1.4, 1.2, 1.1, 1.0, 1.0],
            [2.4, 2.2, 2.0, 1.9, 1.8, 1.7],
        ),
        "E" => (
            [2.4, 1.7, 1.3, 1.0, 1.0, 1.0],
            [4.2, 1.0, 1.0, 1.0, 1.0, 1.0],
        ),
        _ => return None,
    };
    Some((
        interpolate(&ss_cols, &fa, ss),
        interpolate(&s1_cols, &fv, s1),
    ))
}

/// ASCE 7-16 Table 12.8-1: Cu by SD1 (linear between the rows).
pub fn asce716_cu(sd1: f64) -> f64 {
    interpolate(&[0.1, 0.15, 0.2, 0.3, 0.4], &[1.7, 1.6, 1.5, 1.4, 1.4], sd1)
}

impl SeismicCode {
    /// The number of steps: one per direction.
    pub fn steps(&self) -> usize {
        self.directions.len().max(1)
    }

    /// Step `k`'s direction and eccentricity (a step past the last: the last).
    pub fn direction(&self, k: usize) -> SeismicDirection {
        match self.directions.get(k.min(self.steps() - 1)) {
            Some(d) => *d,
            None => SeismicDirection {
                dir: self.dir,
                eccentricity: self.eccentricity,
            },
        }
    }

    /// Fa and Fv: given, or from the site class.
    pub fn site_coefficients(&self) -> Option<(f64, f64)> {
        match (self.fa, self.fv) {
            (Some(fa), Some(fv)) => Some((fa, fv)),
            _ => asce716_site(self.site.as_deref()?, self.ss, self.s1),
        }
    }

    /// ASCE 7-16's coefficients for the building period `t` (s).
    pub fn coefficients(&self, t: f64) -> Coefficients {
        let (fa, fv) = self.site_coefficients().unwrap_or((1.0, 1.0));
        let sds = 2.0 / 3.0 * fa * self.ss;
        let sd1 = 2.0 / 3.0 * fv * self.s1;
        let ri = self.r / self.ie;
        let plateau = sds / ri;
        let falling = |f: f64| {
            if t <= self.tl {
                f * sd1 / (t * ri)
            } else {
                f * sd1 * self.tl / (t * t * ri)
            }
        };
        let site_d = self.site.as_deref() == Some("D") && self.s1 >= 0.2 && self.fa.is_none();
        let mut cs = if site_d {
            let ts = if sds > 0.0 { sd1 / sds } else { 0.0 };
            if t <= 1.5 * ts {
                plateau
            } else {
                falling(1.5)
            }
        } else {
            plateau.min(falling(1.0))
        };
        cs = cs.max((0.044 * sds * self.ie).max(0.01));
        if self.s1 >= 0.6 {
            cs = cs.max(0.5 * self.s1 / ri);
        }
        let k = if t <= 0.5 {
            1.0
        } else if t >= 2.5 {
            2.0
        } else {
            1.0 + (t - 0.5) / 2.0
        };
        Coefficients {
            t,
            k,
            cs,
            fa,
            fv,
            sds,
            sd1,
        }
    }

    /// The approximate period Ta = Ct hn^x (hn in the model's length unit, converted to feet).
    pub fn approximate_period(&self, model: &Model, hn: f64) -> f64 {
        let feet = hn * model.units.metres() / 0.3048;
        self.ct * feet.powf(self.x)
    }

    /// The story levels the loads act on, bottom up, as (index into `model.stories`, height above the
    /// bottom story), and the bottom story's height. `None` when a named story is missing.
    pub fn range(&self, model: &Model) -> Option<(Vec<(usize, f64)>, f64)> {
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
        Some((
            (bottom + 1..=top)
                .map(|s| (s, model.stories[s].z - zb))
                .collect(),
            zb,
        ))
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
        positive(self.r, "R")?;
        positive(self.ie, "Ie")?;
        positive(self.tl, "TL")?;
        if !(self.ss.is_finite() && self.ss >= 0.0 && self.s1.is_finite() && self.s1 >= 0.0) {
            return Err(format!("{what}: Ss and S1 must be 0 or more"));
        }
        if self.site_coefficients().is_none() {
            return Err(format!(
                "{what}: give a site class A to E, or both Fa and Fv"
            ));
        }
        if !(self.ecc_ratio.is_finite() && self.ecc_ratio >= 0.0)
            || self.eccentricity.abs() > 1
            || self.directions.iter().any(|d| d.eccentricity.abs() > 1)
        {
            return Err(format!(
                "{what}: eccentricity must be -1, 0 or 1 and its ratio 0 or more"
            ));
        }
        check_overrides(&self.ecc_overrides, model, what)?;
        match self.period {
            PeriodKind::User => positive(self.t, "the period t")?,
            PeriodKind::Approximate | PeriodKind::Program => {
                positive(self.ct, "Ct")?;
                positive(self.x, "x")?;
            }
        }
        match self.range(model) {
            Some((levels, _)) if !levels.is_empty() => Ok(()),
            Some(_) => Err(format!("{what}: no story between the bottom and the top story")),
            None => Err(format!(
                "{what}: automatic seismic loads need stories (and the top and bottom stories named there)"
            )),
        }
    }
}

/// Joint loads: (joint index, Fx Fy Fz Mx My Mz).
pub type JointLoads = Vec<(usize, [f64; 6])>;

/// ASCE 7-22 Table 12.8-1 (the same as 7-16's; also measured for KDS 41 17 00:2022): Cu by SD1.
pub fn cu(sd1: f64) -> f64 {
    asce716_cu(sd1)
}

/// The equivalent lateral force procedure's part shared by the codes: the story levels, their weights, the
/// vertical distribution (w h^k), the sharing over each level's joints and the eccentricity moments.
struct Elf<'a> {
    model: &'a Model,
    /// The direction's index (0 X, 1 Y).
    d: usize,
    levels: Vec<(usize, f64)>,
    /// The joints with mass in the direction at each level, and each level's weight.
    at_level: Vec<Vec<usize>>,
    weight: Vec<f64>,
    total: f64,
}

impl<'a> Elf<'a> {
    fn new(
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
    fn hn(&self) -> f64 {
        self.levels.last().map_or(0.0, |l| l.1)
    }

    /// The period of the mode with the largest participation in the direction.
    fn modal_period(&self, periods: &[(f64, [f64; 6])], what: &str) -> Result<f64, crate::Error> {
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
    fn joint_loads(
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
        // Each joint's diaphragm level at its story: (group index, tied to it).
        let mut level_of: std::collections::HashMap<usize, (usize, bool)> =
            std::collections::HashMap::new();
        for (gi, gr) in groups.iter().enumerate() {
            for &j in &gr.joints {
                level_of.insert(j, (gi, true));
            }
            for &j in &gr.mass_only {
                level_of.entry(j).or_insert((gi, false));
            }
        }
        // The eccentricity moment per unit force on a level: ∓ ratio × its width at right angles to the load.
        let unit = |gr: &crate::diaphragm::Level| -> f64 {
            if step.eccentricity == 0 || gr.joints.is_empty() {
                return 0.0;
            }
            let perp = 1 - d;
            let (lo, hi) =
                gr.joints
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &j| {
                        let n = &model.nodes[j];
                        let v = [n.x, n.y][perp];
                        (lo.min(v), hi.max(v))
                    });
            let size = overrides
                .iter()
                .find(|o| o.story.0 == gr.story && o.diaphragm == gr.diaphragm)
                .map_or(ecc_ratio * (hi - lo), |o| o.distance);
            let e = size * f64::from(step.eccentricity);
            if d == 0 {
                -e
            } else {
                e
            }
        };
        let mut out: Vec<(usize, [f64; 6])> = Vec::new();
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
            let force = v * w * h.powf(k) / sum;
            for &j in js {
                let f = force * masses[j][d] * g / w;
                let gi = level_of.get(&j).map(|l| l.0);
                let mz = gi.map_or(0.0, |gi| unit(&groups[gi]) * f);
                let n = &model.nodes[j];
                let add = [f, f * n.x, f * n.y, mz];
                match rows.iter_mut().find(|r| r.0 == (li, gi)) {
                    Some(r) => (0..4).for_each(|c| r.1[c] += add[c]),
                    None => rows.push(((li, gi), add)),
                }
                let mut l = [0.0; 6];
                l[d] = f;
                match level_of.get(&j) {
                    Some(&(gi, tied)) if !groups[gi].semi_rigid => {
                        *rigid_force.entry(gi).or_insert(0.0) += f;
                        if tied {
                            out.push((j, l));
                        } else {
                            // Its mass is the floor's: the force acts on the floor, moved to its master.
                            let m = groups[gi].joints[0];
                            let (a, b) = (&model.nodes[j], &model.nodes[m]);
                            l[5] = if d == 0 {
                                -(a.y - b.y) * f
                            } else {
                                (a.x - b.x) * f
                            };
                            out.push((m, l));
                        }
                    }
                    Some(&(gi, _)) => {
                        l[5] = unit(&groups[gi]) * f;
                        out.push((j, l));
                    }
                    None => out.push((j, l)),
                }
            }
        }
        for (gi, f) in rigid_force {
            let mz = unit(&groups[gi]) * f;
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
fn k_of(t: f64) -> f64 {
    if t <= 0.5 {
        1.0
    } else if t >= 2.5 {
        2.0
    } else {
        1.0 + (t - 0.5) / 2.0
    }
}

fn step_name(step: SeismicDirection) -> String {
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

/// The code of a [`SpectrumSeismic`] pattern: set from the pattern's `auto`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpectrumCode {
    #[default]
    #[serde(rename = "asce7-22")]
    Asce722,
    #[serde(rename = "kds41-17-00")]
    Kds,
}

fn is_asce722(c: &SpectrumCode) -> bool {
    *c == SpectrumCode::Asce722
}

fn two() -> u8 {
    2
}

fn is_two(v: &u8) -> bool {
    *v == 2
}

/// Settings of `"auto": "asce7-22"` and `"auto": "kds41-17-00"` on a Seismic pattern (`seismic_spectrum`):
/// the equivalent lateral force procedure from the design spectrum's SDS and SD1 (ASCE 7-22 Method 2; KDS
/// with them given, or from the zone and site class), or from a spectrum (ASCE 7-22 Method 1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpectrumSeismic {
    #[serde(default)]
    pub dir: SeismicDir,
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub eccentricity: i8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<SeismicDirection>,
    #[serde(default = "default_ecc")]
    pub ecc_ratio: f64,
    /// Eccentricity overwrites per story and diaphragm (distances).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ecc_overrides: Vec<EccOverride>,
    #[serde(default)]
    pub period: PeriodKind,
    #[serde(default)]
    pub t: f64,
    /// Ct and x of the approximate period (ASCE 7-22: Ct for hn in feet; KDS: in metres).
    #[serde(default)]
    pub ct: f64,
    #[serde(default)]
    pub x: f64,
    /// ASCE 7-22: 2 (SDS and SD1 given) or 1 (`spectrum`).
    #[serde(default = "two", skip_serializing_if = "is_two")]
    pub method: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd1: Option<f64>,
    /// ASCE 7-22: the mapped S1 (site class BC) for the minimum where it is 0.6 g or more.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub s1: f64,
    /// The long-period transition period (s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tl: Option<f64>,
    /// ASCE 7-22 Method 1: the design spectrum's points (T in s, Sa in g).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum: Vec<[f64; 2]>,
    /// KDS: the seismic zone ("I", "II", or "User" with `s`) and site class ("S1" to "S5") instead of SDS and SD1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// KDS: the effective ground acceleration S of the zone "User" (g).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// KDS: a site deeper than 20 m to rock with a shear wave velocity of 360 m/s or more: Fv times 0.8.
    #[serde(default, skip_serializing_if = "is_false")]
    pub deep_stiff_site: bool,
    pub r: f64,
    pub ie: f64,
    /// Kept for design.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omega: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_story: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_story: Option<Id>,
    /// The code (from the pattern's `auto`).
    #[serde(default, skip_serializing_if = "is_asce722")]
    pub code: SpectrumCode,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// KDS 41 17 00:2022: the effective ground acceleration S of a seismic zone.
pub fn kds_zone_s(zone: &str) -> Option<f64> {
    match zone {
        "I" => Some(0.22),
        "II" => Some(0.14),
        _ => None,
    }
}

/// KDS 41 17 00:2022: the site coefficients Fa, Fv of a site class at S (the columns S 0.1, 0.2, 0.3,
/// linear between, the end values outside).
pub fn kds_site(site: &str, s: f64) -> Option<(f64, f64)> {
    let cols = [0.1, 0.2, 0.3];
    let (fa, fv): ([f64; 3], [f64; 3]) = match site {
        "S1" => ([1.12, 1.12, 1.12], [0.84, 0.84, 0.84]),
        "S2" => ([1.4, 1.4, 1.3], [1.5, 1.4, 1.3]),
        "S3" => ([1.7, 1.5, 1.3], [1.7, 1.6, 1.5]),
        "S4" => ([1.6, 1.4, 1.2], [2.2, 2.0, 1.8]),
        "S5" => ([1.8, 1.3, 1.3], [3.0, 2.7, 2.4]),
        _ => return None,
    };
    Some((interpolate(&cols, &fa, s), interpolate(&cols, &fv, s)))
}

impl SpectrumSeismic {
    pub fn steps(&self) -> usize {
        self.directions.len().max(1)
    }

    pub fn direction(&self, k: usize) -> SeismicDirection {
        match self.directions.get(k.min(self.steps() - 1)) {
            Some(d) => *d,
            None => SeismicDirection {
                dir: self.dir,
                eccentricity: self.eccentricity,
            },
        }
    }

    fn name(&self) -> &'static str {
        match self.code {
            SpectrumCode::Asce722 => "ASCE 7-22",
            SpectrumCode::Kds => "KDS 41 17 00",
        }
    }

    /// SDS and SD1: given, or (KDS) 2/3 × 2.5 Fa S and 2/3 Fv S from the zone and site class.
    pub fn sds_sd1(&self) -> Option<(f64, f64)> {
        match (self.sds, self.sd1) {
            (Some(a), Some(b)) => Some((a, b)),
            _ if self.code == SpectrumCode::Kds => {
                let s = match self.zone.as_deref()? {
                    "User" => self.s.filter(|s| *s > 0.0)?,
                    z => kds_zone_s(z)?,
                };
                let (fa, fv) = kds_site(self.site.as_deref()?, s)?;
                let fv = if self.deep_stiff_site { 0.8 * fv } else { fv };
                Some((2.0 / 3.0 * 2.5 * fa * s, 2.0 / 3.0 * fv * s))
            }
            _ => None,
        }
    }

    /// Method 1: Sa at T (linear between the points, the peak below its period); an error past the last
    /// point.
    fn sa(&self, t: f64) -> Result<f64, String> {
        let pts = &self.spectrum;
        let (ip, peak) = pts
            .iter()
            .enumerate()
            .fold((0, f64::NEG_INFINITY), |(i, m), (k, p)| {
                if p[1] > m {
                    (k, p[1])
                } else {
                    (i, m)
                }
            });
        if t <= pts[ip][0] {
            return Ok(peak);
        }
        let last = pts[pts.len() - 1][0];
        if t > last {
            return Err(format!(
                "the period {t:.4} s is beyond the spectrum's last point ({last} s)"
            ));
        }
        let k = (1..pts.len())
            .find(|&k| t <= pts[k][0])
            .unwrap_or(pts.len() - 1);
        let (a, b) = (pts[k - 1], pts[k]);
        Ok(a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]))
    }

    /// Cs at the period T (s), and the k of the vertical distribution.
    pub fn cs(&self, t: f64) -> Result<f64, String> {
        let ri = self.r / self.ie;
        let sds = self.sds_sd1().map(|p| p.0).or(self.sds).unwrap_or(0.0);
        let mut cs = if self.method == 1 {
            self.sa(t)? / ri
        } else {
            let (sds, sd1) = self.sds_sd1().ok_or("no SDS and SD1")?;
            let tl = self.tl.unwrap_or(f64::INFINITY);
            let falling = if t <= tl {
                sd1 / (t * ri)
            } else {
                sd1 * tl / (t * t * ri)
            };
            (sds / ri).min(falling)
        };
        cs = cs.max((0.044 * sds * self.ie).max(0.01));
        if self.code == SpectrumCode::Asce722 && self.s1 >= 0.6 {
            cs = cs.max(0.5 * self.s1 / ri);
        }
        Ok(cs)
    }

    /// The approximate period Ta = Ct hn^x (ASCE 7-22: hn in feet; KDS: in metres).
    pub fn approximate_period(&self, model: &Model, hn: f64) -> f64 {
        let unit = match self.code {
            SpectrumCode::Asce722 => 0.3048,
            SpectrumCode::Kds => 1.0,
        };
        self.ct * (hn * model.units.metres() / unit).powf(self.x)
    }

    /// The story range as [`SeismicCode::range`].
    fn range(&self, model: &Model) -> Option<Vec<(usize, f64)>> {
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
            (bottom + 1..=top)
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
        positive(self.r, "R")?;
        positive(self.ie, "Ie")?;
        if !(self.ecc_ratio.is_finite() && self.ecc_ratio >= 0.0)
            || self.eccentricity.abs() > 1
            || self.directions.iter().any(|d| d.eccentricity.abs() > 1)
        {
            return Err(format!(
                "{what}: eccentricity must be -1, 0 or 1 and its ratio 0 or more"
            ));
        }
        check_overrides(&self.ecc_overrides, model, what)?;
        match self.period {
            PeriodKind::User => positive(self.t, "the period t")?,
            PeriodKind::Approximate | PeriodKind::Program => {
                positive(self.ct, "Ct")?;
                positive(self.x, "x")?;
            }
        }
        let kds = self.code == SpectrumCode::Kds;
        match (kds, self.method) {
            (false, 1) => {
                // Method 1: the spectrum, and SDS for the minimum (the code's: 90 % of the spectrum's peak
                // between 0.2 and 5 s).
                positive(self.sds.unwrap_or(0.0), "SDS (needed for the minimum Cs)")?;
                if self.spectrum.len() < 2
                    || self.spectrum.iter().any(|p| {
                        !(p[0].is_finite() && p[1].is_finite() && p[0] >= 0.0 && p[1] >= 0.0)
                    })
                    || self.spectrum.windows(2).any(|w| w[1][0] <= w[0][0])
                {
                    return Err(format!(
                        "{what}: the spectrum needs two or more points (T, Sa) with T increasing"
                    ));
                }
                // A spectrum may rise again after its peak: Sa is the highest point's value up to its period and
                // the spectrum's own beyond (probe al); the period from the modes without SD1 takes Cu 1.4.
            }
            (false, 2) => {
                positive(self.sds.unwrap_or(0.0), "SDS")?;
                positive(self.sd1.unwrap_or(0.0), "SD1")?;
                positive(self.tl.unwrap_or(0.0), "TL")?;
            }
            (false, _) => return Err(format!("{what}: the method must be 1 or 2")),
            (true, _) => {
                if self.method != 2 || !self.spectrum.is_empty() {
                    return Err(format!(
                        "{what}: KDS loads take SDS and SD1 or a zone and site class, no spectrum"
                    ));
                }
                match (self.sds, self.sd1, &self.zone, &self.site) {
                    (Some(a), Some(b), None, None) if !self.deep_stiff_site => {
                        positive(a, "SDS")?;
                        positive(b, "SD1")?;
                    }
                    (Some(_), Some(_), None, None) => {
                        return Err(format!(
                            "{what}: a deep stiff site goes with a zone and site class (with SDS and SD1 given, give them for it)"
                        ))
                    }
                    (None, None, Some(_), Some(_)) => {
                        if self.sds_sd1().is_none() {
                            return Err(format!(
                                "{what}: the zone must be I, II or User (with S more than 0) and the site class S1 to S5"
                            ));
                        }
                    }
                    _ => {
                        return Err(format!(
                            "{what}: give SDS and SD1, or a zone and a site class"
                        ))
                    }
                }
                positive(self.tl.unwrap_or(0.0), "TL")?;
            }
        }
        if !(self.s1.is_finite() && self.s1 >= 0.0) {
            return Err(format!("{what}: S1 must be 0 or more"));
        }
        match self.range(model) {
            Some(levels) if !levels.is_empty() => Ok(()),
            Some(_) => Err(format!("{what}: no story between the bottom and the top story")),
            None => Err(format!(
                "{what}: automatic seismic loads need stories (and the top and bottom stories named there)"
            )),
        }
    }
}

fn spectrum_joint_loads(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    masses: &[[f64; 6]],
    periods: &[(f64, [f64; 6])],
    load: &SeismicLoad,
    sp: &SpectrumSeismic,
) -> Result<(JointLoads, String, Vec<crate::results::LateralLoad>), crate::Error> {
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let step = sp.direction(load.step);
    let levels = sp
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let elf = Elf::new(model, masses, levels, step.dir, &what)?;
    let hn = elf.hn();
    let t = match sp.period {
        PeriodKind::User => sp.t,
        PeriodKind::Approximate => sp.approximate_period(model, hn),
        PeriodKind::Program => {
            let ta = sp.approximate_period(model, hn);
            let modal = elf.modal_period(periods, &what)?;
            // Method 1 without SD1: Cu 1.4, as the reference results (the code: Cu by SD1).
            let cu_ = sp.sds_sd1().map(|p| p.1).or(sp.sd1).map_or(1.4, cu);
            modal.min(cu_ * ta)
        }
    };
    let cs = sp.cs(t).map_err(|e| bad(format!("{what}: {e}")))?;
    let k = k_of(t);
    let v = cs * elf.total * load.scale;
    let (out, rows) = elf.joint_loads(
        groups,
        masses,
        v,
        k,
        step,
        sp.ecc_ratio,
        &sp.ecc_overrides,
        &load.pattern,
    );
    let (sds, sd1) = sp
        .sds_sd1()
        .unwrap_or((sp.sds.unwrap_or(0.0), sp.sd1.unwrap_or(0.0)));
    let line = format!(
        "Seismic loads of {} ({}, {}): T {:.4} s, k {:.4}, SDS {:.4}, SD1 {:.4}, Cs {:.6}, W {:.4}, V {:.4}",
        load.pattern,
        sp.name(),
        step_name(step),
        t,
        k,
        sds,
        sd1,
        cs,
        elf.total,
        cs * elf.total
    );
    Ok((out, line, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(site: &str, ss: f64, s1: f64) -> SeismicCode {
        SeismicCode {
            dir: SeismicDir::X,
            eccentricity: 0,
            directions: Vec::new(),
            ecc_ratio: 0.05,
            ecc_overrides: Vec::new(),
            period: PeriodKind::User,
            t: 1.0,
            ct: 0.0,
            x: 0.0,
            ss,
            s1,
            tl: 8.0,
            site: Some(site.into()),
            fa: None,
            fv: None,
            r: 8.0,
            omega: 3.0,
            cd: 5.5,
            ie: 1.0,
            top_story: None,
            bottom_story: None,
        }
    }

    /// The reference program's values read back from its ASCE 7-16 table (study probe a).
    #[test]
    fn site_coefficients_and_cs_match_the_reference() {
        let cases = [
            ("C", 0.25, 0.1, 1.3, 1.5),
            ("D", 0.5, 0.2, 1.4, 2.2),
            ("D", 0.75, 0.3, 1.2, 2.0),
            ("E", 1.25, 0.5, 1.0, 1.0),
            ("C", 1.5, 0.6, 1.2, 1.4),
            ("E", 0.3, 0.08, 2.26, 4.2),
            ("A", 1.0, 0.4, 0.8, 0.8),
            ("B", 0.6, 0.25, 0.9, 0.8),
            ("D", 1.0, 0.4, 1.1, 1.9),
            ("B", 2.29, 0.869, 0.9, 0.8),
        ];
        for (site, ss, s1, fa, fv) in cases {
            let (a, v) = asce716_site(site, ss, s1).unwrap();
            assert!(
                (a - fa).abs() < 1e-12 && (v - fv).abs() < 1e-12,
                "{site} {ss} {s1}: {a} {v}"
            );
        }
        // Cs (T, then the expected value): the site D exception, the long-period branch with its minimum,
        // S1 >= 0.6, 0.044 SDS Ie.
        let c = code("D", 1.0, 0.4);
        assert!((c.coefficients(1.0).cs - 0.091667).abs() < 1e-6);
        assert!((c.coefficients(0.3).cs - 0.091667).abs() < 1e-6);
        let mut l = code("D", 1.0, 0.4);
        l.tl = 2.0;
        assert!((l.coefficients(3.0).cs - 0.032267).abs() < 1e-6);
        let mut n = code("D", 1.0, 0.4);
        n.r = 3.0;
        assert!((n.coefficients(4.0).cs - 0.063333).abs() < 1e-6);
        assert!((code("C", 2.0, 0.75).coefficients(4.0).cs - 0.0704).abs() < 1e-6);
        assert!((code("B", 2.29, 0.869).coefficients(1.0).cs - 0.060456).abs() < 1e-6);
        let mut y = code("D", 1.0, 0.4);
        y.ie = 1.25;
        assert!((y.coefficients(0.7).cs - 0.114583).abs() < 1e-6);
        assert!((code("E", 1.25, 0.5).coefficients(0.5).cs - 0.083333).abs() < 1e-6);
        assert!((code("C", 0.25, 0.1).coefficients(0.5).cs - 0.025).abs() < 1e-6);
        assert!((code("D", 1.0, 0.4).coefficients(1.0).k - 1.25).abs() < 1e-12);
    }

    /// Settings from JSON: `base`'s fields with `extra`'s in their place.
    fn spectrum(json: &str) -> SpectrumSeismic {
        serde_json::from_str(json).unwrap()
    }

    fn spectrum_with(base: &str, extra: &str) -> SpectrumSeismic {
        let mut v: serde_json::Value = serde_json::from_str(base).unwrap();
        let e: serde_json::Value = serde_json::from_str(extra).unwrap();
        for (k, x) in e.as_object().unwrap() {
            v[k] = x.clone();
        }
        serde_json::from_value(v).unwrap()
    }

    /// ASCE 7-22 Method 2 and Method 1 against the Cs the reference program read back (study probe a22).
    #[test]
    fn asce722_cs_matches_the_reference() {
        let m2 = |extra: &str| {
            spectrum_with(
                r#"{"sds": 1.0, "sd1": 0.6, "s1": 0.5, "tl": 8, "r": 8, "ie": 1}"#,
                extra,
            )
        };
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(m2("{}").cs(1.0).unwrap(), 0.075));
        assert!(close(m2("{}").cs(0.3).unwrap(), 0.125));
        assert!(close(m2(r#"{"tl": 2}"#).cs(3.0).unwrap(), 0.044));
        let m = spectrum(r#"{"sds": 1.5, "sd1": 0.9, "s1": 0.75, "tl": 8, "r": 8, "ie": 1}"#);
        assert!(close(m.cs(4.0).unwrap(), 0.066));
        assert!(close(m2(r#"{"r": 3}"#).cs(4.0).unwrap(), 0.05));
        assert!(close(m2(r#"{"ie": 1.25}"#).cs(0.7).unwrap(), 0.133929));
        // Site class D: no exception (7-16's would give 0.09375).
        let d = spectrum(r#"{"sds": 0.8, "sd1": 0.5, "tl": 8, "r": 8, "ie": 1}"#);
        assert!(close(d.cs(1.0).unwrap(), 0.0625));
        // Method 1: RSA peaks at 1.0 at 0.4 s; the row's SDS 1.93 gives the minimum 0.08492.
        let rsa =
            r#"[[0, 0.4], [0.1, 0.9], [0.4, 1.0], [0.8, 0.8], [1.5, 0.5], [3, 0.2], [6, 0.08]]"#;
        let m1 = |s1: f64| {
            spectrum(&format!(
                r#"{{"method": 1, "sds": 1.93, "s1": {s1}, "spectrum": {rsa}, "r": 8, "ie": 1}}"#
            ))
        };
        assert!(close(m1(0.5).cs(0.2).unwrap(), 0.125));
        assert!(close(m1(0.5).cs(1.0).unwrap(), 0.089286));
        assert!(close(m1(0.5).cs(2.0).unwrap(), 0.08492));
        assert!(close(m1(0.7).cs(5.0).unwrap(), 0.08492));
        let rsb = spectrum(
            r#"{"method": 1, "sds": 1.93, "spectrum": [[0, 0.3], [0.5, 0.6], [1, 0.75], [2, 0.4], [4, 0.15]], "r": 8, "ie": 1}"#,
        );
        assert!(close(rsb.cs(0.3).unwrap(), 0.09375));
        assert!(close(rsb.cs(1.5).unwrap(), 0.08492));
        // Past the last point: refused.
        assert!(m1(0.5).cs(7.0).is_err());
    }

    /// KDS 41 17 00:2022: Fa, Fv and SDS, SD1 of every site class in zones I and II, and Cs, against the
    /// reference program's read-back values (study probe k22); Ta with hn in metres.
    #[test]
    fn kds_site_and_cs_match_the_reference() {
        let cases = [
            ("I", "S1", 1.12, 0.84),
            ("I", "S2", 1.38, 1.38),
            ("I", "S3", 1.46, 1.58),
            ("I", "S4", 1.36, 1.96),
            ("I", "S5", 1.3, 2.64),
            ("II", "S1", 1.12, 0.84),
            ("II", "S2", 1.4, 1.46),
            ("II", "S3", 1.62, 1.66),
            ("II", "S4", 1.52, 2.12),
            ("II", "S5", 1.6, 2.88),
        ];
        for (zone, site, fa, fv) in cases {
            let (a, v) = kds_site(site, kds_zone_s(zone).unwrap()).unwrap();
            assert!(
                (a - fa).abs() < 1e-12 && (v - fv).abs() < 1e-12,
                "{zone} {site}: {a} {v}"
            );
        }
        let k = |extra: &str| {
            let mut s = spectrum_with(
                r#"{"zone": "I", "site": "S2", "tl": 8, "r": 8, "ie": 1}"#,
                extra,
            );
            s.code = SpectrumCode::Kds;
            s
        };
        let (sds, sd1) = k("{}").sds_sd1().unwrap();
        assert!((sds - 0.506).abs() < 1e-12 && (sd1 - 0.2024).abs() < 1e-12);
        // A deep stiff site (the program's S-Wave): Fv times 0.8 (probe k22: S2 zone I SD1 0.16192; S4 zone II 0.158293).
        let (_, sd1) = k(r#"{"deep_stiff_site": true}"#).sds_sd1().unwrap();
        assert!((sd1 - 0.16192).abs() < 1e-12, "{sd1}");
        let (_, sd1) = k(r#"{"zone": "II", "site": "S4", "deep_stiff_site": true}"#)
            .sds_sd1()
            .unwrap();
        assert!((sd1 - 0.158293).abs() < 1e-6, "{sd1}");
        // Zone User with its S (the program's window, S 0.3 on S2 with the deep stiff site: SDS 0.65, SD1 0.208).
        let (sds, sd1) = k(r#"{"zone": "User", "s": 0.3, "deep_stiff_site": true}"#)
            .sds_sd1()
            .unwrap();
        assert!(
            (sds - 0.65).abs() < 1e-12 && (sd1 - 0.208).abs() < 1e-12,
            "{sds} {sd1}"
        );
        assert!(k(r#"{"zone": "User"}"#).sds_sd1().is_none());
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(k("{}").cs(1.0).unwrap(), 0.0253));
        assert!(close(k("{}").cs(0.2).unwrap(), 0.06325));
        assert!(close(k("{}").cs(6.0).unwrap(), 0.022264));
        assert!(close(k(r#"{"ie": 1.5}"#).cs(0.7).unwrap(), 0.054214));
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": []}"#,
        )
        .unwrap();
        let ta = k(r#"{"ct": 0.0466, "x": 0.9}"#).approximate_period(&model, 12.5);
        assert!((ta - 0.45249).abs() < 1e-5, "{ta}");
    }

    /// The period's upper limit Cu Ta, Cu linear between the rows of Table 12.8-1 (study probe cu: the period
    /// used over Ta at SD1 0.125 and 0.25, and at KDS's SD1 0.2024).
    #[test]
    fn cu_is_linear_between_the_table_rows() {
        assert!((cu(0.125) - 1.65).abs() < 1e-12);
        assert!((cu(0.25) - 1.45).abs() < 1e-12);
        assert!((cu(0.2024) - 1.4976).abs() < 1e-12);
        assert!((cu(0.05) - 1.7).abs() < 1e-12 && (cu(0.5) - 1.4).abs() < 1e-12);
    }
}
