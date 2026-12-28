//! The factors the solution loop solves with.

use crate::sparse::{Factor, Mended, SymMatrix, WORST_KEPT};

/// What the tangent factorizations of a case showed, kept over the case for the run log (`refactor` makes
/// each new factor after dropping the one before, and with it what that one showed). Bookkeeping only: no
/// solve, verdict or number reads it.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct FactorRecord {
    /// Tangents factorized, those that failed included.
    pub factorizations: usize,
    /// The equation of each tangent that could not be factorized (a pivot nearly zero, not mended), in turn.
    pub failed: Vec<usize>,
    /// Tangents with negative pivots, and the most negative pivots of any one with the equation of its
    /// first (elimination order).
    pub with_negative: usize,
    pub most_negative: Option<(usize, usize)>,
    /// The smallest pivot ratios d_j / K_jj over the case's tangents, each equation once with its smallest,
    /// at most [`WORST_KEPT`], smallest first (ties by equation).
    pub worst: Vec<(f64, usize)>,
    /// The mended equations over the case's tangents, each once with its smallest ratio, by equation.
    pub mended: Vec<Mended>,
}

impl FactorRecord {
    fn add_worst(&mut self, ratio: f64, equation: usize) {
        if let Some(at) = self.worst.iter().position(|w| w.1 == equation) {
            if !(ratio < self.worst[at].0) {
                return;
            }
            self.worst.remove(at);
        }
        let at = self
            .worst
            .partition_point(|w| w.0.total_cmp(&ratio).then(w.1.cmp(&equation)).is_lt());
        self.worst.insert(at, (ratio, equation));
        self.worst.truncate(WORST_KEPT);
    }

    fn add_mended(&mut self, m: &Mended) {
        match self
            .mended
            .binary_search_by_key(&m.equation, |x| x.equation)
        {
            Ok(at) => {
                if m.ratio < self.mended[at].ratio {
                    self.mended[at].ratio = m.ratio;
                }
            }
            Err(at) => self.mended.insert(at, *m),
        }
    }

    /// Takes in one factorization made outside [`Factors`] (a direct history's effective tangent): the factor,
    /// its negative pivots and the first one's equation, the equations mended in it.
    pub(crate) fn made(
        &mut self,
        factor: &Factor,
        negative: usize,
        first_negative: Option<usize>,
        mended: &[Mended],
    ) {
        self.factorizations += 1;
        for m in mended {
            self.add_mended(m);
        }
        self.add(factor, negative, first_negative);
    }

    /// Takes in one factorization made outside [`Factors`] that failed at `equation` (a pivot nearly zero).
    pub(crate) fn failed_at(&mut self, equation: usize) {
        self.factorizations += 1;
        self.failed.push(equation);
    }

    /// Takes in what one tangent's factorization showed.
    fn add(&mut self, factor: &Factor, negative: usize, first_negative: Option<usize>) {
        for &(ratio, equation) in factor.worst_equations() {
            self.add_worst(ratio, equation);
        }
        if negative > 0 {
            self.with_negative += 1;
            if self.most_negative.is_none_or(|(n, _)| negative > n) {
                self.most_negative = Some((negative, first_negative.unwrap_or(0)));
            }
        }
    }
}

/// The base factor (the stiffness without the nonlinear part, factorized by the run) and at most one
/// tangent's: a new tangent's factor is made only after the one before is dropped, so one is in memory
/// besides the base at a time. The base is never freed here.
pub(crate) struct Factors<'a> {
    base: &'a Factor,
    tangent: Option<Factor>,
    /// Mended factorization: the model's "continue when unstable".
    mend: bool,
    /// The equations mended in the base factor and in the tangent's.
    base_mended: Vec<usize>,
    tangent_mended: Vec<usize>,
    /// The latest tangent factor's negative pivot count and first negative pivot equation.
    tangent_negative: (usize, Option<usize>),
    record: FactorRecord,
}

impl<'a> Factors<'a> {
    pub(crate) fn new(base: &'a Factor, mend: bool) -> Factors<'a> {
        Factors {
            base,
            tangent: None,
            mend,
            base_mended: Vec::new(),
            tangent_mended: Vec::new(),
            tangent_negative: (0, None),
            record: FactorRecord::default(),
        }
    }

    /// The equations mended in the base factor, for [`Factors::mended`].
    pub(crate) fn with_base_mended(mut self, equations: Vec<usize>) -> Factors<'a> {
        self.base_mended = equations;
        self
    }

    /// The equations mended in the factor [`Factors::solve`] uses.
    pub(crate) fn mended(&self) -> &[usize] {
        if self.tangent.is_some() {
            &self.tangent_mended
        } else {
            &self.base_mended
        }
    }

    /// What the case's tangent factorizations showed so far (see [`FactorRecord`]).
    pub(crate) fn record(&self) -> &FactorRecord {
        &self.record
    }

    /// The latest tangent factor's negative pivots: `(count, first_equation)` (0 and None without a tangent).
    pub(crate) fn negative_pivots(&self) -> (usize, Option<usize>) {
        self.tangent_negative
    }

    /// Solves in place: on the tangent when there is one, else on the base.
    pub(crate) fn solve(&self, v: &mut [f64]) {
        self.tangent.as_ref().unwrap_or(self.base).solve(v);
    }

    /// Pass the last successful tangent to the next equilibrium of a hold.
    pub(crate) fn into_tangent(self) -> Option<Factor> {
        self.tangent
    }

    /// Back to the base: the tangent's factor dropped.
    pub(crate) fn use_base(&mut self) {
        self.tangent = None;
        self.tangent_negative = (0, None);
    }

    /// Factorizes the tangent `m` (indefinite, mended when the model asks), the one before dropped first.
    /// Err: a pivot nearly zero, not mended; there is then no tangent, the next solve is on the base.
    pub(crate) fn refactor(&mut self, m: SymMatrix) -> Result<(), ()> {
        drop(self.tangent.take());
        self.tangent_mended.clear();
        self.tangent_negative = (0, None);
        self.record.factorizations += 1;
        let (f, _, negative, first_negative) = if self.mend {
            let (f, found) = m.factorize_indefinite_mended();
            self.tangent_mended = found.iter().map(|x| x.equation).collect();
            for x in &found {
                self.record.add_mended(x);
            }
            f
        } else {
            match m.factorize_indefinite() {
                Ok(f) => f,
                Err(equation) => {
                    self.record.failed.push(equation);
                    return Err(());
                }
            }
        };
        self.record.add(&f, negative, first_negative);
        self.tangent_negative = (negative, first_negative);
        self.tangent = Some(f);
        Ok(())
    }
}
