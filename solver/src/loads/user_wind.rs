//! Wind rows applied to the diaphragm levels of a story.

use crate::constraints::diaphragm::{centre_of_mass, Level};
use crate::model::{Id, Model, WindLoad, WindSemiRigid};
use crate::Error;

/// The floor element of a semi-rigid level under a point (in plan): its joints and shape function values.
pub type FloorAt<'a> = &'a dyn Fn(&Level, (f64, f64)) -> Option<Vec<(usize, f64)>>;

/// The user wind rows with no joints of their diaphragm at their story, as "load pattern P: story,
/// diaphragm" or, once the patterns are taken into the cases, "load case C: story, diaphragm"; each listed
/// once. They carry no load.
pub fn skipped_wind_rows(model: &Model, groups: &[Level]) -> Vec<String> {
    let missing = |w: &&WindLoad| {
        !groups
            .iter()
            .any(|g| g.diaphragm == w.diaphragm && g.story == w.story.0)
    };
    let patterns = model
        .load_patterns
        .iter()
        .map(|p| ("load pattern", &p.id, &p.wind_loads));
    let cases = model
        .load_cases
        .iter()
        .map(|c| ("load case", &c.id, &c.wind_loads));
    let mut out: Vec<String> = Vec::new();
    for (kind, id, rows) in patterns.chain(cases) {
        for w in rows.iter().filter(missing) {
            let row = format!("{kind} {id}: {}, {}", w.story, w.diaphragm);
            if !out.contains(&row) {
                out.push(row);
            }
        }
    }
    out
}

/// Joint loads (joint index, Fx Fy Fz Mx My Mz) for one user wind load (rules in the module text).
/// `floor(level, (x, y))` gives the joints and shape function values of the floor element of a
/// semi-rigid level under the point, if any; `attached[j]` says whether joint j has an element, support,
/// spring or link. `notes` gets a line when a point on no floor element falls back to spreading by mass.
#[allow(clippy::too_many_arguments)]
pub fn wind_joint_loads(
    model: &Model,
    groups: &[Level],
    masses: &[[f64; 6]],
    attached: &[bool],
    floor: FloorAt,
    case: &Id,
    w: &WindLoad,
    notes: &mut Vec<String>,
) -> Result<Vec<(usize, [f64; 6])>, Error> {
    let what = format!(
        "load case {case}: user wind load at {} on {}",
        w.story, w.diaphragm
    );
    let Some(g) = groups
        .iter()
        .find(|g| g.diaphragm == w.diaphragm && g.story == w.story.0)
    else {
        // No joints of that diaphragm at that story: the row is skipped (the run lists it once, see
        // `skipped_wind_rows`).
        return Ok(Vec::new());
    };
    // A user seismic load at the centre of mass: its eccentricity moment, ratio x the level's width at right
    // angles to each force (+: towards +Y for Fx, +X for Fy).
    let with_ecc;
    let w = if w.ecc_ratio > 0.0 && w.point == crate::model::WindPoint::CentreOfMass {
        let extent = |c: usize| {
            let (lo, hi) =
                g.joints
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &j| {
                        let v = [model.nodes[j].x, model.nodes[j].y][c];
                        (lo.min(v), hi.max(v))
                    });
            hi - lo
        };
        with_ecc = WindLoad {
            mz: w.mz + w.ecc_ratio * (-extent(1) * w.fx + extent(0) * w.fy),
            ..w.clone()
        };
        &with_ecc
    } else {
        w
    };
    let (mx, my, xcm, ycm) = centre_of_mass(model, g, masses);
    let cm = match (xcm, ycm) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    let need_cm = || {
        cm.ok_or_else(|| {
            Error::Invalid(format!(
                "{what}: the diaphragm has no mass there (the mass source gives it none), so it has no centre of mass"
            ))
        })
    };
    let p = match w.point {
        crate::model::WindPoint::CentreOfMass => need_cm()?,
        crate::model::WindPoint::Coordinates => (w.x, w.y),
    };
    // Fx, Fy at p and Mz, moved to joint j as a rigid body: the moment of the forces about j added.
    let at = |j: usize| -> (usize, [f64; 6]) {
        let n = &model.nodes[j];
        (
            j,
            [
                w.fx,
                w.fy,
                0.0,
                0.0,
                0.0,
                w.mz + (p.0 - n.x) * w.fy - (p.1 - n.y) * w.fx,
            ],
        )
    };
    if !g.semi_rigid {
        return Ok(vec![at(g.joints[0])]);
    }
    // Spread by mass with the moment about the centre of mass as joint moments: each joint takes
    // Fx m_X / M_X and Fy m_Y / M_Y, and the moment times its share of the force (its share of the mass
    // when the row has no force).
    let spread_moments = || -> Result<Vec<(usize, [f64; 6])>, Error> {
        let (xc, yc) = need_cm()?;
        let torsion = w.mz + (p.0 - xc) * w.fy - (p.1 - yc) * w.fx;
        let (ax, ay) = (w.fx.abs(), w.fy.abs());
        Ok(g.mass_joints()
            .filter(|&j| masses[j][0] != 0.0 || masses[j][1] != 0.0)
            .map(|j| {
                let (sx, sy) = (masses[j][0] / mx, masses[j][1] / my);
                let share = if ax + ay > 0.0 {
                    (ax * sx + ay * sy) / (ax + ay)
                } else {
                    (masses[j][0] + masses[j][1]) / (mx + my)
                };
                (j, [w.fx * sx, w.fy * sy, 0.0, 0.0, 0.0, torsion * share])
            })
            .collect())
    };
    let spread = || -> Result<Vec<(usize, [f64; 6])>, Error> {
        let (xc, yc) = need_cm()?;
        // Torsion about the centre of mass, carried as m alpha r at right angles to each radius.
        let torsion = w.mz + (p.0 - xc) * w.fy - (p.1 - yc) * w.fx;
        let inertia: f64 = g
            .mass_joints()
            .map(|j| {
                let n = &model.nodes[j];
                masses[j][0] * (n.y - yc).powi(2) + masses[j][1] * (n.x - xc).powi(2)
            })
            .sum();
        if torsion != 0.0 && inertia <= 0.0 {
            return Err(Error::Invalid(format!(
                "{what}: the diaphragm's mass has no moment of inertia to carry the torsion"
            )));
        }
        let alpha = if torsion == 0.0 {
            0.0
        } else {
            torsion / inertia
        };
        Ok(g.mass_joints()
            .filter(|&j| masses[j][0] != 0.0 || masses[j][1] != 0.0)
            .map(|j| {
                let n = &model.nodes[j];
                let fx = masses[j][0] * (w.fx / mx - alpha * (n.y - yc));
                let fy = masses[j][1] * (w.fy / my + alpha * (n.x - xc));
                (j, [fx, fy, 0.0, 0.0, 0.0, 0.0])
            })
            .collect())
    };
    match w.semi_rigid {
        WindSemiRigid::Floor => match floor(g, p) {
            Some(shares) => Ok(shares
                .iter()
                .map(|&(j, s)| (j, [w.fx * s, w.fy * s, 0.0, 0.0, 0.0, w.mz * s]))
                .collect()),
            None => {
                let line = format!(
                    "User wind loads at {} on {}: the point ({:.4}, {:.4}) lies on no floor element of the \
                     diaphragm, so they are spread over its joints by mass",
                    w.story, w.diaphragm, p.0, p.1
                );
                if !notes.contains(&line) {
                    notes.push(line);
                }
                spread()
            }
        },
        WindSemiRigid::Mass => spread(),
        WindSemiRigid::MassMoments => spread_moments(),
        WindSemiRigid::NearestJoint => {
            let (xc, yc) = need_cm()?;
            // Joint objects only (mesh joints are named ~n), and only ones joined to the structure and in
            // the diaphragm (a disconnected joint whose mass it carries is not).
            let best = g
                .joints
                .iter()
                .copied()
                .filter(|&j| attached[j] && !model.nodes[j].id.0.starts_with('~'))
                .min_by(|&a, &b| {
                    let d = |j: usize| (model.nodes[j].x - xc).hypot(model.nodes[j].y - yc);
                    d(a).total_cmp(&d(b))
                })
                .ok_or_else(|| {
                    Error::Invalid(format!("{what}: the diaphragm has no joint to carry it"))
                })?;
            Ok(vec![at(best)])
        }
    }
}
