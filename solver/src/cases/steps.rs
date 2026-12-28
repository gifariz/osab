//! Nonlinear static cases solved step by step, event to event: a case
//! with steps (displacement control, saved steps) and any case with a multilinear elastic law.
//!
//! With elastic laws the structure is linear while every component stays on its segment, so a step is solved
//! exactly on the tangent of the present set: from the step's start, the bordered solve (the unbalance and the
//! reference load on the same factor) gives the move that brings the step's control to its goal; the first
//! component to reach the end of its segment cuts the step there (an **event**), crosses into the next segment,
//! and the tangent is made again. The path is followed as it is, falling segments included, without a jump to
//! another branch of a curve.
//!
//! - **Load control:** the level goes up by `1 / min_steps` a step to 1.
//! - **Displacement control:** the monitored displacement goes by its share of the way to the target a step; the
//!   level is the unknown. The target is the monitored displacement's change from the case's start (a continued
//!   case ends at its start's value plus the target).
//! - **Conjugate control:** the conjugate displacement (sum(P u) / sum|P| over the reference load's
//!   translational components) goes on a step; the case ends when the monitored displacement reaches the
//!   target, the last step done again under monitored control to the target exactly.
//!
//! Where the control cannot go on (a component at the end of its segment going back and forth between two
//! segments: a peak of the load under load control, a fold of the monitored displacement under displacement
//! control) the case stops at that point, keeping the steps it reached, with the reason.
//!
//! A displacement-controlled fiber section can redistribute at such a turn. For fiber-only laws we
//! retry the step from the last committed state with a nonnegative predictor tangent. The actual
//! descending forces and the original equilibrium tolerance still govern acceptance.
//!
//! A case with its own P-Delta is no longer linear within a set: a step whose end is not in balance at round-off
//! is corrected by Newton steps under the same control; a step that finds no balance is halved.
//!
//! Laws with memory: every accepted step and every event commits their memory (a step halved or
//! corrected leaves it as it was); a component's events are the ends of the piece it is on ahead of its memory
//! in the way it moves, so a turn from a yielding branch is an event of no length. With `events` off a step is
//! not cut: it goes from its start tangent to its goal, then Newton steps under the same control.
//!
//! With the run log's progress lines on, each accepted step and each null step writes a line as it ends:
//! the level (and the monitored displacement), the step size, its Newton
//! iterations and factorizations, the null steps so far, the last relative unbalance.

use super::nonlinear_static::{size_of, Static, POLICY};
use crate::model::StaticStopKind;
use crate::nonlinear::{Factors, Response};
use crate::structure::laws::{Law, Laws, Set};

/// What a step moves.
pub(crate) enum Driver {
    /// The load level.
    Load,
    /// The monitored displacement: (joint DOF, factor) terms of every joint DOF's displacement.
    Displacement,
    /// The conjugate displacement, its coefficients on the equations.
    Conjugate(Vec<f64>),
}

/// A plane section reaches its extreme on one of the two outer strips.
/// Store both rows so a reversal can transfer control to the other edge.
pub(crate) struct FiberEdge {
    pub(crate) other: Vec<(usize, f64)>,
    pub(crate) compression: bool,
}
impl FiberEdge {
    fn extreme(&self, [a, b]: [f64; 2]) -> f64 {
        if self.compression {
            a.min(b).min(0.)
        } else {
            a.max(b).max(0.)
        }
    }
}

/// Iteration limits for static steps without events: up to `constant` iterations
/// reusing the step's start factor, then up to `newton` full Newton iterations, with the stall
/// rule giving up an attempt after `stall` consecutive iterations without a new lowest relative
/// unbalance.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StepIterations {
    pub(crate) constant: usize,
    pub(crate) newton: usize,
    pub(crate) stall: usize,
}

impl StepIterations {
    /// Defaults when `load_cases[].nonlinear.iterations` is missing: stall rule on
    /// (`stall` 4, `newton` 40), constant-stiffness iterations off (`constant` 0) unless asked.
    pub(crate) fn from_model(it: Option<&crate::model::Iterations>) -> Self {
        let count = |v: Option<i64>, default: usize| {
            v.and_then(|n| usize::try_from(n).ok()).unwrap_or(default)
        };
        Self {
            constant: count(it.and_then(|i| i.constant), DEFAULT_CONSTANT),
            newton: count(it.and_then(|i| i.newton), DEFAULT_NEWTON),
            stall: count(it.and_then(|i| i.stall), DEFAULT_STALL),
        }
    }
}

/// A case's steps: what moves, the monitored displacement and its target, the saving.
pub(crate) struct Plan {
    pub(crate) driver: Driver,
    pub(crate) fiber_edge: Option<FiberEdge>,
    /// The monitored displacement's terms on every joint DOF (none under load control).
    pub(crate) monitored: Vec<(usize, f64)>,
    /// The monitored displacement's target: its change from the case's start (load control: none).
    pub(crate) target: Option<f64>,
    pub(crate) min_steps: usize,
    pub(crate) max_steps: usize,
    pub(crate) positive_only: bool,
    /// Whether steps are cut at events, and the most steps the case takes.
    pub(crate) events: bool,
    pub(crate) most_steps: usize,
    /// Iteration limits for steps without events (part C2).
    pub(crate) iterations: StepIterations,
    /// The case as the progress lines name it ("case PUSH").
    pub(crate) case: String,
}

/// A step reached: every joint DOF's displacement, the level, the monitored displacement (the level under
/// load control).
#[derive(Clone)]
pub(crate) struct Reached {
    /// Position on the path before any steps were dropped.
    pub(crate) path_step: usize,
    pub(crate) u: Vec<f64>,
    pub(crate) level: f64,
    pub(crate) monitored: f64,
    /// What results show of the laws with memory there (by component; empty without them).
    pub(crate) components: Vec<Option<crate::structure::laws::ComponentState>>,
    /// Committed joint rotation matrices (empty unless large displacements).
    pub(crate) rotations: Vec<crate::geometry::turns::Mat3>,
}

/// A case solved step by step.
pub(crate) struct Path {
    /// The saved steps, the start first.
    pub(crate) saved: Vec<Reached>,
    /// The first largest absolute load level, with its sign and original step.
    pub(crate) peak: (usize, f64),
    pub(crate) replaced: bool,
    /// Why the case stopped before its end; None when it reached it.
    pub(crate) stopped: Option<String>,
    /// Steps taken (events included), null steps, stall give-ups, factorizations.
    pub(crate) steps: usize,
    pub(crate) nulls: usize,
    pub(crate) stalls: usize,
    pub(crate) factorizations: usize,
    /// For the progress lines only: the Newton iterations of the corrections, the last relative unbalance.
    pub(crate) iterations: usize,
    pub(crate) unbalance: f64,
    /// The largest relative unbalance a step was accepted at above round-off (own P-Delta), if any.
    pub(crate) accepted: Option<f64>,
}

/// Null steps (attempts that found no balance) at most over a case, and halvings of one step in a row.
const MOST_NULLS: usize = 50;
const MOST_HALVINGS: usize = 10;
/// Newton steps at most in a step's correction when event cutting is on (unchanged).
const CORRECTIONS: usize = 30;
/// Defaults for steps without events: stall rule on, constant-stiffness off unless given.
const DEFAULT_CONSTANT: usize = 0;
const DEFAULT_NEWTON: usize = 40;
const DEFAULT_STALL: usize = 4;
// A modified tangent can take many more iterations near tensile softening.
const FIBER_RETRY: usize = 512;
/// A move to an event shorter than this share of the step is none (round-off at an end of a segment).
const NO_MOVE: f64 = 1e-9;
/// Step-end stability and branch-jump check thresholds (large displacements under load control).
const JUMP_LIMIT: f64 = 10.0;
const MIN_CHECK_STEP: f64 = 1e-9;

/// The case's state between steps.
#[derive(Clone)]
struct At {
    u: Vec<f64>,
    level: f64,
    set: Set,
    /// The laws with memory's slopes for the set (empty without them).
    slopes: Vec<f64>,
}

/// Solves the case `response` step by step from `start` (the equations' displacements of a continued case's
/// start; None: from no displacement), on `factors` (their tangent made here).
pub(crate) fn solve_steps(
    response: &mut Static,
    factors: &mut Factors,
    laws: Option<&Laws>,
    plan: &Plan,
    start: Option<Vec<f64>>,
) -> Path {
    let n = response.load().len();
    let p = response.load().to_vec();
    let mut r = vec![0.0f64; n];
    let u0 = start.unwrap_or_else(|| vec![0.0; n]);
    response.trial(&u0, 0.0, &mut r);
    let (set0, slopes0) = if laws.is_some() {
        response.set_at(&response.joint_displacements(&u0))
    } else {
        (Vec::new(), Vec::new())
    };
    // Static stops that a continued case starts already sitting on: pushing further from that stop
    // carries on along the drop/bound instead of stopping again at step 0.
    let start_stops: Vec<Option<f64>> = laws.map_or_else(Vec::new, |l| {
        let u = response.joint_displacements(&u0);
        l.components
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if !response.component_present(i) {
                    return None;
                }
                c.at_static_stop(response.component_own(i, &u))
                    .map(|(_, at, _)| at)
            })
            .collect()
    });
    let mut path = Path {
        saved: Vec::new(),
        peak: (0, 0.0),
        replaced: false,
        stopped: None,
        steps: 0,
        nulls: 0,
        stalls: 0,
        factorizations: 0,
        iterations: 0,
        unbalance: 0.0,
        accepted: None,
    };
    let mut at = At {
        u: u0,
        level: 0.0,
        set: set0,
        slopes: slopes0,
    };
    let mut solver = Solver {
        response,
        factors,
        laws,
        plan,
        p,
    };
    if !solver.factorize(&at.set, &at.slopes, &mut path) {
        path.stopped = Some("the structure has no stiffness in a direction at its start".into());
        path.saved.push(solver.reached(&at, 0));
        return path;
    }
    let m0 = solver.monitored(&at.u, at.level);
    path.saved.push(solver.reached(&at, 0));
    let mut saved_at = true;
    // The target is the monitored displacement's change from the case's start: the case ends at
    // m0 + target. Its sign must be the way the reference load moves it at the start.
    let end_at = plan.target.map(|t| m0 + t);
    if let Some(t) = plan.target {
        let mut db = solver.p.clone();
        solver.solve_eq(&mut db);
        let along = solver.monitored_lin(&db);
        if !(along * t > 0.0) {
            path.stopped = Some(if along == 0.0 || !along.is_finite() {
                "the reference load does not move the monitored displacement at the start".into()
            } else {
                "the target (a change of the monitored displacement from the case's start) is against the way \
                 the reference load moves it at the start"
                    .into()
            });
            return path;
        }
    }
    // The control: its end (None for the conjugate coordinate: the monitored target ends it), the nominal step.
    let (mut driver_end, mut nominal) = match (&plan.driver, plan.target) {
        (Driver::Load, _) => (Some(1.0), 1.0 / plan.min_steps as f64),
        (Driver::Displacement, Some(t)) => (end_at, t / plan.min_steps as f64),
        (Driver::Conjugate(_), Some(t)) => {
            // The conjugate coordinate's way to the target, estimated on the start's tangent.
            let mut db = solver.p.clone();
            solver.solve_eq(&mut db);
            let ratio = solver.conjugate(&db) / solver.monitored_lin(&db);
            if !(ratio.is_finite() && ratio > 0.0) {
                path.stopped = Some(
                    "the conjugate displacement does not follow the monitored displacement at the start"
                        .into(),
                );
                return path;
            }
            (None, ratio * t / plan.min_steps as f64)
        }
        _ => unreachable!("a displacement control has a target"),
    };
    // Conjugate control's last approach: under monitored control.
    let mut last_approach = false;
    let mut h = nominal;
    let mut halvings = 0;
    let mut goal = solver.control(&at.u, at.level, last_approach) + h;
    // The sets met at the present point without moving on (an end of a segment met going back and forth).
    let mut here: Vec<Set> = vec![at.set.clone()];
    // The iterations and factorizations before the step in progress (for its progress line).
    let mut mark = (path.iterations, path.factorizations);
    let mut last_reject: Option<String> = None;
    loop {
        if let Some(end) = driver_end {
            if (goal - end) * h.signum() > 0.0 {
                goal = end;
            }
        }
        if path.steps >= plan.most_steps {
            path.stopped = Some(format!(
                "{} steps taken without reaching the end",
                path.steps
            ));
            return path;
        }
        // The bordered solve on the present tangent.
        solver.response.trial(&at.u, at.level, &mut r);
        let mut da = r.clone();
        solver.solve_eq(&mut da);
        let mut db = solver.p.clone();
        solver.solve_eq(&mut db);
        let after_da: Vec<f64> = at.u.iter().zip(&da).map(|(a, b)| a + b).collect();
        let dl = solver.increment(&after_da, &db, at.level, goal, last_approach);
        if !dl.is_finite() {
            path.stopped = Some(solver.no_way(&at, "the control does not move with the load"));
            return path;
        }
        let du: Vec<f64> = da.iter().zip(&db).map(|(a, b)| a + dl * b).collect();
        // A hinge at a vertical drop (C) or past E with `beyond_last: "zero"` stops a static case on an
        // outward move, keeping the steps reached up to that point (unless the case started there).
        if let Some((comp, kind)) = solver.static_stop(&at, &du, &start_stops) {
            if !saved_at {
                solver.save(&at, true, &mut path);
            }
            let why = solver.static_stop_reason(comp, kind);
            path.stopped = Some(solver.no_way(&at, &why));
            return path;
        }
        // Without event cutting, still switch any component at `at` whose piece ahead in the trial
        // direction differs from the factorized tangent (e.g. an asymmetric curve at zero deformation
        // or a reversal from a committed state) before taking the predictor step.
        if !plan.events && here.len() < 8 {
            if let Some((set, slopes)) = solver.turn_at(&at, &du) {
                if !here.contains(&set) {
                    here.push(set.clone());
                    at.set = set;
                    at.slopes = slopes;
                    if !solver.factorize(&at.set, &at.slopes, &mut path) {
                        path.stopped = Some(solver.no_way(&at, "no stiffness in a direction"));
                        return path;
                    }
                    continue;
                }
            }
        }
        // The first event along the move.
        let (mut alpha, crossing) = solver.first_event(&at, &du, &start_stops);
        if alpha <= NO_MOVE {
            // Components at the end of their segments, moving out: across, without moving on (a law with
            // memory: onto the piece ahead of its memory, a turn's included).
            let mut set = at.set.clone();
            for &(i, up) in &crossing {
                match &solver.laws.expect("events need laws").components[i].law {
                    Law::Memory(_) => {
                        let a = solver.response.ahead(i, if up { 1 } else { -1 });
                        set[i] = a.branch;
                        at.slopes[i] = a.tangent;
                    }
                    law => set[i] = law.across(set[i], up),
                }
            }
            if set == at.set && alpha > 0.0 {
                // The piece ahead is the one the factor has, and ends close by (a part that an earlier move
                // turned back by round-off): the short step to its end, so that the memory passes it.
            } else if here.contains(&set) {
                if !solver.fiber_displacement() {
                    path.stopped = Some(solver.no_way(
                        &at,
                        "a part goes back and forth between two branches of its law here",
                    ));
                    return path;
                }
                // A local loss of tensile stiffness can make two zero-length
                // reversals alternate. Try equilibrium at the displacement goal.
                alpha = 1.;
            } else {
                here.push(set.clone());
                at.set = set;
                if !solver.factorize(&at.set, &at.slopes, &mut path) {
                    path.stopped = Some(solver.no_way(&at, "no stiffness in a direction"));
                    return path;
                }
                continue;
            }
        }
        let alpha = alpha.min(1.0);
        let mut next = At {
            u: at.u.iter().zip(&du).map(|(a, b)| a + alpha * b).collect(),
            level: at.level + alpha * dl,
            set: at.set.clone(),
            slopes: at.slopes.clone(),
        };
        let full = alpha >= 1.0;
        if full {
            // The goal exactly (round-off aside).
            if matches!(plan.driver, Driver::Load) && !last_approach {
                next.level = goal;
            }
        } else {
            // Laws with memory: their pieces ahead once the step is committed.
            for &(i, up) in &crossing {
                let law = &solver.laws.expect("events need laws").components[i].law;
                if !matches!(law, Law::Memory(_)) {
                    next.set[i] = law.across(next.set[i], up);
                }
            }
        }
        let unbalance = solver.response.trial(&next.u, next.level, &mut r);
        path.unbalance = unbalance;
        let balanced_initial = solver.balanced(unbalance, &r);
        let balanced = if balanced_initial {
            true
        } else {
            if full || !plan.events {
                if let Some(laws) = solver.laws {
                    next.set = solver.followed(laws, &next);
                    if laws.memory {
                        next.slopes = solver.response.trial_branches().1.to_vec();
                    }
                }
            }
            let target = solver.control(&next.u, next.level, last_approach);
            if solver.correct(&mut next, target, last_approach, &mut path, &mut r, false) {
                true
            } else if solver.fiber_displacement() {
                next = at.clone();
                solver.response.trial(&at.u, at.level, &mut r);
                solver.correct(&mut next, target, last_approach, &mut path, &mut r, true)
            } else {
                false
            }
        };
        // Step-end stability and branch-jump checks (large displacements under load control).
        let mut factor_is_at_end = false;
        let mut reject_reason: Option<String> = None;
        if balanced
            && solver.response.is_large()
            && matches!(plan.driver, Driver::Load)
            && !last_approach
            && (next.level - at.level).abs() > MIN_CHECK_STEP
        {
            match solver.check_large_step_end(&at, &next, &db, &mut path) {
                Ok(()) => factor_is_at_end = true,
                Err(why) => reject_reason = Some(why),
            }
        }
        if !balanced || reject_reason.is_some() {
            if let Some(why) = reject_reason {
                last_reject = Some(why);
            }
            // A null step: the same step again, half its size.
            path.nulls += 1;
            solver.progress(&at, h, alpha, None, &path, &mut mark);
            halvings += 1;
            if path.nulls > MOST_NULLS || halvings > MOST_HALVINGS {
                let why = last_reject.as_deref().unwrap_or("no balance found");
                path.stopped = Some(solver.no_way(&at, why));
                return path;
            }
            // Restore the response state (own P-Delta geometric blocks) to `at` before re-factorizing.
            solver.response.trial(&at.u, at.level, &mut r);
            if !solver.factorize(&at.set, &at.slopes, &mut path) {
                path.stopped = Some(solver.no_way(&at, "no stiffness in a direction"));
                return path;
            }
            h *= 0.5;
            goal = solver.control(&at.u, at.level, last_approach) + h;
            continue;
        }
        last_reject = None;
        // Conjugate control: the step that passes the monitored target is done again under monitored control.
        if let (Driver::Conjugate(_), Some(t), false) = (&plan.driver, end_at, last_approach) {
            let m_next = solver.monitored(&next.u, next.level);
            if (m_next - t) * (t - m0).signum() > 0.0 {
                last_approach = true;
                driver_end = Some(t);
                h = t - solver.monitored(&at.u, at.level);
                nominal = h;
                goal = t;
                solver.response.trial(&at.u, at.level, &mut r);
                if !solver.factorize(&at.set, &at.slopes, &mut path) {
                    path.stopped = Some(solver.no_way(&at, "no stiffness in a direction"));
                    return path;
                }
                continue;
            }
        }
        path.steps += 1;
        let factor_pieces = factor_is_at_end.then(|| (next.set.clone(), next.slopes.clone()));
        // Every accepted step and every event commits the laws' memory; then each law with memory is on the
        // piece ahead of it in the way it last moved.
        solver.response.commit();
        if let Some(laws) = solver.laws.filter(|l| l.memory) {
            for (i, c) in laws.components.iter().enumerate() {
                if !solver.response.component_present(i) {
                    continue;
                }
                if let Law::Memory(_) = c.law {
                    let d_i = solver.response.kept().d[i];
                    let dir = match c.at_static_stop(d_i) {
                        Some((sign, stop_at, _))
                            if start_stops.get(i).copied().flatten().is_none_or(|a| {
                                (a - stop_at).abs() > 1e-12 * stop_at.abs().max(1.0)
                            }) =>
                        {
                            -sign
                        }
                        _ => solver.response.last_direction(i),
                    };
                    let a = solver.response.ahead(i, dir);
                    next.set[i] = a.branch;
                    next.slopes[i] = a.tangent;
                }
            }
        }
        // A retry may have left the factor on a modified tangent.
        let changed = if let Some((f_set, f_slopes)) = factor_pieces {
            next.set != f_set || next.slopes != f_slopes
        } else if solver.response.is_large() {
            true
        } else {
            next.set != at.set
                || next.slopes != at.slopes
                || solver.fiber_displacement() && !balanced_initial
        };
        at = next;
        here.clear();
        here.push(at.set.clone());
        let factorized = !changed || solver.factorize(&at.set, &at.slopes, &mut path);
        solver.progress(&at, h, alpha, Some(path.steps), &path, &mut mark);
        if !factorized {
            solver.save(&at, true, &mut path);
            path.stopped = Some(solver.no_way(&at, "no stiffness in a direction"));
            return path;
        }
        let ended = match (driver_end, &plan.driver) {
            (Some(end), _) if full => goal == end,
            _ => false,
        };
        saved_at = solver.save(&at, ended, &mut path);
        if ended {
            return path;
        }
        if full {
            if solver.response.is_large() && halvings > 0 {
                halvings -= 1;
                if (2.0 * h).abs() < nominal.abs() {
                    h *= 2.0;
                } else {
                    h = nominal;
                }
            } else {
                halvings = 0;
                h = nominal;
            }
            goal = solver.control(&at.u, at.level, last_approach) + h;
        }
    }
}

struct Solver<'s, 'a, 'b> {
    response: &'s mut Static<'a>,
    factors: &'s mut Factors<'b>,
    laws: Option<&'s Laws>,
    plan: &'s Plan,
    /// The reference load on the equations.
    p: Vec<f64>,
}

impl Solver<'_, '_, '_> {
    /// The progress line of a step that just ended: accepted as step `step` (at `at`, its end), or null
    /// (None: `at` is where it stays), with the size `h` tried and the share `alpha` of it taken (below 1: cut
    /// at an event), the iterations and factorizations since `mark` (then moved on), the null steps so far,
    /// the last relative unbalance. Made only when the log takes progress lines.
    fn progress(
        &self,
        at: &At,
        h: f64,
        alpha: f64,
        step: Option<usize>,
        path: &Path,
        mark: &mut (usize, usize),
    ) {
        let (iterations, factorizations) = (path.iterations - mark.0, path.factorizations - mark.1);
        *mark = (path.iterations, path.factorizations);
        self.response.log().progress(|| {
            let monitored = if self.plan.monitored.is_empty() {
                String::new()
            } else {
                format!(", monitored {:.6e}", self.monitored(&at.u, at.level))
            };
            let cut = if alpha < 1.0 {
                format!(" (cut at an event at {alpha:.4} of it)")
            } else {
                String::new()
            };
            let what = match step {
                Some(n) => format!("step {n:>4} accepted"),
                None => format!("step {:>4} null", path.steps + 1),
            };
            format!(
                "{}: {what}, level {:.6}{monitored}, size {h:.3e}{cut}: iterations {iterations}, \
                 factorizations {factorizations}, null steps {}, unbalance {:.3e}",
                self.plan.case, at.level, path.nulls, path.unbalance
            )
        });
    }

    /// Solves on the active tangent factor: inner GMRES for large displacements, else `factors.solve`.
    fn solve_eq(&mut self, v: &mut [f64]) {
        if self.response.is_large() {
            self.response.solve_large_eq(self.factors, v);
        } else {
            self.factors.solve(v);
        }
    }

    /// Root of the sum of squares of all joints' translations for an equation vector.
    fn trans_norm(&self, u_eq: &[f64]) -> f64 {
        let u = self.response.joint_displacements(u_eq);
        u.as_chunks::<6>()
            .0
            .iter()
            .map(|c| c[0] * c[0] + c[1] * c[1] + c[2] * c[2])
            .sum::<f64>()
            .sqrt()
    }

    /// Step-end stability and branch-jump checks for large displacements under load control.
    /// Leaves the end tangent factorized at `(&next.set, &next.slopes)` when accepted.
    fn check_large_step_end(
        &mut self,
        at: &At,
        next: &At,
        db_start: &[f64],
        path: &mut Path,
    ) -> Result<(), String> {
        let dlevel = (next.level - at.level).abs();
        let du_eq: Vec<f64> = next.u.iter().zip(&at.u).map(|(a, b)| a - b).collect();
        let step_move = self.trans_norm(&du_eq);
        let law_changed = next.set != at.set || next.slopes != at.slopes;

        let unstable_msg = |this: &Self, eq: Option<usize>| -> String {
            let who = eq
                .map(|e| this.response.eq_label(e))
                .unwrap_or_else(|| "unknown DOF".into());
            format!("the next state is not stable ({who})")
        };

        if !law_changed {
            if !self.factorize(&next.set, &next.slopes, path) {
                let eq = self.factors.record().failed.last().copied();
                return Err(unstable_msg(self, eq));
            }
            let (neg, first_neg) = self.factors.negative_pivots();
            if neg > 0 {
                return Err(unstable_msg(self, first_neg));
            }
            let mut db_end = self.p.clone();
            self.solve_eq(&mut db_end);
            let start_move = dlevel * self.trans_norm(db_start);
            let end_move = dlevel * self.trans_norm(&db_end);
            let ref_move = start_move.min(end_move);
            if step_move > JUMP_LIMIT * ref_move {
                let ratio = step_move / ref_move;
                return Err(format!(
                    "the next state is on another branch (it moves {ratio:.0} times as far as the \
                     stiffness at its ends gives)"
                ));
            }
            return Ok(());
        }

        // Check c: a law changed its piece in the step; judge at the end alone with start's pieces
        // first, then end's pieces last (leaving end's pieces factorized for the next step).
        if !self.factorize(&at.set, &at.slopes, path) {
            let eq = self.factors.record().failed.last().copied();
            return Err(unstable_msg(self, eq));
        }
        let (neg1, first_neg1) = self.factors.negative_pivots();
        if neg1 > 0 {
            return Err(unstable_msg(self, first_neg1));
        }
        let mut db_start_pieces = self.p.clone();
        self.solve_eq(&mut db_start_pieces);
        let move_start_pieces = dlevel * self.trans_norm(&db_start_pieces);

        if !self.factorize(&next.set, &next.slopes, path) {
            let eq = self.factors.record().failed.last().copied();
            return Err(unstable_msg(self, eq));
        }
        let (neg2, first_neg2) = self.factors.negative_pivots();
        if neg2 > 0 {
            return Err(unstable_msg(self, first_neg2));
        }
        let mut db_end_pieces = self.p.clone();
        self.solve_eq(&mut db_end_pieces);
        let move_end_pieces = dlevel * self.trans_norm(&db_end_pieces);

        let ref_move = move_start_pieces.max(move_end_pieces);
        if step_move > JUMP_LIMIT * ref_move {
            let ratio = step_move / ref_move;
            return Err(format!(
                "the next state is on another branch (it moves {ratio:.0} times as far as the \
                 stiffness at its ends gives)"
            ));
        }
        Ok(())
    }

    /// The tangent of `set` (laws with memory on `slopes`) factorized; false when it cannot be.
    fn factorize(&mut self, set: &Set, slopes: &[f64], path: &mut Path) -> bool {
        path.factorizations += 1;
        let m = self.response.tangent_for(set.clone(), slopes);
        self.factors.refactor(m).is_ok()
    }

    /// In balance at round-off (or at the case's own tolerance, C3): the relative unbalance (against the
    /// loads, the components' forces and the reactions there), or the unbalance against the reference load
    /// (where the total load is nothing).
    fn balanced(&self, relative: f64, r: &[f64]) -> bool {
        let (target, _) = self.response.targets(POLICY.tolerance);
        relative <= target || size_of(r) <= target * self.response.reference()
    }

    /// The monitored displacement at the equations' values (the level under load control).
    fn monitored(&self, u_eq: &[f64], level: f64) -> f64 {
        if self.plan.monitored.is_empty() {
            return level;
        }
        self.monitored_lin(u_eq)
    }

    /// The monitored displacement's terms applied to equations' values (linear).
    fn monitored_lin(&self, v_eq: &[f64]) -> f64 {
        let u = self.response.joint_displacements(v_eq);
        let first = self.plan.monitored.iter().map(|&(k, f)| f * u[k]).sum();
        match &self.plan.fiber_edge {
            None => first,
            Some(edge) => edge.extreme([first, edge.other.iter().map(|&(k, f)| f * u[k]).sum()]),
        }
    }

    fn increment(&self, after: &[f64], db: &[f64], level: f64, goal: f64, last: bool) -> f64 {
        if let Some(edge) = self
            .plan
            .fiber_edge
            .as_ref()
            .filter(|_| last || matches!(self.plan.driver, Driver::Displacement))
        {
            let rows = |v: &[f64]| {
                let u = self.response.joint_displacements(v);
                [&self.plan.monitored, &edge.other]
                    .map(|row| row.iter().map(|&(k, f)| f * u[k]).sum::<f64>())
            };
            let a = rows(after);
            let b = rows(db);
            // Each edge gives a candidate load increment. Keep only roots
            // on the active edge, preferring forward progress from a tie.
            let mut best = None;
            for i in 0..2 {
                let dl = (goal - a[i]) / b[i];
                let got = edge.extreme([a[0] + b[0] * dl, a[1] + b[1] * dl]);
                if !dl.is_finite() || (got - goal).abs() > 1e-12 * goal.abs().max(1e-6) {
                    continue;
                }
                if best.is_none_or(|x: f64| {
                    (dl >= 0. && x < 0.) || ((dl >= 0.) == (x >= 0.) && dl.abs() < x.abs())
                }) {
                    best = Some(dl);
                }
            }
            return best.unwrap_or(f64::NAN);
        }
        (goal - self.control(after, level, last)) / self.control_lin(db, last)
    }

    fn conjugate(&self, v_eq: &[f64]) -> f64 {
        match &self.plan.driver {
            Driver::Conjugate(c) => c.iter().zip(v_eq).map(|(a, b)| a * b).sum(),
            _ => unreachable!("conjugate control"),
        }
    }

    /// The value of what the steps move.
    fn control(&self, u_eq: &[f64], level: f64, last_approach: bool) -> f64 {
        match (&self.plan.driver, last_approach) {
            (Driver::Load, _) => level,
            (Driver::Displacement, _) | (Driver::Conjugate(_), true) => self.monitored_lin(u_eq),
            (Driver::Conjugate(_), false) => self.conjugate(u_eq),
        }
    }

    /// How what the steps move changes with `db`, the displacements under the reference load (per level).
    fn control_lin(&self, db: &[f64], last_approach: bool) -> f64 {
        match (&self.plan.driver, last_approach) {
            (Driver::Load, _) => 1.0,
            (Driver::Displacement, _) | (Driver::Conjugate(_), true) => self.monitored_lin(db),
            (Driver::Conjugate(_), false) => self.conjugate(db),
        }
    }

    fn reached(&self, at: &At, path_step: usize) -> Reached {
        Reached {
            path_step,
            u: self.response.joint_displacements(&at.u),
            level: at.level,
            monitored: self.monitored(&at.u, at.level),
            components: self.response.kept_states(),
            rotations: self.response.large_rotations(),
        }
    }

    /// Keep the newest step last, also for the positive-only comparison. Step zero
    /// is the start and does not count against the number of steps to save.
    fn save(&self, at: &At, ended: bool, path: &mut Path) -> bool {
        if at.level.abs() > path.peak.1.abs() {
            path.peak = (path.steps, at.level);
        }
        let reached = self.reached(at, path.steps);
        let last = path.saved.last().expect("the start is saved").monitored;
        let sign = self.plan.target.map_or(1.0, f64::signum);
        if self.plan.positive_only && !ended && (reached.monitored - last) * sign <= 0.0 {
            return false;
        }
        if path.saved.len() > self.plan.max_steps {
            path.replaced = true;
            let outgoing = path.saved.pop().expect("full list");
            // A strict record takes the penultimate place. Equal peaks keep
            // the earlier step, and a one-step list only has room for the end.
            if path.saved.len() > 1
                && path
                    .saved
                    .iter()
                    .all(|s| outgoing.level.abs() > s.level.abs())
            {
                *path.saved.last_mut().unwrap() = outgoing;
            }
        }
        path.saved.push(reached);
        true
    }

    /// Whether the trial move `du` from `at` pushes any component outward across a static stop already
    /// reached (vertical drop at C or `beyond_last: "zero"` at E), skipping any stop in `start_stops`.
    fn static_stop(
        &self,
        at: &At,
        du: &[f64],
        start_stops: &[Option<f64>],
    ) -> Option<(usize, StaticStopKind)> {
        let laws = self.laws?;
        let u = self.response.joint_displacements(&at.u);
        let v = self.response.joint_displacements(du);
        for (i, c) in laws.components.iter().enumerate() {
            if !self.response.component_present(i) || c.static_stops.is_empty() {
                continue;
            }
            let d = self.response.component_own(i, &u);
            let dd = c.deformation(&v);
            let skip = start_stops.get(i).copied().flatten();
            if let Some(kind) = c.static_stop_at(d, dd, skip) {
                return Some((i, kind));
            }
        }
        None
    }

    fn static_stop_reason(&self, comp: usize, kind: StaticStopKind) -> String {
        let who = self.response.component_label(comp);
        match kind {
            StaticStopKind::VerticalDrop => format!("{who} reached a vertical drop at C"),
            StaticStopKind::BeyondLastZero => format!("{who} reached E (beyond_last is zero)"),
        }
    }

    /// Components at `at` whose piece ahead in the trial direction `du` differs from the factorized
    /// tangent (zero-length branch switch at the step start, used when event cutting is off).
    fn turn_at(&self, at: &At, du: &[f64]) -> Option<(Set, Vec<f64>)> {
        let laws = self.laws?;
        let u = self.response.joint_displacements(&at.u);
        let v = self.response.joint_displacements(du);
        let mut set = at.set.clone();
        let mut slopes = at.slopes.clone();
        let mut changed = false;
        for (i, c) in laws.components.iter().enumerate() {
            if !self.response.component_present(i) {
                continue;
            }
            let dd = c.deformation(&v);
            if dd == 0.0 {
                continue;
            }
            let up = dd > 0.0;
            if let Law::Memory(_) = c.law {
                let ahead = self.response.ahead(i, if up { 1 } else { -1 });
                if ahead.branch != set[i] || ahead.tangent != slopes[i] {
                    set[i] = ahead.branch;
                    slopes[i] = ahead.tangent;
                    changed = true;
                }
                continue;
            }
            let d = self.response.component_own(i, &u);
            let (lo, hi) = c.law.range(set[i]);
            let a = if up && d + dd > hi {
                (hi - d) / dd
            } else if !up && d + dd < lo {
                (lo - d) / dd
            } else {
                continue;
            };
            if a <= NO_MOVE {
                set[i] = c.law.across(set[i], up);
                changed = true;
            }
        }
        changed.then_some((set, slopes))
    }

    /// The first event along the move `du` from `at`: its fraction of the move (infinite when none), and the
    /// components that reach the end of their segment there, with the side (up: the upper end).
    fn first_event(
        &self,
        at: &At,
        du: &[f64],
        start_stops: &[Option<f64>],
    ) -> (f64, Vec<(usize, bool)>) {
        let Some(laws) = self.laws else {
            return (f64::INFINITY, Vec::new());
        };
        let u = self.response.joint_displacements(&at.u);
        let v = self.response.joint_displacements(du);
        let mut alpha = f64::INFINITY;
        let mut crossing: Vec<(usize, bool, f64)> = Vec::new();
        if !self.plan.events {
            // Even without event cutting, cut at any static stop (vertical drop at C, beyond_last zero at E)
            // so a static case lands at the stop and reports it cleanly.
            for (i, c) in laws.components.iter().enumerate() {
                if !self.response.component_present(i) || c.static_stops.is_empty() {
                    continue;
                }
                let d = self.response.component_own(i, &u);
                let dd = c.deformation(&v);
                if dd == 0.0 {
                    continue;
                }
                let skip = start_stops.get(i).copied().flatten();
                for s in &c.static_stops {
                    if skip.is_some_and(|a| (a - s.at).abs() <= 1e-12 * s.at.abs().max(1.0)) {
                        continue;
                    }
                    if s.at > 0.0 && dd > 0.0 && d < s.at && d + dd > s.at {
                        let a = ((s.at - d) / dd).max(0.0);
                        alpha = alpha.min(a);
                        crossing.push((i, true, a));
                    } else if s.at < 0.0 && dd < 0.0 && d > s.at && d + dd < s.at {
                        let a = ((s.at - d) / dd).max(0.0);
                        alpha = alpha.min(a);
                        crossing.push((i, false, a));
                    }
                }
            }
            let tie = 1e-12 * alpha.max(1e-300);
            let at_first = crossing
                .into_iter()
                .filter(|&(_, _, a)| a <= alpha + tie)
                .map(|(i, up, _)| (i, up))
                .collect();
            return (alpha, at_first);
        }
        for (i, c) in laws.components.iter().enumerate() {
            if !self.response.component_present(i) {
                continue;
            }
            let d = self.response.component_own(i, &u);
            let dd = c.deformation(&v);
            if let Law::Memory(_) = c.law {
                if dd == 0.0 {
                    continue;
                }
                // The piece ahead of its memory: a new branch at once (a turn) is an event of no length.
                let up = dd > 0.0;
                let ahead = self.response.ahead(i, if up { 1 } else { -1 });
                let a = if ahead.branch != at.set[i] || ahead.tangent != at.slopes[i] {
                    0.0
                } else if (up && d + dd > ahead.end) || (!up && d + dd < ahead.end) {
                    ((ahead.end - d) / dd).max(0.0)
                } else {
                    continue;
                };
                alpha = alpha.min(a);
                crossing.push((i, up, a));
                continue;
            }
            let (lo, hi) = c.law.range(at.set[i]);
            let (a, up) = if dd > 0.0 && d + dd > hi {
                ((hi - d) / dd, true)
            } else if dd < 0.0 && d + dd < lo {
                ((lo - d) / dd, false)
            } else {
                continue;
            };
            let a = a.max(0.0);
            alpha = alpha.min(a);
            crossing.push((i, up, a));
        }
        // Every component that reaches its end at the first event (to round-off) crosses there.
        let tie = 1e-12 * alpha.max(1e-300);
        let at_first = crossing
            .into_iter()
            .filter(|&(_, _, a)| a <= alpha + tie)
            .map(|(i, up, _)| (i, up))
            .collect();
        (alpha, at_first)
    }

    fn fiber_displacement(&self) -> bool {
        use crate::structure::laws::Owner;
        matches!(self.plan.driver, Driver::Displacement)
            && self.laws.is_some_and(|l| {
                !l.components.is_empty()
                    && l.components
                        .iter()
                        .all(|c| matches!(c.owner, Owner::Fiber(_) | Owner::FiberLink(_)))
            })
    }

    /// One correction solve and state update on the factor currently held in `self.factors`.
    /// Returns `Some(unbalance)` on a finite step, or `None` when the load increment is not finite.
    fn correction_step(
        &mut self,
        next: &mut At,
        target: f64,
        last_approach: bool,
        path: &mut Path,
        r: &mut [f64],
    ) -> Option<f64> {
        let mut da = r.to_vec();
        self.solve_eq(&mut da);
        let mut db = self.p.clone();
        self.solve_eq(&mut db);
        let after: Vec<f64> = next.u.iter().zip(&da).map(|(a, b)| a + b).collect();
        let dl = if matches!(self.plan.driver, Driver::Load) && !last_approach {
            0.0
        } else {
            self.increment(&after, &db, next.level, target, last_approach)
        };
        if !dl.is_finite() {
            return None;
        }
        for ((u, a), b) in next.u.iter_mut().zip(&da).zip(&db) {
            *u += a + dl * b;
        }
        next.level += dl;
        let unbalance = self.response.trial(&next.u, next.level, r);
        path.iterations += 1;
        path.unbalance = unbalance;
        if let Some(laws) = self.laws {
            next.set = self.followed(laws, next);
            if laws.memory {
                next.slopes = self.response.trial_branches().1.to_vec();
            }
        }
        Some(unbalance)
    }

    /// Corrections that bring the step's end into balance with what the steps move held at `target`.
    ///
    /// With events on (or in the modified-Newton fiber retry), keeps the original full-Newton loop
    /// unchanged. With events off (part C2), runs up to `constant` constant-stiffness iterations on
    /// the step's start factor (stopping early if they stall or diverge, restoring the best iterate),
    /// then up to `newton` Newton iterations governed by the stall rule (`stall` consecutive
    /// iterations without a new lowest relative unbalance).
    fn correct(
        &mut self,
        next: &mut At,
        target: f64,
        last_approach: bool,
        path: &mut Path,
        r: &mut [f64],
        modified: bool,
    ) -> bool {
        if modified || self.plan.events {
            let mut last = f64::INFINITY;
            for _ in 0..if modified { FIBER_RETRY } else { CORRECTIONS } {
                // Modified Newton retry for redistributing wall sections. On
                // falling chords only, freeze the force in the predictor. Every
                // trial still takes the actual force from the committed memory.
                if modified {
                    for k in &mut next.slopes {
                        *k = k.max(0.);
                    }
                }
                if !self.factorize(&next.set, &next.slopes, path) {
                    return false;
                }
                let Some(unbalance) = self.correction_step(next, target, last_approach, path, r)
                else {
                    return false;
                };
                if self.balanced(unbalance, r) {
                    return true;
                }
                if !modified && !(unbalance < last) {
                    if unbalance <= self.response.targets(POLICY.tolerance).1 {
                        path.accepted = Some(path.accepted.map_or(unbalance, |a| a.max(unbalance)));
                        return true;
                    }
                    return false;
                }
                last = unbalance;
            }
            return false;
        }

        let cfg = self.plan.iterations;
        let accept_limit = self.response.targets(POLICY.tolerance).1;

        // Phase 1: up to `constant` constant-stiffness iterations on the step's start factor.
        if cfg.constant > 0 {
            let mut best = path.unbalance;
            let mut best_state = (next.clone(), r.to_vec());
            let mut without_new_lowest = 0usize;
            for c_iter in 1..=cfg.constant {
                if c_iter > 1 && without_new_lowest >= cfg.stall {
                    break;
                }
                let Some(unbalance) = self.correction_step(next, target, last_approach, path, r)
                else {
                    break;
                };
                if self.balanced(unbalance, r) {
                    return true;
                }
                if unbalance < best {
                    best = unbalance;
                    best_state = (next.clone(), r.to_vec());
                    without_new_lowest = 0;
                } else {
                    without_new_lowest += 1;
                }
            }
            // If constant-stiffness drifted above its best iterate, start Newton from the best one.
            if !(path.unbalance <= best) {
                *next = best_state.0;
                r.copy_from_slice(&best_state.1);
                let restored = self.response.trial(&next.u, next.level, r);
                path.unbalance = restored;
                if let Some(laws) = self.laws {
                    next.set = self.followed(laws, next);
                    if laws.memory {
                        next.slopes = self.response.trial_branches().1.to_vec();
                    }
                }
            }
        }

        // Phase 2: up to `newton` Newton iterations with the stall rule.
        let mut lowest = path.unbalance;
        let mut without_new_lowest = 0usize;
        for iter in 1..=cfg.newton {
            if iter > 1 {
                if path.unbalance < lowest {
                    lowest = path.unbalance;
                    without_new_lowest = 0;
                } else {
                    without_new_lowest += 1;
                }
                if without_new_lowest >= cfg.stall {
                    if path.unbalance <= accept_limit {
                        path.accepted = Some(
                            path.accepted
                                .map_or(path.unbalance, |a| a.max(path.unbalance)),
                        );
                        return true;
                    }
                    path.stalls += 1;
                    return false;
                }
            }
            if !self.factorize(&next.set, &next.slopes, path) {
                return false;
            }
            let Some(unbalance) = self.correction_step(next, target, last_approach, path, r) else {
                return false;
            };
            if self.balanced(unbalance, r) {
                return true;
            }
        }
        if path.unbalance <= accept_limit {
            path.accepted = Some(
                path.accepted
                    .map_or(path.unbalance, |a| a.max(path.unbalance)),
            );
            return true;
        }
        false
    }

    /// The set the laws are on at `next`, keeping each component's segment while it is within it to
    /// round-off.
    fn followed(&self, laws: &Laws, next: &At) -> Set {
        let u = self.response.joint_displacements(&next.u);
        let (trial, _) = self.response.trial_branches();
        laws.components
            .iter()
            .zip(&next.set)
            .enumerate()
            .map(|(i, (c, &s))| {
                if !self.response.component_present(i) {
                    return 0;
                }
                if let Law::Memory(_) = c.law {
                    return trial[i];
                }
                let d = self.response.component_own(i, &u);
                let (lo, hi) = c.law.range(s);
                let tol = 1e-12 * (d.abs() + 1e-12);
                if d >= lo - tol && d <= hi + tol {
                    s
                } else {
                    c.law.segment(d)
                }
            })
            .collect()
    }

    /// The reason a case stopped at `at`.
    fn no_way(&self, at: &At, why: &str) -> String {
        match self.plan.target {
            Some(_) => format!(
                "no balance on the path beyond load level {:.4} (monitored displacement {:.6}): {why}",
                at.level,
                self.monitored(&at.u, at.level)
            ),
            None => format!(
                "no balance on the path beyond load level {:.4}: {why}",
                at.level
            ),
        }
    }
}
