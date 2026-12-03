//! Member loads split into loads in a frame element's local directions.

use crate::axes::{self, Axes};
use crate::elements::LocalLoad;
use crate::model::{FrameLoad, LoadDir};

/// Splits a member load into local-direction loads of the axes the element is analysed in (`axes`;
/// a load along local 2 or 3 follows the frame's own axes `geo`), its distances times `s` (the element's
/// length `l` over the drawn frame's, see [`Elem::load_scale`]). Also returns the load's direction as a
/// global unit vector (the load is that vector times its value).
pub(crate) fn resolve(
    ml: &FrameLoad,
    geo: &Axes,
    axes: &Axes,
    l: f64,
    s: f64,
) -> ([f64; 3], Vec<LocalLoad>) {
    let dir = match ml {
        FrameLoad::Uniform { dir, .. }
        | FrameLoad::Trapezoidal { dir, .. }
        | FrameLoad::Point { dir, .. } => *dir,
    };
    let global = match dir {
        LoadDir::X => [1.0, 0.0, 0.0],
        LoadDir::Y => [0.0, 1.0, 0.0],
        LoadDir::Z => [0.0, 0.0, 1.0],
        LoadDir::L1 => geo[0],
        LoadDir::L2 => geo[1],
        LoadDir::L3 => geo[2],
    };
    let local = axes::to_local(axes, global);
    let mut out = Vec::new();
    for (d, &v) in local.iter().enumerate() {
        if v.abs() <= 1e-14 {
            continue;
        }
        out.push(match ml {
            FrameLoad::Uniform { w, from, to, .. } => LocalLoad::uniform(
                d,
                v * w,
                from.map_or(0.0, |x| x * s),
                to.map_or(l, |x| x * s),
            ),
            FrameLoad::Trapezoidal {
                w1, w2, from, to, ..
            } => LocalLoad::Distributed {
                dir: d,
                w1: v * w1,
                w2: v * w2,
                from: from.map_or(0.0, |x| x * s),
                to: to.map_or(l, |x| x * s),
            },
            FrameLoad::Point { p, at, .. } => LocalLoad::Point {
                dir: d,
                p: v * p,
                at: at * s,
            },
        });
    }
    (global, out)
}
