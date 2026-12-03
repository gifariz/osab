/// The material and section of a design: width `b` (1 for per unit width), depth `h`, depth `d` of the
/// tension bars and `dc` of the compression bars (from the compression face), f'c, fy, the bars' modulus,
/// phi; stresses in the model's unit, `psi` the model's stress unit per psi (for beta1).
#[derive(Debug, Clone, Copy)]
pub struct Flexure {
    pub b: f64,
    pub h: f64,
    pub d: f64,
    pub dc: f64,
    pub fc: f64,
    pub fy: f64,
    pub es: f64,
    pub phi: f64,
    pub psi: f64,
}

impl Flexure {
    pub(crate) fn beta1(&self) -> f64 {
        let fc_psi = self.fc / self.psi;
        (0.85 - 0.05 * (fc_psi - 4000.0) / 1000.0).clamp(0.65, 0.85)
    }

    /// Tension bar area for a moment `mu` (0 or more, this face in tension) with an axial force `pu`
    /// (compression positive): the moment about the tension bars' level is mu + pu (d - h/2). Compression bars
    /// are taken when the moment exceeds the tension-controlled capacity; their area is the second value.
    pub fn bars(&self, mu: f64, pu: f64) -> (f64, f64) {
        let (b, h, d, fy, phi) = (self.b, self.h, self.d, self.fy, self.phi);
        let y = d - h / 2.0;
        let mue = mu + pu * y;
        if mue <= 0.0 {
            // No compression block: in tension both layers carry the force (statics about the centroid);
            // in compression no bars are needed.
            if pu >= 0.0 {
                return (0.0, 0.0);
            }
            let nu = -pu;
            let (y1, y2) = (d - h / 2.0, h / 2.0 - self.dc);
            let t1 = (nu * y2 + mu) / (y1 + y2);
            return ((t1 / (phi * fy)).max(0.0), 0.0);
        }
        let c_max = 0.003 / (0.003 + 0.005) * d;
        let a_max = self.beta1() * c_max;
        let k = 0.85 * self.fc * phi * b;
        let disc = d * d - 2.0 * mue / k;
        let a = if disc >= 0.0 {
            d - disc.sqrt()
        } else {
            f64::INFINITY
        };
        if a <= a_max {
            let as_ = mue / (phi * fy * (d - a / 2.0)) - pu / (phi * fy);
            return (as_.max(0.0), 0.0);
        }
        // Compression bars for the moment beyond the tension-controlled capacity.
        let cc = 0.85 * self.fc * b * a_max;
        let muc = phi * cc * (d - a_max / 2.0);
        let mus = mue - muc;
        let fs = (self.es * 0.003 * (c_max - self.dc) / c_max).min(fy);
        let asc = mus / ((fs - 0.85 * self.fc) * (d - self.dc) * phi);
        let as1 = muc / (phi * fy * (d - a_max / 2.0));
        let as2 = mus / (phi * fy * (d - self.dc));
        ((as1 + as2 - pu / (phi * fy)).max(0.0), asc.max(0.0))
    }
}

/// The flexural design of a rectangular beam (width `b`, depth `h`, covers to the bar centres): stresses in the
/// model's unit, `psi` the model's stress unit per psi.
#[derive(Debug, Clone, Copy)]
pub struct BeamFlexure {
    pub b: f64,
    pub h: f64,
    pub cover_top: f64,
    pub cover_bottom: f64,
    pub fc: f64,
    pub fy: f64,
    pub es: f64,
    pub phi: f64,
    pub psi: f64,
}

impl BeamFlexure {
    /// [top, bottom] bars for the moment `m3` (positive: bottom in tension) and the axial force `p` (tension
    /// positive) of one combination. The face that `m3` puts in tension gets the strength design with an axial
    /// tension (compression is left out: it would lower the bars), then at least the lesser of the code minimum
    /// (3 sqrt(f'c) / fy and 200 / fy times b d, psi) and 4/3 of the requirement; the other face gets the
    /// compression bars, or, when the tension leaves no compression block, its share of the tension by statics
    /// between the two bar layers. An error when the section cannot carry the forces.
    pub fn bars(&self, m3: f64, p: f64) -> Result<[f64; 2], String> {
        let bottom_tension = m3 >= 0.0;
        let (cover, other) = if bottom_tension {
            (self.cover_bottom, self.cover_top)
        } else {
            (self.cover_top, self.cover_bottom)
        };
        let d = self.h - cover;
        if !(d > 0.0) || self.b <= 0.0 {
            return Err("covers leave no depth for the bars".into());
        }
        let f = Flexure {
            b: self.b,
            h: self.h,
            d,
            dc: other,
            fc: self.fc,
            fy: self.fy,
            es: self.es,
            phi: self.phi,
            psi: self.psi,
        };
        let mu = m3.abs();
        let pu = if p > 0.0 { -p } else { 0.0 };
        // Compression bars that cannot work (their strain too small) mean the concrete fails in compression.
        let mue = mu + pu * (d - self.h / 2.0);
        let c_max = 0.003 / (0.003 + 0.005) * d;
        let a_max = f.beta1() * c_max;
        let k = 0.85 * self.fc * self.phi * self.b;
        let capacity = k * a_max * (d - a_max / 2.0);
        if mue > capacity {
            let fs = (self.es * 0.003 * (c_max - other) / c_max).min(self.fy);
            if fs <= 0.85 * self.fc {
                return Err("concrete compression failure".into());
            }
        }
        let (main, comp) = f.bars(mu, pu);
        let other_face = if pu < 0.0 && mue <= 0.0 {
            // No compression block: the other layer carries the rest of the tension.
            (p / (self.phi * self.fy) - main).max(0.0)
        } else {
            comp
        };
        let fc_psi = self.fc / self.psi;
        let fy_psi = self.fy / self.psi;
        let as_min = (3.0 * fc_psi.sqrt()).max(200.0) / fy_psi * self.b * d;
        let main = if main > 0.0 {
            main.max(as_min.min(4.0 / 3.0 * main))
        } else {
            0.0
        };
        if main > 0.04 * self.b * d || other_face > 0.04 * self.b * d {
            return Err("bars required exceed the maximum (4% of b d)".into());
        }
        Ok(if bottom_tension {
            [other_face, main]
        } else {
            [main, other_face]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_way_slab_example() {
        // A 6 in slab, d = 5 in, f'c 4,000 psi, fy 60,000 psi, phi 0.9, a 12 in strip: the design moment 55.629 kip-in
        // gives 0.213 in2 and the strip moment 55.22 kip-in 0.2114 in2 (the reference's slab verification example
        // and its hand calculation; units kip, in).
        let f = Flexure {
            b: 12.0,
            h: 6.0,
            d: 5.0,
            dc: 1.0,
            fc: 4.0,
            fy: 60.0,
            es: 29000.0,
            phi: 0.9,
            psi: 0.001,
        };
        let (as_, asc) = f.bars(55.629, 0.0);
        assert!((as_ - 0.213).abs() < 0.0005, "{as_}");
        assert_eq!(asc, 0.0);
        assert!((f.bars(55.22, 0.0).0 - 0.2114).abs() < 0.0005);
    }

    #[test]
    fn axial_force_raises_or_lowers_the_bars() {
        // 300 x 500 mm, bar centres 60 mm from the faces, f'c 40 MPa, fy 550 MPa (N, mm): 160 kNm alone 771 mm2,
        // with 500 kN tension 1,314 mm2, with 300 kN compression counted 460 mm2, 500 kN tension alone 505 mm2 a
        // face (a study of the reference's beam design with axial force).
        let f = Flexure {
            b: 300.0,
            h: 500.0,
            d: 440.0,
            dc: 60.0,
            fc: 40.0,
            fy: 550.0,
            es: 200000.0,
            phi: 0.9,
            psi: 0.006894757,
        };
        let m = 160e6;
        let near = |got: f64, want: f64| (got - want).abs() < 0.01 * want;
        let (a, _) = f.bars(m, 0.0);
        assert!(near(a, 771.0), "{a}");
        let (a, _) = f.bars(m, -500e3);
        assert!(near(a, 1314.0), "{a}");
        let (a, _) = f.bars(m, 300e3);
        assert!(near(a, 460.0), "{a}");
        let (a, _) = f.bars(0.0, -500e3);
        assert!(near(a, 505.0), "{a}");
        assert_eq!(f.bars(0.0, 300e3).0, 0.0);
    }

    #[test]
    fn compression_bars_at_their_own_layer() {
        // An 11 in slab, covers 0.75 in, #6 bars, beyond the tension-controlled limit (lb, in, per inch of
        // width): direction 1 (outer layer, d 9.875 in, compression bars 1.125 in from the compression face)
        // at 120,137 lb-in needs 0.26341 in2 of tension and 0.09015 in2 of compression bars; direction 2 (inner
        // layer, d 9.125 in, compression bars 1.875 in in, stressed to 39.3 ksi) at 88,904 lb-in 0.21752 and
        // 0.08801 in2 (the reference's strip design, probe g5f).
        let f = |d: f64, dc: f64| Flexure {
            b: 1.0,
            h: 11.0,
            d,
            dc,
            fc: 4000.0,
            fy: 60000.0,
            es: 29.0e6,
            phi: 0.9,
            psi: 1.0,
        };
        let (t, c) = f(9.875, 1.125).bars(120_137.0, 0.0);
        assert!(
            (t - 0.26341).abs() < 2e-5 && (c - 0.09015).abs() < 2e-5,
            "{t} {c}"
        );
        let (t, c) = f(9.125, 1.875).bars(88_904.0, 0.0);
        assert!(
            (t - 0.21752).abs() < 2e-5 && (c - 0.08801).abs() < 2e-5,
            "{t} {c}"
        );
    }

    fn beam(b: f64, h: f64, cover: f64) -> BeamFlexure {
        // lb, in
        BeamFlexure {
            b,
            h,
            cover_top: cover,
            cover_bottom: cover,
            fc: 4000.0,
            fy: 60000.0,
            es: 29.0e6,
            phi: 0.9,
            psi: 1.0,
        }
    }

    #[test]
    fn beam_verification_example() {
        // 10 x 15 in, d = 13.5 in, Mu = 1460.4 kip-in: 2.37 in2 of bottom bars, the minimum (0.450 in2) not
        // governing (the reference's beam verification example RC-BM-001, kip and in).
        let f = BeamFlexure {
            fc: 4.0,
            fy: 60.0,
            es: 29000.0,
            psi: 0.001,
            ..beam(10.0, 15.0, 1.5)
        };
        let [top, bottom] = f.bars(1460.4, 0.0).unwrap();
        assert_eq!(top, 0.0);
        assert!((bottom - 2.37).abs() < 0.005, "{bottom}");
    }

    #[test]
    fn beam_minimum_is_four_thirds_of_the_requirement() {
        // 12 x 20 in, bars 2.5 in from the faces: 413,387 lb-in needs 0.4458 in2, the code minimum 0.70 in2, so
        // 4/3 of the requirement: 0.5944 in2 (probe g1, beam B1 at end j).
        let [top, bottom] = beam(12.0, 20.0, 2.5).bars(413_387.0, 0.0).unwrap();
        assert_eq!(top, 0.0);
        assert!((bottom - 0.5944).abs() < 1e-4, "{bottom}");
    }

    #[test]
    fn beam_tension_splits_between_the_layers() {
        // Hogging 144,873 lb-in with 35,367 lb tension leaves no compression block: the layers share the tension
        // by statics, 27,340 lb on top (4/3 of 0.5063 in2: 0.6751) and the rest at the bottom, 0.1486 in2 (probe
        // g1, beam B11 at end i).
        let [top, bottom] = beam(12.0, 20.0, 2.5).bars(-144_873.0, 35_367.0).unwrap();
        assert!((top - 0.6751).abs() < 1e-4, "{top}");
        assert!((bottom - 0.1486).abs() < 1e-4, "{bottom}");
        // Axial compression is left out (it would lower the bars).
        let plain = beam(12.0, 20.0, 2.5).bars(413_387.0, 0.0).unwrap();
        assert_eq!(
            beam(12.0, 20.0, 2.5).bars(413_387.0, -50_000.0).unwrap(),
            plain
        );
    }

    #[test]
    fn beam_that_cannot_carry_the_forces() {
        // A 4 x 3 in dummy beam with 2.5 in covers: bars 0.5 in deep carry a small moment, a larger one needs
        // compression bars that cannot work.
        let small = beam(4.0, 3.0, 2.5).bars(725.0, 0.0).unwrap();
        assert!((small[1] - 0.0311).abs() < 1e-4, "{small:?}");
        assert!(beam(4.0, 3.0, 2.5).bars(1123.0, 0.0).is_err());
        // Covers beyond the depth leave no depth at all.
        assert!(beam(2.0, 2.0, 2.5).bars(10.0, 44.0).is_err());
    }
}
