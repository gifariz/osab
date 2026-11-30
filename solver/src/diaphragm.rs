//! Rigid diaphragms: the joints that belong to a diaphragm (named, or from the floors: see [`groups`]) form
//! one constraint per story. Every joint of a constraint follows a master joint in UX, UY and RZ,
//! u = u_m - θz (y - y_m), v = v_m + θz (x - x_m), θz = θz_m, and keeps its own UZ, RX and RY
//! (docs/phases/PHASE4_PLAN.md, probe finding 5). The analysis applies it exactly with [`crate::rigid::Ties`].
//! A semi-rigid diaphragm ties nothing; it groups the floor's joints per story for the centres of mass
//! and user wind loads.
//!
//! Centres (docs/phases/DIAPHRAGM_CENTERS_PLAN.md, step 1 outcome): the masses of a diaphragm at a story
//! are the lateral masses of its joints there; the centre of mass has x weighted by the Y masses and y by
//! the X masses; the cumulative values cover the same diaphragm at this story and every story above.
//!
//! Motion at the centre of mass ([`MotionPlan`], the diaphragm centre of mass displacements): per story and
//! diaphragm, the centre of mass is the mass centroid of its joints (mesh joints included; x by the Y masses,
//! y by the X masses, z by the X masses), and UX, UY, RZ there are a joint's motion carried rigidly to it:
//! u = u_j - (y - y_j) θz_j, v = v_j + (x - x_j) θz_j, θz = θz_j. A rigid diaphragm's joint is its master (the
//! floor's rigid-body motion); a semi-rigid one's is the joint of the diaphragm nearest the centre in plan,
//! among the model's own joints (the mesh step's are left out), the first in the model's order when two are
//! as near. The row also gives the diaphragm's masses and mass moment of inertia about Z at the centre
//! (zero for a semi-rigid one). A spectrum case also gives each diaphragm's accelerations
//! ([`DiaphragmAcceleration`]): per direction the largest of its model joints' (mesh joints left out),
//! each joint's the modes' accelerations ω² φ combined by the case's rules.
//!
//! User wind loads ([`wind_joint_loads`]) act at the diaphragm's centre of mass or at given (x, y), and no
//! joint is added: on a rigid diaphragm as Fx, Fy and Mz + (x - x_m) Fy - (y - y_m) Fx at the master
//! (statics of a rigid body); on a semi-rigid one into the floor element under the point, spread over the
//! joints as a rigid floor's inertia forces, spread by mass with the moment as joint moments (each joint
//! its share of the force times the moment about the centre of mass), or tied to the joint object nearest
//! the centre of mass.

use std::collections::HashMap;

use serde::Serialize;

use crate::model::{Id, LinkKind, Model, WindLoad, WindSemiRigid};
use crate::results::DiaphragmCentre;
use crate::Error;

/// The joints of one diaphragm at one story, the master first.
#[derive(Debug, Clone)]
pub struct Level {
    pub diaphragm: Id,
    /// The story's name, or its height when the model has no stories.
    pub story: String,
    pub semi_rigid: bool,
    /// The joints in the diaphragm (tied by a rigid one).
    pub joints: Vec<usize>,
    /// Joints whose mass belongs to the diaphragm although they are not in it: corners of its floor
    /// elements that are disconnected or in another diaphragm. They count in the centre of mass; with a
    /// rigid diaphragm their lateral mass is carried to the master as if they were tied.
    pub mass_only: Vec<usize>,
    /// Joints in the diaphragm whose mass goes to another one (corners of another diaphragm's floor).
    pub mass_elsewhere: Vec<usize>,
}

impl Level {
    /// The joints whose masses make up the diaphragm's: its own and the mass-only ones.
    pub fn mass_joints(&self) -> impl Iterator<Item = usize> + '_ {
        self.joints
            .iter()
            .filter(|j| !self.mass_elsewhere.contains(j))
            .chain(&self.mass_only)
            .copied()
    }
}

/// A joint's diaphragm option that keeps it out of every diaphragm (*Disconnect*).
pub const NO_DIAPHRAGM: &str = "disconnect";

/// The model's diaphragm constraints (rigid levels with two or more joints). A joint between two story
/// levels belongs to the story above, one above the top story to the top story's level of its own
/// height. Fails on an unknown diaphragm, a joint in two diaphragms or also in a rigid-link body, and a
/// constraint with more than one joint restrained in UX, UY or RZ (that joint becomes the master).
pub fn levels(model: &Model) -> Result<Vec<Level>, Error> {
    let mut groups = groups(model)?;
    groups.retain(|g| !g.semi_rigid && g.joints.len() > 1);
    Ok(groups)
}

/// Every diaphragm level: rigid ones (also with one joint) and semi-rigid ones.
///
/// A joint's diaphragm (`nodes[].diaphragm`): a named one; `"disconnect"`, none; missing, *from the
/// floors*: the diaphragm of the areas it is a corner of (a rigid one before a semi-rigid one; of two
/// semi-rigid ones the first), else that of the horizontal area with a diaphragm it lies in by position
/// (inside or on an edge in plan, at the area's height). Its **mass** goes with its diaphragm, except that
/// a corner of an area with a diaphragm always gives its mass to that diaphragm (`mass_only` when the
/// joint itself is disconnected or in another diaphragm).
pub fn groups(model: &Model) -> Result<Vec<Level>, Error> {
    let bad = |msg: String| Err(Error::Invalid(msg));
    if model.diaphragms.is_empty()
        && model.nodes.iter().all(|n| n.diaphragm.is_none())
        && model.areas.iter().all(|a| a.diaphragm.is_none())
    {
        return Ok(Vec::new());
    }
    let index: HashMap<&Id, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let find = |d: &Id, what: &str| -> Result<usize, Error> {
        model
            .diaphragms
            .iter()
            .position(|x| &x.id == d)
            .ok_or_else(|| Error::Invalid(format!("{what}: unknown diaphragm {d}")))
    };
    // The diaphragm the areas give each joint (an index into `model.diaphragms`): a rigid one, else the
    // first semi-rigid one; two different rigid ones are refused.
    let mut corner: Vec<Option<usize>> = vec![None; model.nodes.len()];
    for a in &model.areas {
        let Some(d) = &a.diaphragm else { continue };
        let k = find(d, &format!("area {}", a.id))?;
        for id in &a.nodes {
            let Some(&i) = index.get(id) else {
                return bad(format!("area {}: unknown node {id}", a.id));
            };
            match corner[i] {
                None => corner[i] = Some(k),
                Some(e) if e == k => {}
                Some(e) => match (
                    model.diaphragms[e].semi_rigid,
                    model.diaphragms[k].semi_rigid,
                ) {
                    (false, false) => {
                        let (n, first) = (&model.nodes[i].id, &model.diaphragms[e].id);
                        return bad(format!(
                            "joint {n} is in two diaphragms ({first} and {d}); a joint can be in one only"
                        ));
                    }
                    (true, false) => corner[i] = Some(k),
                    _ => {}
                },
            }
        }
    }
    let tol = tolerance(model);
    let inside = by_position(model, &index, tol * 1e3);
    // Each joint's diaphragm (the constraint) and the diaphragm its mass goes to.
    let mut own: Vec<Option<usize>> = vec![None; model.nodes.len()];
    for (i, n) in model.nodes.iter().enumerate() {
        own[i] = match &n.diaphragm {
            Some(d) if d.0 == NO_DIAPHRAGM => None,
            Some(d) => Some(find(d, &format!("joint {}", n.id))?),
            None => corner[i].or(inside[i]),
        };
    }
    let linked: Vec<bool> = {
        let mut v = vec![false; model.nodes.len()];
        for l in model.links.iter().filter(|l| l.kind == LinkKind::Rigid) {
            for id in &l.nodes {
                if let Some(&i) = index.get(id) {
                    v[i] = true;
                }
            }
        }
        v
    };
    let story = |z: f64| -> String {
        match model.stories.iter().find(|s| s.z >= z - tol) {
            Some(s) => s.id.to_string(),
            None => format!("z = {z}"),
        }
    };
    // Without stories, joints within the tolerance of one height share a level.
    let level_of = |groups: &[Level], k: usize, z: f64| -> String {
        if model.stories.is_empty() {
            let d = &model.diaphragms[k];
            let same = groups
                .iter()
                .find(|g| g.diaphragm == d.id && (model.nodes[g.joints[0]].z - z).abs() <= tol);
            same.map_or_else(|| format!("z = {z}"), |g| g.story.clone())
        } else {
            story(z)
        }
    };
    let mut groups: Vec<Level> = Vec::new();
    let mut at: HashMap<(usize, String), usize> = HashMap::new();
    for i in 0..model.nodes.len() {
        let Some(k) = own[i] else { continue };
        let d = &model.diaphragms[k];
        if linked[i] && !d.semi_rigid {
            return bad(format!(
                "joint {} is in diaphragm {} and joined by a rigid link; a joint can be in one of them only",
                model.nodes[i].id, d.id
            ));
        }
        let s = level_of(&groups, k, model.nodes[i].z);
        let g = *at.entry((k, s.clone())).or_insert_with(|| {
            groups.push(Level {
                diaphragm: d.id.clone(),
                story: s,
                semi_rigid: d.semi_rigid,
                joints: Vec::new(),
                mass_only: Vec::new(),
                mass_elsewhere: Vec::new(),
            });
            groups.len() - 1
        });
        groups[g].joints.push(i);
        if corner[i].is_some_and(|c| c != k) {
            groups[g].mass_elsewhere.push(i);
        }
    }
    // Corners whose mass goes to a floor's diaphragm they are not in: to its level at their height (a
    // level with no joint of its own keeps none; those masses stay where they are).
    for i in 0..model.nodes.len() {
        let Some(k) = corner[i] else { continue };
        if own[i] == Some(k) {
            continue;
        }
        let s = level_of(&groups, k, model.nodes[i].z);
        if let Some(&g) = at.get(&(k, s)) {
            groups[g].mass_only.push(i);
        }
    }
    // The master: the joint restrained in UX, UY or RZ, else the first.
    let mut held = vec![false; model.nodes.len()];
    for s in &model.supports {
        if let (Some(&i), Ok(r)) = (index.get(&s.node), s.restraints()) {
            held[i] |= r[0] || r[1] || r[5];
        }
    }
    for g in groups.iter_mut().filter(|g| !g.semi_rigid) {
        let h: Vec<usize> = g.joints.iter().copied().filter(|&i| held[i]).collect();
        if h.len() > 1 {
            return bad(format!(
                "diaphragm {} at {}: joints {} and {} are both restrained in UX, UY or RZ; a diaphragm \
                 level can have such restraints at one joint only",
                g.diaphragm, g.story, model.nodes[h[0]].id, model.nodes[h[1]].id
            ));
        }
        if let Some(&m) = h.first() {
            g.joints.retain(|&i| i != m);
            g.joints.insert(0, m);
        }
    }
    Ok(groups)
}

/// For each joint that is no corner of an area with a diaphragm and has no diaphragm of its own (a wall's
/// corner too): the diaphragm of the horizontal area with a diaphragm it lies in (in plan, inside or within
/// `tol` of an edge, within `tol` of the area's height), if any. The mesh step names its own joints that are
/// no floor's corner as in no diaphragm, so they are not taken here.
fn by_position(model: &Model, index: &HashMap<&Id, usize>, tol: f64) -> Vec<Option<usize>> {
    let mut out = vec![None; model.nodes.len()];
    struct Floor {
        k: usize,
        z: f64,
        poly: Vec<[f64; 2]>,
        lo: [f64; 2],
        hi: [f64; 2],
    }
    let mut floors: Vec<Floor> = Vec::new();
    let mut a_corner = vec![false; model.nodes.len()];
    for a in &model.areas {
        let ids: Vec<usize> = a
            .nodes
            .iter()
            .filter_map(|id| index.get(id).copied())
            .collect();
        let Some(d) = &a.diaphragm else { continue };
        for &i in &ids {
            a_corner[i] = true;
        }
        let Some(k) = model.diaphragms.iter().position(|x| &x.id == d) else {
            continue;
        };
        if ids.len() < 3 {
            continue;
        }
        let z = model.nodes[ids[0]].z;
        if ids.iter().any(|&i| (model.nodes[i].z - z).abs() > tol) {
            continue;
        }
        let poly: Vec<[f64; 2]> = ids
            .iter()
            .map(|&i| [model.nodes[i].x, model.nodes[i].y])
            .collect();
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in &poly {
            for c in 0..2 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
        floors.push(Floor { k, z, poly, lo, hi });
    }
    if floors.is_empty() {
        return out;
    }
    // A grid of cells as large as the biggest floor area, each listing the floors it overlaps.
    let cell = floors
        .iter()
        .map(|f| (f.hi[0] - f.lo[0]).max(f.hi[1] - f.lo[1]))
        .fold(tol.max(1e-9), f64::max);
    let key = |v: f64| (v / cell).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (fi, f) in floors.iter().enumerate() {
        for gx in key(f.lo[0] - tol)..=key(f.hi[0] + tol) {
            for gy in key(f.lo[1] - tol)..=key(f.hi[1] + tol) {
                grid.entry((gx, gy)).or_default().push(fi);
            }
        }
    }
    for (i, n) in model.nodes.iter().enumerate() {
        if a_corner[i] || n.diaphragm.is_some() {
            continue;
        }
        let Some(list) = grid.get(&(key(n.x), key(n.y))) else {
            continue;
        };
        out[i] = list
            .iter()
            .map(|&fi| &floors[fi])
            .find(|f| {
                (n.z - f.z).abs() <= tol
                    && n.x >= f.lo[0] - tol
                    && n.x <= f.hi[0] + tol
                    && n.y >= f.lo[1] - tol
                    && n.y <= f.hi[1] + tol
                    && in_polygon(&f.poly, [n.x, n.y], tol)
            })
            .map(|f| f.k);
    }
    out
}

/// Whether point p lies inside the polygon or within `tol` of its boundary (in plan).
pub fn in_polygon(poly: &[[f64; 2]], p: [f64; 2], tol: f64) -> bool {
    let mut inside = false;
    for k in 0..poly.len() {
        let a = poly[k];
        let b = poly[(k + 1) % poly.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        if len2 > 0.0 {
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (a[0] + t * dx - p[0], a[1] + t * dy - p[1]);
            if qx * qx + qy * qy <= tol * tol {
                return true;
            }
        }
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x > p[0] {
                inside = !inside;
            }
        }
    }
    inside
}

/// The tolerance for heights and positions: 1e-9 of the structure's size (the largest side of the bounding
/// box of the joints that can carry a load or a reaction, at least 1), or the round-off of their coordinates
/// (64 machine precisions of the largest one) when that is larger. It follows the structure, not where the
/// structure lies: a model in survey coordinates (millions of metres from the origin) is measured as the same
/// model near it, and a joint left far away with nothing attached does not change it.
pub fn tolerance(model: &Model) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut far = 0.0f64;
    let carries = carrying(model);
    for n in model
        .nodes
        .iter()
        .zip(&carries)
        .filter(|(_, c)| **c)
        .map(|(n, _)| n)
    {
        for (d, v) in [n.x, n.y, n.z].into_iter().enumerate() {
            lo[d] = lo[d].min(v);
            hi[d] = hi[d].max(v);
            far = far.max(v.abs());
        }
    }
    let size = (0..3)
        .map(|d| hi[d] - lo[d])
        .filter(|s| s.is_finite())
        .fold(1.0f64, f64::max);
    (1e-9 * size).max(64.0 * f64::EPSILON * far)
}

/// The joints that can carry a load or a reaction: with a frame, an area, a link, a support or a spring
/// attached, or in a diaphragm (every joint when none is).
fn carrying(model: &Model) -> Vec<bool> {
    let index: HashMap<&Id, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let mut carries: Vec<bool> = model.nodes.iter().map(|n| n.diaphragm.is_some()).collect();
    for id in model
        .frames
        .iter()
        .flat_map(|f| f.nodes.iter())
        .chain(model.areas.iter().flat_map(|a| a.nodes.iter()))
        .chain(model.links.iter().flat_map(|l| l.nodes.iter()))
        .chain(model.supports.iter().map(|s| &s.node))
        .chain(model.springs.iter().map(|s| &s.node))
    {
        if let Some(&i) = index.get(id) {
            carries[i] = true;
        }
    }
    if !carries.contains(&true) {
        carries.fill(true);
    }
    carries
}

/// Lateral masses (X, Y) of a level's joints and its centre of mass (x by the Y masses, y by the X
/// masses; None without mass in that direction).
pub fn centre_of_mass(
    model: &Model,
    g: &Level,
    masses: &[[f64; 6]],
) -> (f64, f64, Option<f64>, Option<f64>) {
    let mx: f64 = g.mass_joints().map(|j| masses[j][0]).sum();
    let my: f64 = g.mass_joints().map(|j| masses[j][1]).sum();
    let x = g
        .mass_joints()
        .map(|j| masses[j][1] * model.nodes[j].x)
        .sum::<f64>();
    let y = g
        .mass_joints()
        .map(|j| masses[j][0] * model.nodes[j].y)
        .sum::<f64>();
    (
        mx,
        my,
        (my > 0.0).then(|| x / my),
        (mx > 0.0).then(|| y / mx),
    )
}

/// A level's height for the order of the tables: its story's, else its master's.
fn level_height(model: &Model, g: &Level) -> f64 {
    model
        .stories
        .iter()
        .find(|s| s.id.0 == g.story)
        .map_or(model.nodes[g.joints[0]].z, |s| s.z)
}

/// The levels in the tables' order: the highest story first, then in the model's diaphragm order.
fn table_order(model: &Model, groups: &[Level]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|&a, &b| {
        let da = model
            .diaphragms
            .iter()
            .position(|d| d.id == groups[a].diaphragm);
        let db = model
            .diaphragms
            .iter()
            .position(|d| d.id == groups[b].diaphragm);
        level_height(model, &groups[b])
            .total_cmp(&level_height(model, &groups[a]))
            .then(da.cmp(&db))
    });
    order
}

/// A diaphragm's motion at its centre of mass at one story (see the module notes).
#[derive(Debug, Clone, Serialize)]
pub struct DiaphragmMotion {
    pub story: String,
    pub diaphragm: Id,
    /// UX, UY, RZ at the centre (global).
    pub u: [f64; 3],
    /// The centre of mass: X, Y, Z.
    pub point: [f64; 3],
    /// Mass X, mass Y and mass moment of inertia about Z at the centre (zero for a semi-rigid diaphragm).
    pub mass: [f64; 3],
    /// The joint whose motion is carried to the centre.
    pub joint: Id,
}

/// A spectrum case's largest acceleration of a diaphragm's model joints at one story, UX UY UZ RX RY RZ.
#[derive(Debug, Clone, Serialize)]
pub struct DiaphragmAcceleration {
    pub story: String,
    pub diaphragm: Id,
    pub max: [f64; 6],
}

/// Each level's centre of mass and the joint whose motion is carried there (rows in the tables' order;
/// a level without mass in X or Y has none), and the level's model joints (for the accelerations).
#[derive(Debug, Clone, Default)]
pub struct MotionPlan {
    rows: Vec<(DiaphragmMotion, usize, Vec<usize>)>,
}

impl MotionPlan {
    pub fn new(model: &Model, groups: &[Level], masses: &[[f64; 6]]) -> MotionPlan {
        if masses.len() < model.nodes.len() {
            return MotionPlan::default();
        }
        let mut rows = Vec::new();
        for k in table_order(model, groups) {
            let g = &groups[k];
            let (mx, my, Some(x), Some(y)) = centre_of_mass(model, g, masses) else {
                continue;
            };
            let (w, d) = if mx > 0.0 { (mx, 0) } else { (my, 1) };
            let z = g
                .mass_joints()
                .map(|j| masses[j][d] * model.nodes[j].z)
                .sum::<f64>()
                / w;
            // The model's own joints (the mesh step's are left out), in the model's order.
            let mut own: Vec<usize> = g
                .joints
                .iter()
                .copied()
                .filter(|&j| !model.nodes[j].id.0.starts_with('~'))
                .collect();
            own.sort_unstable();
            let joint = if g.semi_rigid {
                // The nearest of them, the first of equally near ones.
                let dist = |j: usize| (model.nodes[j].x - x).hypot(model.nodes[j].y - y);
                let Some(&j) = own.iter().min_by(|&&a, &&b| dist(a).total_cmp(&dist(b))) else {
                    continue;
                };
                j
            } else {
                g.joints[0]
            };
            let mass = if g.semi_rigid {
                [0.0; 3]
            } else {
                let mmi = g
                    .mass_joints()
                    .map(|j| {
                        let n = &model.nodes[j];
                        masses[j][5]
                            + masses[j][0] * (n.y - y).powi(2)
                            + masses[j][1] * (n.x - x).powi(2)
                    })
                    .sum();
                [mx, my, mmi]
            };
            rows.push((
                DiaphragmMotion {
                    story: g.story.clone(),
                    diaphragm: g.diaphragm.clone(),
                    u: [0.0; 3],
                    point: [x, y, z],
                    mass,
                    joint: model.nodes[joint].id.clone(),
                },
                joint,
                own,
            ));
        }
        MotionPlan { rows }
    }

    /// Per row, its level's largest value of `value(joint, direction)` by size over the level's model joints
    /// (a spectrum case's accelerations).
    pub fn accelerations(
        &self,
        value: &mut dyn FnMut(usize, usize) -> f64,
    ) -> Vec<DiaphragmAcceleration> {
        self.rows
            .iter()
            .map(|(row, _, own)| DiaphragmAcceleration {
                story: row.story.clone(),
                diaphragm: row.diaphragm.clone(),
                max: std::array::from_fn(|d| {
                    own.iter().map(|&j| value(j, d).abs()).fold(0.0, f64::max)
                }),
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The rows for the joint displacements `u` (UX..RZ of every joint, in the model's order).
    pub fn motion(&self, model: &Model, u: &[f64]) -> Vec<DiaphragmMotion> {
        self.rows
            .iter()
            .map(|(row, j, _)| {
                let n = &model.nodes[*j];
                let (dx, dy) = (row.point[0] - n.x, row.point[1] - n.y);
                let (ux, uy, rz) = (u[j * 6], u[j * 6 + 1], u[j * 6 + 5]);
                DiaphragmMotion {
                    u: [ux - dy * rz, uy + dx * rz, rz],
                    ..row.clone()
                }
            })
            .collect()
    }
}

/// The rows of the centres table, the highest story first, in diaphragm order; `rigidity` gives a rigid
/// level's centre of rigidity (by its index in `groups`).
pub fn centres(
    model: &Model,
    groups: &[Level],
    masses: &[[f64; 6]],
    rigidity: &HashMap<usize, (f64, f64)>,
) -> Vec<DiaphragmCentre> {
    let height = |g: &Level| level_height(model, g);
    table_order(model, groups)
        .iter()
        .map(|&k| {
            let g = &groups[k];
            let (mx, my, xcm, ycm) = centre_of_mass(model, g, masses);
            if g.semi_rigid {
                return DiaphragmCentre {
                    story: g.story.clone(),
                    diaphragm: g.diaphragm.clone(),
                    mass_x: 0.0,
                    mass_y: 0.0,
                    xcm,
                    ycm,
                    cum_mass_x: 0.0,
                    cum_mass_y: 0.0,
                    xccm: None,
                    yccm: None,
                    xcr: None,
                    ycr: None,
                };
            }
            // This diaphragm at this story and above.
            let mut cum = Level {
                joints: Vec::new(),
                mass_only: Vec::new(),
                mass_elsewhere: Vec::new(),
                ..g.clone()
            };
            for h in groups {
                if h.diaphragm == g.diaphragm && !h.semi_rigid && height(h) >= height(g) {
                    cum.joints.extend(&h.joints);
                    cum.mass_only.extend(&h.mass_only);
                    cum.mass_elsewhere.extend(&h.mass_elsewhere);
                }
            }
            let (cmx, cmy, xccm, yccm) = centre_of_mass(model, &cum, masses);
            let cr = rigidity.get(&k);
            DiaphragmCentre {
                story: g.story.clone(),
                diaphragm: g.diaphragm.clone(),
                mass_x: mx,
                mass_y: my,
                xcm,
                ycm,
                cum_mass_x: cmx,
                cum_mass_y: cmy,
                xccm,
                yccm,
                xcr: cr.map(|c| c.0),
                ycr: cr.map(|c| c.1),
            }
        })
        .collect()
}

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
