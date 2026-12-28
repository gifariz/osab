//! Results of the analysis model, told in objects: a split frame's pieces become one frame result again
//! (stations along the whole frame, the pieces kept for queries), shell elements name their area.

use std::collections::{HashMap, HashSet};

use osab_solver::elements::Side;
use osab_solver::model::{Frame, Id};
use osab_solver::numerics::resources::Resources;
use osab_solver::results::{CaseResults, ElementResults, Meshed, Results, Station};

/// One frame result from its pieces; `offsets` are the object's end length offsets: its stations cover the
/// clear length between them, though a piece's own offset may stop short of the object's (a hinge on it).
fn merge(id: &Id, pieces: Vec<ElementResults>, offsets: [f64; 2]) -> ElementResults {
    let first = &pieces[0];
    let last = &pieces[pieces.len() - 1];
    let mut end_forces = [0.0; 12];
    end_forces[..6].copy_from_slice(&first.end_forces[..6]);
    end_forces[6..].copy_from_slice(&last.end_forces[6..]);
    let mut end_displacements = [0.0; 12];
    end_displacements[..6].copy_from_slice(&first.end_displacements[..6]);
    end_displacements[6..].copy_from_slice(&last.end_displacements[6..]);
    let mut all = Vec::new();
    let mut offset = 0.0;
    for p in &pieces {
        all.extend(p.stations.iter().map(|s| {
            let mut s = *s;
            s.x += offset;
            s
        }));
        offset += p.length;
    }
    let tol = 1e-9 * offset.max(1.0);
    let (a, b) = (offsets[0], offset - offsets[1]);
    let stations = all
        .iter()
        .filter(|s| s.x >= a - tol && s.x <= b + tol)
        .copied()
        .collect();
    let mut r = ElementResults {
        element: id.clone(),
        nodes: [first.nodes[0].clone(), last.nodes[1].clone()],
        length: offset,
        offsets,
        axes: first.axes,
        stations,
        end_forces,
        loads: Vec::new(),
        end_displacements,
        hinges: osab_solver::elements::frame::Hinges {
            jumps: [first.hinges.jumps[0], last.hinges.jumps[1]],
            ..Default::default()
        },
        pdelta: None,
        enveloped: first.enveloped,
        pieces,
    };
    // A clear-length end inside a piece's flexible part (past a hinge) has no station of its own: forces
    // there, the displacement between the stations around it.
    if !r.enveloped {
        for (x, side) in [(a, Side::Right), (b, Side::Left)] {
            if r.stations.iter().any(|s| (s.x - x).abs() <= tol) {
                continue;
            }
            let lo = all.iter().rev().find(|s| s.x < x);
            let hi = all.iter().find(|s| s.x > x);
            let (Some(lo), Some(hi)) = (lo, hi) else {
                continue;
            };
            let t = (x - lo.x) / (hi.x - lo.x);
            let f = r.forces_at_side(x, side);
            let s = Station {
                x,
                P: f[0],
                V2: f[1],
                V3: f[2],
                T: f[3],
                M2: f[4],
                M3: f[5],
                ux: lo.ux + t * (hi.ux - lo.ux),
                uy: lo.uy + t * (hi.uy - lo.uy),
                uz: lo.uz + t * (hi.uz - lo.uz),
            };
            let at = r.stations.partition_point(|q| q.x < x);
            r.stations.insert(at, s);
        }
    }
    r
}

/// Where one object frame's results come from, by place in the analysis model's frames.
#[derive(Clone)]
enum Source {
    /// Not split: its own analysis frame.
    Whole(usize),
    /// Split: its pieces from end i.
    Pieces(Vec<usize>),
    /// No analysis frame of that id.
    None,
}

/// Tells one case's results in objects (`frames`: the object model's frames, their order kept).
pub struct Objects<'a> {
    m: &'a Meshed,
    frames: &'a [Frame],
    pieces: HashMap<&'a Id, &'a Vec<Id>>,
    /// Each object frame's analysis frames, worked out once for every case.
    sources: Vec<Source>,
    /// The parent area of each analysis shell, by its place among the analysis model's areas.
    parents: Vec<Option<&'a Id>>,
    resources: Resources,
}

impl<'a> Objects<'a> {
    /// `resources`: the threads the frames' pieces are put together on (the results do not depend on them).
    pub fn new(m: &'a Meshed, frames: &'a [Frame], resources: Resources) -> Self {
        let pieces: HashMap<&'a Id, &'a Vec<Id>> = m.pieces.iter().map(|(f, p)| (f, p)).collect();
        let at: HashMap<&Id, usize> = m
            .model
            .frames
            .iter()
            .enumerate()
            .map(|(i, f)| (&f.id, i))
            .collect();
        let sources = frames
            .iter()
            .map(|f| match pieces.get(&f.id) {
                Some(ids) => match ids.iter().map(|id| at.get(id).copied()).collect() {
                    Some(places) => Source::Pieces(places),
                    None => Source::None,
                },
                None => at.get(&f.id).map_or(Source::None, |&i| Source::Whole(i)),
            })
            .collect();
        let parents = m.model.areas.iter().map(|a| m.parent.get(&a.id)).collect();
        Objects {
            m,
            frames,
            pieces,
            sources,
            parents,
            resources,
        }
    }

    /// Owned copy of the ID maps used by [`Objects::case`], for streaming callbacks that need `'static`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn to_owned_map(&self) -> OwnedObjects {
        OwnedObjects {
            model_areas: self.m.model.areas.iter().map(|a| a.id.clone()).collect(),
            model_frames: self.m.model.frames.iter().map(|f| f.id.clone()).collect(),
            parent: self.m.parent.clone(),
            pieces: self
                .pieces
                .iter()
                .map(|(&k, &v)| (k.clone(), v.clone()))
                .collect(),
            offsets: self.m.offsets.clone(),
            frame_ids: self.frames.iter().map(|f| f.id.clone()).collect(),
            sources: self.sources.clone(),
            parents: self.parents.iter().map(|p| p.cloned()).collect(),
            resources: self.resources,
        }
    }

    pub fn case(&self, c: &mut CaseResults) {
        // The shells in the analysis model's order (as the solver makes them): their parents by place.
        let model = &self.m.model;
        if c.shells.len() == model.areas.len()
            && c.shells
                .iter()
                .zip(&model.areas)
                .all(|(s, a)| s.element == a.id)
        {
            for (s, p) in c.shells.iter_mut().zip(&self.parents) {
                if let Some(p) = p {
                    s.area = (*p).clone();
                }
            }
        } else {
            for s in &mut c.shells {
                if let Some(p) = self.m.parent.get(&s.element) {
                    s.area = p.clone();
                }
            }
        }
        if c.frames.len() == model.frames.len()
            && c.frames
                .iter()
                .zip(&model.frames)
                .all(|(e, f)| e.element == f.id)
        {
            self.frames_by_place(c);
        } else {
            self.frames_by_id(c);
        }
    }

    /// The object frames of a case whose frames are the analysis model's, in its order: each split frame's
    /// pieces put together on the threads, in the object frames' order.
    fn frames_by_place(&self, c: &mut CaseResults) {
        let mut slots: Vec<Option<ElementResults>> = c.frames.drain(..).map(Some).collect();
        // Most jobs keep a frame as it is: a box for each would cost an allocation per frame and case.
        #[allow(clippy::large_enum_variant)]
        enum Job<'b> {
            Keep(ElementResults),
            Merge(&'b Id, Vec<ElementResults>),
        }
        let mut jobs = Vec::new();
        for (f, source) in self.frames.iter().zip(&self.sources) {
            match source {
                Source::Whole(i) => {
                    if let Some(e) = slots[*i].take() {
                        jobs.push(Job::Keep(e));
                    }
                }
                Source::Pieces(places) => {
                    let parts: Vec<ElementResults> =
                        places.iter().filter_map(|&i| slots[i].take()).collect();
                    if parts.len() == places.len() {
                        jobs.push(Job::Merge(&f.id, parts));
                    }
                }
                Source::None => {}
            }
        }
        c.frames = self.resources.map_owned(jobs, |job| match job {
            Job::Keep(e) => e,
            Job::Merge(id, parts) => merge(id, parts, self.m.offsets[id]),
        });
    }

    /// The object frames of any case, its frames found by id.
    fn frames_by_id(&self, c: &mut CaseResults) {
        let mut by_id: HashMap<Id, ElementResults> =
            c.frames.drain(..).map(|e| (e.element.clone(), e)).collect();
        for f in self.frames {
            match self.pieces.get(&f.id) {
                Some(ids) => {
                    let parts: Vec<ElementResults> =
                        ids.iter().filter_map(|id| by_id.remove(id)).collect();
                    if parts.len() == ids.len() {
                        c.frames.push(merge(&f.id, parts, self.m.offsets[&f.id]));
                    }
                }
                None => {
                    if let Some(e) = by_id.remove(&f.id) {
                        c.frames.push(e);
                    }
                }
            }
        }
    }
}

/// Owned counterpart of [`Objects`] for streaming direct-history callbacks.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct OwnedObjects {
    model_areas: Vec<Id>,
    model_frames: Vec<Id>,
    parent: HashMap<Id, Id>,
    pieces: HashMap<Id, Vec<Id>>,
    offsets: HashMap<Id, [f64; 2]>,
    frame_ids: Vec<Id>,
    sources: Vec<Source>,
    parents: Vec<Option<Id>>,
    resources: Resources,
}

#[cfg(not(target_arch = "wasm32"))]
impl OwnedObjects {
    pub(crate) fn case(&self, c: &mut CaseResults) {
        if c.shells.len() == self.model_areas.len()
            && c.shells
                .iter()
                .zip(&self.model_areas)
                .all(|(s, a)| s.element == *a)
        {
            for (s, p) in c.shells.iter_mut().zip(&self.parents) {
                if let Some(p) = p {
                    s.area = p.clone();
                }
            }
        } else {
            for s in &mut c.shells {
                if let Some(p) = self.parent.get(&s.element) {
                    s.area = p.clone();
                }
            }
        }
        if c.frames.len() == self.model_frames.len()
            && c.frames
                .iter()
                .zip(&self.model_frames)
                .all(|(e, f)| e.element == *f)
        {
            let mut slots: Vec<Option<ElementResults>> = c.frames.drain(..).map(Some).collect();
            #[allow(clippy::large_enum_variant)]
            enum Job<'b> {
                Keep(ElementResults),
                Merge(&'b Id, Vec<ElementResults>),
            }
            let mut jobs = Vec::new();
            for (id, source) in self.frame_ids.iter().zip(&self.sources) {
                match source {
                    Source::Whole(i) => {
                        if let Some(e) = slots[*i].take() {
                            jobs.push(Job::Keep(e));
                        }
                    }
                    Source::Pieces(places) => {
                        let parts: Vec<ElementResults> =
                            places.iter().filter_map(|&i| slots[i].take()).collect();
                        if parts.len() == places.len() {
                            jobs.push(Job::Merge(id, parts));
                        }
                    }
                    Source::None => {}
                }
            }
            c.frames = self.resources.map_owned(jobs, |job| match job {
                Job::Keep(e) => e,
                Job::Merge(id, parts) => merge(id, parts, self.offsets[id]),
            });
        } else {
            let mut by_id: HashMap<Id, ElementResults> =
                c.frames.drain(..).map(|e| (e.element.clone(), e)).collect();
            for id in &self.frame_ids {
                match self.pieces.get(id) {
                    Some(ids) => {
                        let parts: Vec<ElementResults> =
                            ids.iter().filter_map(|pid| by_id.remove(pid)).collect();
                        if parts.len() == ids.len() {
                            c.frames.push(merge(id, parts, self.offsets[id]));
                        }
                    }
                    None => {
                        if let Some(e) = by_id.remove(id) {
                            c.frames.push(e);
                        }
                    }
                }
            }
        }
    }
}

/// The rest of the results told in objects: the mesh step's notes and the mesh.
pub fn finish(m: &Meshed, mut r: Results) -> Results {
    let mut notes = m.notes.clone();
    // Joints left out of the mesh are held where they are (reported with no displacement); the
    // solver's automatic restraints need no note for them.
    const AUTO: &str = "Restrained automatically (no element gives these DOFs stiffness): ";
    if !m.left_out.is_empty() {
        let out: HashSet<&str> = m.left_out.iter().map(|id| id.0.as_str()).collect();
        r.notes.retain_mut(|n| {
            let Some(list) = n.strip_prefix(AUTO) else {
                return true;
            };
            let kept: Vec<String> = list
                .split(", ")
                .filter(|e| e.rsplit_once(':').is_none_or(|(id, _)| !out.contains(id)))
                .map(str::to_string)
                .collect();
            *n = format!("{AUTO}{}", kept.join(", "));
            !kept.is_empty()
        });
    }
    notes.append(&mut r.notes);
    r.notes = notes;
    let info = &m.info;
    if !(info.joints.is_empty()
        && info.shells.is_empty()
        && info.frames.is_empty()
        && info.edge_constraints.is_empty())
    {
        r.mesh = Some(info.clone());
    }
    r
}
