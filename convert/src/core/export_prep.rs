use std::collections::{HashMap, HashSet};

use osab_solver::model::{LoadPattern, PatternLoad, Spring, ONE_SIDED_JOINT};
use osab_solver::{Id, Model};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use super::report::Report;

/// The model-wide `insertion_offsets` `drawing-only`: no text model holds it, so every frame's and area's stiffness
/// transform is taken off instead (the same analysis), with a note.
pub(crate) fn drawing_only_offsets(m: &mut Model, report: &mut Report) {
    use osab_solver::model::InsertionOffsets;
    if m.insertion_offsets != InsertionOffsets::DrawingOnly {
        return;
    }
    m.insertion_offsets = InsertionOffsets::AsAssigned;
    let mut n = 0;
    for ins in m.frames.iter_mut().filter_map(|f| f.insertion.as_mut()) {
        n += usize::from(ins.transform);
        ins.transform = false;
    }
    for ins in m.areas.iter_mut().filter_map(|a| a.insertion.as_mut()) {
        n += usize::from(ins.transform);
        ins.transform = false;
    }
    report.note(format!(
        "insertion offsets move the drawing only (model-wide): written as {n} frames and areas without the stiffness transform"
    ));
}

/// A mass source's `frame_mass` `pieces`: no text model holds it, so the mass of a frame the mesh step splits goes
/// to the frame's own ends there (the default), and the report says so.
pub(crate) fn object_frame_mass(m: &mut Model, report: &mut Report) {
    use osab_solver::model::FrameMass;
    let mut n = 0;
    for ms in m.mass_sources_mut() {
        n += usize::from(ms.frame_mass == FrameMass::Pieces);
        ms.frame_mass = FrameMass::Object;
    }
    if n > 0 {
        report.not_written(
            "mass_source.frame_mass (pieces)",
            "the text has no such option; a split frame's mass goes to the frame's own ends there",
            n,
        );
    }
}

pub(crate) fn reason(task: &str) -> String {
    if task.is_empty() {
        "the text model has no such data".into()
    } else {
        "not written yet".into()
    }
}

/// Takes the fields outside `allowed` off every item, reporting each kind of field (once per item holding a
/// value other than the default, `minimal` deserialised).
pub(crate) fn keep_fields<T: Serialize + DeserializeOwned>(
    list: &mut [T],
    part: &str,
    allowed: &[&str],
    tasks: &[(&str, &str)],
    minimal: Value,
    report: &mut Report,
) {
    let defaults: serde_json::Map<String, Value> = serde_json::from_value::<T>(minimal)
        .ok()
        .and_then(|d| serde_json::to_value(d).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for item in list.iter_mut() {
        let Ok(Value::Object(mut v)) = serde_json::to_value(&*item) else {
            continue;
        };
        let extra: Vec<String> = v
            .iter()
            .filter(|(k, val)| !allowed.contains(&k.as_str()) && defaults.get(*k) != Some(*val))
            .map(|(k, _)| k.clone())
            .collect();
        if extra.is_empty() {
            continue;
        }
        for k in &extra {
            let task = tasks.iter().find(|t| t.0 == k).map_or("", |t| t.1);
            report.not_written(&format!("{part}[].{k}"), &reason(task), 1);
            match defaults.get(k) {
                Some(d) => v.insert(k.clone(), d.clone()),
                None => v.remove(k),
            };
        }
        if let Ok(back) = serde_json::from_value(Value::Object(v)) {
            *item = back;
        }
    }
}

/// Loads held by a case itself (older files) become a load pattern of the case's name, used by the case.
pub(crate) fn cases_into_patterns(m: &mut Model, report: &mut Report) {
    let mut names: HashSet<String> = m.load_patterns.iter().map(|p| p.id.0.clone()).collect();
    let mut n = 0;
    for c in &mut m.load_cases {
        if c.node_loads.is_empty()
            && c.frame_loads.is_empty()
            && c.area_loads.is_empty()
            && c.self_weight == 0.0
        {
            continue;
        }
        let mut id = c.id.0.clone();
        let mut k = 1;
        while names.contains(&id) {
            k += 1;
            id = format!("{}_{k}", c.id.0);
        }
        names.insert(id.clone());
        let mut p: LoadPattern =
            serde_json::from_value(json!({ "id": id, "type": "other" })).expect("a pattern");
        p.self_weight = c.self_weight;
        p.node_loads = std::mem::take(&mut c.node_loads);
        p.frame_loads = std::mem::take(&mut c.frame_loads);
        p.area_loads = std::mem::take(&mut c.area_loads);
        c.self_weight = 0.0;
        c.loads.push(PatternLoad {
            pattern: Id(id),
            scale: 1.0,
        });
        m.load_patterns.push(p);
        n += 1;
    }
    if n > 0 {
        report.note(format!(
            "{n} load cases hold their loads themselves: each written as a load pattern of its name (type Other) used by the case"
        ));
    }
}

/// A section's own weight per length (`self_weight`, a section of several materials) as its weight and mass
/// modifiers, which the text holds: times w / (the material's weight x A), the material its frames use (directly
/// or through a nonprismatic section's segments). OSAB weighs a frame and lumps its mass from the same number, so
/// both modifiers take the factor. A section whose frames use materials of different weights takes the first's,
/// with a note; one with no material weight or no area cannot carry it and is reported.
pub(crate) fn self_weight_as_modifiers(m: &mut Model, report: &mut Report) {
    let weight_of = |id: &Id| m.material(id).map(|x| x.weight);
    let mut uses: HashMap<Id, Vec<f64>> = HashMap::new();
    for f in &m.frames {
        let Some(w) = weight_of(&f.material) else {
            continue;
        };
        let mut on = vec![f.section.clone()];
        if let Some(np) = m.section(&f.section).and_then(|s| s.nonprismatic.as_ref()) {
            for g in &np.segments {
                on.push(g.start.clone());
                on.push(g.end.clone());
            }
        }
        for id in on {
            uses.entry(id).or_default().push(w);
        }
    }
    let mut lost = 0;
    for s in &mut m.sections {
        let Some(own) = s.self_weight.take() else {
            continue;
        };
        let weights = uses.get(&s.id).cloned().unwrap_or_default();
        let Some(&w) = weights.first() else {
            lost += 1;
            continue;
        };
        if w * s.A <= 0.0 {
            lost += 1;
            continue;
        }
        if weights.iter().any(|x| (x - w).abs() > 1e-9 * w) {
            report.note(format!(
                "frame section {}: its own weight per length written for its first frames' material; its frames \
                 of a material of another weight weigh by that material instead",
                s.id
            ));
        }
        let k = own / (w * s.A);
        s.modifiers.weight *= k;
        s.modifiers.mass *= k;
    }
    if lost > 0 {
        report.not_written(
            "frame sections' own weight (a section with no area or no material weight)",
            "the text gives a section's weight only as a factor on its material's weight times its area",
            lost,
        );
    }
}

/// Joint springs: one per joint (several on a joint added up), on joints the model has, with some stiffness.
pub(crate) fn springs(m: &mut Model, report: &mut Report) {
    let nodes: HashSet<&Id> = m.nodes.iter().map(|n| &n.id).collect();
    let mut merged: Vec<Spring> = Vec::new();
    let mut at: HashMap<Id, usize> = HashMap::new();
    for s in &m.springs {
        if !nodes.contains(&s.node) {
            continue;
        }
        let k = *at.entry(s.node.clone()).or_insert_with(|| {
            merged.push(Spring {
                node: s.node.clone(),
                ..Spring::default()
            });
            merged.len() - 1
        });
        let t = &mut merged[k];
        for ((direction, prior), next) in ONE_SIDED_JOINT
            .into_iter()
            .zip(t.as_array())
            .zip(s.as_array())
        {
            let side = s.one_sided.get(direction);
            if prior != 0.0 && next != 0.0 && t.one_sided.get(direction) != side {
                t.one_sided.remove(direction);
                report.not_written(
                    "springs[].one_sided (mixed springs at a joint)",
                    "springs sharing a direction with different laws are added as bilateral stiffness",
                    1,
                );
            } else if let Some(&side) = side.filter(|_| prior == 0.0) {
                t.one_sided.insert(direction.to_string(), side);
            }
        }
        t.ux += s.ux;
        t.uy += s.uy;
        t.uz += s.uz;
        t.rx += s.rx;
        t.ry += s.ry;
        t.rz += s.rz;
    }
    merged.retain(|s| s.as_array().iter().any(|v| *v != 0.0));
    m.springs = merged;
}
