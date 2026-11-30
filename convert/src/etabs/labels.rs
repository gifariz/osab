//! Labels by plan position, the same on every story: the rule of OSAB's app (`gui/src/model/labels.ts`), which
//! was measured against ETABS (docs/SOURCES.md, *Labels by plan position*; probe data
//! `checks/probe_data/etabs_story_labels.json`), so the export writes one plan object per label and the
//! object's assignments on each of its stories (CONVERTER_PLAN.md section 5).
//!
//! An object's label is a letter by its type (J joints, C / B / D frames by direction, null frames too, L links,
//! F / W areas by slope, openings and null areas too) and a number. Rules:
//! - the key is the letter and the object's joints in any order, each as its X and Y, how many stories it lies
//!   below the object's story, and its distance to its own story's level;
//! - labels given with the objects are kept: a label belongs to the key most of its objects have (the first
//!   one's on a tie); an object on a key takes the key's first label free on its story; new keys get the next
//!   number of their letter. Label and story stay unique.
//!
//! The model's labels come in beside the model ([`Given`], read from the same file by [`Given::from_json`]),
//! since the analysis model does not keep them. [`for_export`] adds what one connectivity record per label
//! needs: the objects of a label also share their joint order.

use std::collections::{HashMap, HashSet};

use osab_solver::model::Node;
use osab_solver::{Id, Model};
use serde::Deserialize;

/// Label letter of joints.
pub const JOINT: &str = "J";
/// Label letter of links.
pub const LINK: &str = "L";

/// Joints at the same height within this belong to the same level (the app's `SAME_POINT`).
const SAME_POINT: f64 = 1e-6;

/// One value per joint, frame, link and area, in the model's order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PerKind<T> {
    pub nodes: Vec<T>,
    pub frames: Vec<T>,
    pub links: Vec<T>,
    pub areas: Vec<T>,
}

/// The labels a model file gives its objects (none where it gives none).
pub type Given = PerKind<Option<String>>;

/// An object's label and the index of its story (base first, see [`story_levels`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub label: String,
    pub story: usize,
}

/// Every object's label and story; none for an object one of whose joints is missing.
pub type Labels = PerKind<Option<Placed>>;

impl Given {
    /// No labels given, for every object of the model.
    pub fn none(m: &Model) -> Given {
        PerKind {
            nodes: vec![None; m.nodes.len()],
            frames: vec![None; m.frames.len()],
            links: vec![None; m.links.len()],
            areas: vec![None; m.areas.len()],
        }
    }

    /// The `label` of every joint, frame, link and area of an OSAB model file, in file order (the order the
    /// model reads them in).
    pub fn from_json(text: &str) -> Result<Given, serde_json::Error> {
        #[derive(Deserialize)]
        struct Object {
            #[serde(default)]
            label: Option<String>,
        }
        #[derive(Deserialize)]
        struct File {
            #[serde(default)]
            nodes: Vec<Object>,
            #[serde(default)]
            frames: Vec<Object>,
            #[serde(default)]
            links: Vec<Object>,
            #[serde(default)]
            areas: Vec<Object>,
        }
        let f: File = serde_json::from_str(text)?;
        let take = |v: Vec<Object>| v.into_iter().map(|o| o.label).collect();
        Ok(PerKind {
            nodes: take(f.nodes),
            frames: take(f.frames),
            links: take(f.links),
            areas: take(f.areas),
        })
    }
}

impl Labels {
    /// The labels alone, to give back to [`plan`].
    pub fn given(&self) -> Given {
        let take = |v: &[Option<Placed>]| {
            v.iter()
                .map(|p| p.as_ref().map(|p| p.label.clone()))
                .collect()
        };
        PerKind {
            nodes: take(&self.nodes),
            frames: take(&self.frames),
            links: take(&self.links),
            areas: take(&self.areas),
        }
    }
}

/// The model's story levels, base first: the app's grid stories when it has some, else the model's own.
pub fn story_levels(m: &Model) -> Vec<(Id, f64)> {
    let grid = m
        .gui
        .as_ref()
        .and_then(|g| g.get("grid"))
        .and_then(|g| g.get("stories"))
        .and_then(|s| s.as_array())
        .filter(|s| !s.is_empty());
    let mut levels: Vec<(Id, f64)> = match grid {
        Some(rows) => rows
            .iter()
            .map(|r| {
                let label = r.get("label").and_then(|v| v.as_str()).unwrap_or("");
                let z = r.get("z").and_then(|v| v.as_f64()).unwrap_or(0.0);
                (Id::from(label), z)
            })
            .collect(),
        None => m.stories.iter().map(|s| (s.id.clone(), s.z)).collect(),
    };
    levels.sort_by(|a, b| a.1.total_cmp(&b.1));
    levels
}

/// The story a height belongs to: the lowest level at or above it (0 below the base, the top above the top;
/// 0 in a model without stories).
pub fn story_index_at(levels: &[(Id, f64)], z: f64) -> usize {
    levels
        .iter()
        .position(|l| z <= l.1 + SAME_POINT)
        .unwrap_or(levels.len().saturating_sub(1))
}

/// A coordinate on a 1e-6 grid, rounded half up.
fn grid(v: f64) -> i64 {
    (v * 1e6 + 0.5).floor() as i64
}

/// One joint of a key: X, Y, stories below the object's story, distance to its own level.
type Part = (i64, i64, usize, i64);

/// A joint order and how many objects of a label have it.
type Counted = (Vec<Part>, usize);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    prefix: String,
    parts: Vec<Part>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Nodes,
    Frames,
    Links,
    Areas,
}

struct Item {
    kind: Kind,
    index: usize,
    prefix: String,
    key: Key,
    /// The joints' parts in the object's own order (the order one connectivity record keeps).
    ordered: Vec<Part>,
    story: usize,
    label: Option<String>,
}

/// Column, beam or brace by direction and the model's angle limits (the app's `lineType`).
pub(crate) fn frame_prefix(a: [f64; 3], b: [f64; 3], column: f64, beam_floor: f64) -> &'static str {
    let s = (b[2] - a[2])
        .abs()
        .atan2((b[0] - a[0]).hypot(b[1] - a[1]))
        .to_degrees();
    if 90.0 - s < column - 1e-9 {
        "C"
    } else if s < beam_floor - 1e-9 {
        "B"
    } else {
        "D"
    }
}

/// Floor or wall by slope (the app's `areaPrefix`): the normal of a quadrilateral from its mid-sides, of a
/// triangle from two edges, of other polygons by Newell's sums.
pub(crate) fn area_prefix(p: &[[f64; 3]], beam_floor: f64) -> &'static str {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let mid = |a: [f64; 3], b: [f64; 3]| {
        [
            (a[0] + b[0]) / 2.0,
            (a[1] + b[1]) / 2.0,
            (a[2] + b[2]) / 2.0,
        ]
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let n = match p.len() {
        4 => cross(
            sub(mid(p[1], p[2]), mid(p[0], p[3])),
            sub(mid(p[2], p[3]), mid(p[0], p[1])),
        ),
        3 => cross(sub(p[1], p[0]), sub(p[2], p[0])),
        _ => {
            let mut n = [0.0; 3];
            for k in 0..p.len() {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                n[0] += (a[1] - b[1]) * (a[2] + b[2]);
                n[1] += (a[2] - b[2]) * (a[0] + b[0]);
                n[2] += (a[0] - b[0]) * (a[1] + b[1]);
            }
            n
        }
    };
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let slope = (n[2].abs() / len).min(1.0).acos().to_degrees();
    if slope < beam_floor - 1e-9 {
        "F"
    } else {
        "W"
    }
}

/// `C12` -> (`C`, 12): letters then digits, nothing else.
fn split_label(label: &str) -> Option<(&str, u64)> {
    let digits = label.find(|c: char| c.is_ascii_digit())?;
    let (letters, number) = label.split_at(digits);
    if letters.is_empty() || !letters.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    if !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((letters, number.parse().ok()?))
}

/// The objects with their keys, in model order (joints, frames, links, areas).
fn items(m: &Model, given: &Given) -> Vec<Item> {
    let levels = story_levels(m);
    let at: HashMap<&Id, &Node> = m.nodes.iter().map(|n| (&n.id, n)).collect();
    let story_of = |z: f64| {
        if levels.is_empty() {
            0
        } else {
            story_index_at(&levels, z)
        }
    };
    let level_of = |k: usize| levels.get(k).map_or(0.0, |l| l.1);
    let lim = m.angle_limits();
    let mut items = Vec::new();
    let mut push = |kind: Kind, index: usize, prefix: &str, ids: &[Id], label: Option<&String>| {
        let Some(ns) = ids
            .iter()
            .map(|id| at.get(id).copied())
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let stories: Vec<usize> = ns.iter().map(|n| story_of(n.z)).collect();
        let story = stories.iter().copied().max().unwrap_or(0);
        let ordered: Vec<Part> = ns
            .iter()
            .zip(&stories)
            .map(|(n, &s)| (grid(n.x), grid(n.y), story - s, grid(n.z - level_of(s))))
            .collect();
        let mut parts = ordered.clone();
        parts.sort();
        items.push(Item {
            kind,
            index,
            prefix: prefix.to_string(),
            key: Key {
                prefix: prefix.to_string(),
                parts,
            },
            ordered,
            story,
            label: label.cloned(),
        });
    };
    let xyz = |ids: &[Id]| -> Option<Vec<[f64; 3]>> {
        ids.iter()
            .map(|id| at.get(id).map(|n| [n.x, n.y, n.z]))
            .collect()
    };
    fn label(v: &[Option<String>], i: usize) -> Option<&String> {
        v.get(i).and_then(|l| l.as_ref())
    }
    for (i, n) in m.nodes.iter().enumerate() {
        push(
            Kind::Nodes,
            i,
            JOINT,
            std::slice::from_ref(&n.id),
            label(&given.nodes, i),
        );
    }
    for (i, f) in m.frames.iter().enumerate() {
        if let Some(p) = xyz(&f.nodes) {
            let prefix = frame_prefix(p[0], p[1], lim.column, lim.beam_floor);
            push(Kind::Frames, i, prefix, &f.nodes, label(&given.frames, i));
        }
    }
    for (i, l) in m.links.iter().enumerate() {
        push(Kind::Links, i, LINK, &l.nodes, label(&given.links, i));
    }
    for (i, a) in m.areas.iter().enumerate() {
        if let Some(p) = xyz(&a.nodes) {
            let prefix = area_prefix(&p, lim.beam_floor);
            push(Kind::Areas, i, prefix, &a.nodes, label(&given.areas, i));
        }
    }
    items
}

/// Gives every item its label (the app's `labelPlan`). Lists keep insertion order, so ties fall as in the app.
fn assign(items: &mut [Item]) -> HashMap<String, u64> {
    // 1. Each label in use belongs to the key most of its holders have (the first holder's on a tie).
    let mut holders: Vec<(String, Vec<usize>)> = Vec::new();
    let mut holder_index: HashMap<String, usize> = HashMap::new();
    let mut next: HashMap<String, u64> = HashMap::new(); // letter -> next number
    for (i, it) in items.iter().enumerate() {
        let Some(label) = &it.label else { continue };
        let Some((letters, n)) = split_label(label) else {
            continue;
        };
        if letters != it.prefix {
            continue;
        }
        let k = *holder_index.entry(label.clone()).or_insert_with(|| {
            holders.push((label.clone(), Vec::new()));
            holders.len() - 1
        });
        holders[k].1.push(i);
        let e = next.entry(letters.to_string()).or_insert(1);
        *e = (*e).max(n + 1);
    }
    let mut owned: HashMap<Key, Vec<(String, usize)>> = HashMap::new(); // key -> its labels and counts
    for (label, hs) in &holders {
        let mut count: Vec<(&Key, usize)> = Vec::new();
        for &h in hs {
            match count.iter_mut().find(|(k, _)| **k == items[h].key) {
                Some(c) => c.1 += 1,
                None => count.push((&items[h].key, 1)),
            }
        }
        let mut owner = 0;
        for (k, c) in count.iter().enumerate() {
            if c.1 > count[owner].1 {
                owner = k;
            }
        }
        let (key, c) = count[owner];
        owned
            .entry(key.clone())
            .or_default()
            .push((label.clone(), c));
    }
    // A key with several labels uses the one most objects have first (the lowest number on a tie).
    let number = |l: &str| split_label(l).map_or(0, |(_, n)| n);
    for list in owned.values_mut() {
        list.sort_by(|a, b| b.1.cmp(&a.1).then(number(&a.0).cmp(&number(&b.0))));
    }
    // 2. In model order, every object takes its key's first label free on its story, or the next number of
    // its letter.
    let mut taken: HashSet<(String, usize)> = HashSet::new();
    for it in items.iter_mut() {
        let list = owned.entry(it.key.clone()).or_default();
        let free = list
            .iter()
            .find(|(l, _)| !taken.contains(&(l.clone(), it.story)))
            .map(|(l, _)| l.clone());
        let label = free.unwrap_or_else(|| {
            let n = next.entry(it.prefix.clone()).or_insert(1);
            let l = format!("{}{}", it.prefix, n);
            *n += 1;
            list.push((l.clone(), 0));
            l
        });
        taken.insert((label.clone(), it.story));
        it.label = Some(label);
    }
    next
}

fn collect(m: &Model, items: &[Item]) -> Labels {
    let mut out = PerKind {
        nodes: vec![None; m.nodes.len()],
        frames: vec![None; m.frames.len()],
        links: vec![None; m.links.len()],
        areas: vec![None; m.areas.len()],
    };
    for it in items {
        let slot = match it.kind {
            Kind::Nodes => &mut out.nodes,
            Kind::Frames => &mut out.frames,
            Kind::Links => &mut out.links,
            Kind::Areas => &mut out.areas,
        };
        slot[it.index] = it.label.clone().map(|label| Placed {
            label,
            story: it.story,
        });
    }
    out
}

/// Every object's label by the rule, keeping the given ones where the rule allows (the app's `withLabels`).
pub fn plan(m: &Model, given: &Given) -> Labels {
    let mut items = items(m, given);
    assign(&mut items);
    collect(m, &items)
}

/// Labels for the export: the rule's, then, since one connectivity record per label fixes the joint order for
/// every story, the objects of a label whose joints come in another order (a beam drawn B-A under one drawn
/// A-B, a floor with its corners from another one) get the next number of their letter, so no object is
/// written turned round. The order most of the label's objects have (the first object's on a tie) keeps the
/// label. Returns the labels and one note per object relabelled.
pub fn for_export(m: &Model, given: &Given) -> (Labels, Vec<String>) {
    let mut items = items(m, given);
    let mut next = assign(&mut items);
    let mut notes = Vec::new();
    // Per label: its orders with their counts, in the order first met.
    let mut orders: Vec<(String, Vec<Counted>)> = Vec::new();
    for it in &items {
        let label = it.label.clone().unwrap_or_default();
        let k = match orders.iter().position(|(l, _)| *l == label) {
            Some(k) => k,
            None => {
                orders.push((label, Vec::new()));
                orders.len() - 1
            }
        };
        match orders[k].1.iter_mut().find(|(o, _)| *o == it.ordered) {
            Some(c) => c.1 += 1,
            None => orders[k].1.push((it.ordered.clone(), 1)),
        }
    }
    // Per (label, order) that does not keep the label: its new label.
    let mut renamed: HashMap<(String, Vec<Part>), String> = HashMap::new();
    for (label, list) in &orders {
        if list.len() < 2 {
            continue;
        }
        let mut keep = 0;
        for (k, c) in list.iter().enumerate() {
            if c.1 > list[keep].1 {
                keep = k;
            }
        }
        for (k, (order, _)) in list.iter().enumerate() {
            if k == keep {
                continue;
            }
            let prefix = split_label(label).map_or("", |(l, _)| l).to_string();
            let n = next.entry(prefix.clone()).or_insert(1);
            renamed.insert((label.clone(), order.clone()), format!("{prefix}{n}"));
            *n += 1;
        }
    }
    let name = |m: &Model, it: &Item| -> String {
        match it.kind {
            Kind::Nodes => format!("joint {}", m.nodes[it.index].id),
            Kind::Frames => format!("frame {}", m.frames[it.index].id),
            Kind::Links => format!("link {}", m.links[it.index].id),
            Kind::Areas => format!("area {}", m.areas[it.index].id),
        }
    };
    for it in items.iter_mut() {
        let label = it.label.clone().unwrap_or_default();
        if let Some(new) = renamed.get(&(label.clone(), it.ordered.clone())) {
            notes.push(format!(
                "{}: label {label} written as {new} (its joints come in another order than the other objects of {label})",
                name(m, it)
            ));
            it.label = Some(new.clone());
        }
    }
    (collect(m, &items), notes)
}
