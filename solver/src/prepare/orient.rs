use crate::model::draw_order_reversed;
use crate::model::{
    coords, length, EndOffsets, FrameLoad, Id, LinkKind, LoadDir, Model, Node, NonprismaticPart,
};
use std::collections::HashMap;

impl Model {
    /// Applies the end-order rule (see [`draw_order_reversed`]) to every frame and link. A reversed
    /// frame keeps the same physical meaning: `angle` changes sign and frame loads are mirrored
    /// (distances measured from the new end i, local 1 and 3 directions negated, since those axes flip).
    /// Returns the model as analysed and the ids of the frames that were reversed.
    pub fn oriented(&self) -> (Model, Vec<Id>) {
        let nodes: HashMap<&Id, &Node> = self.nodes.iter().map(|n| (&n.id, n)).collect();
        let mut m = self.clone();
        let mut reversed = Vec::new();
        // Original length of each reversed frame, for mirroring load positions.
        let mut lengths: HashMap<Id, f64> = HashMap::new();
        for e in &mut m.frames {
            let (Some(a), Some(b)) = (nodes.get(&e.nodes[0]), nodes.get(&e.nodes[1])) else {
                continue;
            };
            if draw_order_reversed(a, b) {
                e.nodes.swap(0, 1);
                e.angle = -e.angle;
                e.releases = e.releases.swapped();
                for h in &mut e.hinges {
                    h.at = 1.0 - h.at;
                }
                if let Some(EndOffsets::Lengths { i, j }) = e.end_offsets {
                    e.end_offsets = Some(EndOffsets::Lengths { i: j, j: i });
                }
                if let Some(ins) = &mut e.insertion {
                    *ins = ins.reversed();
                }
                // A nonprismatic frame's variation stays where it was: its part runs backwards.
                if self
                    .section(&e.section)
                    .is_some_and(|s| s.nonprismatic.is_some())
                {
                    let p = e.nonprismatic_part.unwrap_or(NonprismaticPart {
                        from: 0.0,
                        to: 1.0,
                        length: 0.0,
                    });
                    e.nonprismatic_part = Some(NonprismaticPart {
                        from: p.to,
                        to: p.from,
                        length: p.length,
                    });
                }
                reversed.push(e.id.clone());
                lengths.insert(e.id.clone(), length(a, b));
            }
        }
        // A rigid link carries no loads or angle, so reversing it changes nothing but which end is i. A
        // linear link keeps the ends as drawn (its local axes, angle and dj2, dj3 depend on them).
        for l in m.links.iter_mut().filter(|l| l.kind == LinkKind::Rigid) {
            if let (Some(a), Some(b)) = (nodes.get(&l.nodes[0]), nodes.get(&l.nodes[1])) {
                if draw_order_reversed(a, b) {
                    l.nodes.swap(0, 1);
                }
            }
        }
        // Areas start at their first lowest corner. The direction is kept, so the local
        // axes, loads and results mean the same.
        for a in &mut m.areas {
            let pts: Option<Vec<[f64; 3]>> = a
                .nodes
                .iter()
                .map(|id| nodes.get(id).map(|n| coords(n)))
                .collect();
            if let Some(pts) = pts {
                let first = crate::area::first_corner(&pts);
                a.nodes.rotate_left(first);
            }
        }
        let (plain, stages) = Model::split_cases(&mut m.load_cases);
        // The patterns' loads too: an analysis has them in its cases by now, an export writes them as they are.
        let sets = (plain.into_iter().chain(stages).map(|c| &mut c.frame_loads))
            .chain(m.load_patterns.iter_mut().map(|p| &mut p.frame_loads));
        for loads in sets {
            for ml in loads {
                let Some(&len) = lengths.get(ml.frame()) else {
                    continue;
                };
                let flip = |dir: LoadDir, v: f64| match dir {
                    LoadDir::L1 | LoadDir::L3 => -v,
                    _ => v,
                };
                match ml {
                    FrameLoad::Uniform {
                        dir, w, from, to, ..
                    } => {
                        *w = flip(*dir, *w);
                        let (a, b) = (from.unwrap_or(0.0), to.unwrap_or(len));
                        if from.is_some() || to.is_some() {
                            *from = Some(len - b);
                            *to = Some(len - a);
                        }
                    }
                    FrameLoad::Trapezoidal {
                        dir,
                        w1,
                        w2,
                        from,
                        to,
                        ..
                    } => {
                        let (v1, v2) = (flip(*dir, *w2), flip(*dir, *w1));
                        (*w1, *w2) = (v1, v2);
                        let (a, b) = (from.unwrap_or(0.0), to.unwrap_or(len));
                        if from.is_some() || to.is_some() {
                            *from = Some(len - b);
                            *to = Some(len - a);
                        }
                    }
                    FrameLoad::Point { dir, p, at, .. } => {
                        *p = flip(*dir, *p);
                        *at = len - *at;
                    }
                }
            }
        }
        (m, reversed)
    }
}
