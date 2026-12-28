//! Output stations: where each frame's results are reported (docs/SOURCES.md, "Output stations").
//!
//! A frame object's stations lie on its clear length (between its end length offsets, both clear ends
//! included), divided equally by the object's [`OutputStations`]:
//! - a number of stations: once for the whole object; two rows are added at each point load on the frame (of
//!   any load case, so every case and combination has the same rows: just before and just after the load)
//!   and at each cut the mesh step made inside the clear length (the end of the piece before it and the
//!   start of the piece after it); a regular station closer than the merging distance to such a point is that
//!   point's two rows;
//! - a largest spacing: on each analysis piece's own clear part, restarted at each point load inside it:
//!   every stretch from a piece's clear end or a point load to the next one is divided into
//!   n = max(1, ceil((length - 1 mm) / spacing)) equal parts, its ends included (so a cut and a point load
//!   have two rows each); a piece wholly inside an end offset has none.
//!
//! Every case, combination, spectrum and history case of a run takes these stations, so a combination's rows
//! are its parts' rows, duplicates included.
//!
//! A frame with no output stations of its own: `Model::default_output_stations`.

use std::collections::HashMap;

use crate::axes::Axes;
use crate::elements::{LocalLoad, Side};
use crate::loads::frames::resolve;
use crate::model::{FrameLoad, Id, OutputStations};
use crate::structure::Structure;

/// What the layout of one frame element needs: its length, its end length offsets and the positions of
/// the point loads inside it (from its end i).
pub(crate) struct Piece {
    pub(crate) length: f64,
    pub(crate) offsets: [f64; 2],
    pub(crate) points: Vec<f64>,
}

/// The stations of every frame element of a prepared model (one per frame, in the model's order), each
/// `(x, side)` from the element's end i, in order: a piece of a split object takes the part of the object's
/// stations that lies on it. `geometry`: each frame element's two local axes systems and length, for its
/// point loads.
pub(crate) fn layouts(structure: &Structure) -> Vec<Vec<(f64, Side)>> {
    let model = structure.model;
    let nodes = &structure.node_index;
    let offsets = &structure.offsets;
    let geometry: Vec<(Axes, Axes, f64, f64)> = structure
        .frames
        .iter()
        .map(|e| (e.geo, e.axes, e.props.l, e.load_scale()))
        .collect();
    let index: HashMap<&Id, usize> = model
        .frames
        .iter()
        .enumerate()
        .map(|(i, f)| (&f.id, i))
        .collect();
    // The point loads of every load case and of every history case's own loads, on each frame element.
    let mut points: Vec<Vec<f64>> = vec![Vec::new(); model.frames.len()];
    let history = model
        .history_cases
        .iter()
        .flat_map(|h| &h.loads)
        .filter_map(|l| l.loads.as_deref());
    let extra_stage_loads = model
        .station_cases
        .iter()
        .flat_map(|c| c.stages())
        .flat_map(|s| &s.loads)
        .filter_map(|l| l.applied.as_deref())
        .map(|a| &a.loads);
    for c in model
        .load_cases
        .iter()
        .chain(&model.station_cases)
        .chain(model.stage_loads().map(|a| &a.loads))
        .chain(extra_stage_loads)
        .chain(history)
    {
        for ml in &c.frame_loads {
            if !matches!(ml, FrameLoad::Point { .. }) {
                continue;
            }
            let Some(&e) = index.get(ml.frame()) else {
                continue;
            };
            let (geo, axes, l, scale) = &geometry[e];
            for ld in resolve(ml, geo, axes, *l, *scale).1 {
                if let LocalLoad::Point { at, .. } = ld {
                    points[e].push(at);
                }
            }
        }
    }
    // The objects: a split frame's pieces (the mesh step lists them from the object's end i), else each
    // frame alone.
    let mut objects: Vec<Vec<usize>> = Vec::new();
    let mut of: HashMap<&Id, usize> = HashMap::new();
    for (i, f) in model.frames.iter().enumerate() {
        match &f.object {
            Some(o) => match of.get(o) {
                Some(&k) => objects[k].push(i),
                None => {
                    of.insert(o, objects.len());
                    objects.push(vec![i]);
                }
            },
            None => objects.push(vec![i]),
        }
    }
    let mut out: Vec<Vec<(f64, Side)>> = vec![Vec::new(); model.frames.len()];
    let mut points = points.into_iter().map(Some).collect::<Vec<_>>();
    for pieces in objects {
        let first = &model.frames[pieces[0]];
        let last = &model.frames[pieces[pieces.len() - 1]];
        let node = |id: &Id| &model.nodes[nodes[id]];
        let setting = first.output_stations.unwrap_or_else(|| {
            model.default_output_stations(node(&first.nodes[0]), node(&last.nodes[1]))
        });
        let parts: Vec<Piece> = pieces
            .iter()
            .map(|&e| Piece {
                length: geometry[e].2,
                offsets: offsets[e],
                points: points[e].take().unwrap_or_default(),
            })
            .collect();
        let allowance = 0.001 / model.units.metres();
        for (e, at) in pieces.iter().zip(object_layout(setting, &parts, allowance)) {
            out[*e] = at;
        }
    }
    out
}

/// The stations of a largest spacing `s` on each piece alone: its clear part, restarted at each point load
/// inside it, each stretch divided into max(1, ceil((length - allowance) / s)) equal parts, ends included.
fn spaced_layout(s: f64, pieces: &[Piece], allowance: f64) -> Vec<Vec<(f64, Side)>> {
    pieces
        .iter()
        .map(|p| {
            let (a, b) = (p.offsets[0], p.length - p.offsets[1]);
            let tol = 1e-9 * p.length.max(1.0);
            if b - a <= tol {
                return Vec::new();
            }
            let mut ends: Vec<f64> = p
                .points
                .iter()
                .copied()
                .filter(|&x| x > a + tol && x < b - tol)
                .collect();
            ends.sort_by(f64::total_cmp);
            ends.dedup_by(|x, y| (*x - *y).abs() <= tol);
            ends.insert(0, a);
            ends.push(b);
            let mut at = Vec::new();
            for w in ends.windows(2) {
                let (from, to) = (w[0], w[1]);
                let n = (((to - from - allowance) / s).ceil().max(1.0)) as usize;
                at.push((from, Side::Right));
                for i in 1..n {
                    at.push((from + (to - from) * i as f64 / n as f64, Side::Left));
                }
                at.push((to, Side::Left));
            }
            at
        })
        .collect()
}

/// The stations of one object (its pieces from end i, one piece when it is not split), per piece;
/// `allowance`: 1 mm in the model's length unit (a largest spacing's stretches).
pub(crate) fn object_layout(
    setting: OutputStations,
    pieces: &[Piece],
    allowance: f64,
) -> Vec<Vec<(f64, Side)>> {
    if let OutputStations::MaxSpacing(s) = setting {
        return spaced_layout(s, pieces, allowance);
    }
    // Where each piece starts along the object.
    let mut starts = Vec::with_capacity(pieces.len());
    let mut total = 0.0;
    for p in pieces {
        starts.push(total);
        total += p.length;
    }
    let tol = 1e-9 * total.max(1.0);
    // The object's clear length: a piece's offset at end i lies in the object's offset at end i (the mesh
    // step gives each piece the part of the object's offsets on it), and likewise at end j.
    let a = pieces
        .iter()
        .zip(&starts)
        .filter(|(p, _)| p.offsets[0] > 0.0)
        .map(|(p, s)| s + p.offsets[0])
        .fold(0.0, f64::max);
    let b = pieces
        .iter()
        .zip(&starts)
        .filter(|(p, _)| p.offsets[1] > 0.0)
        .map(|(p, s)| s + p.length - p.offsets[1])
        .fold(total, f64::min);
    let inside = |x: f64| x > a + tol && x < b - tol;
    // The points with two rows: the cuts and the point loads inside the clear length, each once.
    let mut twice: Vec<f64> = starts[1..].iter().copied().filter(|&x| inside(x)).collect();
    for (p, s) in pieces.iter().zip(&starts) {
        twice.extend(p.points.iter().map(|x| s + x).filter(|&x| inside(x)));
    }
    twice.sort_by(f64::total_cmp);
    twice.dedup_by(|x, y| (*x - *y).abs() <= tol);
    let regular: Vec<f64> = if b - a > tol {
        setting.stations(a, b)
    } else {
        vec![a]
    };
    let mut out: Vec<Vec<(f64, Side)>> = vec![Vec::new(); pieces.len()];
    let n = pieces.len();
    // The piece holding x: the first that ends after it (x at a cut: the piece after the cut).
    let piece_of = |x: f64| {
        (0..n)
            .find(|&k| x < starts[k] + pieces[k].length - tol)
            .unwrap_or(n - 1)
    };
    for x in regular {
        if twice.iter().any(|p| (p - x).abs() <= tol) {
            continue;
        }
        let k = piece_of(x);
        let side = if x <= a + tol {
            Side::Right
        } else {
            Side::Left
        };
        out[k].push(((x - starts[k]).clamp(0.0, pieces[k].length), side));
    }
    for x in twice {
        match starts[1..].iter().position(|s| (s - x).abs() <= tol) {
            // A cut: the end of the piece before it and the start of the piece after it.
            Some(c) => {
                out[c].push((pieces[c].length, Side::Left));
                out[c + 1].push((0.0, Side::Right));
            }
            None => {
                let k = piece_of(x);
                let at = x - starts[k];
                out[k].push((at, Side::Left));
                out[k].push((at, Side::Right));
            }
        }
    }
    for at in &mut out {
        at.sort_by(|p, q| {
            p.0.total_cmp(&q.0)
                .then((p.1 == Side::Right).cmp(&(q.1 == Side::Right)))
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MM: f64 = 0.001;

    fn xs(at: &[(f64, Side)]) -> Vec<f64> {
        at.iter().map(|p| (p.0 * 1e9).round() / 1e9).collect()
    }

    fn piece(length: f64, offsets: [f64; 2], points: Vec<f64>) -> Piece {
        Piece {
            length,
            offsets,
            points,
        }
    }

    // A minimum number divides the clear length.
    #[test]
    fn a_minimum_number_divides_the_clear_length() {
        let at = object_layout(
            OutputStations::MinNumber(4),
            &[piece(6.0, [0.7, 1.1], vec![])],
            MM,
        );
        assert_eq!(xs(&at[0]), vec![0.7, 2.1, 3.5, 4.9]);
        assert_eq!(at[0][0].1, Side::Right);
        assert_eq!(at[0][3].1, Side::Left);
    }

    #[test]
    fn a_point_load_has_two_rows_also_on_a_regular_station() {
        let at = object_layout(
            OutputStations::MinNumber(3),
            &[piece(8.0, [0.0; 2], vec![2.1])],
            MM,
        );
        assert_eq!(xs(&at[0]), vec![0.0, 2.1, 2.1, 4.0, 8.0]);
        assert_eq!((at[0][1].1, at[0][2].1), (Side::Left, Side::Right));
        let at = object_layout(
            OutputStations::MinNumber(3),
            &[piece(8.0, [0.0; 2], vec![4.0])],
            MM,
        );
        assert_eq!(xs(&at[0]), vec![0.0, 4.0, 4.0, 8.0]);
    }

    #[test]
    fn a_split_object_has_one_grid_and_two_rows_at_each_cut() {
        // 8 m, minimum 4, cut at 1.9 and 5.1 m.
        let at = object_layout(
            OutputStations::MinNumber(4),
            &[
                piece(1.9, [0.0; 2], vec![]),
                piece(3.2, [0.0; 2], vec![]),
                piece(2.9, [0.0; 2], vec![]),
            ],
            MM,
        );
        let r = |x: f64| (x * 1e9).round() / 1e9;
        assert_eq!(xs(&at[0]), vec![0.0, 1.9]);
        assert_eq!(xs(&at[1]), vec![0.0, r(8.0 / 3.0 - 1.9), 3.2]);
        assert_eq!(xs(&at[2]), vec![0.0, r(16.0 / 3.0 - 5.1), 2.9]);
        assert_eq!((at[0][1].1, at[1][0].1), (Side::Left, Side::Right));
    }

    #[test]
    fn a_beam_spacing_and_the_clear_ends() {
        // 8 m with 0.25 m offsets at most 0.5 m apart: 15 parts, 16 stations.
        let at = object_layout(
            OutputStations::MaxSpacing(0.5),
            &[piece(8.0, [0.25, 0.25], vec![])],
            MM,
        );
        assert_eq!(at[0].len(), 16);
        assert_eq!(xs(&at[0])[..2], [0.25, 0.75]);
        // A cut inside the offset at end i adds no rows: the clear length starts on the second piece.
        let at = object_layout(
            OutputStations::MinNumber(3),
            &[
                piece(0.2, [0.2, 0.0], vec![]),
                piece(7.8, [0.05, 0.0], vec![]),
            ],
            MM,
        );
        assert!(at[0].is_empty());
        assert_eq!(xs(&at[1]), vec![0.05, 3.925, 7.8]);
    }

    // A largest spacing on each piece alone, restarted at a point load; 1 mm allowance.
    #[test]
    fn a_spacing_goes_by_piece_and_restarts_at_point_loads() {
        let at = object_layout(
            OutputStations::MaxSpacing(0.5),
            &[
                piece(1.0, [0.0; 2], vec![]),
                piece(1.35, [0.0; 2], vec![]),
                piece(1.75, [0.0; 2], vec![0.65]),
                piece(1.9, [0.0; 2], vec![]),
            ],
            MM,
        );
        let counts: Vec<usize> = at.iter().map(Vec::len).collect();
        assert_eq!(counts, [3, 4, 3 + 4, 5]);
        assert_eq!(xs(&at[2])[2..4], [0.65, 0.65]);
        assert_eq!((at[2][2].1, at[2][3].1), (Side::Left, Side::Right));
        // 1.0001 and 1.0009 m stretches keep two parts, 2.009 m takes five.
        let n = |l: f64| {
            object_layout(
                OutputStations::MaxSpacing(0.5),
                &[piece(l, [0.0; 2], vec![])],
                MM,
            )[0]
            .len()
                - 1
        };
        assert_eq!((n(1.0001), n(1.0009), n(2.009)), (2, 2, 5));
        // A piece wholly inside the offset at end i has no rows.
        let at = object_layout(
            OutputStations::MaxSpacing(0.5),
            &[
                piece(0.2, [0.2, 0.0], vec![]),
                piece(0.8, [0.05, 0.0], vec![]),
            ],
            MM,
        );
        assert!(at[0].is_empty());
        assert_eq!(xs(&at[1]), vec![0.05, 0.425, 0.8]);
    }
}
