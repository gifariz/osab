//! Construction inventories before transfer and after restoring stored meshes.
use super::{invalid, Build, Error, Id, Meshed, Model};
use osab_solver::model::{Built, LinkKind};
use std::collections::{HashMap, HashSet};

pub(super) fn floors(b: &Build<'_>) -> Result<(), Error> {
    if b.obj.staged_field().is_none() {
        return Ok(());
    }
    // A membrane load transferred to beams loses the identity of its floor.
    // Check the original pattern before that transfer, including chained histories.
    for history in &b.obj.history_cases {
        let Some(named) = b.obj.staged_history_source(&history.id) else {
            continue;
        };
        let Some(built) = b.obj.built_after(named) else {
            continue;
        };
        for h in b.hosts.iter().filter(|h| h.membrane_floor) {
            let a = &b.obj.areas[h.index].id;
            if !built.there.contains(&("area", a.clone()))
                && history
                    .loads
                    .iter()
                    .filter_map(|l| l.loads.as_deref())
                    .any(|c| c.self_weight != 0. || c.area_loads.iter().any(|al| al.area == *a))
            {
                return Err(invalid(format!("history case {}: floor {a} hands its load to its beams and joints and is not there at the end of {named}: not built yet",history.id)));
            }
        }
    }
    let overlaps: Vec<_> = b
        .element_of_area
        .iter()
        .flat_map(|(a, els)| {
            els.iter()
                .filter_map(|e| b.parent.get(e))
                .filter(move |p| *p != a)
                .map(move |p| (a, p))
        })
        .collect();
    for c in &b.obj.load_cases {
        if c.stages().is_empty() {
            if b.obj.chain_has_staged(&c.id) {
                if let (Some(built), Some(named)) = (b.obj.built_before(c), Model::case_source(c)) {
                    for h in b.hosts.iter().filter(|h| h.membrane_floor) {
                        let a = &b.obj.areas[h.index].id;
                        if !built.there.contains(&("area", a.clone()))
                            && (c.self_weight != 0.0 || c.area_loads.iter().any(|al| al.area == *a))
                        {
                            return Err(invalid(format!(
                                "load case {}: floor {a} hands its load to its beams and joints and is not there at the end of {named}: not built yet",
                                c.id
                            )));
                        }
                    }
                }
            }
            continue;
        }
        let mut built = b.obj.built_before(c).unwrap_or_default();
        for (i, s) in c.stages().iter().enumerate() {
            let name = s.label(i);
            let parts = s.resolve(b.obj).map_err(invalid)?;
            built.advance(&parts, &name).map_err(invalid)?;
            let there = |kind, id: &Id| built.there.contains(&(kind, id.clone()));
            for &(a, p) in &overlaps {
                if there("area", a) != there("area", p) {
                    return Err(invalid(format!("load case {}: stages: areas {a} and {p} overlap and are not there in the same stages",c.id)));
                }
            }
            let removed_areas: HashSet<&Id> =
                parts.remove.iter().flat_map(|l| l.areas.iter()).collect();
            let dropped_areas: HashSet<&Id> = s
                .change
                .iter()
                .zip(&parts.change)
                .filter(|(ch, _)| ch.drop_loads())
                .flat_map(|(_, l)| l.areas.iter())
                .collect();
            for (hi, h) in b.hosts.iter().enumerate().filter(|(_, h)| h.membrane_floor) {
                let a = &b.obj.areas[h.index].id;
                if removed_areas.contains(a) {
                    return Err(invalid(format!("load case {}: stage {name}: floor {a} hands its load to its beams and joints: removing it is not built yet",c.id)));
                }
                if dropped_areas.contains(a) {
                    return Err(invalid(format!("load case {}: stage {name}: floor {a} hands its load to its beams and joints: dropping its loads is not built yet",c.id)));
                }
                if there("area", a) {
                    for &(fi, ..) in &b.plans[&hi].frames {
                        let beam = &b.load_frames[fi].id;
                        if !there("frame", beam) {
                            return Err(invalid(format!("load case {}: stage {name}: floor {a} carries its load to beam {beam}, which is not there",c.id)));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn finish(drawn: &Model, m: &mut Meshed) -> Result<(), Error> {
    if drawn.staged_field().is_none() {
        return Ok(());
    }
    let pieces: HashMap<_, _> = m.pieces.iter().map(|(f, p)| (f, p)).collect();
    let mut frame_hinges: HashMap<&Id, Vec<Id>> = HashMap::new();
    for (link_id, (frame_id, _)) in &m.hinge_links {
        frame_hinges
            .entry(frame_id)
            .or_default()
            .push(link_id.clone());
    }
    for a in &mut m.model.areas {
        if let Some(parent) = m.parent.get(&a.id) {
            if parent != &a.id {
                a.object = Some(parent.clone());
            }
        }
    }
    let mut children: HashMap<&Id, Vec<Id>> = HashMap::new();
    for a in &m.model.areas {
        children
            .entry(m.parent.get(&a.id).unwrap_or(&a.id))
            .or_default()
            .push(a.id.clone())
    }
    let tied: Vec<_> = drawn
        .links
        .iter()
        .filter(|l| {
            l.kind == LinkKind::Rigid
                || drawn
                    .link_properties
                    .iter()
                    .any(|p| Some(&p.id) == l.property.as_ref() && !p.fixed.is_empty())
        })
        .collect();
    let nodes: HashSet<&Id> = m.model.nodes.iter().map(|n| &n.id).collect();
    let left_out: HashSet<&Id> = m.left_out.iter().collect();
    let expand_built = |src: Built| -> Built {
        let mut out = Built::default();
        for (kind, id) in src.there {
            match kind {
                "frame" => {
                    if let Some(hinges) = frame_hinges.get(&id) {
                        for h in hinges {
                            out.there.insert(("link", h.clone()));
                        }
                    }
                    for f in pieces
                        .get(&id)
                        .map_or(std::slice::from_ref(&id), |v| v.as_slice())
                    {
                        out.there.insert(("frame", f.clone()));
                    }
                }
                "area" => {
                    for a in children
                        .get(&id)
                        .map_or(std::slice::from_ref(&id), |v| v.as_slice())
                    {
                        out.there.insert(("area", a.clone()));
                    }
                }
                other => {
                    out.there.insert((other, id));
                }
            }
        }
        out
    };
    let prior_removed = |case: &osab_solver::model::LoadCase| -> HashSet<Id> {
        let mut rem = HashSet::new();
        let mut seen = HashSet::new();
        let mut cur = Model::case_source(case);
        while let Some(cid) = cur {
            if !seen.insert(cid) {
                break;
            }
            let Some(prev) = drawn.load_cases.iter().find(|c| &c.id == cid) else {
                break;
            };
            for s in prev.stages() {
                if let Ok(parts) = s.resolve(drawn) {
                    rem.extend(parts.remove.iter().flat_map(|p| p.links.iter().cloned()));
                }
            }
            cur = Model::case_source(prev);
        }
        rem
    };
    for c in &mut m.model.load_cases {
        let id = c.id.clone();
        let (mut built, mut removed) = if !tied.is_empty() && !c.stages().is_empty() {
            let drawn_case = drawn.load_cases.iter().find(|dc| dc.id == id);
            let b = drawn_case
                .and_then(|dc| drawn.built_before(dc))
                .map(expand_built)
                .unwrap_or_default();
            let r = drawn_case.map(prior_removed).unwrap_or_default();
            (b, r)
        } else {
            (Built::default(), HashSet::new())
        };
        for (i, s) in c.stages_mut().iter_mut().enumerate() {
            let name = s.label(i);
            for l in &mut s.loads {
                if let Some(j) = l
                    .applied
                    .iter()
                    .flat_map(|a| &a.joints)
                    .find(|j| left_out.contains(&j.node) || !nodes.contains(&j.node))
                {
                    return Err(invalid(format!("load case {id}: stage {name}: pattern {} loads joint {}, which nothing is connected to",l.pattern,j.node)));
                }
                if let Some(a) = l.applied.as_deref_mut() {
                    a.areas = a
                        .areas
                        .iter()
                        .flat_map(|id| children.get(id).into_iter().flatten())
                        .cloned()
                        .collect();
                }
            }
            let p = s.parts.as_mut().expect("resolved before mesh");
            for list in p
                .add
                .iter_mut()
                .chain(&mut p.change)
                .chain(&mut p.remove)
                .chain(p.loads.iter_mut().flatten())
            {
                for f in &list.frames {
                    if let Some(hinges) = frame_hinges.get(f) {
                        list.links.extend(hinges.iter().cloned());
                    }
                }
                list.frames = list
                    .frames
                    .iter()
                    .flat_map(|f| {
                        pieces
                            .get(f)
                            .map_or(std::slice::from_ref(f), |v| v.as_slice())
                    })
                    .cloned()
                    .collect();
                list.areas = list
                    .areas
                    .iter()
                    .flat_map(|a| children.get(a).into_iter().flatten())
                    .cloned()
                    .collect();
            }
            if tied.is_empty() {
                continue;
            }
            built.advance(p, &name).map_err(invalid)?;
            removed.extend(p.remove.iter().flat_map(|p| p.links.iter().cloned()));
            let there = |kind, id: &Id| built.there.contains(&(kind, id.clone()));
            let joints: HashSet<_> = m
                .model
                .frames
                .iter()
                .filter(|f| there("frame", &f.id))
                .flat_map(|f| &f.nodes)
                .chain(
                    m.model
                        .areas
                        .iter()
                        .filter(|a| there("area", &a.id))
                        .flat_map(|a| &a.nodes),
                )
                .chain(
                    m.model
                        .links
                        .iter()
                        .filter(|l| there("link", &l.id))
                        .flat_map(|l| &l.nodes),
                )
                .collect();
            for l in &tied {
                let [a, b] = &l.nodes;
                if !there("link", &l.id) && joints.contains(a) && joints.contains(b) {
                    let when = if removed.contains(&l.id) {
                        "after it is removed"
                    } else {
                        "before it is added"
                    };
                    return Err(invalid(format!("load case {id}: stage {name}: link {} ties joints {a} and {b} {when} (its fixed directions act from the start; a very stiff link can come later)",l.id)));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use osab_solver::model::{NonlinearCase, PartList, Stage, StageAdd, StageGroup, StageParts};

    #[test]
    fn hinged_frame_part_list_carries_its_hinge_links_and_passes_r9() {
        let json = r#"{
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "C", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "S", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "hinge_properties": [{
                "id": "H1",
                "type": "moment-rotation",
                "direction": "M3",
                "points": [[0.0, 100.0], [0.02, 110.0], [0.02, 20.0], [0.04, 20.0]]
            }],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "3", "x": 4.0, "y": 0.0, "z": 3.0}
            ],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "3", "fix": "pinned"}
            ],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "S"},
                {"id": "B1", "type": "frame", "nodes": ["2", "3"], "material": "C", "section": "S",
                 "hinges": [{"property": "H1", "at": 0.0}, {"property": "H1", "at": 1.0}]}
            ],
            "load_cases": [{"id": "NL", "nonlinear": {}}]
        }"#;
        let drawn = Model::from_json(json).unwrap();
        let mut meshed = crate::mesh(&drawn).unwrap();
        assert_eq!(meshed.hinge_links.len(), 2);
        let expected_links: Vec<Id> = meshed.hinge_links.keys().cloned().collect();

        // Attach a 3-stage case: add C1, add B1, remove B1.
        let stage_with = |add: Option<&str>, remove: Option<&str>| {
            let mut parts = StageParts::default();
            let mut s = Stage {
                name: None,
                days: 0.0,
                add: Vec::new(),
                remove: Vec::new(),
                change: Vec::new(),
                loads: Vec::new(),
                parts: None,
                other: Default::default(),
            };
            if let Some(f) = add {
                s.add.push(StageAdd {
                    group: f.into(),
                    age: 0.0,
                    other: Default::default(),
                });
                parts.add.push(PartList {
                    frames: vec![f.into()],
                    ..Default::default()
                });
            }
            if let Some(f) = remove {
                s.remove.push(StageGroup {
                    group: f.into(),
                    other: Default::default(),
                });
                parts.remove.push(PartList {
                    frames: vec![f.into()],
                    ..Default::default()
                });
            }
            s.parts = Some(parts);
            s
        };
        let mut drawn_staged = drawn.clone();
        let stages = vec![
            stage_with(Some("C1"), None),
            stage_with(Some("B1"), None),
            stage_with(None, Some("B1")),
        ];
        drawn_staged.load_cases[0].nonlinear = Some(NonlinearCase {
            stages: Some(stages.clone()),
            ..Default::default()
        });
        meshed.model.load_cases[0].nonlinear = Some(NonlinearCase {
            stages: Some(stages),
            ..Default::default()
        });

        finish(&drawn_staged, &mut meshed).unwrap();
        let out = meshed.model.load_cases[0].stages();
        assert!(out[0].parts.as_ref().unwrap().add[0].links.is_empty());
        assert_eq!(out[1].parts.as_ref().unwrap().add[0].links, expected_links);
        assert_eq!(
            out[2].parts.as_ref().unwrap().remove[0].links,
            expected_links
        );
    }
}
