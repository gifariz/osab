//! Age in days, notional size in mm, mean strength in MPa.
use crate::model::materials::ConcreteTime;

#[derive(Clone)]
pub(crate) struct Law {
    pub time: ConcreteTime,
    pub h: f64,
    pub f: f64,
}
impl Law {
    pub fn modulus(&self, t: f64) -> f64 {
        if self.time.aging != Some(true) {
            return 1.;
        }
        (0.5 * self.time.cement_s.unwrap_or(0.25) * (1. - (28. / t).sqrt())).exp()
    }
    pub fn phi(&self, t: f64, t0: f64) -> f64 {
        let dt = t - t0;
        if dt <= 0. || self.time.creep != Some(true) {
            return 0.;
        }
        let (h, f, r) = (self.h, self.f, self.time.humidity.unwrap_or(0.5));
        let age = 0.1 + t0.powf(0.2);
        if self.time.code.as_deref() == Some("ceb-fip-2010") {
            let a = (35. / f).sqrt();
            let bh = (1.5 * h + 250. * a).min(1500. * a);
            let basic = 1.8 / f.powf(0.7) * ((30. / t0 + 0.035).powi(2) * dt).ln_1p();
            basic
                + 412. / f.powf(1.4) * (1. - r) / (0.001 * h).cbrt() / age
                    * (dt / (bh + dt)).powf(1. / (2.3 + 3.5 / t0.sqrt()))
        } else {
            let bh = (250. + 1.5 * h * (1. + (1.2 * r).powi(18))).min(1500.);
            (1. + (1. - r) / (0.46 * (h / 100.).cbrt())) * 5.3 / (f / 10.).sqrt() / age
                * (dt / (bh + dt)).powf(0.3)
        }
    }
    pub fn strain(&self, t: f64) -> f64 {
        if self.time.shrinkage != Some(true) {
            return 0.;
        }
        let (h, f, r) = (self.h, self.f, self.time.humidity.unwrap_or(0.5));
        let dt = (t - self.time.shrinkage_start.unwrap_or_default()).max(0.);
        let drying = (dt / (0.035 * h * h + dt)).sqrt();
        let g = |limit: f64| {
            if r >= limit {
                0.25
            } else {
                -1.55 * (1. - r.powi(3))
            }
        };
        if self.time.code.as_deref() == Some("ceb-fip-2010") {
            -700e-6 * (f / (60. + f)).powf(2.5) * (1. - (-0.2 * t.sqrt()).exp())
                + 660e-6 * (-0.012 * f).exp() * g(0.99 * (35. / f).powf(0.1).min(1.)) * drying
        } else {
            (160. + 10. * self.time.shrinkage_coefficient.unwrap_or(5.) * (9. - f / 10.))
                * 1e-6
                * g(0.99)
                * drying
        }
    }
}

pub fn concrete_share(e: f64, a: f64, es: f64, bars: f64) -> f64 {
    let concrete = e * (a - bars);
    concrete / (concrete + es * bars)
}

#[test]
fn concrete_laws() {
    let near = |x: f64, y: f64| assert!((x - y).abs() <= 1e-12 * y.abs(), "{x} vs {y}");
    let mut time = ConcreteTime {
        aging: Some(true),
        creep: Some(true),
        shrinkage: Some(true),
        ..Default::default()
    };
    for (t, y) in [
        (1., 17.544834110367503),
        (3., 23.203800357015572),
        (7., 26.474907077537857),
        (14., 28.48622640344379),
        (28., 30.),
        (56., 31.118703402989194),
        (120., 32.002583861751355),
        (365., 32.837663807473205),
        (7., 24.80877401830087),
    ] {
        if y < 25. && t == 7. {
            time.cement_s = Some(0.38)
        }
        near(
            30. * Law {
                time: time.clone(),
                h: 150.,
                f: 38.,
            }
            .modulus(t),
            y,
        )
    }
    for (i, code) in ["ceb-fip-90", "ceb-fip-2010"].iter().enumerate() {
        time.code = Some(code.to_string());
        for (t, t0, h, f, r, w) in [
            (
                1028.,
                28.,
                150.,
                38.,
                0.5,
                [2.3040780901901523, 2.0255340241409163],
            ),
            (
                1028.,
                28.,
                250.,
                38.,
                0.5,
                [2.067419592978483, 1.8375299690554936],
            ),
            (
                10028.,
                3.,
                900.,
                48.,
                0.8,
                [2.08431874942309, 1.9291796796775689],
            ),
            (
                58.,
                28.,
                150.,
                38.,
                0.5,
                [1.1098898668071098, 0.9634912490049485],
            ),
        ] {
            time.humidity = Some(r);
            let l = Law {
                time: time.clone(),
                h,
                f,
            };
            near(l.phi(t, t0), w[i]);
            near(l.phi(t0, t0), 0.)
        }
        for (t, ts, h, f, r, w) in [
            (
                1028.,
                0.,
                150.,
                38.,
                0.5,
                [-0.00042863484407823515, -0.0004923476323586893],
            ),
            (
                400.,
                7.,
                900.,
                48.,
                0.8,
                [-3.2725287602295545e-05, -0.0001233076885719844],
            ),
            (
                400.,
                7.,
                300.,
                38.,
                0.99,
                [3.4970351540634085e-05, -2.9507199516410345e-05],
            ),
            (5., 7., 300., 38., 0.5, [0., -2.3632450106409315e-05]),
        ] {
            time.humidity = Some(r);
            time.shrinkage_start = Some(ts);
            near(
                Law {
                    time: time.clone(),
                    h,
                    f,
                }
                .strain(t),
                w[i],
            )
        }
    }
    for (p, y) in [
        (0., 1.),
        (1., 0.9369238927157715),
        (2., 0.880266941644421),
        (4., 0.7826529505965624),
    ] {
        near(
            concrete_share(30e6, 0.09, 199947978.79595762, p * 0.0009),
            y,
        )
    }
}
