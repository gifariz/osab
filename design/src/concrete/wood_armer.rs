/// Design moments per unit width by the Wood-Armer rules: ([bottom 1, bottom 2], [top 1, top 2]), each 0 or more
/// (positive moments put the bottom in tension).
pub fn wood_armer(m1: f64, m2: f64, m12: f64) -> ([f64; 2], [f64; 2]) {
    // Each face: m + |m12| in both directions; where one direction comes out negative, it gets nothing and the
    // other takes its moment plus m12^2 over the first direction's moment.
    let face = |p1: f64, p2: f64| {
        let a = m12.abs();
        let (u1, u2) = (p1 + a, p2 + a);
        let v = if u1 < 0.0 {
            [
                0.0,
                if p1 != 0.0 {
                    p2 + m12 * m12 / p1.abs()
                } else {
                    0.0
                },
            ]
        } else if u2 < 0.0 {
            [
                if p2 != 0.0 {
                    p1 + m12 * m12 / p2.abs()
                } else {
                    0.0
                },
                0.0,
            ]
        } else {
            [u1, u2]
        };
        v.map(|x| x.max(0.0))
    };
    (face(m1, m2), face(-m1, -m2))
}

/// The axial design force of a corner in each direction (tension positive): the in-plane force plus the absolute
/// in-plane shear.
pub fn axial_forces(f11: f64, f22: f64, f12: f64) -> [f64; 2] {
    [f11 + f12.abs(), f22 + f12.abs()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wood_armer_rules() {
        // No twist: each sign to its face.
        assert_eq!(wood_armer(10.0, -4.0, 0.0), ([10.0, 0.0], [0.0, 4.0]));
        // Twist adds to both faces.
        assert_eq!(wood_armer(10.0, 6.0, 2.0), ([12.0, 8.0], [0.0, 0.0]));
        // A strongly negative m1: no bottom bars in direction 1, direction 2 takes m2 + m12^2 / |m1|.
        let (b, t) = wood_armer(-10.0, 1.0, 2.0);
        assert_eq!(b, [0.0, 1.4]);
        assert_eq!(t, [12.0, 1.0]);
        // A strongly negative m2: the same rule the other way round, on both faces.
        let (b, t) = wood_armer(10.0, -6.0, 2.0);
        assert!(
            (b[0] - (10.0 + 4.0 / 6.0)).abs() < 1e-12 && b[1] == 0.0,
            "{b:?}"
        );
        assert!(t[0] == 0.0 && (t[1] - 6.4).abs() < 1e-12, "{t:?}");
        // In-plane shear adds to the axial force in both directions.
        assert_eq!(axial_forces(-3.0, 5.0, -2.0), [-1.0, 7.0]);
    }
}
