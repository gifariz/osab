//! Shared staged-construction helpers used by both import and export.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use osab_solver::model::{Group, LoadCase, LoadOn, Model, Node, ShellType, Stage, StageLoad};
use osab_solver::Id;

/// Looks up a group by name: a listed group in `m.groups` wins; otherwise `"All"` resolves to
/// every joint, frame, link, and area in the model; any other unknown name returns `None`.
pub(crate) fn group_by_name<'a>(m: &'a Model, id: &Id) -> Option<Cow<'a, Group>> {
    if let Some(g) = m.groups.iter().find(|g| g.id == *id) {
        return Some(Cow::Borrowed(g));
    }
    if id.0 == "All" {
        return Some(Cow::Owned(Group {
            id: Id::from("All"),
            color: None,
            nodes: m.nodes.iter().map(|n| n.id.clone()).collect(),
            frames: m.frames.iter().map(|f| f.id.clone()).collect(),
            links: m.links.iter().map(|l| l.id.clone()).collect(),
            areas: m.areas.iter().map(|a| a.id.clone()).collect(),
        }));
    }
    None
}

/// True when `g` holds every frame, area and link of `m` (and the model has at least one).
pub(crate) fn is_all_objects_group(m: &Model, g: &Group) -> bool {
    if m.frames.is_empty() && m.areas.is_empty() && m.links.is_empty() {
        return false;
    }
    let fset: HashSet<&Id> = g.frames.iter().collect();
    let aset: HashSet<&Id> = g.areas.iter().collect();
    let lset: HashSet<&Id> = g.links.iter().collect();
    m.frames.iter().all(|f| fset.contains(&f.id))
        && m.areas.iter().all(|a| aset.contains(&a.id))
        && m.links.iter().all(|l| lset.contains(&l.id))
}

/// A free name for a listed group called All that does not hold every object: in a text, All is every object.
pub(crate) fn name_for_listed_all(m: &Model) -> Id {
    let taken = |n: &str| m.groups.iter().any(|g| g.id.0.eq_ignore_ascii_case(n));
    let base = "All (listed)";
    if !taken(base) {
        return Id::from(base);
    }
    Id((2usize..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken(n))
        .unwrap())
}

/// Every stage that names the group `from` names `to`.
pub(crate) fn rename_group_in_stages(m: &mut Model, from: &Id, to: &Id) {
    let stages = m.load_cases.iter_mut().flat_map(LoadCase::stages_mut);
    for st in stages {
        let on_loads = st.loads.iter_mut().filter_map(|l| match &mut l.on {
            LoadOn::Group(id) => Some(id),
            _ => None,
        });
        for id in (st.add.iter_mut().map(|x| &mut x.group))
            .chain(st.remove.iter_mut().map(|x| &mut x.group))
            .chain(st.change.iter_mut().map(|x| &mut x.group))
            .chain(on_loads)
            .filter(|id| **id == *from)
        {
            *id = to.clone();
        }
    }
}

/// Case `id` of `m` and the cases it goes on from, the first one first.
pub(crate) fn chain_of<'a>(m: &'a Model, id: &Id) -> Vec<&'a LoadCase> {
    let mut chain: Vec<&LoadCase> = Vec::new();
    let mut at = Some(id);
    while let Some(c) = at.and_then(|id| m.load_cases.iter().find(|c| c.id == *id)) {
        if chain.iter().any(|x| x.id == c.id) {
            break;
        }
        chain.push(c);
        at = Model::case_source(c);
    }
    chain.reverse();
    chain
}

/// The stages of the case `case` goes on from, with those before it: a case without stages counts as one
/// in which everything is there and takes its loads (`true`).
fn stages_before(m: &Model, case: &LoadCase) -> Vec<(bool, Stage)> {
    let Some(from) = Model::case_source(case) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in chain_of(m, from) {
        if c.stages().is_empty() {
            let loads = c
                .loads
                .iter()
                .map(|l| StageLoad {
                    pattern: l.pattern.clone(),
                    scale: l.scale,
                    on: LoadOn::All,
                    applied: None,
                    other: Default::default(),
                })
                .collect();
            out.push((
                true,
                Stage {
                    name: None,
                    days: 0.0,
                    add: Vec::new(),
                    remove: Vec::new(),
                    change: Vec::new(),
                    loads,
                    parts: None,
                    other: Default::default(),
                },
            ));
        } else {
            out.extend(c.stages().iter().map(|st| (false, st.clone())));
        }
    }
    out
}

/// Returns `true` if any part in `change_group` carries loads at stage `stage_idx` of `case` that were
/// applied in an earlier stage, of this case or of one it goes on from, and are still on that part: frame
/// loads, area loads, self-weight, or beams carrying a loaded Membrane floor. Joint loads do not count.
pub(crate) fn stage_change_loaded(
    m: &Model,
    case: &LoadCase,
    stage_idx: usize,
    change_group: &Id,
) -> bool {
    let stages = case.stages();
    let Some(target_group) = group_by_name(m, change_group) else {
        return false;
    };

    // Identify Membrane areas (including decks, which act as one-way Membrane floors) and the
    // horizontal beams that carry each Membrane floor.
    let node_map: HashMap<&Id, &Node> = m.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut membrane_beams: HashMap<&Id, Vec<Id>> = HashMap::new();
    for area in &m.areas {
        let is_membrane = m
            .area_section(&area.section)
            .is_some_and(|s| s.kind == ShellType::Membrane || s.deck.is_some());
        if !is_membrane {
            continue;
        }
        let poly: Vec<[f64; 3]> = area
            .nodes
            .iter()
            .filter_map(|id| node_map.get(id).map(|n| [n.x, n.y, n.z]))
            .collect();
        if poly.len() < 3 {
            continue;
        }
        let z_mean = poly.iter().map(|p| p[2]).sum::<f64>() / poly.len() as f64;
        // Only horizontal Membrane floors transfer gravity to supporting beams.
        if poly.iter().any(|p| (p[2] - z_mean).abs() > 1e-2) {
            continue;
        }
        let poly_xy: Vec<[f64; 2]> = poly.iter().map(|p| [p[0], p[1]]).collect();
        let mut beams = Vec::new();
        for frame in &m.frames {
            let (Some(n0), Some(n1)) =
                (node_map.get(&frame.nodes[0]), node_map.get(&frame.nodes[1]))
            else {
                continue;
            };
            if (n0.z - z_mean).abs() > 1e-2 || (n1.z - z_mean).abs() > 1e-2 {
                continue;
            }
            let p0 = [n0.x, n0.y];
            let p1 = [n1.x, n1.y];
            if segment_on_polygon(p0, p1, &poly_xy) {
                beams.push(frame.id.clone());
            }
        }
        if !beams.is_empty() {
            membrane_beams.insert(&area.id, beams);
        }
    }

    // Per-pattern lookup: self-weight flag, loaded frames, loaded areas (joint loads ignored).
    struct PatInfo {
        self_weight: bool,
        frames: HashSet<Id>,
        areas: HashSet<Id>,
    }
    let mut pat_map: HashMap<&Id, PatInfo> = HashMap::new();
    for pat in &m.load_patterns {
        let frames: HashSet<Id> = pat.frame_loads.iter().map(|l| l.frame().clone()).collect();
        let areas: HashSet<Id> = pat.area_loads.iter().map(|l| l.area.clone()).collect();
        pat_map.insert(
            &pat.id,
            PatInfo {
                self_weight: pat.self_weight != 0.0,
                frames,
                areas,
            },
        );
    }

    let mut active_frames: HashSet<Id> = HashSet::new();
    let mut active_areas: HashSet<Id> = HashSet::new();
    let mut loaded_frames: HashSet<Id> = HashSet::new();
    let mut loaded_areas: HashSet<Id> = HashSet::new();

    let before = stages_before(m, case);
    let own = stages[..stage_idx].iter().map(|st| (false, st));
    for (everything, st) in before.iter().map(|(all, st)| (*all, st)).chain(own) {
        if everything {
            active_frames = m.frames.iter().map(|f| f.id.clone()).collect();
            active_areas = m.areas.iter().map(|a| a.id.clone()).collect();
        }
        let mut added_frames: HashSet<Id> = HashSet::new();
        let mut added_areas: HashSet<Id> = HashSet::new();
        for a in &st.add {
            if let Some(g) = group_by_name(m, &a.group) {
                added_frames.extend(g.frames.iter().cloned());
                added_areas.extend(g.areas.iter().cloned());
            }
        }
        active_frames.extend(added_frames.iter().cloned());
        active_areas.extend(added_areas.iter().cloned());

        for r in &st.remove {
            if let Some(g) = group_by_name(m, &r.group) {
                for f in &g.frames {
                    active_frames.remove(f);
                    loaded_frames.remove(f);
                }
                for a in &g.areas {
                    active_areas.remove(a);
                    loaded_areas.remove(a);
                }
            }
        }

        for ch in &st.change {
            if ch.drop_loads() {
                if let Some(g) = group_by_name(m, &ch.group) {
                    for f in &g.frames {
                        loaded_frames.remove(f);
                    }
                    for a in &g.areas {
                        loaded_areas.remove(a);
                    }
                }
            }
        }

        for ld in &st.loads {
            if ld.scale == 0.0 {
                continue;
            }
            let Some(pinfo) = pat_map.get(&ld.pattern) else {
                continue;
            };
            let (t_frames, t_areas): (HashSet<Id>, HashSet<Id>) = match &ld.on {
                LoadOn::All => (active_frames.clone(), active_areas.clone()),
                LoadOn::Added => (added_frames.clone(), added_areas.clone()),
                LoadOn::Missing => (HashSet::new(), HashSet::new()),
                LoadOn::Group(gid) => {
                    if let Some(g) = group_by_name(m, gid) {
                        let fs = g
                            .frames
                            .iter()
                            .filter(|id| active_frames.contains(*id))
                            .cloned()
                            .collect();
                        let as_ = g
                            .areas
                            .iter()
                            .filter(|id| active_areas.contains(*id))
                            .cloned()
                            .collect();
                        (fs, as_)
                    } else {
                        (HashSet::new(), HashSet::new())
                    }
                }
            };

            for fid in &t_frames {
                if pinfo.self_weight || pinfo.frames.contains(fid) {
                    loaded_frames.insert(fid.clone());
                }
            }
            for aid in &t_areas {
                if pinfo.self_weight || pinfo.areas.contains(aid) {
                    loaded_areas.insert(aid.clone());
                    if let Some(beams) = membrane_beams.get(aid) {
                        for b in beams {
                            if active_frames.contains(b) {
                                loaded_frames.insert(b.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    // Removals in the current stage happen before section changes.
    if let Some(cur) = stages.get(stage_idx) {
        for r in &cur.remove {
            if let Some(g) = group_by_name(m, &r.group) {
                for f in &g.frames {
                    loaded_frames.remove(f);
                }
                for a in &g.areas {
                    loaded_areas.remove(a);
                }
            }
        }
    }

    target_group
        .frames
        .iter()
        .any(|f| loaded_frames.contains(f))
        || target_group.areas.iter().any(|a| loaded_areas.contains(a))
}

/// Whether some length of `p0`-`p1` lies in the polygon or along its boundary (a beam may be longer than the
/// floor panel it carries). The segment is cut where it meets the boundary and at the corners on it.
fn segment_on_polygon(p0: [f64; 2], p1: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let eps = 1e-2;
    let d = [p1[0] - p0[0], p1[1] - p0[1]];
    let len = d[0].hypot(d[1]);
    if len <= eps {
        return false;
    }
    let along = |q: [f64; 2]| ((q[0] - p0[0]) * d[0] + (q[1] - p0[1]) * d[1]) / (len * len);
    let mut cuts = vec![0.0, 1.0];
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        if point_segment_dist(a, p0, p1) <= eps {
            cuts.push(along(a));
        }
        let e = [b[0] - a[0], b[1] - a[1]];
        let cross = d[0] * e[1] - d[1] * e[0];
        if cross.abs() > 1e-12 * len * e[0].hypot(e[1]) {
            let w = [a[0] - p0[0], a[1] - p0[1]];
            let t = (w[0] * e[1] - w[1] * e[0]) / cross;
            let s = (w[0] * d[1] - w[1] * d[0]) / cross;
            if (0.0..=1.0).contains(&s) {
                cuts.push(t);
            }
        }
    }
    cuts.retain(|t| (0.0..=1.0).contains(t));
    cuts.sort_by(f64::total_cmp);
    cuts.windows(2).any(|w| {
        (w[1] - w[0]) * len > 2.0 * eps && {
            let t = 0.5 * (w[0] + w[1]);
            point_on_or_in_polygon([p0[0] + t * d[0], p0[1] + t * d[1]], poly)
        }
    })
}

fn point_on_or_in_polygon(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let eps = 1e-2;
    let n = poly.len();
    // On any edge?
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if point_segment_dist(p, a, b) <= eps {
            return true;
        }
    }
    // Ray casting for interior.
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        if ((yi > p[1]) != (yj > p[1])) && (p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn point_segment_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-18 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    let qx = a[0] + t * dx;
    let qy = a[1] + t * dy;
    ((p[0] - qx).powi(2) + (p[1] - qy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn group_by_name_resolves_all_and_listed_wins() {
        let m = Model::from_json(
            &json!({
                "version": 5,
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "C", "E": 24e6, "nu": 0.25, "weight": 25.0}],
                "sections": [
                    {"id": "S1", "A": 0.12, "I22": 0.0009, "I33": 0.0016, "J": 0.0012},
                    {"id": "S2", "A": 0.24, "I22": 0.0018, "I33": 0.0032, "J": 0.0024}
                ],
                "nodes": [
                    {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "2", "x": 4.0, "y": 0.0, "z": 0.0}
                ],
                "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "pinned"}],
                "frames": [{"id": "B1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "S1"}],
                "load_patterns": [{"id": "H", "self_weight": 1.0}],
                "load_cases": [{"id": "S", "nonlinear": {"stages": [
                    {"add": [{"group": "All"}], "loads": [{"pattern": "H", "on": "all"}]},
                    {"change": [{"group": "All", "section": "S2"}]}
                ]}}]
            })
            .to_string(),
        )
        .unwrap();

        let g = group_by_name(&m, &Id::from("All")).expect("All resolves");
        assert_eq!(g.frames, vec![Id::from("B1")]);
        assert_eq!(g.nodes, vec![Id::from("1"), Id::from("2")]);
        assert!(group_by_name(&m, &Id::from("Missing")).is_none());
        assert!(stage_change_loaded(
            &m,
            &m.load_cases[0],
            1,
            &Id::from("All")
        ));

        let mut listed = m.clone();
        listed.groups.push(Group {
            id: Id::from("All"),
            color: None,
            nodes: vec![],
            frames: vec![],
            links: vec![],
            areas: vec![],
        });
        assert!(group_by_name(&listed, &Id::from("All"))
            .unwrap()
            .frames
            .is_empty());
        assert!(!stage_change_loaded(
            &listed,
            &listed.load_cases[0],
            1,
            &Id::from("All")
        ));
    }
}
