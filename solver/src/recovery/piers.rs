//! Pier and spandrel results: forces from the sums over their cuts.

use crate::axes::{self, Vec3};
use crate::dof::NDF;
use crate::model::walls::{Kind, WallSection};
use crate::model::{coords, Id, Model};
use crate::recovery::Forces;
use crate::results::{PierForce, PierSection, SpandrelForce, SpandrelSection};
use crate::structure::element::ElementRef;
use crate::timing;
use std::collections::HashMap;

impl super::Recover<'_> {
    /// Piers and spandrels: forces from the sums over their cuts.
    pub(super) fn pier_results(
        &self,
        f: &Forces,
        shell_loads: &[Vec<f64>],
    ) -> (Vec<PierForce>, Vec<SpandrelForce>) {
        #[cfg(test)]
        super::history::count_kind();
        let _time = timing::Span::new("derived: pier cuts");
        let Some(p) = &self.plan.piers else {
            return (Vec::new(), Vec::new());
        };
        let mut wall_sums = p.zero();
        f.each(self.elements(), false, |el, ids, fe| match el {
            ElementRef::Frame(i, _) => {
                p.add(&mut wall_sums, &p.frame_ends[i], ids, &|k| {
                    std::array::from_fn(|d| fe[k * NDF + d])
                });
            }
            ElementRef::Shell(_, sh) => {
                let ai = sh.area;
                let own = &shell_loads[ai];
                let own = |a: usize| own.get(a).copied().unwrap_or(0.0);
                p.add(&mut wall_sums, &p.area_ends[ai], ids, &|k| {
                    std::array::from_fn(|d| fe[k * NDF + d] - own(k * NDF + d))
                });
            }
            ElementRef::SimplifiedWall(_, sw) => {
                let ai = sw.area;
                let own = &shell_loads[ai];
                let own = |a: usize| own.get(a).copied().unwrap_or(0.0);
                p.add(&mut wall_sums, &p.area_ends[ai], ids, &|k| {
                    std::array::from_fn(|d| fe[k * NDF + d] - own(k * NDF + d))
                });
            }
            ElementRef::SimplifiedSlab(_, ss) => {
                let ai = ss.area;
                let own = &shell_loads[ai];
                let own = |a: usize| own.get(a).copied().unwrap_or(0.0);
                p.add(&mut wall_sums, &p.area_ends[ai], ids, &|k| {
                    std::array::from_fn(|d| fe[k * NDF + d] - own(k * NDF + d))
                });
            }
            ElementRef::WallJoint(_, w) => {
                p.add_hidden(&mut wall_sums, &p.area_ends[w.area], ids, &|k| {
                    std::array::from_fn(|d| fe[k * NDF + d])
                });
            }
            ElementRef::EdgeTie(i, _) => {
                if let Some(&ai) = self.plan.edge_area.get(i) {
                    p.add_hidden(&mut wall_sums, &p.area_ends[ai], ids, &|k| {
                        std::array::from_fn(|d| fe[k * NDF + d])
                    });
                }
            }
            ElementRef::Link(..) | ElementRef::JointSpring(_) | ElementRef::Added(_) => {}
        });
        p.forces(&wall_sums)
    }
}
pub const FORCE_NAMES: [&str; 6] = ["P", "V2", "V3", "T", "M2", "M3"];

/// Whether an element with joint positions `p` (along a cut's direction) lies wholly on the far side
/// of the cut at `at` from the material: at or below it for a bottom or left end (`low`), at or above
/// it for a top or right end.
fn beyond(p: &[f64], at: f64, low: bool, tol: f64) -> bool {
    if low {
        p.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b)) <= at + tol
    } else {
        p.iter().fold(f64::INFINITY, |a, &b| a.min(b)) >= at - tol
    }
}

/// One cut of a pier or spandrel in the analysis model.
#[derive(Debug, Clone)]
struct End {
    centroid: Vec3,
    axes: [Vec3; 3],
    sign: f64,
    /// The cut: the plane where `dir . x = at`, material on the side of increasing `dir . x` at the
    /// bottom and left end (`low`), of decreasing at the top and right end.
    dir: Vec3,
    at: f64,
    low: bool,
    /// Joints above this height give no force.
    roof: f64,
}

/// The piers' and spandrels' cuts in the analysis model and which elements give them forces.
#[derive(Debug, Clone)]
pub struct Cuts {
    sections: Vec<(Kind, Id, String, f64)>,
    /// Two per section: bottom, top (pier) or left, right (spandrel).
    ends: Vec<End>,
    /// Per frame and per area of the model: the ends it gives forces to.
    pub frame_ends: Vec<Vec<usize>>,
    pub area_ends: Vec<Vec<usize>>,
    xyz: Vec<Vec3>,
    /// A joint lies on a cut within `on_tol`; an element lies beyond it within `side_tol`.
    on_tol: f64,
    side_tol: f64,
}

impl Cuts {
    /// The cuts of `sections` (members named by the model's frames and areas); None without any.
    pub fn new(model: &Model, sections: &[WallSection]) -> Option<Cuts> {
        if sections.is_empty() {
            return None;
        }
        let xyz: Vec<Vec3> = model.nodes.iter().map(coords).collect();
        let index: HashMap<&Id, usize> = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (&n.id, i))
            .collect();
        let size = xyz
            .iter()
            .flat_map(|p| p.iter().map(|v| v.abs()))
            .fold(1.0f64, f64::max);
        let (on_tol, side_tol) = (1e-9 * size, 1e-7 * size);
        let frame_at: HashMap<&Id, usize> = model
            .frames
            .iter()
            .enumerate()
            .map(|(i, f)| (&f.id, i))
            .collect();
        let area_at: HashMap<&Id, usize> = model
            .areas
            .iter()
            .enumerate()
            .map(|(i, a)| (&a.id, i))
            .collect();
        let mut cuts = Cuts {
            sections: Vec::new(),
            ends: Vec::new(),
            frame_ends: vec![Vec::new(); model.frames.len()],
            area_ends: vec![Vec::new(); model.areas.len()],
            xyz,
            on_tol,
            side_tol,
        };
        for ws in sections {
            // Members: (frame?, element index, joints, area of a wall strip per length or the frame's).
            let mut members: Vec<(bool, usize, Vec<usize>, f64)> = Vec::new();
            for id in &ws.areas {
                let Some(&i) = area_at.get(id) else { continue };
                let a = &model.areas[i];
                let t = model
                    .area_section(&a.section)
                    .map_or(0.0, |s| s.analysed().1);
                members.push((false, i, a.nodes.iter().map(|n| index[n]).collect(), t));
            }
            for id in &ws.frames {
                let Some(&i) = frame_at.get(id) else { continue };
                let f = &model.frames[i];
                let area = model.section(&f.section).map_or(0.0, |s| s.A);
                members.push((true, i, f.nodes.iter().map(|n| index[n]).collect(), area));
            }
            if members.is_empty() {
                continue;
            }
            let pier = ws.kind == Kind::Pier;
            let d = if pier { [0.0, 0.0, 1.0] } else { ws.dir };
            let proj = |n: usize| axes::dot(cuts.xyz[n], d);
            let all = members.iter().flat_map(|m| m.2.iter().map(|&n| proj(n)));
            let lo = all.clone().fold(f64::INFINITY, f64::min);
            let hi = all.fold(f64::NEG_INFINITY, f64::max);
            let mut centroids = [[0.0; 3]; 2];
            let mut taps: [Vec<(bool, usize)>; 2] = [Vec::new(), Vec::new()];
            for (e, cut) in [lo, hi].into_iter().enumerate() {
                let (mut total, mut sum) = (0.0, [0.0; 3]);
                let mut corners: Vec<Vec3> = Vec::new();
                for (frame, i, nodes, area) in &members {
                    let p: Vec<f64> = nodes.iter().map(|&n| proj(n)).collect();
                    if beyond(&p, cut, e == 0, side_tol) {
                        continue;
                    }
                    let on: Vec<usize> = nodes
                        .iter()
                        .zip(&p)
                        .filter(|(_, t)| (*t - cut).abs() <= on_tol)
                        .map(|(&n, _)| n)
                        .collect();
                    if on.is_empty() {
                        continue;
                    }
                    taps[e].push((*frame, *i));
                    corners.extend(on.iter().map(|&n| cuts.xyz[n]));
                    let (a, c) = match (frame, on.as_slice()) {
                        (false, [m, n]) => {
                            let (pm, pn) = (cuts.xyz[*m], cuts.xyz[*n]);
                            let l = axes::dot(axes::sub(pm, pn), axes::sub(pm, pn)).sqrt();
                            (l * area, axes::scale(axes::add(pm, pn), 0.5))
                        }
                        (true, [m]) => (*area, cuts.xyz[*m]),
                        _ => (0.0, [0.0; 3]),
                    };
                    total += a;
                    sum = axes::add(sum, axes::scale(c, a));
                }
                centroids[e] = if total > 0.0 {
                    axes::scale(sum, 1.0 / total)
                } else if !corners.is_empty() {
                    let k = corners.len() as f64;
                    let mean = corners.iter().fold([0.0; 3], |s, p| axes::add(s, *p));
                    [
                        mean[0] / k,
                        mean[1] / k,
                        if pier { mean[2] / k } else { 0.0 },
                    ]
                } else {
                    [0.0; 3]
                };
            }
            let basis = if pier {
                let a2 = ws.dir;
                [[0.0, 0.0, 1.0], a2, [-a2[1], a2[0], 0.0]]
            } else {
                let h = axes::sub(centroids[1], centroids[0]);
                let len = (h[0] * h[0] + h[1] * h[1]).sqrt();
                let a1 = if len > on_tol {
                    [h[0] / len, h[1] / len, 0.0]
                } else {
                    ws.dir
                };
                [a1, [0.0, 0.0, 1.0], axes::cross(a1, [0.0, 0.0, 1.0])]
            };
            let base = cuts.ends.len();
            for e in 0..2 {
                for &(frame, i) in &taps[e] {
                    let list = if frame {
                        &mut cuts.frame_ends[i]
                    } else {
                        &mut cuts.area_ends[i]
                    };
                    list.push(base + e);
                }
                cuts.ends.push(End {
                    centroid: centroids[e],
                    axes: basis,
                    sign: if e == 0 { -1.0 } else { 1.0 },
                    dir: d,
                    at: [lo, hi][e],
                    low: e == 0,
                    roof: ws.roof,
                });
            }
            cuts.sections.push((
                ws.kind,
                ws.label.clone(),
                ws.story.clone(),
                ws.dir[1].atan2(ws.dir[0]).to_degrees(),
            ));
        }
        (!cuts.sections.is_empty()).then_some(cuts)
    }

    /// Room for the sums: force and moment (about the centroid) per end.
    pub fn zero(&self) -> Vec<[f64; 6]> {
        vec![[0.0; 6]; self.ends.len()]
    }

    /// Adds an element's part to the ends `ends` (those it reaches from the material side): `g(k)` is
    /// the force and moment joint `nodes[k]` puts on it (global); only joints on each cut count.
    pub fn add(
        &self,
        acc: &mut [[f64; 6]],
        ends: &[usize],
        nodes: &[usize],
        g: &dyn Fn(usize) -> [f64; 6],
    ) {
        self.add_where(acc, ends, nodes, g, false);
    }

    /// Like [`Self::add`] for a hidden element of an area (an edge constraint's beams, a frame-joint
    /// spring), `ends` being the area's: only the ends it reaches from the material side itself.
    pub fn add_hidden(
        &self,
        acc: &mut [[f64; 6]],
        ends: &[usize],
        nodes: &[usize],
        g: &dyn Fn(usize) -> [f64; 6],
    ) {
        self.add_where(acc, ends, nodes, g, true);
    }

    fn add_where(
        &self,
        acc: &mut [[f64; 6]],
        ends: &[usize],
        nodes: &[usize],
        g: &dyn Fn(usize) -> [f64; 6],
        side: bool,
    ) {
        for &e in ends {
            let end = &self.ends[e];
            let p: Vec<f64> = nodes
                .iter()
                .map(|&n| axes::dot(self.xyz[n], end.dir))
                .collect();
            if side && beyond(&p, end.at, end.low, self.side_tol) {
                continue;
            }
            for (k, n) in nodes.iter().enumerate() {
                if (p[k] - end.at).abs() > self.on_tol || self.xyz[*n][2] > end.roof {
                    continue;
                }
                let v = g(k);
                let f = [v[0], v[1], v[2]];
                let m = axes::add(
                    [v[3], v[4], v[5]],
                    axes::cross(axes::sub(self.xyz[*n], end.centroid), f),
                );
                for d in 0..3 {
                    acc[e][d] += f[d];
                    acc[e][3 + d] += m[d];
                }
            }
        }
    }

    /// P V2 V3 T M2 M3 of the sums.
    fn components(&self, acc: &[[f64; 6]], e: usize) -> [f64; 6] {
        let end = &self.ends[e];
        let f = [acc[e][0], acc[e][1], acc[e][2]].map(|v| end.sign * v);
        let m = [acc[e][3], acc[e][4], acc[e][5]].map(|v| end.sign * v);
        let a = &end.axes;
        [
            axes::dot(f, a[0]),
            axes::dot(f, a[1]),
            axes::dot(f, a[2]),
            axes::dot(m, a[0]),
            -axes::dot(m, a[1]),
            axes::dot(m, a[2]),
        ]
    }

    /// The pier and spandrel forces of the sums.
    pub fn forces(&self, acc: &[[f64; 6]]) -> (Vec<PierForce>, Vec<SpandrelForce>) {
        let (mut piers, mut spandrels) = (Vec::new(), Vec::new());
        for (s, (kind, label, story, _)) in self.sections.iter().enumerate() {
            let [a, b] = [2 * s, 2 * s + 1].map(|e| self.components(acc, e));
            match kind {
                Kind::Pier => piers.push(PierForce {
                    story: story.clone(),
                    pier: label.clone(),
                    top: b,
                    bottom: a,
                }),
                Kind::Spandrel => spandrels.push(SpandrelForce {
                    story: story.clone(),
                    spandrel: label.clone(),
                    left: a,
                    right: b,
                }),
            }
        }
        (piers, spandrels)
    }

    /// The sections' axis angles and cut centroids.
    pub fn sections(&self) -> (Vec<PierSection>, Vec<SpandrelSection>) {
        let (mut piers, mut spandrels) = (Vec::new(), Vec::new());
        for (s, (kind, label, story, angle)) in self.sections.iter().enumerate() {
            let [a, b] = [2 * s, 2 * s + 1].map(|e| self.ends[e].centroid);
            match kind {
                Kind::Pier => piers.push(PierSection {
                    story: story.clone(),
                    pier: label.clone(),
                    angle: *angle,
                    bottom: a,
                    top: b,
                }),
                Kind::Spandrel => spandrels.push(SpandrelSection {
                    story: story.clone(),
                    spandrel: label.clone(),
                    left: a,
                    right: b,
                }),
            }
        }
        (piers, spandrels)
    }
}
