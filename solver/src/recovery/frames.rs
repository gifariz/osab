//! Frame results turned from the principal axes back to the frame's local axes.

use crate::axes::{self, Axes};
use crate::elements;
use crate::elements::LocalLoad;
use crate::recovery::Forces;
use crate::results::ElementResults;
use crate::timing;

/// A member analysed in its principal axes (turned by `turn` from the frame's local axes `geo`): its
/// end forces, displacements, loads and station forces in the frame's local axes.
pub(crate) fn to_frame_axes(er: &mut ElementResults, geo: &Axes, turn: f64) {
    let (s, c) = turn.sin_cos();
    if let Some(p) = &mut er.pdelta {
        p.turn = turn;
    }
    let back = |a: f64, b: f64| (c * a - s * b, s * a + c * b);
    for v in [&mut er.end_forces, &mut er.end_displacements] {
        for k in [1, 4, 7, 10] {
            (v[k], v[k + 1]) = back(v[k], v[k + 1]);
        }
    }
    for st in &mut er.stations {
        (st.V2, st.V3) = back(st.V2, st.V3);
        // M2 is the moment vector's local-2 part with the sign changed (it compresses the +3 face).
        (st.M2, st.M3) = (c * st.M2 + s * st.M3, -s * st.M2 + c * st.M3);
    }
    // A load along principal 2 (dir 1) or 3 (dir 2) has parts along local 2 and 3.
    let parts = |dir: usize| -> Vec<(usize, f64)> {
        match dir {
            1 => vec![(1, c), (2, s)],
            2 => vec![(1, -s), (2, c)],
            d => vec![(d, 1.0)],
        }
    };
    er.loads = er
        .loads
        .iter()
        .flat_map(|ld| {
            let dir = match ld {
                LocalLoad::Point { dir, .. } | LocalLoad::Distributed { dir, .. } => *dir,
            };
            parts(dir)
                .into_iter()
                .filter(|(_, f)| f.abs() > 1e-15)
                .map(|(d, f)| match *ld {
                    LocalLoad::Point { p, at, .. } => LocalLoad::Point {
                        dir: d,
                        p: f * p,
                        at,
                    },
                    LocalLoad::Distributed {
                        w1, w2, from, to, ..
                    } => LocalLoad::Distributed {
                        dir: d,
                        w1: f * w1,
                        w2: f * w2,
                        from,
                        to,
                    },
                })
                .collect::<Vec<_>>()
        })
        .collect();
    er.axes = *geo;
}

impl super::Recover<'_> {
    /// The movement without force of frame `i` in a stage, at the places `xs` along it, in its axes: the curve through
    /// its ends including the accumulated strain from loads along it. None where there is none.
    fn free_shape(&self, i: usize, xs: &[f64]) -> Option<Vec<[f64; 3]>> {
        let (view, base) = self.stage?;
        if !view.frame_present(i) {
            return None;
        }
        let el = &view.frames(base)[i];
        let b = view.frame_block_index(i);
        let free = view.element_free(b, &el.nodes, base.block(b))?;
        let curve = view.parts[b]
            .as_ref()?
            .time
            .as_ref()
            .and_then(|t| t.curve.as_deref());
        let fixed = curve.map_or(&[0.; 12], |c| &c.fixed);
        let loads = curve.map_or(&[][..], |c| c.loads.as_slice());
        let (end, ul, hinges) = el.end_forces_at(free.try_into().ok()?, fixed, loads);
        Some(elements::local_displacements(
            &el.props, &ul, &end, loads, &hinges, xs,
        ))
    }

    /// Frames: forces and displacements at their output stations (`crate::recovery::stations`), in the
    /// frame's axes.
    pub(super) fn frame_results(&self, f: &Forces) -> Vec<ElementResults> {
        #[cfg(test)]
        super::history::count_kind();
        let _time = timing::Span::new("recovery: frames");
        // Each frame alone, on the run's threads, in the frames' order.
        let at: Vec<usize> = (0..self.frames.len().min(f.frames.len())).collect();
        let frames = self.frames;
        let drawn_frames = &self.structure.frames;
        let large = self.large.is_some();
        let stations = &self.structure.stations;
        self.resources
            .map_in_blocks(&at, crate::parallel::BLOCK, |&i| {
                let (el, (base, _)) = (&frames[i], &f.frames[i]);
                let mut er = base.clone();
                er.set_stations(&stations[i]);
                let xs: Vec<f64> = er.stations.iter().map(|s| s.x).collect();
                let mut disp = elements::local_displacements(
                    &el.props,
                    &er.end_displacements,
                    &er.end_forces,
                    &er.loads,
                    &er.hinges,
                    &xs,
                );
                // What the member moved without force (its shape when a stage changed its section) shows too: its
                // ends stay at its joints.
                if let Some(free) = self.free_shape(i, &xs) {
                    for (d, f) in disp.iter_mut().zip(free) {
                        *d = axes::add(*d, f);
                    }
                }
                if large {
                    let drawn = &drawn_frames[i];
                    for (s, d) in er.stations.iter_mut().zip(disp) {
                        let now = axes::add(
                            el.start,
                            axes::to_global(&el.axes, [s.x + d[0], d[1], d[2]]),
                        );
                        let start = axes::add(drawn.start, axes::scale(drawn.axes[0], s.x));
                        [s.ux, s.uy, s.uz] = axes::sub(now, start);
                    }
                    if el.turn != 0.0 {
                        to_frame_axes(&mut er, &drawn.geo, el.turn);
                    }
                } else {
                    for (s, d) in er.stations.iter_mut().zip(disp) {
                        [s.ux, s.uy, s.uz] = axes::to_global(&el.axes, d);
                    }
                    if el.turn != 0.0 {
                        to_frame_axes(&mut er, &el.geo, el.turn);
                    }
                }
                er
            })
    }
}
