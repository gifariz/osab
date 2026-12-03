//! Frame results turned from the principal axes back to the frame's local axes.

use crate::axes::{self, Axes};
use crate::combine::STATIONS;
use crate::elements::LocalLoad;
use crate::elements::{self, Side};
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
    /// Frames: forces and displacements at stations (at `layout` when given, else equally spaced and both
    /// sides of their point loads), in the frame's axes.
    pub(super) fn frame_results(
        &self,
        f: &Forces,
        layout: Option<&[Vec<(f64, Side)>]>,
    ) -> Vec<ElementResults> {
        let structure = self.structure;
        let _time = timing::Span::new("recovery: frames");
        structure
            .frames
            .iter()
            .zip(&f.frames)
            .enumerate()
            .map(|(i, (el, (base, _)))| {
                let mut er = base.clone();
                match layout {
                    Some(at) => er.set_stations(&at[i]),
                    None => er.make_stations(STATIONS),
                }
                let xs: Vec<f64> = er.stations.iter().map(|s| s.x).collect();
                let disp = elements::local_displacements(
                    &el.props,
                    &er.end_displacements,
                    &er.end_forces,
                    &er.loads,
                    &er.hinges,
                    &xs,
                );
                for (s, d) in er.stations.iter_mut().zip(disp) {
                    [s.ux, s.uy, s.uz] = axes::to_global(&el.axes, d);
                }
                if el.turn != 0.0 {
                    to_frame_axes(&mut er, &el.geo, el.turn);
                }
                er
            })
            .collect()
    }
}
