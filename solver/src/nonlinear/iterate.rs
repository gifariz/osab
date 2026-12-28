//! The solution loop.

use super::{Factors, Response, State};

/// How the iterations of a load step go: when they stop, and when they change method.
pub(crate) struct Policy {
    /// Converged when the relative unbalance is at most this (the response's own rule may differ:
    /// [`Response::verdict`]).
    pub tolerance: f64,
    /// Constant-stiffness iterations at most; 0: Newton steps at once.
    pub constant: usize,
    /// Newton steps at most.
    pub newton: usize,
    /// Whether the constant-stiffness iterations stop, given the relative unbalance of each so far.
    pub leave_constant: fn(&[f64]) -> bool,
    /// Whether the Newton steps are given up, given the relative unbalance after each so far.
    pub newton_stalled: fn(&[f64]) -> bool,
    /// Halvings of a load step that does not converge, at most over the whole case (0: a step that does
    /// not converge ends the loop).
    pub halvings: usize,
    /// Factorizations at most over the whole case.
    pub factorizations: usize,
}

/// How the load is applied.
pub(crate) enum Control {
    /// In `steps` equal steps of the load level to 1.
    Load { steps: usize },
}

/// What the response makes of the last trial (see [`Response::verdict`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The step's end.
    Converged,
    /// On with the next iteration; in Newton steps, on a tangent factorized at the last trial (`refactor`)
    /// or on the factor that solved the last iteration.
    Continue { refactor: bool },
    /// This attempt at the step stops (a mechanism under load, a set that cycles).
    Failed,
}

/// Where the loop ended.
pub(crate) enum Outcome {
    Converged {
        iterations: usize,
        unbalance: f64,
        state: State,
    },
    /// `best`: the iterate with the lowest unbalance in the last attempt at a step, if finite (the caller
    /// decides what to use: it is not an equilibrium). `reached`: the state at the end of the last step that
    /// converged (its `level` below 1), None when none did.
    NotConverged {
        iterations: usize,
        last: f64,
        best: Option<(f64, State)>,
        reached: Option<State>,
    },
}

/// The displacements on the equations a case starts from (a continued case: the end of the case it
/// continues), at load level 0; the first solve is then on the tangent there.
pub(crate) struct Start {
    pub u_eq: Vec<f64>,
}

/// [`solve_from`] from no displacement.
pub(crate) fn solve(
    response: &mut dyn Response,
    factors: &mut Factors,
    control: Control,
    policy: &Policy,
) -> Outcome {
    solve_from(response, factors, control, policy, None)
}

/// Solves the structure's response to its load in load steps. Each step goes to its level (k / steps,
/// exactly 1 at the last) from the end of the step before: constant-stiffness iterations on the base factor
/// from the step's start; when they stop without converging ([`Policy::leave_constant`] or out of them), from
/// the step's start again as Newton steps, the first on the base factor, each later one on the tangent at
/// the last trial or on the factor before, as the response's verdict says. With [`Policy::constant`] 0 the
/// Newton steps come at once. A step ends when the response's verdict ([`Response::verdict`]) is converged.
/// A non-finite unbalance ends the attempt at once, and so do Newton steps given up (out of them,
/// [`Policy::newton_stalled`], a tangent that cannot be factorized, the case's factorizations used up, or
/// the verdict failed). A failed attempt is tried again from the last step's end with half the step
/// (at most [`Policy::halvings`] times over the case); without a halving left, the loop ends. The iterations
/// are counted over all steps; the best iterate is the attempt's own, kept across its restart.
///
/// The first step from no displacement starts with the unbalance the load at its level (no trial there);
/// any other step (or a start, [`Start`]) starts with one trial at the step's start and its level, not
/// counted as an iteration. From a start, the first solve is on the tangent at the start.
pub(crate) fn solve_from(
    response: &mut dyn Response,
    factors: &mut Factors,
    control: Control,
    policy: &Policy,
    start: Option<Start>,
) -> Outcome {
    let Control::Load { steps } = control;
    assert!(steps >= 1, "at least one load step");
    let n = response.load().len();
    let from_zero = start.is_none();
    let mut u_eq = start.map_or_else(|| vec![0.0f64; n], |s| s.u_eq);
    let mut r = vec![0.0f64; n];
    let mut it = 0;
    let mut factorizations = 0;
    let mut halvings = 0;
    // The levels still to reach, the next last; the level reached, its displacements and its state (only
    // kept when steps may be halved).
    let mut targets: Vec<f64> = (1..=steps)
        .rev()
        .map(|step| {
            if step == steps {
                1.0
            } else {
                step as f64 / steps as f64
            }
        })
        .collect();
    let mut at = 0.0f64;
    let mut at_u = (policy.halvings > 0).then(|| u_eq.clone());
    let mut reached: Option<State> = None;
    while let Some(&level) = targets.last() {
        // The step's start: its displacements and its unbalance (from no displacement, the whole load).
        let start_unbalance = if from_zero && at == 0.0 {
            if level == 1.0 {
                r.copy_from_slice(response.load());
            } else {
                for (a, b) in r.iter_mut().zip(response.load()) {
                    *a = level * b;
                }
            }
            1.0
        } else {
            response.trial(&u_eq, level, &mut r)
        };
        let start = (u_eq.clone(), r.clone());
        response.begin_attempt(start_unbalance);
        factors.use_base();
        if !from_zero && at == 0.0 {
            factorizations += 1;
            if factors.refactor(response.tangent()).is_err() {
                factors.use_base();
            }
        }
        let attempt = attempt(
            response,
            factors,
            policy,
            &mut u_eq,
            &mut r,
            start,
            level,
            &mut it,
            &mut factorizations,
        );
        match attempt {
            Ok(unbalance) => {
                targets.pop();
                if targets.is_empty() {
                    return Outcome::Converged {
                        iterations: it,
                        unbalance,
                        state: response.state(),
                    };
                }
                at = level;
                if let Some(at_u) = &mut at_u {
                    at_u.copy_from_slice(&u_eq);
                    reached = Some(response.state());
                }
            }
            Err((last, best)) => {
                let budget = factorizations < policy.factorizations;
                match &at_u {
                    Some(at_u) if halvings < policy.halvings && budget => {
                        halvings += 1;
                        u_eq.copy_from_slice(at_u);
                        targets.push(at + 0.5 * (level - at));
                    }
                    _ => {
                        return Outcome::NotConverged {
                            iterations: it,
                            last,
                            best,
                            reached,
                        };
                    }
                }
            }
        }
    }
    unreachable!("the last step returns")
}

/// One attempt at a load step from `start` (its displacements and unbalance, also in `u_eq` and `r`): Ok
/// with the last unbalance when converged, else the last unbalance and the attempt's best iterate.
#[allow(clippy::too_many_arguments)]
fn attempt(
    response: &mut dyn Response,
    factors: &mut Factors,
    policy: &Policy,
    u_eq: &mut [f64],
    r: &mut [f64],
    start: (Vec<f64>, Vec<f64>),
    level: f64,
    it: &mut usize,
    factorizations: &mut usize,
) -> Result<f64, (f64, Option<(f64, State)>)> {
    // The relative unbalance of each constant-stiffness iteration; then the Newton steps taken (None
    // before them).
    let mut constant: Vec<f64> = Vec::new();
    let mut newton: Option<usize> = (policy.constant == 0).then_some(0);
    // The relative unbalance after each Newton step.
    let mut newton_unbalance: Vec<f64> = Vec::new();
    // The iterate with the lowest unbalance so far (finite).
    let mut best: Option<(f64, State)> = None;
    loop {
        *it += 1;
        let mut du = r.to_vec();
        factors.solve(&mut du);
        for (a, b) in u_eq.iter_mut().zip(&du) {
            *a += b;
        }
        let last = response.trial(u_eq, level, r);
        let verdict = response.verdict(last, policy, factors.mended());
        if verdict == Verdict::Converged {
            return Ok(last);
        }
        if !last.is_finite() || verdict == Verdict::Failed {
            return Err((last, best));
        }
        if best.as_ref().is_none_or(|b| last < b.0) {
            best = Some((last, response.state()));
        }
        match &mut newton {
            None => {
                constant.push(last);
                if constant.len() >= policy.constant || (policy.leave_constant)(&constant) {
                    // Again from the step's start, as Newton steps: the first on the base factor.
                    newton = Some(0);
                    u_eq.copy_from_slice(&start.0);
                    r.copy_from_slice(&start.1);
                    factors.use_base();
                }
            }
            Some(taken) => {
                *taken += 1;
                newton_unbalance.push(last);
                let Verdict::Continue { refactor } = verdict else {
                    unreachable!("converged and failed have returned")
                };
                // Out of steps, or the unbalance has stopped falling: no use factorizing again.
                if *taken >= policy.newton || (policy.newton_stalled)(&newton_unbalance) {
                    return Err((last, best));
                }
                if refactor {
                    if *factorizations >= policy.factorizations {
                        return Err((last, best));
                    }
                    *factorizations += 1;
                    if factors.refactor(response.tangent()).is_err() {
                        return Err((last, best));
                    }
                }
            }
        }
    }
}
