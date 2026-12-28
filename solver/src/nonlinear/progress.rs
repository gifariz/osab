//! What a direct history keeps for the run log and `--timing` only:
//! why each tangent was factorized, where the case's time went, the memory it held by kind,
//! and the counts of the substep attempt in progress. Bookkeeping only: no solve, verdict or number reads it.

/// Why a direct history factorized its effective tangent (counted where the factor is made).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FactorReason {
    /// The first of the case.
    Start,
    /// The substep's size changed (a halving, a step grown back, a span's own size).
    Size,
    /// The set changed: a component went onto another branch or segment of its law.
    Branch,
    /// Only the slopes changed: a law's or a fiber's tangent on the same branch.
    Slopes,
    /// The kept policy: the iterations left on the kept factor would cost more than a new one.
    Cost,
}

impl FactorReason {
    /// Every reason, in the order the log lists them.
    pub(crate) const ALL: [FactorReason; 5] = [
        FactorReason::Start,
        FactorReason::Size,
        FactorReason::Branch,
        FactorReason::Slopes,
        FactorReason::Cost,
    ];

    /// Its name in the log.
    pub(crate) fn name(self) -> &'static str {
        match self {
            FactorReason::Start => "start",
            FactorReason::Size => "size",
            FactorReason::Branch => "branch",
            FactorReason::Slopes => "slopes",
            FactorReason::Cost => "cost",
        }
    }
}

/// Factorizations counted by reason.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FactorReasons([usize; FactorReason::ALL.len()]);

impl FactorReasons {
    pub(crate) fn add(&mut self, reason: FactorReason) {
        self.0[reason as usize] += 1;
    }

    pub(crate) fn of(&self, reason: FactorReason) -> usize {
        self.0[reason as usize]
    }

    pub(crate) fn total(&self) -> usize {
        self.0.iter().sum()
    }

    /// As "3 (size 1, branch 2)": the total, then the reasons that occurred, in [`FactorReason::ALL`]'s
    /// order; "0" when there are none.
    pub(crate) fn list(&self) -> String {
        let parts: Vec<String> = FactorReason::ALL
            .iter()
            .filter(|&&r| self.of(r) > 0)
            .map(|&r| format!("{} {}", r.name(), self.of(r)))
            .collect();
        if parts.is_empty() {
            "0".into()
        } else {
            format!("{} ({})", self.total(), parts.join(", "))
        }
    }
}

/// Where a direct history's time went, in seconds of wall clock (0 in the browser build, which has no
/// clock). The parts do not overlap; the case's whole time less their sum is the gap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct HistoryTimes {
    /// Assembling the effective matrix for a factorization.
    pub(crate) assembly: f64,
    /// The laws' and fibers' evaluation: the loop over the components in each trial (one timer for both,
    /// since splitting them would read the clock per component).
    pub(crate) laws: f64,
    /// The rest of each trial: inertia, damping and elastic forces, the unbalance and its measure.
    pub(crate) trial_rest: f64,
    /// Factorizing the effective matrix (with the modal damping's low-rank factor, when there is one).
    pub(crate) factorization: f64,
    /// Solving on the factor.
    pub(crate) solves: f64,
    /// Working out the results at the output steps.
    pub(crate) recovery: f64,
    /// Handing the case's results on at its end (where the caller writes them).
    pub(crate) writing: f64,
}

impl HistoryTimes {
    /// The parts with their names in the log and in `--timing`'s report.
    fn parts(&self) -> [(&'static str, &'static str, f64); 7] {
        [
            (
                "assembly",
                "history: assembly of the effective matrix",
                self.assembly,
            ),
            ("laws and fibers", "history: laws and fibers", self.laws),
            (
                "rest of the trials",
                "history: rest of the trials",
                self.trial_rest,
            ),
            (
                "factorizations",
                "history: factorizations",
                self.factorization,
            ),
            ("solves", "history: solves", self.solves),
            (
                "result recovery",
                "history: result recovery at output steps",
                self.recovery,
            ),
            (
                "writing",
                "history: results handed on (writing)",
                self.writing,
            ),
        ]
    }

    pub(crate) fn sum(&self) -> f64 {
        self.parts().iter().map(|p| p.2).sum()
    }

    /// The run log's line: each part, their sum against the case's `whole` time, and the gap.
    pub(crate) fn line(&self, whole: f64) -> String {
        let parts: Vec<String> = self
            .parts()
            .iter()
            .map(|(name, _, s)| format!("{name} {s:.3}"))
            .collect();
        let sum = self.sum();
        format!(
            "times, s: {}; sum {sum:.3} of the case's {whole:.3} (gap {:.3})",
            parts.join(", "),
            whole - sum
        )
    }

    /// The parts, and the gap as "history: other", as phases of `--timing`'s report (nested in the
    /// history's own phase).
    pub(crate) fn record_phases(&self, whole: f64) {
        for (_, phase, s) in self.parts() {
            crate::timing::phase(phase, s);
        }
        crate::timing::phase("history: other (the gap)", (whole - self.sum()).max(0.0));
    }
}

/// The most memory a direct history held at a time, by kind, in bytes, worked out from the sizes of what it
/// holds (not measured, so the same on every run).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MemoryByKind {
    /// The effective matrix's factor (its entries, as the sparse factor reports them).
    pub(crate) factor: usize,
    /// The modal damping block (n x r) and its low-rank factor.
    pub(crate) modal_damping: usize,
    /// Uncarried stiffness blocks retained to recover link forces.
    pub(crate) link_damping: usize,
    /// The laws' states: committed (memory, deformations, forces, work) and at trials (branches and slopes of
    /// the iterates alive at a time).
    pub(crate) committed: usize,
    pub(crate) trial: usize,
    /// The results kept until the case ends: the rows and their monitor values, the snapshots, the
    /// envelopes.
    pub(crate) rows: usize,
    pub(crate) snapshots: usize,
    pub(crate) envelopes: usize,
}

/// Bytes as MB, for the log.
fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

impl MemoryByKind {
    pub(crate) fn total(&self) -> usize {
        self.factor
            + self.modal_damping
            + self.link_damping
            + self.committed
            + self.trial
            + self.rows
            + self.snapshots
            + self.envelopes
    }

    /// The run log's line, in MB.
    pub(crate) fn line(&self) -> String {
        format!(
            "memory, MB (the most held, from sizes): factor {:.3}, modal damping {:.3}, link damping {:.3}, law states {:.3} \
             committed + {:.3} trial, results kept to the end {:.3} (rows {:.3}, snapshots {:.3}, envelopes \
             {:.3}); {:.3} in all",
            mb(self.factor),
            mb(self.modal_damping),
            mb(self.link_damping),
            mb(self.committed),
            mb(self.trial),
            mb(self.rows + self.snapshots + self.envelopes),
            mb(self.rows),
            mb(self.snapshots),
            mb(self.envelopes),
            mb(self.total())
        )
    }
}

/// The substep attempt in progress (reset at its start), for its progress line.
#[derive(Clone, Debug, Default)]
pub(crate) struct Attempt {
    /// Iterations begun (the constant ones included).
    pub(crate) iterations: usize,
    /// Of them, those on a kept factor (the kept policy's constant phase, K0; 0 under the exact policy).
    pub(crate) constant: usize,
    /// Its factorizations, by reason.
    pub(crate) factorizations: FactorReasons,
    /// The relative unbalance at its last iterate.
    pub(crate) unbalance: f64,
    /// A failed attempt's block for the log: why it failed (made only when the log takes progress lines).
    pub(crate) why: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_count_and_list_in_order() {
        let mut r = FactorReasons::default();
        assert_eq!(r.list(), "0");
        r.add(FactorReason::Branch);
        r.add(FactorReason::Start);
        r.add(FactorReason::Branch);
        assert_eq!(r.total(), 3);
        assert_eq!(r.of(FactorReason::Branch), 2);
        assert_eq!(r.list(), "3 (start 1, branch 2)");
    }

    #[test]
    fn times_line_shows_the_gap() {
        let t = HistoryTimes {
            assembly: 1.0,
            solves: 0.5,
            ..Default::default()
        };
        let line = t.line(2.0);
        assert!(line.contains("assembly 1.000"), "{line}");
        assert!(
            line.ends_with("sum 1.500 of the case's 2.000 (gap 0.500)"),
            "{line}"
        );
    }
}
