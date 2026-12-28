//! The response spectrum of a record: for each period, a single
//! oscillator of that period and damping integrated exactly under the record (the history cases' integrator),
//! from rest, over the record and one period after its end (the free motion after it can raise a long period's
//! peak), read at steps no longer than the record's smallest step and no longer than a twentieth of the period.
//! Its peak is the exact one, not the largest reading: inside each step (the load straight over it) the closed form
//! is followed to where the response turns (its rate is zero; for a pair, x x' + y y'), found by bisection, and its
//! value there counts too, so no peak between two readings is lost. The spectral displacement is that peak and
//! the pseudo-acceleration is it times w^2. A pair: the maximum direction, the largest over time of
//! sqrt(x^2 + y^2) (at any time the largest response over every direction in plan is the length of the vector, so
//! no search over angles is needed); or SRSS, the square root of the sum of the squares of the two components'
//! spectra.

use super::function::Curve;
use super::grid::{grid, same_time};
use super::modal::{integrate, step, Mode};
use crate::model::history::PairSpectrum;

/// One period's spectral displacement and pseudo-acceleration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ordinate {
    pub(crate) displacement: f64,
    pub(crate) pseudo_acceleration: f64,
}

/// An oscillator's response to one record at every time of the reading grid (knots included), with the load
/// just after and just before each time: the exact state anywhere inside a step follows from them.
struct Trace {
    q: Vec<f64>,
    v: Vec<f64>,
    after: Vec<f64>,
    before: Vec<f64>,
}

impl Trace {
    fn of(record: &Curve, m: Mode, times: &[f64], same: f64) -> Trace {
        let after: Vec<f64> = times.iter().map(|t| -record.at(*t, true, same)).collect();
        let before: Vec<f64> = times.iter().map(|t| -record.at(*t, false, same)).collect();
        let all: Vec<usize> = (0..times.len()).collect();
        let motion = integrate(m, times, &all, &after, &before, false).expect("a rest start");
        Trace {
            q: motion.q,
            v: motion.rate,
            after,
            before,
        }
    }

    /// The displacement, rate and acceleration `tau` into step k (of length `h`): the closed form from time k
    /// under the load going straight over the step.
    fn at(&self, m: Mode, k: usize, h: f64, tau: f64) -> [f64; 3] {
        let p0 = self.after[k];
        let p = p0 + (self.before[k + 1] - p0) * tau / h;
        // At the step's start, its own state (a step of 0 has no slope).
        let (q, v) = if tau > 0.0 {
            step(m, self.q[k], self.v[k], p0, p, tau)
        } else {
            (self.q[k], self.v[k])
        };
        [q, v, p - 2.0 * m.zeta * m.omega * v - m.omega * m.omega * q]
    }
}

/// Bisections that bring a zero within 2^-60 of its step.
const BISECTIONS: usize = 60;

/// Where `g` (with other signs at `a` and `b`) is zero between them.
fn zero(mut a: f64, mut b: f64, g: impl Fn(f64) -> f64) -> f64 {
    let ga = g(a) > 0.0;
    for _ in 0..BISECTIONS {
        let c = 0.5 * (a + b);
        if (g(c) > 0.0) == ga {
            a = c;
        } else {
            b = c;
        }
    }
    0.5 * (a + b)
}

/// The largest size of one record's response: at every time of the grid and where it turns inside a step. A
/// step is at most a twentieth of the period, so its acceleration (a damped sinusoid plus the load's share, or
/// over-damped two exponentials) is zero at most once in it: split there, the rate is monotone on each part and
/// turns at most once on each, where its sign changes.
fn peak(t: &Trace, m: Mode, times: &[f64]) -> f64 {
    let mut best = t.q.iter().fold(0.0f64, |m, a| m.max(a.abs()));
    for k in 0..times.len() - 1 {
        let h = times[k + 1] - times[k];
        let state = |tau: f64| t.at(m, k, h, tau);
        let (a0, a1) = (state(0.0)[2], state(h)[2]);
        let mut parts = vec![0.0, h];
        if a0 * a1 < 0.0 {
            parts.insert(1, zero(0.0, h, |tau| state(tau)[2]));
        }
        for w in parts.windows(2) {
            let (v0, v1) = (state(w[0])[1], state(w[1])[1]);
            if w[0] > 0.0 {
                best = best.max(state(w[0])[0].abs());
            }
            if v0 * v1 < 0.0 {
                let tau = zero(w[0], w[1], |tau| state(tau)[1]);
                best = best.max(state(tau)[0].abs());
            }
        }
    }
    best
}

/// Points per step at which a pair's x x' + y y' is looked at for its sign changes.
const PAIR_POINTS: usize = 32;

/// The largest length of a pair's response vector: at every time of the grid and where x x' + y y' (half the
/// change of the squared length) changes sign between `PAIR_POINTS` points of a step.
fn peak_of_pair(x: &Trace, y: &Trace, m: Mode, times: &[f64]) -> f64 {
    let mut best =
        x.q.iter()
            .zip(&y.q)
            .fold(0.0f64, |b, (p, q)| b.max(p.hypot(*q)));
    for k in 0..times.len() - 1 {
        let h = times[k + 1] - times[k];
        let length = |tau: f64| {
            let (a, b) = (x.at(m, k, h, tau), y.at(m, k, h, tau));
            (a[0].hypot(b[0]), a[0] * a[1] + b[0] * b[1])
        };
        let mut before = length(0.0);
        for j in 1..=PAIR_POINTS {
            let (t0, t1) = (
                h * (j - 1) as f64 / PAIR_POINTS as f64,
                h * j as f64 / PAIR_POINTS as f64,
            );
            let now = length(t1);
            best = best.max(now.0);
            if before.1 > 0.0 && now.1 < 0.0 {
                let tau = zero(t0, t1, |tau| length(tau).1);
                best = best.max(length(tau).0);
            }
            before = now;
        }
    }
    best
}

/// The spectrum of one record, or of a pair by `rule`, at damping `zeta` over `periods` (s, above 0).
pub(crate) fn record_spectrum(
    records: &[Curve],
    rule: PairSpectrum,
    zeta: f64,
    periods: &[f64],
) -> Vec<Ordinate> {
    let step = records
        .iter()
        .map(Curve::smallest_step)
        .fold(f64::INFINITY, f64::min);
    let end = records.iter().map(Curve::end).fold(0.0, f64::max);
    periods
        .iter()
        .map(|&period| {
            let omega = 2.0 * std::f64::consts::PI / period;
            let m = Mode { omega, zeta };
            let h = step.min(period / 20.0);
            let count = ((end + period) / h).ceil().max(1.0) as usize;
            let g = grid(
                count,
                h,
                records.iter().flat_map(|r| r.knots()).collect::<Vec<_>>(),
            );
            let traces: Vec<Trace> = records
                .iter()
                .map(|r| Trace::of(r, m, &g.times, same_time(h)))
                .collect();
            let displacement = match (traces.as_slice(), rule) {
                ([one], _) => peak(one, m, &g.times),
                ([a, b], PairSpectrum::MaximumDirection) => peak_of_pair(a, b, m, &g.times),
                ([a, b], PairSpectrum::Srss) => peak(a, m, &g.times).hypot(peak(b, m, &g.times)),
                _ => unreachable!("one record or a pair"),
            };
            Ordinate {
                displacement,
                pseudo_acceleration: omega * omega * displacement,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::history::TimeFunction;

    fn sine() -> Curve {
        // 0.8 sin(2 pi 1.25 t) every 0.002 s for four cycles.
        let f = TimeFunction {
            dt: Some(0.002),
            values: (0..=1600)
                .map(|k| 0.8 * (2.0 * std::f64::consts::PI * 1.25 * k as f64 * 0.002).sin())
                .collect(),
            ..Default::default()
        };
        Curve::of(&f).unwrap()
    }

    #[test]
    fn a_sines_spectrum_is_its_exact_peak() {
        // The exact peaks at 0.80 s of an oscillator under this record (straight lines between its points), worked
        // out by a separate script: at 2 % and at 5 % (m/s2).
        for (zeta, want) in [(0.02, 7.90298996956532), (0.05, 5.72816220914969)] {
            let s = record_spectrum(&[sine()], PairSpectrum::MaximumDirection, zeta, &[0.8]);
            assert!(
                (s[0].pseudo_acceleration / want - 1.0).abs() < 1e-9,
                "{zeta}: {s:?}"
            );
        }
    }

    #[test]
    fn a_peak_between_two_readings_is_found() {
        // A short pulse, then free motion: the exact peak against the largest reading of a grid 2000 times finer
        // than the reading step (T/20); the readings alone fall short.
        let pulse = Curve::of(&TimeFunction {
            points: vec![[0.0, 0.0], [0.013, 3.0], [0.041, -1.0], [0.07, 0.0]],
            ..Default::default()
        })
        .unwrap();
        for period in [0.21, 0.77, 2.3] {
            let m = Mode {
                omega: 2.0 * std::f64::consts::PI / period,
                zeta: 0.05,
            };
            let exact = record_spectrum(
                std::slice::from_ref(&pulse),
                PairSpectrum::MaximumDirection,
                0.05,
                &[period],
            )[0]
            .displacement;
            let h = period / 20.0 / 2000.0;
            let g = grid(((0.07 + period) / h).ceil() as usize, h, pulse.knots());
            let fine = Trace::of(&pulse, m, &g.times, same_time(h));
            let read = fine.q.iter().fold(0.0f64, |a, b| a.max(b.abs()));
            assert!(exact >= read * (1.0 - 1e-12), "{period}: {exact} {read}");
            assert!(exact <= read * (1.0 + 1e-8), "{period}: {exact} {read}");
            let h = period / 20.0;
            let g = grid(((0.07 + period) / h).ceil() as usize, h, pulse.knots());
            let coarse = Trace::of(&pulse, m, &g.times, same_time(h));
            let read = coarse.q.iter().fold(0.0f64, |a, b| a.max(b.abs()));
            assert!(exact > read * (1.0 + 1e-5), "{period}: {exact} {read}");
        }
    }

    #[test]
    fn a_pair_by_maximum_direction_is_between_its_largest_component_and_srss() {
        let a = sine();
        let b = Curve::of(&TimeFunction {
            points: vec![[0.0, 0.0], [0.3, 1.2], [0.7, -0.4], [1.1, 0.0]],
            ..Default::default()
        })
        .unwrap();
        for period in [0.25, 0.65, 1.25] {
            let one = |c: &Curve| {
                record_spectrum(std::slice::from_ref(c), PairSpectrum::Srss, 0.05, &[period])[0]
                    .displacement
            };
            let max_dir = record_spectrum(
                &[a.clone(), b.clone()],
                PairSpectrum::MaximumDirection,
                0.05,
                &[period],
            )[0]
            .displacement;
            let srss =
                record_spectrum(&[a.clone(), b.clone()], PairSpectrum::Srss, 0.05, &[period])[0]
                    .displacement;
            assert!(max_dir >= one(&a).max(one(&b)) * (1.0 - 1e-12), "{period}");
            assert!(max_dir <= srss * (1.0 + 1e-12), "{period}");
            // SRSS of the two components (each read here over the pair's length).
            assert!(srss >= one(&a).hypot(one(&b)) * (1.0 - 1e-9));
        }
    }
}
