//! Pier and spandrel forces (docs/phases/PIER_SPANDREL_PLAN.md).
//!
//! A pier is the vertical walls and vertical frames with one pier label at a story; a spandrel the
//! vertical walls and horizontal frames with one spandrel label at a story (or on every story). Each has
//! two cuts: a pier its bottom and top (horizontal planes at its lowest and highest joint), a spandrel
//! its left and right end (vertical planes at the ends of its plan direction). The forces at a cut are
//! the sum of what the cut's joints put on the labelled elements on the material side of it (frame end
//! forces, shell joint forces K u less the element's own loads, the hidden beams of the shell's edge
//! constraints and its frame-joint springs), moved to the cut's centroid and given in the section's
//! axes: P, V2, V3 along 1, 2, 3, T about 1, M2 = -(moment about 2), M3 about 3; sign +1 at the top and
//! the right end, -1 at the bottom and the left end (P > 0 is tension).
//!
//! - **Labels**: a pier label counts on a wall whose normal is within sine 0.001 of horizontal and on a
//!   frame whose ends are within the merge tolerance (0.001 m) in plan; a spandrel label on such a wall
//!   and on a frame whose ends are at the same height within that tolerance. Others are left out.
//! - **Stories**: a pier's objects at the story holding their highest joint. A spandrel wall at the
//!   story level nearest its middle height (the base too; halfway goes up); a spandrel frame at its
//!   story like a pier's, but it makes a spandrel at the level nearest its middle only above the base.
//!   A multi-story spandrel label is one spandrel at the highest of those levels (the first story for
//!   the base). A spandrel needs all its corners within the merge tolerance of its first wall's plane
//!   (of the vertical plane through its first frame) and a joint at or below the highest level; joints
//!   above that level give it no force.
//! - **Pier axes**: 1 = +Z; 2 horizontal at the angle from the walls at the bottom cut (else the top
//!   cut): walls in the model's order, each with its corners from the first of its lowest edge, group
//!   with the first earlier wall whose normal is within 0.99 of theirs (|n . n_g| > 0.99) and whose
//!   first corner is that wall's or lies in its plane direction (|unit(v - v_g) x n_g| > 0.99); the
//!   group with the longest length at the cut (the first of equal ones) gives 2 = its first wall's
//!   horizontal direction, as an angle in (-90, 90]. Without walls at either cut, the first frame's
//!   local 2 (an angle in (-180, 180]). 3 = 1 x 2.
//! - **Spandrel axes**: the plan direction of the longest plan distance between two of its corners or
//!   frame ends (the first pair of equal ones) gives the two cuts; 1 = the horizontal direction from
//!   the left cut's centroid to the right one's, 2 = +Z, 3 = 1 x 2.
//! - **Centroids**: wall strips on the cut (length x thickness, at their middle) and frames crossing it
//!   (section area at the joint), by area. A cut touching only corners at one plan point: that point at
//!   height 0.

use crate::model::walls::{Kind, WallSection};

use std::collections::HashMap;

use crate::axes::{self, Vec3};
use crate::model::{coords, Id, Model, SpandrelLabel};

/// The merge tolerance the labels and spandrel planes are judged with: 0.001 m.
fn merge_tol(model: &Model) -> f64 {
    0.001 / model.units.metres()
}

/// `a` over its length (each part divided: the 0.99 limits are judged on exactly these numbers).
fn unit(a: Vec3) -> Vec3 {
    let l = axes::dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

/// An angle in degrees made to lie in (-90, 90].
fn half_turn(a: f64) -> f64 {
    let a = (a + 90.0).rem_euclid(180.0) - 90.0;
    if a <= -90.0 + 1e-8 {
        90.0
    } else {
        a
    }
}

fn plan_dist2(a: Vec3, b: Vec3) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// A labelled object: wall corners from the first of its lowest edge (the winding kept), or a frame's
/// two ends, lower first.
struct Object<'a> {
    id: &'a Id,
    wall: bool,
    pts: Vec<Vec3>,
    /// Story holding its highest joint (index into the levels, 1 and up).
    story: usize,
    /// Level nearest its middle height (0 = the base).
    near: usize,
}

/// The piers and spandrels of an object model, the highest story first, then by label; members are
/// the objects themselves (the mesh step changes them into its elements). Labels the rules leave out
/// are named in `notes`.
pub fn sections(model: &Model, notes: &mut Vec<String>) -> Vec<WallSection> {
    if model.pier_labels.is_empty() && model.spandrel_labels.is_empty() {
        return Vec::new();
    }
    let index: HashMap<&Id, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let at = |id: &Id| coords(&model.nodes[index[id]]);
    let tol = crate::diaphragm::tolerance(model);
    // The round-off of the coordinates, which grows with their size.
    let far = model
        .nodes
        .iter()
        .flat_map(|n| [n.x.abs(), n.y.abs(), n.z.abs()])
        .fold(1.0f64, f64::max);
    let merge = merge_tol(model);
    let levels: Vec<f64> = model.stories.iter().map(|s| s.z).collect();
    let flat = levels.len() < 2;
    // The story holding a highest joint at `zmax`: the first level at or above it (the top story
    // above them all); story 1 without two levels.
    let story_of = |zmax: f64| -> usize {
        if flat {
            return 1;
        }
        (1..levels.len())
            .find(|&i| zmax <= levels[i] + tol)
            .unwrap_or(levels.len() - 1)
    };
    // The level nearest height `z` (0 = the base; of two within the tolerance, the higher one);
    // level 1 without two levels.
    let nearest = |z: f64| -> usize {
        if flat {
            return 1;
        }
        let mut best = 0;
        for (i, l) in levels.iter().enumerate().skip(1) {
            if (l - z).abs() <= (levels[best] - z).abs() + tol {
                best = i;
            }
        }
        best
    };
    // The story name of level `i` (empty without two levels).
    let name = |i: usize| -> String {
        if flat {
            String::new()
        } else {
            model.stories[i].id.to_string()
        }
    };
    // An object's story (from its highest joint) and the level nearest its middle height.
    let levels_of = |lo: f64, hi: f64| (story_of(hi), nearest(0.5 * (lo + hi)));
    // The labelled objects the rules accept, per kind; the others named in a note.
    let mut piers: Vec<(&Id, Object)> = Vec::new();
    let mut spandrels: Vec<(&Id, Object)> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    collect_walls(
        model,
        &at,
        tol,
        &levels_of,
        &mut piers,
        &mut spandrels,
        &mut left_out,
    );
    collect_frames(
        model,
        &at,
        merge,
        &levels_of,
        &mut piers,
        &mut spandrels,
        &mut left_out,
    );
    if !left_out.is_empty() {
        notes.push(format!(
            "Pier and spandrel labels left out (piers take vertical walls and frames, spandrels vertical walls and horizontal frames): {}",
            left_out.join(", ")
        ));
    }
    let top = levels.last().copied().unwrap_or(f64::INFINITY);
    let mut found: Vec<(usize, usize, WallSection)> = Vec::new();

    // Piers: per label and story.
    pier_sections(model, &piers, tol, &name, &mut found);

    // Spandrels: per label and the level nearest the walls' middles (frames' too, above the base).
    let pier_count = found.len();
    for (li, label) in model.spandrel_labels.iter().enumerate() {
        for (s, members) in spandrel_groups(&spandrels, label) {
            let points: Vec<Vec3> = members.iter().flat_map(|o| o.pts.iter().copied()).collect();
            if points.is_empty() || points.iter().all(|p| p[2] > top + tol) {
                continue;
            }
            // All corners in one vertical plane: the first wall's, else through the first frame.
            let off = plane_offset(&members, &points);
            if off > merge + 1e-12 * far {
                notes.push(format!(
                    "Spandrel {} at {}: its walls and frames are not in one plane, so it has no forces",
                    label.id,
                    name(s)
                ));
                continue;
            }
            // The longest plan distance between two points (the first pair of equal ones).
            let pair = longest_plan_pair(&points);
            let h = axes::sub(pair.1, pair.0);
            let angle = half_turn(h[1].atan2(h[0]).to_degrees()).to_radians();
            found.push((
                s,
                li,
                WallSection {
                    kind: Kind::Spandrel,
                    label: label.id.clone(),
                    story: name(s),
                    dir: [angle.cos(), angle.sin(), 0.0],
                    areas: members
                        .iter()
                        .filter(|o| o.wall)
                        .map(|o| o.id.clone())
                        .collect(),
                    frames: members
                        .iter()
                        .filter(|o| !o.wall)
                        .map(|o| o.id.clone())
                        .collect(),
                    roof: top + tol,
                },
            ));
        }
    }
    // The highest story first, then the label order (piers before spandrels).
    let (p, s) = found.split_at_mut(pier_count);
    p.sort_by_key(|(st, li, _)| (std::cmp::Reverse(*st), *li));
    s.sort_by_key(|(st, li, _)| (std::cmp::Reverse(*st), *li));
    found.into_iter().map(|(_, _, w)| w).collect()
}

/// A labelled object from its points, its story and nearest level from `levels_of`.
fn object<'a>(
    id: &'a Id,
    wall: bool,
    pts: Vec<Vec3>,
    levels_of: &dyn Fn(f64, f64) -> (usize, usize),
) -> Object<'a> {
    let lo = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let hi = pts.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    let (story, near) = levels_of(lo, hi);
    Object {
        id,
        wall,
        pts,
        story,
        near,
    }
}

/// Adds the labelled vertical walls to `piers` and `spandrels`, the others to `left_out`.
fn collect_walls<'a>(
    model: &'a Model,
    at: &dyn Fn(&Id) -> Vec3,
    tol: f64,
    levels_of: &dyn Fn(f64, f64) -> (usize, usize),
    piers: &mut Vec<(&'a Id, Object<'a>)>,
    spandrels: &mut Vec<(&'a Id, Object<'a>)>,
    left_out: &mut Vec<String>,
) {
    for a in &model.areas {
        if a.pier.is_none() && a.spandrel.is_none() {
            continue;
        }
        let pts: Vec<Vec3> = a.nodes.iter().map(at).collect();
        let n = pts.len();
        let vertical = !a.is_null() && n >= 3 && axes::newell(&pts)[2].abs() < 0.001;
        if !vertical {
            left_out.push(format!("area {}", a.id));
            continue;
        }
        let lo = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let low = |k: usize| (pts[k % n][2] - lo).abs() <= tol;
        let first = (0..n)
            .find(|&k| low(k) && low(k + 1))
            .or_else(|| (0..n).find(|&k| low(k)))
            .unwrap_or(0);
        let pts: Vec<Vec3> = (0..n).map(|k| pts[(first + k) % n]).collect();
        if let Some(p) = &a.pier {
            piers.push((p, object(&a.id, true, pts.clone(), levels_of)));
        }
        if let Some(s) = &a.spandrel {
            spandrels.push((s, object(&a.id, true, pts, levels_of)));
        }
    }
}

/// Adds the labelled frames the rules accept to `piers` and `spandrels`, others to `left_out`.
fn collect_frames<'a>(
    model: &'a Model,
    at: &dyn Fn(&Id) -> Vec3,
    merge: f64,
    levels_of: &dyn Fn(f64, f64) -> (usize, usize),
    piers: &mut Vec<(&'a Id, Object<'a>)>,
    spandrels: &mut Vec<(&'a Id, Object<'a>)>,
    left_out: &mut Vec<String>,
) {
    for f in &model.frames {
        if f.pier.is_none() && f.spandrel.is_none() {
            continue;
        }
        let (mut i, mut j) = (at(&f.nodes[0]), at(&f.nodes[1]));
        if i[2] > j[2] {
            std::mem::swap(&mut i, &mut j);
        }
        let real = !f.is_null();
        let mut out = false;
        if let Some(p) = &f.pier {
            if real && plan_dist2(i, j).sqrt() <= merge {
                piers.push((p, object(&f.id, false, vec![i, j], levels_of)));
            } else {
                out = true;
            }
        }
        if let Some(s) = &f.spandrel {
            if real && (j[2] - i[2]).abs() <= merge {
                spandrels.push((s, object(&f.id, false, vec![i, j], levels_of)));
            } else {
                out = true;
            }
        }
        if out {
            left_out.push(format!("frame {}", f.id));
        }
    }
}

/// Adds to `found` a pier section per pier label and story that gives an axis angle.
fn pier_sections(
    model: &Model,
    piers: &[(&Id, Object)],
    tol: f64,
    name: &dyn Fn(usize) -> String,
    found: &mut Vec<(usize, usize, WallSection)>,
) {
    for (li, label) in model.pier_labels.iter().enumerate() {
        let mine: Vec<&Object> = piers
            .iter()
            .filter(|(l, _)| *l == &label.id)
            .map(|(_, o)| o)
            .collect();
        let mut stories: Vec<usize> = mine.iter().map(|o| o.story).collect();
        stories.sort_unstable();
        stories.dedup();
        for s in stories {
            let members: Vec<&Object> = mine.iter().copied().filter(|o| o.story == s).collect();
            let Some(angle) = pier_angle(model, &members, tol) else {
                continue;
            };
            let (sn, cs) = angle.to_radians().sin_cos();
            found.push((
                s,
                li,
                WallSection {
                    kind: Kind::Pier,
                    label: label.id.clone(),
                    story: name(s),
                    dir: [cs, sn, 0.0],
                    areas: members
                        .iter()
                        .filter(|o| o.wall)
                        .map(|o| o.id.clone())
                        .collect(),
                    frames: members
                        .iter()
                        .filter(|o| !o.wall)
                        .map(|o| o.id.clone())
                        .collect(),
                    roof: f64::INFINITY,
                },
            ));
        }
    }
}

/// The spandrel label's objects grouped by the level they make a spandrel at.
fn spandrel_groups<'s, 'a>(
    spandrels: &'s [(&'a Id, Object<'a>)],
    label: &SpandrelLabel,
) -> Vec<(usize, Vec<&'s Object<'a>>)> {
    let mine: Vec<&Object> = spandrels
        .iter()
        .filter(|(l, _)| *l == &label.id)
        .map(|(_, o)| o)
        .collect();
    let mut seeds: Vec<usize> = mine
        .iter()
        .filter(|o| o.wall || o.near > 0)
        .map(|o| o.near)
        .collect();
    seeds.sort_unstable();
    seeds.dedup();
    if label.multi_story {
        match seeds.last() {
            Some(&s) => vec![(s.max(1), mine.clone())],
            None => Vec::new(),
        }
    } else {
        seeds
            .iter()
            .map(|&s| {
                let members = mine
                    .iter()
                    .copied()
                    .filter(|o| if o.wall { o.near == s } else { o.story == s })
                    .collect();
                (s, members)
            })
            .collect()
    }
}

/// The largest distance of `points` from the first wall's plane (else the first frame's).
fn plane_offset(members: &[&Object], points: &[Vec3]) -> f64 {
    let normal = match members.iter().find(|o| o.wall) {
        Some(w) => axes::newell(&w.pts),
        None => axes::normalize(axes::cross(
            axes::sub(points[1], points[0]),
            [0.0, 0.0, 1.0],
        )),
    };
    points
        .iter()
        .map(|p| axes::dot(normal, axes::sub(*p, points[0])).abs())
        .fold(0.0f64, f64::max)
}

/// The two points the longest plan distance apart (the first pair of equal ones).
fn longest_plan_pair(points: &[Vec3]) -> (Vec3, Vec3) {
    let (mut best, mut pair) = (-1.0, (points[0], points[0]));
    for a in points {
        for b in points {
            let d = plan_dist2(*a, *b);
            if d > best {
                best = d;
                pair = (*a, *b);
            }
        }
    }
    pair
}

/// A pier's axis angle (degrees): from its walls at the bottom cut, else the top cut, else its first
/// frame's local 2. None without either.
fn pier_angle(model: &Model, members: &[&Object], tol: f64) -> Option<f64> {
    struct Plane {
        angle: f64,
        length: f64,
        normal: Vec3,
        anchor: Vec3,
    }
    let all = members.iter().flat_map(|o| o.pts.iter());
    let lo = all.clone().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let hi = all.map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    for z in [lo, hi] {
        let mut planes: Vec<Plane> = Vec::new();
        for w in members.iter().filter(|o| o.wall) {
            let on: Vec<Vec3> = w
                .pts
                .iter()
                .copied()
                .filter(|p| (p[2] - z).abs() <= tol)
                .collect();
            if on.len() < 2 {
                continue;
            }
            let length = on
                .iter()
                .flat_map(|a| {
                    on.iter()
                        .map(move |b| axes::dot(axes::sub(*a, *b), axes::sub(*a, *b)))
                })
                .fold(0.0f64, f64::max)
                .sqrt();
            let p = &w.pts;
            let mut n = unit(axes::cross(axes::sub(p[1], p[0]), axes::sub(p[2], p[0])));
            let angle = half_turn((-n[0]).atan2(n[1]).to_degrees());
            let (s, c) = angle.to_radians().sin_cos();
            if axes::dot(n, [-s, c, 0.0]) < 0.0 {
                n = axes::scale(n, -1.0);
            }
            let anchor = p[0];
            let joins = |g: &Plane| {
                let d = axes::sub(anchor, g.anchor);
                let along = axes::dot(d, d).sqrt() <= tol || {
                    let c = axes::cross(unit(d), g.normal);
                    axes::dot(c, c).sqrt() > 0.99
                };
                axes::dot(n, g.normal).abs() > 0.99 && along
            };
            match planes.iter_mut().find(|g| joins(g)) {
                Some(g) => g.length += length,
                None => planes.push(Plane {
                    angle,
                    length,
                    normal: n,
                    anchor,
                }),
            }
        }
        let mut best: Option<&Plane> = None;
        for g in &planes {
            if best.is_none_or(|b| g.length > b.length) {
                best = Some(g);
            }
        }
        if let Some(b) = best {
            return Some(b.angle);
        }
    }
    let first = members.iter().find(|o| !o.wall)?;
    let f = model.frames.iter().find(|f| &f.id == first.id)?;
    let e2 = axes::local_axes(first.pts[0], first.pts[1], f.angle)[1];
    let a = e2[1].atan2(e2[0]).to_degrees();
    Some(if a <= -180.0 + 1e-8 { 180.0 } else { a })
}
