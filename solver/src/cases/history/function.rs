//! A time function's value at a time, and the loads of a history case as functions of time
//!.
//!
//! A function is straight lines between its points (values at equal steps are points at `j x dt`); it is 0
//! before its first point and after its last. A jump is two points at one time: just before that time the
//! function has the first value, just after it the last. A load is `scale x f((t - arrival) / time_factor)`, less
//! its value at the case's start where that is taken as balanced ([`Signal::of`]).
//!
//! The grid counts a point within a tolerance of an output time once, at the output time, and the two can differ
//! in their last digit (70 x 0.01 is above 0.7). The function jumps at that time of the grid too: compared
//! without the tolerance, the value after the jump would act over the whole step before it.

use super::grid::same_time;
use crate::model::history::{HistoryCase, HistoryLoad, TimeFunction};
use crate::model::Model;

/// A function as points (time, value), times never going back.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Curve {
    points: Vec<[f64; 2]>,
}

impl Curve {
    /// The function's points; None when it has no values (a record file not read).
    pub(crate) fn of(f: &TimeFunction) -> Option<Curve> {
        let points: Vec<[f64; 2]> = if let Some(s) = &f.sine {
            s.points()
        } else if !f.points.is_empty() {
            f.points.clone()
        } else {
            let dt = f.dt?;
            f.values
                .iter()
                .enumerate()
                .map(|(j, v)| [j as f64 * dt, *v])
                .collect()
        };
        (!points.is_empty()).then_some(Curve { points })
    }

    /// The values just before and just after `t` where the function jumps there (its points within `same` of `t`
    /// are at `t`); None where it does not. It is 0 before its first point and `end` after its last.
    fn jump(&self, t: f64, same: f64, end: f64) -> Option<[f64; 2]> {
        let p = &self.points;
        let lo = p.partition_point(|q| q[0] < t - same);
        let hi = p.partition_point(|q| q[0] <= t + same);
        if lo == hi {
            return None;
        }
        let before = if lo == 0 { 0.0 } else { p[lo][1] };
        let after = if hi == p.len() { end } else { p[hi - 1][1] };
        (before != after).then_some([before, after])
    }

    /// The value at `t`: just after it (`after`) or just before it, 0 outside the points. A jump within `same` of
    /// `t` is at `t`.
    pub(crate) fn at(&self, t: f64, after: bool, same: f64) -> f64 {
        match self.jump(t, same, 0.0) {
            Some(v) => v[usize::from(after)],
            None => self.between(t, after),
        }
    }

    /// The value at `t` by its points' times as they are.
    fn between(&self, t: f64, after: bool) -> f64 {
        let p = &self.points;
        let (first, last) = (p[0][0], p[p.len() - 1][0]);
        if t < first || t > last || (t == first && !after) || (t == last && after) {
            return 0.0;
        }
        // The points at `t` exactly: the first of them just before, the last just after.
        let lo = p.partition_point(|q| q[0] < t);
        let hi = p.partition_point(|q| q[0] <= t);
        if lo < hi {
            return if after { p[hi - 1][1] } else { p[lo][1] };
        }
        // Inside a segment.
        let (a, b) = (p[lo - 1], p[lo]);
        a[1] + (t - a[0]) * (b[1] - a[1]) / (b[0] - a[0])
    }

    /// The times of its points.
    pub(crate) fn knots(&self) -> impl Iterator<Item = f64> + '_ {
        self.points.iter().map(|p| p[0])
    }

    /// The time of its last point.
    pub(crate) fn end(&self) -> f64 {
        self.points[self.points.len() - 1][0]
    }

    /// The smallest step between two of its points (0 for one point; a jump not counted).
    pub(crate) fn smallest_step(&self) -> f64 {
        self.points
            .windows(2)
            .map(|w| w[1][0] - w[0][0])
            .filter(|h| *h > 0.0)
            .fold(f64::INFINITY, f64::min)
    }
}

/// One load's function of time: `scale x f((t - arrival) / time_factor) - balanced`.
#[derive(Debug, Clone)]
pub(crate) struct Signal {
    pub(crate) curve: Curve,
    pub(crate) scale: f64,
    pub(crate) arrival: f64,
    pub(crate) time_factor: f64,
    /// The part of its value taken as balanced at the case's start (0: it acts as written).
    pub(crate) balanced: f64,
    /// A jump this close to a time of the case is at that time (see [`same_time`]).
    pub(crate) same: f64,
}

impl Signal {
    /// What acts of it at `t`, just after or just before it: its value less the part taken as balanced.
    pub(crate) fn at(&self, t: f64, after: bool) -> f64 {
        self.written(t, after) - self.balanced
    }

    /// The load `l` of `case` with its function's `curve` and the whole `scale`. A history that continues another
    /// history takes its value at the case's start (t = 0) as balanced there: only the change from that value
    /// acts, unless the case says it is applied. From rest and after a static case it acts as written.
    pub(crate) fn of(
        model: &Model,
        case: &HistoryCase,
        l: &HistoryLoad,
        curve: Curve,
        scale: f64,
    ) -> Signal {
        let mut s = Signal {
            curve,
            scale,
            arrival: l.arrival,
            time_factor: l.time_factor,
            balanced: 0.0,
            same: same_time(case.steps.dt),
        };
        if case.balances_first_value(model) {
            s.balance_start();
        }
        s
    }

    fn balance_start(&mut self) {
        self.balanced = self.written(0.0, true);
    }

    /// Its value as written at `t`, just after or just before it: 0 before its first point, its last value held
    /// after its last point.
    pub(crate) fn written(&self, t: f64, after: bool) -> f64 {
        let x = (t - self.arrival) / self.time_factor;
        let p = &self.curve.points;
        let last = p[p.len() - 1];
        if let Some(v) = self.curve.jump(x, self.same / self.time_factor, last[1]) {
            return self.scale * v[usize::from(after)];
        }
        if x > last[0] || (x == last[0] && after) {
            return self.scale * last[1];
        }
        self.scale * self.curve.between(x, after)
    }

    /// The times of its knots in the case's time.
    pub(crate) fn knots(&self) -> impl Iterator<Item = f64> + '_ {
        self.curve
            .knots()
            .map(|k| self.arrival + self.time_factor * k)
    }

    /// The time it ends in the case's time.
    pub(crate) fn end(&self) -> f64 {
        self.arrival + self.time_factor * self.curve.end()
    }

    /// Its smallest step in the case's time.
    pub(crate) fn smallest_step(&self) -> f64 {
        self.time_factor * self.curve.smallest_step()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(points: &[[f64; 2]]) -> Curve {
        Curve {
            points: points.to_vec(),
        }
    }

    #[test]
    fn straight_lines_zero_outside_and_jumps() {
        let c = curve(&[[0.0, 0.0], [1.0, 2.0], [1.0, -1.0], [3.0, 1.0]]);
        assert_eq!(c.at(0.5, true, 0.0), 1.0);
        assert_eq!(c.at(0.5, false, 0.0), 1.0);
        // The jump at 1: 2 just before, -1 just after.
        assert_eq!(c.at(1.0, false, 0.0), 2.0);
        assert_eq!(c.at(1.0, true, 0.0), -1.0);
        assert_eq!(c.at(2.0, true, 0.0), 0.0);
        // Outside the points, and at their ends from outside.
        assert_eq!(c.at(-0.1, true, 0.0), 0.0);
        assert_eq!(c.at(3.5, true, 0.0), 0.0);
        assert_eq!(c.at(3.0, false, 0.0), 1.0);
        assert_eq!(c.at(3.0, true, 0.0), 0.0);
        assert_eq!(c.smallest_step(), 1.0);
    }

    #[test]
    fn values_at_equal_steps_and_a_shifted_stretched_load() {
        let f = TimeFunction {
            dt: Some(0.1),
            values: vec![0.0, 1.0, 1.0, 0.0],
            ..Default::default()
        };
        let s = Signal {
            curve: Curve::of(&f).unwrap(),
            scale: 1.7,
            arrival: 0.055,
            time_factor: 1.5,
            balanced: 0.0,
            same: 0.0,
        };
        // f(0.05) = 0.5 is reached at 0.055 + 1.5 x 0.05.
        assert!((s.at(0.055 + 0.075, true) - 0.85).abs() < 1e-15);
        assert_eq!(s.at(0.05, true), 0.0);
        let knots: Vec<f64> = s.knots().collect();
        assert!((knots[1] - 0.205).abs() < 1e-15);
        assert!((s.end() - (0.055 + 1.5 * 0.3)).abs() < 1e-15);
    }

    #[test]
    fn a_load_is_zero_before_its_first_point_and_holds_its_last_value() {
        let s = Signal {
            curve: curve(&[[0.5, 0.8], [1.0, 0.75]]),
            scale: 2.0,
            arrival: 0.0,
            time_factor: 1.0,
            balanced: 0.0,
            same: 0.0,
        };
        assert_eq!(s.at(0.2, true), 0.0);
        assert_eq!(s.at(0.5, false), 0.0);
        assert_eq!(s.at(0.5, true), 1.6);
        assert_eq!(s.at(1.0, false), 1.5);
        assert_eq!(s.at(1.0, true), 1.5);
        assert_eq!(s.at(7.0, false), 1.5);
        // The function itself (the record spectrum's) is 0 after its last point.
        assert_eq!(s.curve.at(7.0, false, 0.0), 0.0);
    }

    #[test]
    fn a_start_taken_as_balanced_leaves_the_change() {
        let signal = |points: &[[f64; 2]], scale: f64, arrival: f64| {
            let mut s = Signal {
                curve: curve(points),
                scale,
                arrival,
                time_factor: 1.0,
                balanced: 0.0,
                same: 0.0,
            };
            s.balance_start();
            s
        };
        // The value at the case's start goes, also where the last value is held.
        let s = signal(&[[0.0, -0.5], [1.0, 1.5], [2.0, 0.25]], 2.0, 0.0);
        assert_eq!(s.balanced, -1.0);
        assert_eq!(s.at(0.0, true), 0.0);
        assert_eq!(s.at(1.0, true), 4.0);
        assert_eq!(s.at(9.0, false), 1.5);
        // A function that begins later than the case has nothing at the start: it acts as written.
        let s = signal(&[[0.0, 1.0], [1.0, 0.0]], 1.0, 0.25);
        assert_eq!(s.balanced, 0.0);
        assert_eq!(s.at(0.25, true), 1.0);
        // One that began before the case: its value there, not its first point's.
        let s = signal(&[[0.0, 0.0], [1.0, 4.0]], 1.0, -0.25);
        assert_eq!(s.balanced, 1.0);
        assert_eq!(s.at(0.5, true), 2.0);
        // A jump at the start: the value just after it.
        let s = signal(&[[0.0, 3.0], [0.0, 1.0], [1.0, 2.0]], 1.0, 0.0);
        assert_eq!(s.at(1.0, false), 1.0);
    }

    #[test]
    fn a_jump_is_at_its_time_of_the_grid_whatever_the_last_digit() {
        // 1 up to the jump and 3 after it; the jump at each output time of 2000, written as a decimal, also
        // reached through an arrival time and a time factor.
        let (mut above, mut below) = (0, 0);
        for dt in [0.02, 0.01, 0.005, 0.001] {
            for (arrival, time_factor) in [(0.0, 1.0), (0.3, 1.0), (-0.15, 1.5), (0.1, 0.7)] {
                for n in 1..=2000 {
                    let t = n as f64 * dt;
                    let jump: f64 = format!("{:.9}", (t - arrival) / time_factor)
                        .parse()
                        .unwrap();
                    if jump < 0.1 {
                        continue;
                    }
                    let s = Signal {
                        curve: curve(&[[0.0, 1.0], [jump, 1.0], [jump, 3.0], [jump + 1.0, 3.0]]),
                        scale: 1.0,
                        arrival,
                        time_factor,
                        balanced: 0.0,
                        same: same_time(dt),
                    };
                    // A decimal rounded too far from the output time is a time of its own in the grid.
                    if s.knots().all(|k| (k - t).abs() > same_time(dt)) {
                        continue;
                    }
                    let x = (t - arrival) / time_factor;
                    above += usize::from(x > jump);
                    below += usize::from(x < jump);
                    assert_eq!((s.at(t, false), s.at(t, true)), (1.0, 3.0), "{n} x {dt}");
                    // A thousandth of a step away there is no jump.
                    let (early, late) = (t - dt / 1000.0, t + dt / 1000.0);
                    assert_eq!((s.at(early, false), s.at(early, true)), (1.0, 1.0));
                    assert_eq!((s.at(late, false), s.at(late, true)), (3.0, 3.0));
                }
            }
        }
        assert!(above > 1000 && below > 1000, "{above} {below}");
    }

    #[test]
    fn a_start_and_an_end_at_a_time_of_the_grid() {
        let t = 70.0 * 0.01;
        assert!(t > 0.7);
        // A load that begins with 2 at 0.7: nothing before, and 0 to 2 is its jump there.
        let c = curve(&[[0.7, 2.0], [1.0, 4.0]]);
        assert_eq!((c.at(t, false, 1e-11), c.at(t, true, 1e-11)), (0.0, 2.0));
        // A record that ends with 4 at 0.7: 0 after it.
        let c = curve(&[[0.0, 0.0], [0.7, 4.0]]);
        assert_eq!((c.at(t, false, 1e-11), c.at(t, true, 1e-11)), (4.0, 0.0));
        // A corner without a jump keeps the value on its line, to the bit.
        let c = curve(&[[0.0, 0.0], [0.7, 4.0], [1.0, 1.0]]);
        for after in [false, true] {
            assert_eq!(c.at(t, after, 1e-11), c.between(t, after));
        }
    }

    fn sine(s: crate::model::history::Sine) -> Curve {
        Curve::of(&TimeFunction {
            sine: Some(s),
            ..Default::default()
        })
        .unwrap()
    }

    #[test]
    fn a_sine_waves_samples() {
        use crate::model::history::Sine;
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * (1.0 + b.abs());
        // Start, end and a quarter period: 2 sin(2 pi (t - 0.3) / 0.4), two cycles, 8 steps each.
        let c = sine(Sine {
            period: 0.4,
            amplitude: 2.0,
            cycles: 2.0,
            steps_per_cycle: 8,
            start: 0.3,
            ..Default::default()
        });
        assert_eq!(c.points.len(), 17);
        assert_eq!(c.points[0], [0.3, 0.0]);
        assert!(close(c.points[2][0], 0.4) && close(c.points[2][1], 2.0));
        assert!(close(c.points[16][0], 1.1) && c.points[16][1].abs() < 1e-14);
        assert!((c.smallest_step() - 0.05).abs() < 1e-15);
        // 0 before the start; straight between the samples.
        assert_eq!(c.at(0.2, true, 0.0), 0.0);
        let mid = 0.5 * (c.points[1][1] + c.points[2][1]);
        assert!(close(
            c.at(0.5 * (c.points[1][0] + c.points[2][0]), true, 0.0),
            mid
        ));
        // A phase of 90 degrees starts at the amplitude.
        let c = sine(Sine {
            phase: 90.0,
            cycles: 1.0,
            steps_per_cycle: 8,
            ..Default::default()
        });
        assert!(close(c.points[0][1], 1.0) && close(c.points[8][1], 1.0));
        // A ramp over the first cycle: a quarter of the way at sample 2, whole from sample 8 on.
        let c = sine(Sine {
            amplitude: 4.0,
            cycles: 2.0,
            steps_per_cycle: 8,
            ramp_cycles: 1.0,
            ..Default::default()
        });
        assert!(close(c.points[2][1], 1.0));
        assert!(close(c.points[10][1], 4.0));
        // A fraction of a cycle: the last sample at the end, a shorter step.
        let c = sine(Sine {
            period: 1.0,
            cycles: 1.3,
            steps_per_cycle: 8,
            ..Default::default()
        });
        assert_eq!(c.points.len(), 12);
        assert!(close(c.points[11][0], 1.3));
        assert!(close(
            c.points[11][1],
            (2.0 * std::f64::consts::PI * 1.3).sin()
        ));
    }
}
