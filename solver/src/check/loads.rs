use super::{bad, Index};
use crate::model::{length, Area, Frame, FrameKind, FrameLoad, LoadCase, Model, Node};
use crate::Error;

impl Model {
    pub(super) fn check_loads(
        &self,
        areas: &Index<'_, Area>,
        nodes: &Index<'_, Node>,
        frames: &Index<'_, Frame>,
    ) -> Result<(), Error> {
        let sets: Vec<(String, std::borrow::Cow<LoadCase>)> = self
            .load_cases
            .iter()
            .map(|c| (format!("load case {}", c.id), std::borrow::Cow::Borrowed(c)))
            .chain(self.load_patterns.iter().map(|p| {
                (
                    format!("load pattern {}", p.id),
                    std::borrow::Cow::Owned(p.as_case()),
                )
            }))
            .chain(
                self.mass_source
                    .iter()
                    .chain(&self.mass_sources)
                    .flat_map(|s| &s.loads)
                    .chain(self.p_delta.iter().flat_map(|p| &p.loads))
                    .filter_map(|l| l.loads.as_deref())
                    .map(|c| {
                        (
                            format!("load pattern {}", c.id),
                            std::borrow::Cow::Borrowed(c),
                        )
                    }),
            )
            .collect();
        for (what, c) in &sets {
            for l in &c.wind_loads {
                if !self.stories.iter().any(|s| s.id == l.story) {
                    return bad(format!(
                        "{what}: user wind load at unknown story {} (user wind loads need the model's stories)",
                        l.story
                    ));
                }
                if !self.diaphragms.iter().any(|d| d.id == l.diaphragm) {
                    return bad(format!(
                        "{what}: user wind load on unknown diaphragm {}",
                        l.diaphragm
                    ));
                }
                if ![l.fx, l.fy, l.mz, l.x, l.y].iter().all(|v| v.is_finite()) {
                    return bad(format!(
                        "{what}: user wind load at {} {} must be numbers",
                        l.story, l.diaphragm
                    ));
                }
            }
            for l in &c.area_loads {
                if !areas.contains_key(&l.area) {
                    return bad(format!("{what}: unknown area {}", l.area));
                }
                if !l.q.is_finite() {
                    return bad(format!("{what}: load on area {} must be a number", l.area));
                }
            }
            for l in &c.node_loads {
                if !nodes.contains_key(&l.node) {
                    return bad(format!("{what}: unknown node {}", l.node));
                }
                if !l.as_array().iter().all(|v| v.is_finite()) {
                    return bad(format!("{what}: load on node {} must be numbers", l.node));
                }
            }
            for l in &c.frame_loads {
                let Some(e) = frames.get(l.frame()) else {
                    return bad(format!("{what}: unknown frame {}", l.frame()));
                };
                if e.kind == FrameKind::Truss {
                    return bad(format!(
                        "{what}: frame loads on truss {} are not supported yet",
                        e.id
                    ));
                }
                let len = length(nodes[&e.nodes[0]], nodes[&e.nodes[1]]);
                let value = match l {
                    FrameLoad::Uniform { w, .. } => *w,
                    FrameLoad::Trapezoidal { w1, w2, .. } => w1 + w2,
                    FrameLoad::Point { p, .. } => *p,
                };
                if !value.is_finite() {
                    return bad(format!("{what}: load on frame {} must be a number", e.id));
                }
                let tol = 1e-9 * len;
                let ok = |x: f64| x >= -tol && x <= len + tol;
                match l {
                    FrameLoad::Uniform { from, to, .. }
                    | FrameLoad::Trapezoidal { from, to, .. } => {
                        let (a, b) = (from.unwrap_or(0.0), to.unwrap_or(len));
                        if !(ok(a) && ok(b) && a < b) {
                            return bad(format!(
                                "{what}: distributed load on frame {} needs 0 <= from < to <= length ({len})", e.id
                            ));
                        }
                    }
                    FrameLoad::Point { at, .. } => {
                        if !ok(*at) {
                            return bad(format!(
                                "{what}: point load on frame {} must be within 0..{len}",
                                e.id
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
