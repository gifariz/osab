use crate::model::{coords, EndOffsets, Frame, FrameKind, Id, Model, Node};
use std::collections::HashMap;

impl Model {
    /// End length offsets of every frame (in `frames` order), at its first and second joint as given:
    /// given lengths, or automatic ones (docs/phases/PHASE4_PLAN.md, probe findings 2a):
    /// - a beam end where a column ends from below (the column's upper end): (t3/2) cos^2 a + (t2/2) sin^2 a
    ///   of that column (the largest of several), a = angle between the beam and the column's local 2 axis;
    /// - a column's upper end: the largest, over the beams there, of the beam's depth t3 x
    ///   max(cos^2 a, sin^2 a); a column's lower end: 0;
    /// - braces, trusses, null frames and everything else: 0 (slabs and walls never count).
    ///
    /// Columns and beams follow the model's angle limits (object types).
    pub fn end_offsets(&self) -> Vec<[f64; 2]> {
        let nodes: HashMap<&Id, &Node> = self.nodes.iter().map(|n| (&n.id, n)).collect();
        let lim = self.angle_limits();
        let sec = |f: &Frame| self.section(&f.section);
        let dims = |f: &Frame| {
            sec(f).map_or((0.0, 0.0), |s| {
                (s.depth.unwrap_or(0.0), s.width.unwrap_or(0.0))
            })
        };
        // Kind, lower and upper joint, horizontal direction of each frame.
        #[derive(PartialEq)]
        enum Kind {
            Column,
            Beam,
            Other,
        }
        let info: Vec<(Kind, usize, [f64; 2])> = self
            .frames
            .iter()
            .map(|f| {
                let (a, b) = (coords(nodes[&f.nodes[0]]), coords(nodes[&f.nodes[1]]));
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let h = (d[0] * d[0] + d[1] * d[1]).sqrt();
                let tilt = d[2].abs().atan2(h).to_degrees(); // from horizontal
                let kind = if f.is_null() || f.kind == FrameKind::Truss {
                    Kind::Other
                } else if 90.0 - tilt <= lim.column + 1e-9 {
                    Kind::Column
                } else if tilt <= lim.beam_floor + 1e-9 {
                    Kind::Beam
                } else {
                    Kind::Other
                };
                let upper = if d[2] >= 0.0 { 1 } else { 0 };
                let dir = if h > 0.0 {
                    [d[0] / h, d[1] / h]
                } else {
                    [0.0, 0.0]
                };
                (kind, upper, dir)
            })
            .collect();
        // cos^2 of the angle between a horizontal direction and a column's local 2 axis.
        let cos2 = |dir: [f64; 2], col: &Frame| {
            let a = col.angle.to_radians();
            let c = dir[0] * a.cos() + dir[1] * a.sin();
            (c * c).min(1.0)
        };
        fn ends_at(f: &Frame, end: usize) -> &Id {
            &f.nodes[end]
        }
        // Columns by their upper joint and beams by their joints, in frame order.
        let mut columns_below: HashMap<&Id, Vec<usize>> = HashMap::new();
        let mut beams_at: HashMap<&Id, Vec<usize>> = HashMap::new();
        for (i, (f, (kind, up, _))) in self.frames.iter().zip(&info).enumerate() {
            match kind {
                Kind::Column => columns_below.entry(ends_at(f, *up)).or_default().push(i),
                Kind::Beam => {
                    for (k, n) in f.nodes.iter().enumerate() {
                        if !f.nodes[..k].contains(n) {
                            beams_at.entry(n).or_default().push(i);
                        }
                    }
                }
                Kind::Other => {}
            }
        }
        self.frames
            .iter()
            .zip(&info)
            .map(|(f, (kind, upper, dir))| {
                let lengths = match f.end_offsets {
                    None => return [0.0, 0.0],
                    Some(EndOffsets::Lengths { i, j }) => return [i, j],
                    Some(EndOffsets::Auto(_)) => [0usize, 1],
                };
                lengths.map(|end| {
                    let joint = ends_at(f, end);
                    match kind {
                        Kind::Beam => {
                            // Pointing from this end into the beam.
                            let d = if end == 0 { *dir } else { [-dir[0], -dir[1]] };
                            columns_below
                                .get(joint)
                                .into_iter()
                                .flatten()
                                .map(|&c| (&self.frames[c], info[c].1))
                                .map(|(c, up)| {
                                    let (t3, t2) = if self
                                        .section(&c.section)
                                        .is_some_and(|s| s.nonprismatic.is_some())
                                    {
                                        self.section_dims_at(c, up)
                                    } else {
                                        dims(c)
                                    };
                                    let k = cos2(d, c);
                                    t3 / 2.0 * k + t2 / 2.0 * (1.0 - k)
                                })
                                .fold(0.0, f64::max)
                        }
                        Kind::Column if end == *upper => beams_at
                            .get(joint)
                            .into_iter()
                            .flatten()
                            .map(|&b| (&self.frames[b], &info[b].2))
                            .map(|(b, bd)| {
                                let k = cos2(*bd, f);
                                dims(b).0 * k.max(1.0 - k)
                            })
                            .fold(0.0, f64::max),
                        _ => 0.0,
                    }
                })
            })
            .collect()
    }
}
