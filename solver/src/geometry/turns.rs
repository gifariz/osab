//! Finite 3D rotations: rotation vectors, rotation matrices and their products.

use super::axes::{cross, dot, scale, Vec3};
use std::f64::consts::PI;

/// 3x3 matrix in row-major order.
pub type Mat3 = [[f64; 3]; 3];

/// The 3x3 identity matrix.
pub const ONE: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The skew-symmetric matrix `[a]x` such that `[a]x b = a x b`.
pub fn skew(a: Vec3) -> Mat3 {
    [[0.0, -a[2], a[1]], [a[2], 0.0, -a[0]], [-a[1], a[0], 0.0]]
}

/// Matrix-vector product `m * v`.
pub fn mat_vec(m: &Mat3, v: Vec3) -> Vec3 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Matrix-matrix product `a * b`.
pub fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

/// Transpose of a 3x3 matrix.
pub fn transpose(a: &Mat3) -> Mat3 {
    [
        [a[0][0], a[1][0], a[2][0]],
        [a[0][1], a[1][1], a[2][1]],
        [a[0][2], a[1][2], a[2][2]],
    ]
}

/// The rotation matrix of the rotation vector `v` (Rodrigues' formula, series below `1e-4` rad).
pub fn turn(v: Vec3) -> Mat3 {
    let t2 = dot(v, v);
    let t = t2.sqrt();
    let s = skew(v);
    let s2 = mul(&s, &s);
    let (c1, c2) = if t < 1e-4 {
        (
            1.0 - t2 / 6.0 + t2 * t2 / 120.0,
            0.5 - t2 / 24.0 + t2 * t2 / 720.0,
        )
    } else {
        (t.sin() / t, (1.0 - t.cos()) / t2)
    };
    let mut out = ONE;
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] += c1 * s[r][c] + c2 * s2[r][c];
        }
    }
    out
}

/// The rotation vector of a rotation matrix `r` (by `atan2` of sine and cosine; valid up to `pi`).
pub fn vector(r: &Mat3) -> Vec3 {
    let w = [
        0.5 * (r[2][1] - r[1][2]),
        0.5 * (r[0][2] - r[2][0]),
        0.5 * (r[1][0] - r[0][1]),
    ];
    let s = dot(w, w).sqrt();
    let c = 0.5 * ((r[0][0] + r[1][1] + r[2][2]) - 1.0);
    if s < 1e-12 {
        if c >= 0.0 {
            return w;
        }
        // Half a turn (angle near pi): extract the unit axis from the largest diagonal of (R + I) / 2.
        let d = [
            0.5 * (r[0][0] + 1.0),
            0.5 * (r[1][1] + 1.0),
            0.5 * (r[2][2] + 1.0),
        ];
        let k = if d[0] >= d[1] && d[0] >= d[2] {
            0
        } else if d[1] >= d[2] {
            1
        } else {
            2
        };
        let col = [
            0.5 * (r[0][k] + r[k][0]) + if k == 0 { 1.0 } else { 0.0 },
            0.5 * (r[1][k] + r[k][1]) + if k == 1 { 1.0 } else { 0.0 },
            0.5 * (r[2][k] + r[k][2]) + if k == 2 { 1.0 } else { 0.0 },
        ];
        let n = dot(col, col).sqrt();
        if n == 0.0 {
            return [PI, 0.0, 0.0];
        }
        return scale(col, PI / n);
    }
    scale(w, s.atan2(c) / s)
}

/// The smallest rotation taking unit vector `from` to unit vector `to`. When `from` and `to` are
/// opposite (`1 + from . to < 1e-12`), returns half a turn about `half_axis`.
pub fn smallest_turn(from: Vec3, to: Vec3, half_axis: Vec3) -> Mat3 {
    let c = dot(from, to);
    if 1.0 + c < 1e-12 {
        return turn(scale(half_axis, PI));
    }
    let a = cross(from, to);
    let s = skew(a);
    let s2 = mul(&s, &s);
    let inv = 1.0 / (1.0 + c);
    let mut out = ONE;
    for r in 0..3 {
        for col in 0..3 {
            out[r][col] += s[r][col] + s2[r][col] * inv;
        }
    }
    out
}

/// Frobenius norm of `a - b`.
pub fn diff_norm(a: &Mat3, b: &Mat3) -> f64 {
    let mut sum = 0.0;
    for r in 0..3 {
        for c in 0..3 {
            let d = a[r][c] - b[r][c];
            sum += d * d;
        }
    }
    sum.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_and_vector_round_trip() {
        let cases: &[Vec3] = &[
            [0.0, 0.0, 0.0],
            [1e-9, -2e-9, 3e-9],
            [3e-5, -4e-5, 2e-5],
            [0.3, -0.7, 0.5],
            [1.2, -0.8, 0.9],
            [0.0, PI - 1e-6, 0.0],
            [0.6 * (PI - 1e-4), -0.8 * (PI - 1e-4), 0.0],
        ];
        for &v in cases {
            let r = turn(v);
            // Orthogonality: R^T R = I
            let rt_r = mul(&transpose(&r), &r);
            assert!(
                diff_norm(&rt_r, &ONE) < 1e-15,
                "not orthogonal for {v:?}: {}",
                diff_norm(&rt_r, &ONE)
            );
            let back = vector(&r);
            for k in 0..3 {
                assert!(
                    (back[k] - v[k]).abs() < 1e-15 * (1.0 + dot(v, v).sqrt()),
                    "round trip failed for {v:?}: got {back:?}"
                );
            }
        }
        // Exact pi: sign of axis is arbitrary, so check turn(vector(turn(v))) == turn(v).
        let v_pi = [0.0, PI, 0.0];
        let r_pi = turn(v_pi);
        let back = vector(&r_pi);
        assert!((dot(back, back).sqrt() - PI).abs() < 1e-15);
        assert!(diff_norm(&turn(back), &r_pi) < 1e-15);
    }
}
