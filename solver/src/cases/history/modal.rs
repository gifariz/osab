//! Each mode of a linear modal history integrated exactly:
//!
//! q'' + 2 zeta w q' + w^2 q = p(t), p straight between the grid's times,
//!
//! in closed form over each interval: the particular solution of a straight load, A + B tau with
//! B = s / w^2 and A = p0 / w^2 - 2 zeta s / w^3, plus the free motion of what is left, under-damped
//! (zeta < 1), critically damped (zeta = 1) or over-damped (zeta > 1: high modes under proportional damping):
//! x(tau) = e^(-zeta w tau) (x0 C + (v0 + zeta w x0) S), v(tau) = e^(-zeta w tau) (v0 C - (w^2 x0 + zeta w v0) S),
//! with C, S = cos, sin(wd tau) / wd (under), 1, tau (critical), cosh, sinh(w' tau) / w' (over). The load of a
//! ground acceleration is **minus** the participation factor times it. A rest start, or a
//! periodic one: the state that the case's duration brings back (two unknowns per mode).

/// One mode: its circular frequency and damping ratio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mode {
    pub(crate) omega: f64,
    pub(crate) zeta: f64,
}

/// q, its rate and its acceleration at the output samples.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Motion {
    pub(crate) q: Vec<f64>,
    pub(crate) rate: Vec<f64>,
    pub(crate) acceleration: Vec<f64>,
}

/// C and S of the free motion over `tau` (see the module's text).
fn free_terms(zeta: f64, w: f64, tau: f64) -> (f64, f64) {
    let small = |x: f64| x.abs() < 1e-4;
    if zeta < 1.0 {
        let wd = w * (1.0 - zeta * zeta).sqrt();
        let a = wd * tau;
        let s = if small(a) {
            tau * (1.0 - a * a / 6.0)
        } else {
            a.sin() / wd
        };
        (a.cos(), s)
    } else if zeta == 1.0 {
        (1.0, tau)
    } else {
        let wp = w * (zeta * zeta - 1.0).sqrt();
        let a = wp * tau;
        let s = if small(a) {
            tau * (1.0 + a * a / 6.0)
        } else {
            a.sinh() / wp
        };
        (a.cosh(), s)
    }
}

/// The free motion over `tau` from (x0, v0).
fn free(x0: f64, v0: f64, zeta: f64, w: f64, tau: f64) -> (f64, f64) {
    let (c, s) = free_terms(zeta, w, tau);
    let e = (-zeta * w * tau).exp();
    (
        e * (x0 * c + (v0 + zeta * w * x0) * s),
        e * (v0 * c - (w * w * x0 + zeta * w * v0) * s),
    )
}

/// The state after `h` from (q0, v0) under the load going straight from p0 to p1.
pub(super) fn step(m: Mode, q0: f64, v0: f64, p0: f64, p1: f64, h: f64) -> (f64, f64) {
    let w2 = m.omega * m.omega;
    let s = (p1 - p0) / h;
    let b = s / w2;
    let a = p0 / w2 - 2.0 * m.zeta * s / (w2 * m.omega);
    let (x, v) = free(q0 - a, v0 - b, m.zeta, m.omega, h);
    (x + a + b * h, v + b)
}

/// Integrates one mode over the grid `times` (the output samples at `output`) under the load `p(k)`: just after
/// time k (`p_after[k]`) and just before it (`p_before[k]`), from rest or periodically. Err: a periodic start that
/// has none (an undamped mode over a whole number of its periods).
pub(crate) fn integrate(
    m: Mode,
    times: &[f64],
    output: &[usize],
    p_after: &[f64],
    p_before: &[f64],
    periodic: bool,
) -> Result<Motion, String> {
    let run = |q0: f64, v0: f64, record: bool| {
        let mut q = q0;
        let mut v = v0;
        let mut out = Motion {
            q: Vec::with_capacity(if record { output.len() } else { 0 }),
            rate: Vec::new(),
            acceleration: Vec::new(),
        };
        let mut next = output.iter().peekable();
        let mut put = |k: usize, q: f64, v: f64, out: &mut Motion| {
            if record && next.next_if(|o| **o == k).is_some() {
                out.q.push(q);
                out.rate.push(v);
                let p = if k == 0 { p_after[0] } else { p_before[k] };
                out.acceleration
                    .push(p - 2.0 * m.zeta * m.omega * v - m.omega * m.omega * q);
            }
        };
        put(0, q, v, &mut out);
        for k in 1..times.len() {
            (q, v) = step(
                m,
                q,
                v,
                p_after[k - 1],
                p_before[k],
                times[k] - times[k - 1],
            );
            put(k, q, v, &mut out);
        }
        (q, v, out)
    };
    if !periodic {
        return Ok(run(0.0, 0.0, true).2);
    }
    // x(T) = F x(0) + g: F the free motion over the duration, g the state reached from rest.
    let duration = times[times.len() - 1] - times[0];
    let (f11, f21) = free(1.0, 0.0, m.zeta, m.omega, duration);
    let (f12, f22) = free(0.0, 1.0, m.zeta, m.omega, duration);
    let (g1, g2, _) = run(0.0, 0.0, false);
    // (I - F) x0 = g.
    let (a11, a12, a21, a22) = (1.0 - f11, -f12, -f21, 1.0 - f22);
    let det = a11 * a22 - a12 * a21;
    if !(det.abs() > 1e-12) {
        return Err(
            "undamped and the case's duration a whole number of its periods: it has no periodic start".into(),
        );
    }
    let q0 = (g1 * a22 - a12 * g2) / det;
    let v0 = (a11 * g2 - a21 * g1) / det;
    Ok(run(q0, v0, true).2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of equal steps and a load sampled on it.
    fn sampled(n: usize, dt: f64, f: impl Fn(f64) -> f64) -> (Vec<f64>, Vec<usize>, Vec<f64>) {
        let times: Vec<f64> = (0..=n).map(|k| k as f64 * dt).collect();
        let p: Vec<f64> = times.iter().map(|t| f(*t)).collect();
        ((times), (0..=n).collect(), p)
    }

    #[test]
    fn a_step_load_gives_the_closed_form_in_each_branch() {
        // p = P from t = 0 (a jump at 0): q = P/w^2 (1 - e^(-zeta w t) (cos wd t + zeta w / wd sin wd t)) and its
        // critically and over-damped counterparts.
        let w = 2.0 * std::f64::consts::PI / 0.65;
        let p = 3.0;
        let (times, out, _) = sampled(400, 0.01, |_| p);
        let after = vec![p; times.len()];
        let before = {
            let mut b = vec![p; times.len()];
            b[0] = 0.0;
            b
        };
        for zeta in [0.0, 0.02, 0.05, 1.0, 1.7] {
            let m = Mode { omega: w, zeta };
            let r = integrate(m, &times, &out, &after, &before, false).unwrap();
            for (k, t) in times.iter().enumerate() {
                let e = (-zeta * w * t).exp();
                let free = if zeta < 1.0 {
                    let wd = w * (1.0 - zeta * zeta).sqrt();
                    e * ((wd * t).cos() + zeta * w / wd * (wd * t).sin())
                } else if zeta == 1.0 {
                    e * (1.0 + w * t)
                } else {
                    let wp = w * (zeta * zeta - 1.0).sqrt();
                    e * ((wp * t).cosh() + zeta * w / wp * (wp * t).sinh())
                };
                let want = p / (w * w) * (1.0 - free);
                assert!(
                    (r.q[k] - want).abs() <= 1e-12 * p / (w * w),
                    "zeta {zeta} t {t}: {} {want}",
                    r.q[k]
                );
            }
            // The equation of motion holds at every sample.
            for k in 1..times.len() {
                let lhs = r.acceleration[k] + 2.0 * zeta * w * r.rate[k] + w * w * r.q[k];
                assert!((lhs - p).abs() <= 1e-9 * p, "{lhs}");
            }
        }
    }

    #[test]
    fn a_straight_load_is_followed_exactly_whatever_the_steps() {
        // A ramp then a fall, integrated in one step per segment or in many: the same state at the knots.
        let m = Mode {
            omega: 9.0,
            zeta: 0.03,
        };
        let knots = [0.0, 0.4, 1.0, 1.7];
        let value = |t: f64| {
            if t <= 0.4 {
                t / 0.4
            } else if t <= 1.0 {
                1.0 - (t - 0.4) / 0.6 * 1.5
            } else {
                -0.5 + (t - 1.0) / 0.7 * 0.5
            }
        };
        let coarse_p: Vec<f64> = knots.iter().map(|t| value(*t)).collect();
        let coarse = integrate(m, &knots, &[0, 1, 2, 3], &coarse_p, &coarse_p, false).unwrap();
        let fine_t: Vec<f64> = (0..=170).map(|k| k as f64 * 0.01).collect();
        let fine_p: Vec<f64> = fine_t.iter().map(|t| value(*t)).collect();
        let fine = integrate(m, &fine_t, &[0, 40, 100, 170], &fine_p, &fine_p, false).unwrap();
        for k in 0..4 {
            assert!(
                (coarse.q[k] - fine.q[k]).abs() < 1e-13,
                "{coarse:?} {fine:?}"
            );
        }
    }

    #[test]
    fn a_periodic_start_repeats() {
        let m = Mode {
            omega: 2.0 * std::f64::consts::PI / 0.65,
            zeta: 0.05,
        };
        let (times, out, p) = sampled(128, 0.025, |t| {
            (2.0 * std::f64::consts::PI * 1.25 * t).sin()
        });
        let r = integrate(m, &times, &out, &p, &p, true).unwrap();
        let n = r.q.len() - 1;
        assert!((r.q[0] - r.q[n]).abs() < 1e-14 && (r.rate[0] - r.rate[n]).abs() < 1e-12);
        // Undamped over a whole number of its periods: none.
        let undamped = Mode {
            omega: 2.0 * std::f64::consts::PI / 0.8,
            zeta: 0.0,
        };
        assert!(integrate(undamped, &times, &out, &p, &p, true).is_err());
    }
}
