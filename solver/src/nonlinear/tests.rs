//! The loop's control sequence, on a made-up response of one equation: the base factor is 1, each tangent's
//! factor a power of two, and every trial sets the unbalance to 1; so each iteration's step tells which factor
//! solved it, and the value it starts from tells where the iteration started. The policy is P-Delta's
//! (`cases::pdelta::geometric`), written out here: the loop knows no client.

use std::sync::Arc;

use super::*;
use crate::sparse::{Factor, Pattern, SymMatrix};

fn one(value: f64) -> SymMatrix {
    let mut m = SymMatrix::new(Arc::new(Pattern::new(&[Vec::new()], &[1])));
    m.add(0, 0, value);
    m
}

fn base() -> Factor {
    one(1.0).factorize().unwrap().0
}

/// Returns the scripted relative unbalances in turn; records the displacement of every trial.
struct Scripted {
    load: Vec<f64>,
    unbalance: Vec<f64>,
    /// A tangent that is zero: its factorization fails unless mended.
    singular: bool,
    trials: Vec<f64>,
    levels: Vec<f64>,
    /// The verdict on each trial in turn, in place of the policy's tolerance (when given).
    verdicts: Option<Vec<Verdict>>,
    /// The equations mended in the factor of each trial's iteration, as the loop reports them.
    mended: Vec<Vec<usize>>,
    /// Attempts begun.
    attempts: usize,
}

impl Scripted {
    fn new(unbalance: &[f64]) -> Scripted {
        Scripted {
            load: vec![1.0],
            unbalance: unbalance.to_vec(),
            singular: false,
            trials: Vec::new(),
            levels: Vec::new(),
            verdicts: None,
            mended: Vec::new(),
            attempts: 0,
        }
    }

    /// Scripted verdicts too (one per trial that is an iteration, in turn).
    fn judged(unbalance: &[f64], verdicts: &[Verdict]) -> Scripted {
        Scripted {
            verdicts: Some(verdicts.to_vec()),
            ..Scripted::new(unbalance)
        }
    }
}

impl Response for Scripted {
    fn load(&self) -> &[f64] {
        &self.load
    }

    fn trial(&mut self, u_eq: &[f64], level: f64, r: &mut [f64]) -> f64 {
        self.trials.push(u_eq[0]);
        self.levels.push(level);
        r[0] = 1.0;
        self.unbalance[self.trials.len() - 1]
    }

    fn tangent(&mut self) -> SymMatrix {
        if self.singular {
            one(0.0)
        } else {
            one(2f64.powi(self.trials.len() as i32))
        }
    }

    fn state(&self) -> State {
        State {
            u: vec![*self.trials.last().unwrap()],
            axial: Vec::new(),
            level: *self.levels.last().unwrap(),
        }
    }

    fn verdict(&mut self, last: f64, policy: &Policy, mended: &[usize]) -> Verdict {
        self.mended.push(mended.to_vec());
        match &mut self.verdicts {
            Some(v) => v.remove(0),
            None if last <= policy.tolerance => Verdict::Converged,
            None => Verdict::Continue { refactor: true },
        }
    }

    fn begin_attempt(&mut self, _: f64) {
        self.attempts += 1;
    }
}

/// Grown twice in a row, the first comparison not counted.
fn grown_twice(u: &[f64]) -> bool {
    let n = u.len();
    n >= 4 && u[n - 1] > u[n - 2] && u[n - 2] > u[n - 3]
}

/// None of the last four below the lowest before them.
fn four_without_a_new_lowest(u: &[f64]) -> bool {
    let n = u.len();
    n > 4 && {
        let lowest = u[..n - 4].iter().cloned().fold(f64::INFINITY, f64::min);
        u[n - 4..].iter().all(|x| !(*x < lowest))
    }
}

const POLICY: Policy = Policy {
    tolerance: 1e-4,
    constant: 10,
    newton: 40,
    leave_constant: grown_twice,
    newton_stalled: four_without_a_new_lowest,
    halvings: 0,
    factorizations: usize::MAX,
};

/// Newton at once, no stall rule, up to three halvings and eight factorizations: a nonlinear case's kind
/// of policy.
fn never(_: &[f64]) -> bool {
    false
}

const NEWTON_AT_ONCE: Policy = Policy {
    tolerance: 1e-4,
    constant: 0,
    newton: 10,
    leave_constant: never,
    newton_stalled: never,
    halvings: 3,
    factorizations: 8,
};

fn run(response: &mut Scripted, mend: bool, policy: &Policy) -> Outcome {
    run_steps(response, mend, policy, 1)
}

fn run_steps(response: &mut Scripted, mend: bool, policy: &Policy, steps: usize) -> Outcome {
    let base = base();
    let mut factors = Factors::new(&base, mend);
    solve(response, &mut factors, Control::Load { steps }, policy)
}

/// The best iterate of an outcome that did not converge: (its unbalance, its displacement).
fn best(outcome: &Outcome) -> Option<(f64, f64)> {
    match outcome {
        Outcome::NotConverged { best, .. } => best.as_ref().map(|(b, s)| (*b, s.u[0])),
        Outcome::Converged { .. } => panic!("converged"),
    }
}

fn iterations(outcome: &Outcome) -> usize {
    match outcome {
        Outcome::Converged { iterations, .. } | Outcome::NotConverged { iterations, .. } => {
            *iterations
        }
    }
}

#[test]
fn constant_stiffness_converges_on_the_base_factor() {
    let mut r = Scripted::new(&[0.5, 0.1, 1e-5]);
    let outcome = run(&mut r, true, &POLICY);
    assert!(matches!(outcome, Outcome::Converged { iterations: 3, .. }));
    // Each step on the base factor: 1, from where the last ended.
    assert_eq!(r.trials, [1.0, 2.0, 3.0]);
    let Outcome::Converged {
        state, unbalance, ..
    } = outcome
    else {
        unreachable!()
    };
    assert_eq!((unbalance, state.u[0]), (1e-5, 3.0));
}

#[test]
fn growing_twice_restarts_from_zero_with_newton_the_first_step_on_the_base() {
    // Three rises: left after the fourth; the restart's first step on the base (from 0 to 1), then on the
    // tangent at that trial (the fifth: 2^5), then on the tangent at the sixth (2^6).
    let mut r = Scripted::new(&[0.5, 0.6, 0.7, 0.8, 0.4, 0.3, 1e-6]);
    let outcome = run(&mut r, true, &POLICY);
    assert!(matches!(outcome, Outcome::Converged { iterations: 7, .. }));
    assert_eq!(
        r.trials,
        [
            1.0,
            2.0,
            3.0,
            4.0,
            1.0,
            1.0 + 1.0 / 32.0,
            1.0 + 1.0 / 32.0 + 1.0 / 64.0
        ]
    );
}

#[test]
fn out_of_constant_stiffness_iterations_restarts_too() {
    let mut unbalance: Vec<f64> = (0..10).map(|i| 0.5 - 0.01 * i as f64).collect();
    unbalance.push(1e-6);
    let mut r = Scripted::new(&unbalance);
    let outcome = run(&mut r, true, &POLICY);
    assert_eq!(iterations(&outcome), 11);
    assert_eq!(r.trials[9..], [10.0, 1.0]);
}

#[test]
fn a_stall_gives_up_with_the_best_of_the_constant_stiffness_phase() {
    // Grown twice after the second (the lowest): left after the fourth. The four Newton steps after the
    // first bring no new lowest of their own: given up after the fifth (the ninth iteration), with the
    // second iterate.
    let mut r = Scripted::new(&[0.3, 0.2, 0.25, 0.3, 0.35, 0.5, 0.6, 0.6, 0.7]);
    let outcome = run(&mut r, true, &POLICY);
    assert_eq!(iterations(&outcome), 9);
    assert_eq!(best(&outcome), Some((0.2, 2.0)));
    let Outcome::NotConverged { last, .. } = outcome else {
        unreachable!()
    };
    assert_eq!(last, 0.7);
}

#[test]
fn newton_gives_up_when_out_of_steps() {
    let policy = Policy {
        newton: 3,
        ..POLICY
    };
    // Falling all along (no stall), left by the count of constant-stiffness iterations: three Newton steps.
    let unbalance: Vec<f64> = (0..20).map(|i| 0.9 - 0.01 * i as f64).collect();
    let mut r = Scripted::new(&unbalance);
    let outcome = run(&mut r, true, &policy);
    assert_eq!(iterations(&outcome), 13);
    // The best is the last one: lower than every constant-stiffness iteration.
    assert_eq!(best(&outcome).map(|b| b.0), Some(unbalance[12]));
}

#[test]
fn a_non_finite_unbalance_gives_up_at_once() {
    let mut r = Scripted::new(&[f64::INFINITY]);
    let outcome = run(&mut r, true, &POLICY);
    assert_eq!(iterations(&outcome), 1);
    assert_eq!(best(&outcome), None);
    let mut r = Scripted::new(&[0.5, 0.4, f64::INFINITY]);
    let outcome = run(&mut r, true, &POLICY);
    assert_eq!(iterations(&outcome), 3);
    assert_eq!(best(&outcome), Some((0.4, 2.0)));
}

#[test]
fn a_tangent_that_cannot_be_factorized_gives_up_unless_mended() {
    let script = [0.5, 0.6, 0.7, 0.8, 0.4, 0.3, 1e-6];
    let mut r = Scripted::new(&script);
    r.singular = true;
    let outcome = run(&mut r, false, &POLICY);
    // Given up at the first Newton factorization: after the restart's first trial.
    assert_eq!(iterations(&outcome), 5);
    assert_eq!(best(&outcome), Some((0.4, 1.0)));
    // Mended, the same tangent is factorized and the steps go on.
    let mut r = Scripted::new(&script);
    r.singular = true;
    assert!(matches!(
        run(&mut r, true, &POLICY),
        Outcome::Converged { iterations: 7, .. }
    ));
}

#[test]
fn a_load_step_starts_from_the_end_of_the_one_before() {
    // Two steps. The first, to 1/2, from no displacement with the unbalance half the load (no trial there),
    // converged at once. The second starts with a trial at that end and level 1, not counted, then converges
    // at once from there.
    let mut r = Scripted::new(&[1e-6, 0.5, 1e-6]);
    let outcome = run_steps(&mut r, true, &POLICY, 2);
    assert_eq!(iterations(&outcome), 2);
    assert_eq!(r.trials, [0.5, 0.5, 1.5]);
    assert_eq!(r.levels, [0.5, 1.0, 1.0]);
}

#[test]
fn each_load_step_restarts_from_its_own_start_on_the_base_factor() {
    // The first step (to 1/2) grows twice: Newton from no displacement again with half the load, then on
    // the tangent at the fifth trial (2^5). The second step starts on the base factor, not that tangent; it
    // grows twice too, and its Newton restart goes back to its own start (0.53125), not to zero.
    let mut r = Scripted::new(&[
        0.5, 0.6, 0.7, 0.8, 0.4, 1e-6, // the first step
        0.9, 0.5, 0.6, 0.7, 0.8, 1e-6, // the second: its start, four iterations, the restart
    ]);
    let outcome = run_steps(&mut r, true, &POLICY, 2);
    assert_eq!(iterations(&outcome), 11);
    let first = 0.5 + 1.0 / 32.0;
    assert_eq!(
        r.trials,
        [
            0.5,
            1.5,
            2.5,
            3.5,
            0.5,
            first,
            first,
            first + 1.0,
            first + 2.0,
            first + 3.0,
            first + 4.0,
            first + 1.0
        ]
    );
    assert_eq!(&r.levels[..6], [0.5; 6]);
    assert_eq!(&r.levels[6..], [1.0; 6]);
}

/// The state the loop ended in short of the whole load: (its level, its displacement).
fn reached(outcome: &Outcome) -> Option<(f64, f64)> {
    match outcome {
        Outcome::NotConverged { reached, .. } => reached.as_ref().map(|s| (s.level, s.u[0])),
        Outcome::Converged { .. } => panic!("converged"),
    }
}

const GO: Verdict = Verdict::Continue { refactor: true };
const SAME: Verdict = Verdict::Continue { refactor: false };

#[test]
fn newton_at_once_has_no_constant_stiffness_phase() {
    // The first solve on the base (0 to 1), the second on the tangent at the first trial (2^1).
    let mut r = Scripted::new(&[0.5, 1e-6]);
    let outcome = run(&mut r, true, &NEWTON_AT_ONCE);
    assert!(matches!(outcome, Outcome::Converged { iterations: 2, .. }));
    assert_eq!(r.trials, [1.0, 1.5]);
}

#[test]
fn the_verdict_decides_convergence_and_the_factor() {
    // Unbalances below the tolerance that the verdict does not accept go on; a verdict that keeps the
    // factor solves again on it (the tangent at the second trial, 2^2, twice), then converges whatever the
    // unbalance.
    let mut r = Scripted::judged(
        &[1e-6, 1e-7, 1e-8, 0.9],
        &[GO, GO, SAME, Verdict::Converged],
    );
    let outcome = run(&mut r, true, &NEWTON_AT_ONCE);
    let Outcome::Converged {
        iterations,
        unbalance,
        ..
    } = outcome
    else {
        panic!("not converged")
    };
    assert_eq!((iterations, unbalance), (4, 0.9));
    assert_eq!(r.trials, [1.0, 1.5, 1.75, 2.0]);
}

#[test]
fn the_verdict_hands_the_loop_the_mended_equations() {
    // The base's mended equations for the first solve; a zero tangent, mended, for the second.
    let mut r = Scripted::new(&[0.5, 1e-6]);
    r.singular = true;
    let base = base();
    let mut factors = Factors::new(&base, true).with_base_mended(vec![7]);
    let outcome = solve(
        &mut r,
        &mut factors,
        Control::Load { steps: 1 },
        &NEWTON_AT_ONCE,
    );
    assert!(matches!(outcome, Outcome::Converged { .. }));
    assert_eq!(r.mended, [vec![7], vec![0]]);
}

#[test]
fn a_failed_step_is_halved_and_the_last_converged_state_returned() {
    // To 1: failed at once. To 1/2: converged after one iteration (0 to 1/2 on the base). To 1 from there:
    // failed. To 3/4: failed. To 5/8: failed. Out of halvings: the state at 1/2.
    let f = Verdict::Failed;
    let mut r = Scripted::judged(&[0.5; 9], &[f, Verdict::Converged, f, f, f]);
    let outcome = run(&mut r, true, &NEWTON_AT_ONCE);
    assert_eq!(iterations(&outcome), 5);
    assert_eq!(reached(&outcome), Some((0.5, 0.5)));
    // Each attempt after the first from zero starts with a trial at its start: the levels of every trial.
    assert_eq!(r.levels, [1.0, 0.5, 1.0, 1.0, 0.75, 0.75, 0.625, 0.625]);
    assert_eq!(r.attempts, 5);
}

#[test]
fn halving_from_zero_starts_each_attempt_from_no_displacement() {
    // Every attempt fails: 1, 1/2, 1/4, 1/8, then out of halvings with nothing reached.
    let mut r = Scripted::judged(&[0.5; 4], &[Verdict::Failed; 4]);
    let outcome = run(&mut r, true, &NEWTON_AT_ONCE);
    assert_eq!(reached(&outcome), None);
    assert_eq!(r.levels, [1.0, 0.5, 0.25, 0.125]);
    // The load at each level copied (no trial at no displacement): each first step from 0 by the level.
    assert_eq!(r.trials, [1.0, 0.5, 0.25, 0.125]);
}

#[test]
fn the_factorizations_of_a_case_are_limited() {
    // Never converging, never failing: eight factorizations (after the first nine solves), then given up
    // with no halving left to pay for.
    let mut r = Scripted::judged(&[0.5; 40], &[GO; 40]);
    let outcome = run(&mut r, true, &NEWTON_AT_ONCE);
    assert_eq!(iterations(&outcome), 9);
    assert_eq!(reached(&outcome), None);
}

#[test]
fn a_start_is_tried_and_its_first_solve_is_on_its_tangent() {
    // From 3 at level 0: a trial there at level 1 (the first trial, 2^1 the tangent), then one solve on
    // it: 3 + 1/2.
    let mut r = Scripted::new(&[0.5, 1e-6]);
    let base = base();
    let mut factors = Factors::new(&base, true);
    let outcome = solve_from(
        &mut r,
        &mut factors,
        Control::Load { steps: 1 },
        &NEWTON_AT_ONCE,
        Some(Start { u_eq: vec![3.0] }),
    );
    assert!(matches!(outcome, Outcome::Converged { iterations: 1, .. }));
    assert_eq!(r.trials, [3.0, 3.5]);
}

/// Two equations: a soft spring `ks` to ground and a stiff bar (1e11) on to a free end. With `ks` negative
/// the second pivot is about `ks`: negative, and 11 digits lost.
fn spring_and_bar(ks: f64) -> SymMatrix {
    let kb = 1e11;
    let pattern = Arc::new(Pattern::new(&[vec![1], vec![0]], &[1, 1]));
    let e = |v: usize| pattern.first_equation(v);
    let mut m = SymMatrix::new(pattern.clone());
    m.add(e(0), e(0), ks + kb);
    m.add(e(0), e(1), -kb);
    m.add(e(1), e(1), kb);
    m
}

#[test]
fn the_factors_keep_what_each_tangent_showed_over_the_case() {
    let base = base();
    let mut factors = Factors::new(&base, false);
    assert_eq!(*factors.record(), Default::default());
    // A tangent with one negative pivot and 11 digits lost.
    assert!(factors.refactor(spring_and_bar(-1.0)).is_ok());
    let (_, cond, negative, first) = spring_and_bar(-1.0).factorize_indefinite().unwrap();
    assert_eq!((negative, first.is_some()), (1, true));
    let after_first = factors.record().clone();
    assert_eq!(after_first.factorizations, 1);
    assert_eq!(after_first.with_negative, 1);
    assert_eq!(after_first.most_negative, Some((1, first.unwrap())));
    assert_eq!(after_first.worst, [(cond.worst_ratio, cond.worst_equation)]);
    assert!(cond.worst_ratio < 1e-10);
    // A sound tangent next, then back to the base: what the first showed is still there.
    assert!(factors.refactor(spring_and_bar(1e3)).is_ok());
    factors.use_base();
    let record = factors.record();
    assert_eq!(record.factorizations, 2);
    assert_eq!(record.with_negative, 1);
    assert_eq!(record.most_negative, after_first.most_negative);
    // The same equation once, with its smaller ratio.
    assert_eq!(record.worst, after_first.worst);
    // A tangent that cannot be factorized: its equation kept, no tangent.
    assert!(factors.refactor(one(0.0)).is_err());
    assert_eq!(factors.record().failed, [0]);
    assert_eq!(factors.record().factorizations, 3);
    assert!(factors.mended().is_empty());
}

#[test]
fn the_factors_keep_the_mended_equations_of_earlier_tangents() {
    let base = base();
    let mut factors = Factors::new(&base, true);
    assert!(factors.refactor(one(0.0)).is_ok());
    assert_eq!(factors.mended(), [0]);
    assert!(factors.refactor(one(2.0)).is_ok());
    // The loop sees only the present tangent's; the record keeps the earlier one's.
    assert!(factors.mended().is_empty());
    let record = factors.record();
    assert_eq!(record.mended.len(), 1);
    assert_eq!(record.mended[0].equation, 0);
    assert!(record.failed.is_empty() && record.worst.is_empty());
}
