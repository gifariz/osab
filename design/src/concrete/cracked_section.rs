/// The lowest bending factor a cracked section gets.
pub const MIN_FACTOR: f64 = 0.01;

/// Section values of one direction and one face (per unit width).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    /// Gross, uncracked transformed and cracked inertia.
    pub ig: f64,
    pub iut: f64,
    pub icr: f64,
    /// Cracking moment.
    pub mcr: f64,
    /// The moment that gives the tension face the same stress as a unit in-plane force, on the uncracked
    /// transformed section: I_ut / (y_t A_ut) (N adds N / A_ut there, M adds M y_t / I_ut).
    pub n_lever: f64,
    /// The axial tension that alone cracks the section (fr A_ut; beams only, floors: infinite).
    pub n_alone: f64,
}

impl Section {
    /// Thickness `h`, bar depth `d`, bar area per unit width `as_` (already at least the minimum),
    /// modular ratio `n` = Es / Ec, modulus of rupture `fr`.
    pub fn new(h: f64, d: f64, as_: f64, n: f64, fr: f64) -> Section {
        let ig = h.powi(3) / 12.0;
        // Uncracked transformed section, the bars as (n - 1) As; y from the compression face.
        let k = n - 1.0;
        let area = h + k * as_;
        let y = (h * h / 2.0 + k * as_ * d) / area;
        let iut = ig + h * (y - h / 2.0).powi(2) + k * as_ * (d - y).powi(2);
        let mcr = fr * iut / (h - y);
        // Cracked transformed section: neutral axis kd from the compression face.
        let nr = n * as_ / d;
        let kd = ((2.0 * nr + nr * nr).sqrt() - nr) * d;
        let icr = kd.powi(3) / 3.0 + n * as_ * (d - kd).powi(2);
        let n_lever = iut / ((h - y) * area);
        Section {
            ig,
            iut,
            icr,
            mcr,
            n_lever,
            n_alone: fr * area,
        }
    }

    /// A rectangular beam `b` x `h` with tension bars `as_` at depth `d` and compression bars `asc` at depth
    /// `dc` (both from the compression face), modular ratio `n`, modulus of rupture `fr`: the uncracked
    /// transformed section counts both layers as (n - 1) A; the cracked section counts the tension bars as
    /// n As and the compression bars as (n - 1) A's. An axial force enters as for floors (see
    /// [`Section::factor_axial`]). Bars above the centre of the section (covers at or beyond its depth) are
    /// taken as they are.
    #[allow(clippy::too_many_arguments)]
    pub fn beam(b: f64, h: f64, as_: f64, d: f64, asc: f64, dc: f64, n: f64, fr: f64) -> Section {
        let ig = b * h.powi(3) / 12.0;
        let k = n - 1.0;
        let area = b * h + k * (as_ + asc);
        let y = (b * h * h / 2.0 + k * (as_ * d + asc * dc)) / area;
        let iut = ig
            + b * h * (y - h / 2.0).powi(2)
            + k * as_ * (d - y).powi(2)
            + k * asc * (dc - y).powi(2);
        let mcr = fr * iut / (h - y);
        // Neutral axis x from the compression face: b x^2 / 2 + (n - 1) A's (x - dc) = n As (d - x).
        let (qa, qb, qc) = (b / 2.0, k * asc + n * as_, -(k * asc * dc + n * as_ * d));
        let x = ((-qb + (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).max(0.0);
        let icr = b * x.powi(3) / 3.0 + k * asc * (x - dc).powi(2) + n * as_ * (d - x).powi(2);
        Section {
            ig,
            iut,
            icr,
            mcr,
            n_lever: iut / ((h - y) * area),
            n_alone: fr * area,
        }
    }

    /// The factor for the moment `m` and the axial or in-plane force `n` (per unit width for a floor, tension
    /// positive): a tension that alone reaches fr A_ut gives the lowest factor; otherwise the section cracks
    /// when |M| + N I_ut / (y_t A_ut) > Mcr and the cracked value follows the moment alone.
    pub fn factor_axial(&self, m: f64, n: f64) -> f64 {
        if n >= self.n_alone {
            return MIN_FACTOR;
        }
        self.factor_with(m, n * self.n_lever)
    }

    /// The bending factor for a moment of size `m`.
    pub fn factor(&self, m: f64) -> f64 {
        self.factor_with(m, 0.0)
    }

    /// The bending factor for a moment of size `m` with an in-plane force whose moment equivalent is `n_m`
    /// (the force per unit width, tension positive, times [`Section::n_lever`]): the section cracks when
    /// |M| + n_m > Mcr (the uncracked transformed section's tension-face stress reaching fr); the cracked
    /// value then follows the moment alone.
    pub fn factor_with(&self, m: f64, n_m: f64) -> f64 {
        let m = m.abs();
        if m + n_m <= self.mcr {
            return 1.0;
        }
        // Cracked by the decision: the law with zeta as it comes, negative too when the in-plane tension cracks
        // the section while |M| < Mcr. 1/Ie at or below zero gives the lowest factor; the factor stays in
        // [MIN_FACTOR, 1].
        let zeta = if m > 0.0 {
            1.0 - (self.mcr / m).powi(2)
        } else {
            f64::NEG_INFINITY
        };
        let inv = zeta / self.icr + (1.0 - zeta) / self.iut;
        if !(inv > 0.0) {
            return MIN_FACTOR;
        }
        (1.0 / inv / self.ig).clamp(MIN_FACTOR, 1.0)
    }
}

/// The factors of a floor element's sections for the average moments and in-plane forces (per unit width) of
/// directions 1 and 2.
pub fn floor_factors(
    bottom: &[Section; 2],
    top: &[Section; 2],
    m: [f64; 2],
    n: [f64; 2],
) -> [f64; 2] {
    let f = |dir: usize| {
        let s = if m[dir] >= 0.0 {
            &bottom[dir]
        } else {
            &top[dir]
        };
        s.factor_axial(m[dir], n[dir])
    };
    [f(0), f(1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 in slab, f'c 4000 psi (Ec = 57,000 sqrt(f'c)), bottom bars 0.31 in^2 at 12 in, d = 6.875 in
    /// (probe p1 of the study).
    fn p1() -> Section {
        let fc: f64 = 4000.0;
        let n = 29.0e6 / (57000.0 * fc.sqrt());
        Section::new(8.0, 6.875, 0.31 / 12.0, n, 4.0 * fc.sqrt())
    }

    #[test]
    fn section_values_of_the_strip_probe() {
        let s = p1();
        assert!((s.icr / s.ig - 0.167082).abs() < 1e-6, "{}", s.icr / s.ig);
        assert!((s.iut / s.ig - 1.03447).abs() < 1e-5, "{}", s.iut / s.ig);
        assert!((s.mcr - 2836.84).abs() < 0.01, "{}", s.mcr);
    }

    #[test]
    fn in_plane_force_moves_the_cracking_check_not_the_value() {
        let s = p1();
        let m = 2.0 * s.mcr;
        // Compression large enough keeps it uncracked; the value otherwise follows the moment alone.
        assert_eq!(s.factor_with(m, -1.5 * s.mcr), 1.0);
        assert_eq!(s.factor_with(m, -0.5 * s.mcr), s.factor(m));
        // Tension cracks it below Mcr: zeta = 1 - (Mcr/M)² < 0, and 1/Ie comes out negative here (probe p14),
        // so the section takes the lowest factor.
        assert_eq!(s.factor_with(0.9 * s.mcr, 0.2 * s.mcr), MIN_FACTOR);
        // Just below Mcr, 1/Ie stays positive with Ie above I_ut: cut to 1.
        assert_eq!(s.factor_with(0.999 * s.mcr, 0.01 * s.mcr), 1.0);
        // No moment at all, cracked by tension alone: the lowest factor.
        assert_eq!(s.factor_with(0.0, 1.5 * s.mcr), MIN_FACTOR);
    }

    #[test]
    fn beam_section_counts_both_bar_layers() {
        // A 12 x 24 in beam, f'c 4000 psi (fr = 4 sqrt(f'c), n = 29e6 / 57000 sqrt(4000)), 0.5184 in2 at 21.8125 in
        // and 0.33 in2 at 2.1875 in: Icr and (1/Icr - 1/Iut) Mcr^2 fitted to the probe's beam factors (lb, in).
        let n = 29.0e6 / 3604996.5325919525;
        let fr = 4.0 * 4000f64.sqrt();
        let s = Section::beam(12.0, 24.0, 0.5184, 21.8125, 0.33, 2.1875, n, fr);
        assert!((s.icr - 1573.98).abs() < 0.02, "{}", s.icr);
        let slope = (1.0 / s.icr - 1.0 / s.iut) * s.mcr * s.mcr;
        assert!((slope / 5.25306e7 - 1.0).abs() < 1e-5, "{slope}");
        // Without compression bars the cracked section is the plain one (n As only).
        let plain = Section::beam(12.0, 24.0, 0.5184, 21.8125, 0.0, 2.1875, n, fr);
        let r = 0.5184 / (12.0 * 21.8125);
        let k = ((2.0 * n * r + (n * r).powi(2)).sqrt() - n * r) * 21.8125;
        let icr = 12.0 * k.powi(3) / 3.0 + n * 0.5184 * (21.8125 - k).powi(2);
        assert!((plain.icr - icr).abs() < 1e-9 * icr);
    }

    #[test]
    fn in_plane_force_counts_on_the_transformed_section() {
        // The in-plane force's moment equivalent is I_ut / (y_t A_ut), not the gross section's h / 6: the
        // bars move the centroid toward the tension face and add area.
        let s = p1();
        let fc: f64 = 4000.0;
        let n = 29.0e6 / (57000.0 * fc.sqrt());
        let (h, d, as_) = (8.0, 6.875, 0.31 / 12.0);
        let area = h + (n - 1.0) * as_;
        let y = (h * h / 2.0 + (n - 1.0) * as_ * d) / area;
        assert!((s.n_lever - s.iut / ((h - y) * area)).abs() < 1e-12);
        assert!((s.n_lever / (h / 6.0) - 1.0).abs() > 1e-3, "{}", s.n_lever);
        // A moment 2% above Mcr with compression between the two terms: the gross term would leave it
        // uncracked, the transformed one cracks it (the decision the reference makes).
        let m = 1.02 * s.mcr;
        let c = 0.02 * s.mcr / (0.5 * (s.n_lever + h / 6.0));
        let (gross, transformed) = (-c * h / 6.0, -c * s.n_lever);
        assert_eq!(s.factor_with(m, gross.min(transformed)), 1.0);
        assert!(s.factor_with(m, gross.max(transformed)) <= 1.0);
        assert_ne!(
            m + gross.min(transformed) > s.mcr,
            m + gross.max(transformed) > s.mcr
        );
    }

    #[test]
    fn factor_below_at_and_above_cracking() {
        let s = p1();
        assert_eq!(s.factor(2828.7), 1.0);
        // Just above Mcr the law gives more than 1 (I_ut > I_g): cut to 1.
        assert_eq!(s.factor(2841.5), 1.0);
        // Probe p1, mid-span element under D + SDL + L, iteration lag removed.
        let t = s.factor(13571.8);
        let c = 0.7f64.powi(17);
        assert!(((t + c * (1.0 - t)) - 0.175358).abs() < 1e-6, "{t}");
        assert_eq!(s.factor(-13571.8), t);
    }
}
