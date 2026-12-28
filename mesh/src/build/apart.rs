//! What stays apart: joints of two objects closer than 2 mm to each other, or to an edge or a frame of another object,
//! that are neither one joint nor tied. They look like one place in the drawing and carry nothing from one object to
//! the other, so a note of the run names them. Seen from the finished analysis model alone.

use std::collections::HashMap;

use osab_solver::axes::{self, Vec3};
use osab_solver::model::{coords, Id};
use osab_solver::results::Meshed;

use super::elements::body_of;
use crate::boxes::{self, Boxes};
use crate::geom;

/// One of them: the joint, how far off, the other joint or none (an edge or a frame), and the other object there.
struct Place<'a> {
    joint: usize,
    off: f64,
    other: Option<usize>,
    object: &'a Id,
}

/// The note on the places where objects lie apart, if there are any.
pub(super) fn note(meshed: &Meshed) -> Option<String> {
    let m = &meshed.model;
    let near = 2.0 * m.units.frame_join();
    let at: Vec<Vec3> = m.nodes.iter().map(coords).collect();
    let index: HashMap<&Id, usize> = (m.nodes.iter().enumerate())
        .map(|(i, n)| (&n.id, i))
        .collect();
    let drawn: HashMap<&Id, &Id> = (meshed.info.frames.iter().chain(&meshed.info.shells))
        .map(|e| (&e.id, &e.parent))
        .chain(&meshed.parent)
        .collect();
    let object = |id: &'_ Id| -> Id { (*drawn.get(id).unwrap_or(&id)).clone() };

    // The lines of the elements (first joint, second, object), and the objects and elements at every joint.
    let mut names: Vec<Id> = Vec::new();
    let mut number: HashMap<Id, usize> = HashMap::new();
    let mut lines: Vec<(usize, usize, usize)> = Vec::new();
    let mut objects: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    let mut elements: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    let shells = (m.areas.iter().filter(|a| !a.is_null() && !a.opening))
        .map(|a| (&a.id, a.nodes.as_slice()));
    let frames = (m.frames.iter().filter(|f| !f.is_null())).map(|f| (&f.id, f.nodes.as_slice()));
    for (e, (id, nodes)) in shells.chain(frames).enumerate() {
        let of = object(id);
        let o = *number.entry(of.clone()).or_insert_with(|| {
            names.push(of);
            names.len() - 1
        });
        let ids: Vec<usize> = nodes.iter().filter_map(|n| index.get(n).copied()).collect();
        for (k, &i) in ids.iter().enumerate() {
            if !objects[i].contains(&o) {
                objects[i].push(o);
            }
            elements[i].push(e);
            if k > 0 || ids.len() > 2 {
                let j = ids[(k + ids.len() - 1) % ids.len()];
                lines.push((i.min(j), i.max(j), o));
            }
        }
    }
    lines.sort_unstable();
    lines.dedup();

    // Joints that act together: through links of any kind, and a joint tied to an edge with the edge's ends.
    let mut body: Vec<usize> = (0..at.len()).collect();
    let mut together = |a: &Id, b: &Id| {
        if let (Some(&a), Some(&b)) = (index.get(a), index.get(b)) {
            let (a, b) = (body_of(&mut body, a), body_of(&mut body, b));
            body[a] = b;
        }
    };
    for l in &m.links {
        together(&l.nodes[0], &l.nodes[1]);
    }
    for c in &m.edge_constraints {
        together(&c.node, &c.edge[0]);
        together(&c.node, &c.edge[1]);
    }

    let used: Vec<usize> = (0..at.len()).filter(|&i| !objects[i].is_empty()).collect();
    let joints = Boxes::new(used.iter().map(|&i| [at[i]; 2]).collect());
    let mut found: Vec<Place> = Vec::new();
    for &(u, v, o) in &lines {
        let d = axes::sub(at[v], at[u]);
        let len = geom::dist3(at[u], at[v]);
        for j in joints.meeting(&boxes::around([at[u], at[v]], near)) {
            let j = used[j];
            if j == u || j == v {
                continue;
            }
            for end in [u, v] {
                let off = geom::dist3(at[j], at[end]);
                // Each pair once, from the joint that comes later; the object that only one of them is on. (Of two joints
                // of one floor, one may be another floor's too, on a sliver of the first beside it.)
                let only = (objects[end].iter().find(|x| !objects[j].contains(x)))
                    .or_else(|| objects[j].iter().find(|x| !objects[end].contains(x)));
                if let Some(&object) = only.filter(|_| {
                    off < near
                        && end < j
                        && !elements[j].iter().any(|e| elements[end].contains(e))
                        && body_of(&mut body, j) != body_of(&mut body, end)
                }) {
                    found.push(Place {
                        joint: j,
                        off,
                        other: Some(end),
                        object: &names[object],
                    });
                }
            }
            let along = axes::dot(axes::sub(at[j], at[u]), d) / len;
            if along <= near || along >= len - near || objects[j].contains(&o) {
                continue;
            }
            let off = geom::dist3(at[j], axes::add(at[u], axes::scale(d, along / len)));
            // A joint on the edge itself is tied, or named with the edge constraints that are off.
            if off < near && off > m.edge_tie() && body_of(&mut body, j) != body_of(&mut body, u) {
                found.push(Place {
                    joint: j,
                    off,
                    other: None,
                    object: &names[o],
                });
            }
        }
    }
    found.sort_by(|a, b| {
        (a.joint, a.other.is_none(), a.other, a.object)
            .cmp(&(b.joint, b.other.is_none(), b.other, b.object))
            .then(a.off.total_cmp(&b.off))
    });
    found.dedup_by_key(|p| (p.joint, p.other, p.object));
    let first = found.first()?;
    let of = |i: usize| -> String {
        let shown: Vec<&str> = (objects[i].iter().take(3))
            .map(|&o| names[o].0.as_str())
            .collect();
        let more = if objects[i].len() > 3 { ", ..." } else { "" };
        format!("{}{more}", shown.join(", "))
    };
    let far = |v: f64| {
        // In mm to 0.01, without zeros at the end.
        let v = (v * m.units.metres() * 1e5).round() / 100.0;
        format!("{v} mm")
    };
    let place = at[first.joint].map(|v| ((v * 1e4).round() / 1e4 + 0.0).to_string());
    let j = first.joint;
    Some(format!(
        "Warning: floors, walls or frames lie closer than 2 mm to each other at {} place{} and are not connected there{} joint {} of {} is {} from {}, at ({}). To connect them, move the one joint onto the other with Edit > Move, which makes one joint of the two, or give both objects the same coordinates",
        found.len(),
        if found.len() == 1 { "" } else { "s" },
        if found.len() == 1 { ":" } else { "; the first one:" },
        m.nodes[j].id,
        of(j),
        far(first.off),
        match first.other {
            Some(i) => format!("joint {} of {}", m.nodes[i].id, of(i)),
            None => format!("the line of {}", first.object),
        },
        place.join(", "),
    ))
}
