use crate::model::{length, FrameLoad, Id, Model, Node};
use std::collections::HashMap;

impl Model {
    /// Frame loads that start before or end past their frame by no more than the joining distance (rounding
    /// in a converted model) cut to the frame, and a note naming them; larger overruns are left for the check
    /// to refuse.
    pub fn with_fitted_frame_loads(&self) -> (std::borrow::Cow<'_, Model>, Option<String>) {
        let nodes: HashMap<&Id, &Node> = self.nodes.iter().map(|n| (&n.id, n)).collect();
        let lengths: HashMap<&Id, f64> = self
            .frames
            .iter()
            .filter_map(|f| {
                Some((
                    &f.id,
                    length(nodes.get(&f.nodes[0])?, nodes.get(&f.nodes[1])?),
                ))
            })
            .collect();
        let join = self.units.frame_join();
        // The load's range cut to the frame, when it lies past the frame by more than rounding but no more
        // than `join`.
        let fit = |l: &FrameLoad| -> Option<FrameLoad> {
            let len = *lengths.get(l.frame())?;
            let tol = 1e-9 * len;
            let clip = |x: f64| -> Option<f64> {
                if x < -tol && x >= -join {
                    Some(0.0)
                } else if x > len + tol && x <= len + join {
                    Some(len)
                } else {
                    None
                }
            };
            let mut l2 = l.clone();
            let changed = match &mut l2 {
                FrameLoad::Uniform { from, to, .. } | FrameLoad::Trapezoidal { from, to, .. } => {
                    let mut c = false;
                    for v in [from, to].into_iter().flatten() {
                        if let Some(x) = clip(*v) {
                            *v = x;
                            c = true;
                        }
                    }
                    c
                }
                FrameLoad::Point { at, .. } => match clip(*at) {
                    Some(x) => {
                        *at = x;
                        true
                    }
                    None => false,
                },
            };
            changed.then_some(l2)
        };
        let any = self
            .load_cases
            .iter()
            .flat_map(|c| &c.frame_loads)
            .chain(self.load_patterns.iter().flat_map(|p| &p.frame_loads))
            .any(|l| fit(l).is_some());
        if !any {
            return (std::borrow::Cow::Borrowed(self), None);
        }
        let mut m = self.clone();
        let mut cut: Vec<String> = Vec::new();
        // A load lying wholly past the frame's end (both ends cut to the same point) has no length left: dropped.
        let no_length = |l: &FrameLoad| match l {
            FrameLoad::Uniform { from, to, .. } | FrameLoad::Trapezoidal { from, to, .. } => {
                matches!((from, to), (Some(a), Some(b)) if a >= b)
            }
            FrameLoad::Point { .. } => false,
        };
        let mut fit_all = |loads: &mut Vec<FrameLoad>, owner: &Id| {
            let mut kept = Vec::with_capacity(loads.len());
            for l in loads.drain(..) {
                match fit(&l) {
                    Some(l2) => {
                        cut.push(format!("{} ({owner})", l.frame()));
                        if !no_length(&l2) {
                            kept.push(l2);
                        }
                    }
                    None => kept.push(l),
                }
            }
            *loads = kept;
        };
        for c in &mut m.load_cases {
            fit_all(&mut c.frame_loads, &c.id.clone());
        }
        for p in &mut m.load_patterns {
            fit_all(&mut p.frame_loads, &p.id.clone());
        }
        cut.sort();
        cut.dedup();
        let note = format!(
            "Frame loads ending past their frame by no more than the joining distance (rounding) cut at the frame's end: {}",
            cut.join(", ")
        );
        (std::borrow::Cow::Owned(m), Some(note))
    }
}
