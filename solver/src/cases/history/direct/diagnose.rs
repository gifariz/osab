use super::*;

/// Checks whether the shortest mode with at least 1 % of the mass gets fewer than 10 substeps per
/// period at the case's maximum substep size.
pub(super) fn check_period_substeps(
    modal: Option<&ModalResults>,
    h_max: f64,
    what: &str,
    notes: &mut Vec<String>,
) {
    let Some(modal) = modal else {
        return;
    };
    let shortest = modal
        .modes
        .iter()
        .filter(|md| {
            !md.static_mode
                && md.period > 0.0
                && (md.mass_ratio[0] >= 0.01
                    || md.mass_ratio[1] >= 0.01
                    || md.mass_ratio[2] >= 0.01)
        })
        .min_by(|a, b| a.period.total_cmp(&b.period));
    if let Some(md) = shortest {
        let per_period = md.period / h_max;
        if per_period < 10.0 {
            notes.push(format!(
                "Warning: {what}: mode {} (period {:.4} s, >= 1 % mass) gets {per_period:.1} substeps per period \
                 at max substep {h_max} s (fewer than 10)",
                md.mode, md.period
            ));
        }
    }
}

/// The run log's block at a direct history's end, after its summary line: the time by part against
/// the case's whole time, the factorizations by reason, the memory by kind; the times also as phases of
/// `--timing`'s report.
pub(super) fn case_end_block(
    structure: &Structure<'_>,
    times: &HistoryTimes,
    whole: f64,
    reasons: &FactorReasons,
    memory: &MemoryByKind,
) {
    structure.log.line(|| format!("  {}", times.line(whole)));
    structure
        .log
        .line(|| format!("  factorizations by reason: {}", reasons.list()));
    structure.log.line(|| format!("  {}", memory.line()));
    times.record_phases(whole);
}

/// The most components a failed attempt's block in the run log names.
pub(super) const WHY_FAILED: usize = 5;

/// The largest of the forces `f` weighted by `scale` (as `trial` weighs the unbalance): its value and
/// equation (None without equations).
pub(super) fn largest(f: &[f64], scale: &[f64]) -> Option<(f64, usize)> {
    f.iter()
        .zip(scale)
        .enumerate()
        .max_by(|a, b| (a.1 .0 * a.1 .1).abs().total_cmp(&(b.1 .0 * b.1 .1).abs()))
        .map(|(e, (&x, _))| (x, e))
}

/// The fiber wall of area `a` (a shell's or a simplified wall's).
pub(super) fn fiber_wall<'s>(
    structure: &'s Structure<'_>,
    a: usize,
) -> Option<&'s crate::structure::fibers::FiberWall> {
    structure
        .shells
        .iter()
        .filter(|e| e.area == a)
        .find_map(|e| e.fibers.as_deref())
        .or_else(|| {
            structure
                .simplified_walls
                .iter()
                .filter(|e| e.area == a)
                .find_map(|e| e.fibers.as_deref())
        })
}
impl<'a> NonlinearDirect<'a> {
    /// After a failed attempt, when the log takes progress lines (`start_set`: the committed branches, kept
    /// only then): why it failed, in `attempt.why`. The components that changed branch in the attempt
    /// (their branch at the last iterate differs from the committed one), the five with the largest
    /// unbalance first, each by name with its deformation and its branch before and after; then the largest
    /// damping force beside the largest restoring force at the last iterate, each at its joint and direction.
    pub(super) fn why_failed(
        &mut self,
        state: &NonlinearState,
        du_step: &[f64],
        last: &NonlinearTrial,
        start_set: Option<&[u32]>,
        r: &[f64],
    ) {
        let Some(start_set) = start_set else {
            return;
        };
        let structure = self.structure;
        let mut lines = Vec::new();
        if let Some(laws) = self.laws {
            let w = self.weight;
            let u_star: Vec<f64> = state
                .u
                .iter()
                .zip(du_step)
                .map(|(u, d)| u + w * d)
                .collect();
            let u_full = scatter_displacements(structure, &u_star, self.n_nodes);
            let mut changed: Vec<(f64, usize)> = laws
                .components
                .iter()
                .enumerate()
                .filter(|&(i, _)| last.set.get(i) != start_set.get(i))
                .map(|(i, c)| (self.component_unbalance(c, r), i))
                .collect();
            let count = changed.len();
            changed.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            changed.truncate(WHY_FAILED);
            lines.push(if count == 0 {
                "  why: no component changed branch in the attempt".to_string()
            } else {
                format!(
                    "  why: {count} component(s) changed branch in the attempt; the largest unbalance at \
                     its last iterate:"
                )
            });
            for (unbalance, i) in changed {
                let d = laws.components[i]
                    .deformations(&u_full, state.kept.free[i])
                    .own;
                lines.push(format!(
                    "    {}: unbalance {unbalance:.3e}, deformation {d:.6e}{}, branch {} -> {}",
                    self.component_name(i),
                    self.fiber_strain(i, d),
                    start_set[i],
                    last.set[i]
                ));
            }
        }
        if let (Some((fd, ed)), Some((fr, er))) = (
            largest(&last.f_damp, &self.eq_scale),
            largest(&last.f_restore, &self.eq_scale),
        ) {
            lines.push(format!(
                "    at the last iterate: the largest damping force {fd:.3e} at {}, the largest restoring \
                 force {fr:.3e} at {}",
                crate::cases::conditioning::equation_name(structure, ed),
                crate::cases::conditioning::equation_name(structure, er)
            ));
        }
        self.attempt.why = lines;
    }

    /// A component's unbalance: the norm of the residual `r` at its equations (those its row reaches, through
    /// the ties), weighted as `trial` weighs them.
    pub(super) fn component_unbalance(
        &self,
        c: &crate::structure::laws::Component,
        r: &[f64],
    ) -> f64 {
        let blk = c.block(1.0, &self.structure.ties);
        let size = blk.size();
        let mut sq = 0.0f64;
        for a in 0..size {
            if blk.k[a * size + a] == 0.0 {
                continue;
            }
            if let Some(e) = self.structure.map.eq[blk.dof(a)] {
                let x = self.eq_scale[e] * r[e];
                sq += x * x;
            }
        }
        sq.sqrt()
    }

    /// Component `i` by name: a wall's fiber with its material and position, a link or a frame hinge's link
    /// with its direction, a joint's spring with its direction.
    pub(super) fn component_name(&self, i: usize) -> String {
        let structure = self.structure;
        let model = structure.model;
        let Some(laws) = self.laws else {
            return format!("component {i}");
        };
        let c = &laws.components[i];
        match c.owner {
            Owner::Fiber(a) => {
                let j = c.direction;
                match fiber_wall(structure, a).and_then(|w| w.rows.get(j)) {
                    Some(row) => format!(
                        "wall {}, {} fiber {} at x = {:.4}",
                        model.areas[a].id,
                        if row.steel { "steel" } else { "concrete" },
                        j + 1,
                        row.x
                    ),
                    None => format!("wall {} fiber {}", model.areas[a].id, j + 1),
                }
            }
            Owner::Link(li) => {
                let link = &model.links[structure.linear_links[li].index];
                let kind = if link.id.0.starts_with("~hinge") {
                    "hinge"
                } else {
                    "link"
                };
                format!("{kind} {} {}", link.id, LINK_DIRECTIONS[c.direction])
            }
            Owner::FiberLink(li) => {
                let link = &model.links[structure.linear_links[li].index];
                let j = c.direction;
                match structure
                    .fiber_links
                    .iter()
                    .find(|fl| fl.link == li)
                    .and_then(|fl| fl.rows.get(j))
                {
                    Some(row) => format!(
                        "hinge {}, {} fiber {} at ({:.4}, {:.4})",
                        link.id,
                        if row.steel { "steel" } else { "concrete" },
                        j + 1,
                        row.y,
                        row.z
                    ),
                    None => format!("hinge {} fiber {}", link.id, j + 1),
                }
            }
            Owner::Joint(n, _) => {
                let direction = match c.b.as_slice() {
                    [(dof, _)] => format!(" {}", crate::model::DOF_NAMES[dof % NDF]),
                    _ => String::new(),
                };
                format!("joint {}{direction}", model.nodes[n].id)
            }
        }
    }

    /// A fiber's strain at deformation `d`, as ", strain ..." (nothing for the other components).
    pub(super) fn fiber_strain(&self, i: usize, d: f64) -> String {
        let Some(c) = self.laws.map(|l| &l.components[i]) else {
            return String::new();
        };
        match c.owner {
            Owner::Fiber(a) => fiber_wall(self.structure, a)
                .map_or_else(String::new, |w| format!(", strain {:.6e}", d / w.height)),
            Owner::FiberLink(li) => self
                .structure
                .fiber_links
                .iter()
                .find(|fl| fl.link == li)
                .map_or_else(String::new, |fl| format!(", strain {:.6e}", d / fl.length)),
            _ => String::new(),
        }
    }

    /// The progress line of the substep attempt that just ended: the case, the time reached (or tried),
    /// h, the constant-stiffness and Newton iterations, the attempt's evaluations by kind and factorizations
    /// by reason, the halvings so far, the last relative unbalance, and for a failed attempt its reason.
    pub(super) fn substep_line(&self, what: &str, t: f64, h: f64, failed: Option<&str>) -> String {
        let a = &self.attempt;
        let e = self.substep_evaluations.get();
        let end = match failed {
            None => String::new(),
            Some(reason) => format!("; failed: {reason}"),
        };
        format!(
            "{what}: t {t:>11.6} s, h {h:.3e} s, {:<8} iterations {} + {:>2}, evaluations {:>3} (Newton {}, \
             kink {}, halved {}), factorizations {}, halvings {}, unbalance {:.3e}{end}",
            if failed.is_none() {
                "accepted"
            } else {
                "failed"
            },
            a.constant,
            a.iterations - a.constant,
            e.total(),
            e.newton,
            e.kink,
            e.halving,
            a.factorizations.list(),
            self.halvings,
            a.unbalance
        )
    }
}
