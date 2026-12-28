use super::*;

/// Why the structure is evaluated (one call of `NonlinearDirect::trial`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Evaluation {
    /// At a substep's start (a Newton evaluation outside any iteration).
    Start,
    /// At an iteration's full Newton step (the first evaluation of the iteration).
    Newton,
    /// At a kink fraction of the line search.
    Kink,
    /// At a halving trial of the line search.
    Halving,
}

/// Structure evaluations of a nonlinear direct history, by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Evaluations {
    /// At each substep's start and at each iteration's full Newton step.
    pub(super) newton: usize,
    /// At the kink fractions of the line search.
    pub(super) kink: usize,
    /// At the halving trials of the line search.
    pub(super) halving: usize,
}

impl Evaluations {
    pub(super) fn total(&self) -> usize {
        self.newton + self.kink + self.halving
    }

    pub(super) fn add(&mut self, kind: Evaluation) {
        match kind {
            Evaluation::Start | Evaluation::Newton => self.newton += 1,
            Evaluation::Kink => self.kink += 1,
            Evaluation::Halving => self.halving += 1,
        }
    }
}

/// A nonlinear direct case's structure evaluations over the whole case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct LineSearchCounts {
    pub(super) evaluations: Evaluations,
    /// The most evaluations in one iteration: its full Newton step and its line-search trials.
    pub(super) most_in_iteration: usize,
    /// The kink lists longer than `KINK_TRIALS`, cut by `kink_trials`.
    pub(super) lists_cut: usize,
    /// The longest of those lists, as collected.
    pub(super) longest_cut: usize,
}

impl LineSearchCounts {
    /// The counts as the summary line gives them (`halved` for the halving trials, so that the
    /// summary names substep halvings alone as `halving(s)`); the cut lists only when there are
    /// any.
    pub(super) fn summary(&self) -> String {
        let e = &self.evaluations;
        let mut text = format!(
            "{} evaluation(s) (Newton {}, kink {}, halved {}; at most {} in one iteration)",
            e.total(),
            e.newton,
            e.kink,
            e.halving,
            self.most_in_iteration
        );
        if self.lists_cut > 0 {
            text.push_str(&format!(
                ", kink lists over {KINK_TRIALS}: {} (longest {})",
                self.lists_cut, self.longest_cut
            ));
        }
        text
    }
}

/// The most kink fractions an iteration's line search tries.
pub(super) const KINK_TRIALS: usize = 8;
/// The most halving trials of an iteration's line search.
pub(super) const HALVING_TRIALS: usize = 30;
/// The default cap on all line-search trials of one iteration, kinks and halvings together.
pub(super) const DEFAULT_TRIALS_CAP: usize = KINK_TRIALS + HALVING_TRIALS;
/// Two kink fractions closer than this (in step fraction) are one trial.
pub(super) const KINK_NEAR: f64 = 1e-9;

/// The kink fractions an iteration's line search tries, from the list collected over the
/// components (`raw`, in step fraction).
///
/// A list of `KINK_TRIALS` or fewer is tried as collected: in its order, duplicates included. A
/// longer list is sorted ascending and a value within `KINK_NEAR` of the last value kept is
/// dropped (the smaller stays); if `KINK_TRIALS` or fewer remain, all are tried in ascending
/// order, otherwise `KINK_TRIALS` spread evenly over the sorted list, at indices
/// round(k (m - 1) / (KINK_TRIALS - 1)) for k = 0..KINK_TRIALS, where m is the length after the
/// drop: the smallest fraction (the first knot crossed) and the largest are always tried.
pub(super) fn kink_trials(raw: &[f64]) -> Vec<f64> {
    if raw.len() <= KINK_TRIALS {
        return raw.to_vec();
    }
    let mut sorted = raw.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mut kept: Vec<f64> = Vec::with_capacity(sorted.len());
    for f in sorted {
        if kept.last().is_some_and(|&last| f - last <= KINK_NEAR) {
            continue;
        }
        kept.push(f);
    }
    let m = kept.len();
    if m <= KINK_TRIALS {
        return kept;
    }
    let span = KINK_TRIALS - 1;
    (0..KINK_TRIALS)
        .map(|k| kept[(2 * k * (m - 1) + span) / (2 * span)])
        .collect()
}

impl<'a> NonlinearDirect<'a> {
    /// The kink fractions to try for a collected list, counting the lists that are cut.
    pub(super) fn kink_list(&self, raw: &[f64]) -> Vec<f64> {
        if raw.len() > KINK_TRIALS {
            let mut case = self.line_search.get();
            case.lists_cut += 1;
            case.longest_cut = case.longest_cut.max(raw.len());
            self.line_search.set(case);
        }
        kink_trials(raw)
    }
}

impl NonlinearDirect<'_> {
    /// Search along the correction. None means the unloading tangent was
    /// switched at the current iterate, so solve again before moving.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn search(
        &self,
        h: f64,
        state: &NonlinearState,
        predictor: &Predictor,
        du_step: &[f64],
        du: &[f64],
        last: &mut NonlinearTrial,
        switched_here: bool,
        cand: &mut [f64],
        cand_trial: NonlinearTrial,
        r: &[f64],
        r_cand: &[f64],
        r_try: &mut [f64],
    ) -> Option<(Vec<f64>, Vec<f64>, NonlinearTrial)> {
        let n = state.u.len();
        let w = self.weight;
        // Full Newton step did not reduce the residual (overshot a stiffness kink such as a
        // frame hinge's unloading band or a Takeda zero-force crossing).
        // 1) If starting at a committed memory point `d_kept` and the trial step reverses
        //    a memory component onto its unloading branch, switch that component's tangent
        //    to its unloading slope at the current iterate and re-solve before moving.
        let mut did_switch = false;
        let mut kink_fracs: Vec<f64> = Vec::new();
        if let Some(laws) = self.laws {
            let u_cur_star: Vec<f64> = (0..n).map(|i| state.u[i] + w * du_step[i]).collect();
            let u_cand_star: Vec<f64> = (0..n).map(|i| state.u[i] + w * cand[i]).collect();
            let u_cur_full = scatter_displacements(self.structure, &u_cur_star, self.n_nodes);
            let u_cand_full = scatter_displacements(self.structure, &u_cand_star, self.n_nodes);
            let mut next_set = last.set.clone();
            let mut next_slopes = last.slopes.clone();
            for (i, c) in laws.components.iter().enumerate() {
                let Law::Memory(hyst) = &c.law else {
                    continue;
                };
                let m = state.kept.memory[i].as_ref().expect("committed memory");
                let d_kept = state.kept.d[i];
                let d_cur = c.deformations(&u_cur_full, state.kept.free[i]).own;
                let d_cand = c.deformations(&u_cand_full, state.kept.free[i]).own;
                let dd_try = d_cand - d_cur;
                if dd_try == 0.0 || !dd_try.is_finite() {
                    continue;
                }
                let dir = if dd_try > 0.0 { 1i8 } else { -1i8 };
                let d_scale = d_kept
                    .abs()
                    .max(hyst.backbone.first(0)[0].abs())
                    .max(hyst.backbone.first(1)[0].abs())
                    .max(1e-12);
                let at_kept = (d_cur - d_kept).abs() <= 1e-12 * d_scale;
                let ahead = hyst.ahead(m, d_kept, dir);
                if at_kept && !switched_here {
                    let k_tol = 1e-12 * ahead.tangent.abs().max(last.slopes[i].abs()).max(1.0);
                    if ahead.branch != last.set[i] || (ahead.tangent - last.slopes[i]).abs() > k_tol
                    {
                        next_set[i] = ahead.branch;
                        next_slopes[i] = ahead.tangent;
                        did_switch = true;
                    }
                }
                // Collect kink-midpoint fractions if the trial step jumps across `d_kept`
                // or across the piece `[d_kept, ahead.end]`.
                if ahead.end.is_finite() {
                    let d_mid = 0.5 * (d_kept + ahead.end);
                    let f_mid = (d_mid - d_cur) / dd_try;
                    if f_mid > 1e-12 && f_mid < 1.0 {
                        kink_fracs.push(f_mid);
                    }
                    let f_end = (ahead.end - d_cur) / dd_try;
                    if f_end > 1e-12 && f_end < 1.0 {
                        kink_fracs.push(f_end);
                    }
                }
                let f_kept = (d_kept - d_cur) / dd_try;
                if f_kept > 1e-12 && f_kept < 1.0 {
                    kink_fracs.push(f_kept);
                }
            }
            if did_switch {
                last.set = next_set;
                last.slopes = next_slopes;
                return None;
            }
        }

        let kinks = self.kink_list(&kink_fracs);
        let mut best_cand = cand.to_vec();
        let mut best_r = r_cand.to_vec();
        let mut best_trial = cand_trial;
        let evaluate = |kind, frac: f64, cand: &mut [f64], residual: &mut [f64]| {
            for i in 0..n {
                cand[i] = du_step[i] + frac * du[i];
            }
            self.trial(
                kind,
                h,
                cand,
                &state.u,
                &state.v,
                &predictor.u_tilde,
                &predictor.v_pred,
                &predictor.q_star,
                &state.kept,
                residual,
            )
        };
        // 2) Search for zero work of the unbalance along the Newton correction.
        // The endpoints are already evaluated. Until a sign change, back up
        // towards zero. Once bracketed, keep the half containing the root.
        let g0 = dot(du, r);
        let limit = self.search_tolerance * g0.abs();
        let balanced = |g: f64| limit.is_finite() && g.abs() <= limit;
        let opposite = |g: f64| g.is_finite() && g.is_sign_positive() != g0.is_sign_positive();
        let g1 = dot(du, r_cand);
        let mut bracketed = opposite(g1);
        let (mut lo, mut hi) = (0.0, 1.0);
        let mut halvings = 0;
        let budget = if balanced(g1) && best_trial.rel.is_finite() {
            0
        } else {
            self.trials_cap
        };
        for _ in 0..budget {
            // Prefer a crossing near the midpoint. The middle half guarantees
            // contraction even for clustered knots. Never evaluate an endpoint twice.
            let mid = 0.5 * (lo + hi);
            let kink = kinks
                .iter()
                .copied()
                .filter(|&s| (s - mid).abs() <= 0.25 * (hi - lo))
                .min_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs()));
            let (frac, kind) = if let Some(s) = kink {
                (s, Evaluation::Kink)
            } else {
                if !bracketed && halvings == HALVING_TRIALS {
                    break;
                }
                halvings += 1;
                (mid, Evaluation::Halving)
            };
            if frac <= lo || frac >= hi {
                break;
            }
            let tr = evaluate(kind, frac, cand, r_try);
            let g = dot(du, r_try);
            // At the cap or with no bracket, fall back to the smallest finite
            // residual seen. A successful work test takes precedence.
            let accept = tr.rel.is_finite() && (balanced(g) || tr.rel <= self.tol);
            if accept
                || (tr.rr.is_finite() && (!best_trial.rr.is_finite() || tr.rr < best_trial.rr))
            {
                best_cand.copy_from_slice(cand);
                best_r.copy_from_slice(r_try);
                best_trial = tr;
            }
            if accept {
                break;
            }
            if opposite(g) {
                hi = frac;
                bracketed = true;
            } else if bracketed && g.is_finite() {
                lo = frac;
            } else {
                hi = frac;
                bracketed = false;
            }
        }

        Some((best_cand, best_r, best_trial))
    }
}
