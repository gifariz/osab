//! Wind loads on areas and frames, and distribution to semi-rigid diaphragm joints.

use super::kds::{kds_area_pressures, kds_frame_cd, kds_terrain};
use super::profile::Profile;
use super::{AreaCp, CornerLoad, Face, WindAutoLoad, WindStandard};
use crate::model::{Id, Model};

#[cfg(doc)]
use super::kds::KdsAreaPressures;

/// The unit normal of an area by its corner order (local 3) and each corner's share of its area: a
/// triangle a third each; a quad the integral of its bilinear shape function over the area (in the plane
/// through the lines joining the midpoints of opposite sides); more corners an equal share each. `None`
/// for an area of no size.
pub(super) fn corner_shares(p: &[[f64; 3]]) -> Option<([f64; 3], Vec<f64>)> {
    use crate::axes::{cross, dot, scale, sub};
    let n = p.len();
    let normal = match n {
        0..=2 => return None,
        3 => cross(sub(p[1], p[0]), sub(p[2], p[0])),
        4 => cross(sub(p[2], p[0]), sub(p[3], p[1])),
        _ => (0..n).fold([0.0; 3], |s, k| {
            let c = cross(p[k], p[(k + 1) % n]);
            [s[0] + c[0], s[1] + c[1], s[2] + c[2]]
        }),
    };
    let len = dot(normal, normal).sqrt();
    if !(len > 0.0) {
        return None;
    }
    let e3 = scale(normal, 1.0 / len);
    if n != 4 {
        // |normal| is twice the area for a triangle and for the polygon sum.
        let area = len / 2.0;
        return Some((e3, vec![area / n as f64; n]));
    }
    // The quad in its plane: axes e1 along the first side, e2 = e3 x e1.
    let d = sub(p[1], p[0]);
    let d = sub(d, scale(e3, dot(d, e3)));
    let e1 = scale(d, 1.0 / dot(d, d).sqrt());
    let e2 = cross(e3, e1);
    let xy: Vec<(f64, f64)> = p
        .iter()
        .map(|&q| (dot(sub(q, p[0]), e1), dot(sub(q, p[0]), e2)))
        .collect();
    const CORNERS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let g = 1.0 / 3f64.sqrt();
    let mut share = vec![0.0; 4];
    // 2 x 2 Gauss points: exact for the shape function times the Jacobian.
    for xi in [-g, g] {
        for eta in [-g, g] {
            let (mut jx, mut jy) = ([0.0; 2], [0.0; 2]);
            for (k, &(a, b)) in CORNERS.iter().enumerate() {
                let (dxi, deta) = (0.25 * a * (1.0 + b * eta), 0.25 * b * (1.0 + a * xi));
                jx[0] += dxi * xy[k].0;
                jx[1] += deta * xy[k].0;
                jy[0] += dxi * xy[k].1;
                jy[1] += deta * xy[k].1;
            }
            let det = jx[0] * jy[1] - jx[1] * jy[0];
            for (k, &(a, b)) in CORNERS.iter().enumerate() {
                share[k] += 0.25 * (1.0 + a * xi) * (1.0 + b * eta) * det;
            }
        }
    }
    Some((e3, share))
}

/// KDS 41 12 00 exposure from frames (an open structure, Eqn. 5.2-3): the wind loads of the frame objects of
/// `model` (before the mesh step) for `load`, as distributed loads along global X and Y, scale 1: per unit length
/// kz qH GD CD b along the wind (the pattern's angle), kz of Table 5.7-1 at the height above the bottom story (as
/// for walls), qH and GD as for areas ([`kds_area_pressures`]), CD of [`kds_frame_cd`] (a round member's qz at the
/// height), b the member's width across the wind: t2 |c2| + t3 |c3| (c2, c3 the wind's parts along local 2 and 3;
/// t3 the section's depth, t2 its width), a round member's diameter sqrt(c2² + c3²), kz qH GD CD at least 650 N/m²
/// (the code's least design wind load of open structures, times the effective area). The part of a member between
/// the bottom and top stories takes wind, in straight stretches between the heights where kz changes its rule,
/// each at most a fortieth of the range's height (kz's curve made into chords; CD at each stretch's middle).
pub fn frame_loads(
    model: &Model,
    load: &WindAutoLoad,
) -> Result<Vec<crate::model::FrameLoad>, crate::Error> {
    use crate::model::{FrameLoad, LoadDir};
    let code = &load.code;
    if !code.exposure_from.frames() {
        return Ok(Vec::new());
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let levels = code
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let p = kds_area_pressures(model, code, &levels).map_err(|m| bad(format!("{what}: {m}")))?;
    let phi = code.solidity.unwrap_or(0.0);
    let metre = model.units.metres();
    let z0 = model.stories[levels[0].0].z;
    let top = levels[levels.len() - 1].1; // model units above the bottom story
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    // qz (N/m²) at z (m) above the bottom story, for a round member's CD.
    let qz = |z: f64| {
        let kzr = if z <= zb { low } else { c * z.powf(alpha) };
        let v = code.speed * code.kd * kzr * code.kzt * code.importance;
        0.5 * 1.225 * v * v
    };
    // kz qH GD at z (model units above the bottom story), model force per length².
    let windward = |z: f64| {
        let w = AreaCp {
            area: Id(String::new()),
            cp: 0.0,
            face: Face::Windward,
        };
        (p.pressure(&w, z) - p.q * p.add) / 0.8
    };
    // The least design wind load of other structures (open structures): 650 N/m² of the effective area.
    let least = 650.0 * metre.powi(2) / model.units.newtons();
    let (sn, cs) = code.angle.to_radians().sin_cos();
    let wind = [cs, sn, 0.0];
    let nodes: std::collections::HashMap<&Id, &crate::model::Node> =
        model.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut out = Vec::new();
    for f in &model.frames {
        let (Some(a), Some(b)) = (nodes.get(&f.nodes[0]), nodes.get(&f.nodes[1])) else {
            continue;
        };
        let (za, zb_) = (a.z - z0, b.z - z0);
        let (lo, hi) = (za.min(zb_).max(0.0), za.max(zb_).min(top));
        if lo > hi + crate::diaphragm::tolerance(model) || (za.max(zb_) < 0.0) || za.min(zb_) > top
        {
            continue;
        }
        let sec = model.sections.iter().find(|s| s.id == f.section);
        let shape = sec.and_then(|s| s.shape.as_ref());
        let field = |k: &str| shape.and_then(|v| v.get(k)).and_then(|v| v.as_f64());
        let kind = shape
            .and_then(|v| v.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let round = matches!(kind, "circle" | "pipe" | "filled_pipe" | "encased_circle");
        let depth = sec
            .and_then(|s| s.depth)
            .or_else(|| field("depth"))
            .or_else(|| field("diameter"));
        let width = sec
            .and_then(|s| s.width)
            .or_else(|| field("width"))
            .or_else(|| field("diameter"));
        let (Some(t3), Some(t2)) = (depth, width) else {
            return Err(bad(format!(
                "{what}: frame {} takes wind from frames, but its section {} has no depth and width",
                f.id, f.section
            )));
        };
        let ax = crate::axes::local_axes([a.x, a.y, a.z], [b.x, b.y, b.z], f.angle);
        let dot = |e: [f64; 3]| e[0] * wind[0] + e[1] * wind[1] + e[2] * wind[2];
        let (c2, c3) = (dot(ax[1]), dot(ax[2]));
        let breadth = if round {
            t3 * (c2 * c2 + c3 * c3).sqrt()
        } else {
            t2 * c2.abs() + t3 * c3.abs()
        };
        if breadth <= 0.0 {
            continue;
        }
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt();
        // Distance from end i at height z (model units above the bottom story).
        let at = |z: f64| {
            if (zb_ - za).abs() > 0.0 {
                (z - za) / (zb_ - za) * len
            } else {
                0.0
            }
        };
        let w_at = |z: f64, zm: f64| {
            let cd = kds_frame_cd(phi, round, t3 * metre * qz(zm * metre).sqrt());
            (windward(z) * cd).max(least) * breadth
        };
        let mut push = |s: f64, e: f64, w1: f64, w2: f64| {
            let (s, e, w1, w2) = if s <= e {
                (s, e, w1, w2)
            } else {
                (e, s, w2, w1)
            };
            if e - s <= 0.0 {
                return;
            }
            for (dir, k) in [(LoadDir::X, cs), (LoadDir::Y, sn)] {
                if k.abs() > 1e-12 {
                    out.push(FrameLoad::Trapezoidal {
                        frame: f.id.clone(),
                        dir,
                        w1: w1 * k,
                        w2: w2 * k,
                        from: Some(s),
                        to: Some(e),
                    });
                }
            }
        };
        if (zb_ - za).abs() <= crate::diaphragm::tolerance(model) {
            // Level: one pressure all along.
            let w = w_at(za, za);
            push(0.0, len, w, w);
            continue;
        }
        // Heights where kz changes its rule, and stretches of at most a fortieth of the range.
        let mut cuts = vec![lo, hi];
        for zc in [zb / metre, 0.8 * top] {
            if zc > lo && zc < hi {
                cuts.push(zc);
            }
        }
        cuts.sort_by(f64::total_cmp);
        let most = top / 40.0;
        for pair in cuts.windows(2) {
            let (z1, z2) = (pair[0], pair[1]);
            let n = (((z2 - z1) / most).ceil() as usize).max(1);
            for k in 0..n {
                let s = z1 + (z2 - z1) * k as f64 / n as f64;
                let e = z1 + (z2 - z1) * (k + 1) as f64 / n as f64;
                let m = 0.5 * (s + e);
                push(at(s), at(e), w_at(s, m), w_at(e, m));
            }
        }
    }
    Ok(out)
}

/// Exposure from areas: works out `load`'s corner forces from the area objects of `model` (before the
/// mesh step), unless done already. Each area with a pressure coefficient takes, at each corner, the
/// pressure q G Cp times the corner's share of the area along its local 3 (+Cp pushes along +3): windward
/// q at the corner's height above the bottom story (at least 15 ft), leeward qh at the top story; a
/// corner below the bottom story takes none. KDS 41 12 00: the pressures of [`KdsAreaPressures`], none at or
/// below the bottom story (a corner above the top story is loaded).
pub fn resolve_areas(model: &Model, load: &mut WindAutoLoad) -> Result<(), crate::Error> {
    let code = &load.code;
    if !code.exposure_from.areas() || !load.corners.is_empty() {
        return Ok(());
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let levels = code
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let zb = model.stories[levels[0].0].z;
    let prof = Profile::new(code, model);
    let qh = prof.q(levels[levels.len() - 1].1);
    let tol = crate::diaphragm::tolerance(model);
    let kds = if code.standard == WindStandard::Kds41 {
        Some(kds_area_pressures(model, code, &levels).map_err(|m| bad(format!("{what}: {m}")))?)
    } else {
        None
    };
    let nodes: std::collections::HashMap<&Id, &crate::model::Node> =
        model.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut corners: Vec<CornerLoad> = Vec::new();
    for c in &code.area_cp {
        let a = model.areas.iter().find(|a| a.id == c.area).ok_or_else(|| {
            bad(format!(
                "{what}: pressure coefficient on unknown area {}",
                c.area
            ))
        })?;
        let pts: Vec<(&Id, [f64; 3])> = a
            .nodes
            .iter()
            .map(|id| {
                nodes
                    .get(id)
                    .map(|n| (id, [n.x, n.y, n.z]))
                    .ok_or_else(|| bad(format!("area {}: unknown node {id}", a.id)))
            })
            .collect::<Result<_, _>>()?;
        let xyz: Vec<[f64; 3]> = pts.iter().map(|p| p.1).collect();
        let (e3, share) =
            corner_shares(&xyz).ok_or_else(|| bad(format!("{what}: area {} has no size", a.id)))?;
        for (k, &(id, q)) in pts.iter().enumerate() {
            let z = q[2] - zb;
            let f = match &kds {
                // KDS: nothing at or below the bottom story.
                Some(_) if z <= tol => continue,
                Some(p) => p.pressure(c, z) * share[k],
                None if z < -tol => continue,
                None => {
                    let qz = match c.face {
                        Face::Windward => prof.q(z),
                        Face::Leeward => qh,
                    };
                    qz * code.gust * c.cp * share[k]
                }
            };
            corners.push(CornerLoad {
                node: id.clone(),
                f: [f * e3[0], f * e3[1], f * e3[2]],
            });
        }
    }
    load.corners = corners;
    Ok(())
}

/// Exposure from areas: the corner forces times the scale, and a line for the notes.
pub(super) fn corner_joint_loads(
    model: &Model,
    load: &WindAutoLoad,
) -> Result<(crate::seismic::JointLoads, String), crate::Error> {
    let index: std::collections::HashMap<&Id, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let mut out: crate::seismic::JointLoads = Vec::new();
    let mut total = [0.0; 3];
    for c in &load.corners {
        let j = *index.get(&c.node).ok_or_else(|| {
            crate::Error::Invalid(format!(
                "load pattern {}: wind on an area corner at unknown node {}",
                load.pattern, c.node
            ))
        })?;
        let f = c.f.map(|v| v * load.scale);
        for k in 0..3 {
            total[k] += f[k];
        }
        out.push((j, [f[0], f[1], f[2], 0.0, 0.0, 0.0]));
    }
    let line = format!(
        "Wind loads of {} ({}, exposure from areas: {} areas): Fx {:.4}, Fy {:.4}, Fz {:.4}",
        load.pattern,
        load.code.standard.name(),
        load.code.area_cp.len(),
        total[0],
        total[1],
        total[2]
    );
    Ok((out, line))
}

/// A semi-rigid diaphragm's force (fx, fy) and moment mz spread over its joints by their spacing across
/// the force (see the module notes); `c` is the point the force acts at.
pub(super) fn spread(
    model: &Model,
    joints: &[usize],
    c: (f64, f64),
    fx: f64,
    fy: f64,
    mz: f64,
) -> crate::seismic::JointLoads {
    let f = fx.hypot(fy);
    if f == 0.0 {
        return Vec::new();
    }
    let (ux, uy) = (fx / f, fy / f);
    let tol = crate::diaphragm::tolerance(model);
    // (joint, across, along) relative to the point.
    let mut p: Vec<(usize, f64, f64)> = joints
        .iter()
        .map(|&j| {
            let (dx, dy) = (model.nodes[j].x - c.0, model.nodes[j].y - c.1);
            (j, -dx * uy + dy * ux, dx * ux + dy * uy)
        })
        .collect();
    p.sort_by(|a, b| a.1.total_cmp(&b.1));
    // Joints on one line along the force (the same position across it) take the line's first position.
    let mut i = 0;
    while i < p.len() {
        let mut k = i + 1;
        while k < p.len() && p[k].1 - p[i].1 <= tol {
            k += 1;
        }
        let s = p[i].1;
        for q in p[i..k].iter_mut() {
            q.1 = s;
        }
        i = k;
    }
    let (lo, hi) = (p[0].1, p[p.len() - 1].1);
    if hi - lo <= tol {
        // All on one line along the force: the most windward joint takes it.
        let w = p
            .iter()
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map_or(joints[0], |q| q.0);
        return vec![(w, [fx, fy, 0.0, 0.0, 0.0, mz])];
    }
    // The width across the force in m = min(n - 1, 9) equal steps: m + 1 slots from one extreme to the
    // other. Each joint goes to its nearest slot (on the edge between two, the lower one), each slot keeps
    // its most windward joint. The line through the middle of the extents (the point, unless exposure
    // widths are given) is an edge when m is odd: its most leeward joint goes to the slot above it, so the
    // line's most windward joint takes the half distance to the line before, the most leeward the half to
    // the line after.
    let m = (p.len() - 1).min(9);
    let step = (hi - lo) / m as f64;
    let slot_of = |s: f64| -> usize {
        let e = (s - lo) / step + 0.5;
        let k = e.floor();
        let k = if k > 0.0 && (e - k) * step <= tol {
            k - 1.0
        } else {
            k
        };
        k.clamp(0.0, m as f64) as usize
    };
    let mut slot: Vec<usize> = p.iter().map(|q| slot_of(q.1)).collect();
    if m % 2 == 1 {
        let mid = (lo + hi) / 2.0;
        let on: Vec<usize> = (0..p.len())
            .filter(|&k| (p[k].1 - mid).abs() <= tol)
            .collect();
        if on.len() > 1 {
            if let Some(&lee) = on.iter().max_by(|&&a, &&b| p[a].2.total_cmp(&p[b].2)) {
                slot[lee] = m.div_ceil(2);
            }
        }
    }
    let mut best: Vec<Option<usize>> = vec![None; m + 1];
    for (k, q) in p.iter().enumerate() {
        let b = &mut best[slot[k]];
        if b.is_none_or(|w| q.2 < p[w].2) {
            *b = Some(k);
        }
    }
    let p: Vec<(usize, f64, f64)> = best.into_iter().flatten().map(|k| p[k]).collect();
    let n = p.len();
    let width = p[n - 1].1 - p[0].1;
    let share: Vec<f64> = (0..n)
        .map(|k| {
            let lo = if k > 0 { p[k - 1].1 } else { p[k].1 };
            let hi = if k + 1 < n { p[k + 1].1 } else { p[k].1 };
            (hi - lo) / 2.0
        })
        .collect();
    let sc: f64 = (0..n).map(|k| share[k] * p[k].1).sum::<f64>() / width;
    let den: f64 = (0..n).map(|k| share[k] * (p[k].1 - sc).powi(2)).sum();
    (0..n)
        .filter(|&k| share[k] != 0.0)
        .map(|k| {
            let mut v = f * share[k] / width;
            if den > 0.0 {
                v -= mz * share[k] * (p[k].1 - sc) / den;
            }
            (p[k].0, [v * ux, v * uy, 0.0, 0.0, 0.0, 0.0])
        })
        .collect()
}
