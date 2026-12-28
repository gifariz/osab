//! The time grid of a history case: the output samples `k x dt`
//! (k = 0 to count, never added up) merged with every knot of every load's function inside the case, a knot equal
//! to another time within a tolerance counted once.

/// The merged times and where the output samples are among them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Grid {
    /// Every time, increasing, the first 0 and the last `count x dt`.
    pub(crate) times: Vec<f64>,
    /// For output sample k, its place in `times`.
    pub(crate) output: Vec<usize>,
}

/// How close two times are to be one, for output steps of `dt`: in the grid, and where a function jumps.
pub(crate) fn same_time(dt: f64) -> f64 {
    1e-9 * dt
}

/// The grid of `count` output steps of `dt`, split at `knots`.
pub(crate) fn grid(count: usize, dt: f64, knots: impl IntoIterator<Item = f64>) -> Grid {
    let end = count as f64 * dt;
    let tol = same_time(dt);
    // The knots strictly inside the case and not on an output time.
    let mut inner: Vec<f64> = knots
        .into_iter()
        .filter(|t| *t > tol && *t < end - tol)
        .filter(|t| {
            let k = (t / dt).round();
            (t - k * dt).abs() > tol
        })
        .collect();
    inner.sort_by(f64::total_cmp);
    inner.dedup_by(|b, a| *b - *a <= tol);
    let mut times = Vec::with_capacity(count + 1 + inner.len());
    let mut output = Vec::with_capacity(count + 1);
    let mut next = inner.into_iter().peekable();
    for k in 0..=count {
        let t = k as f64 * dt;
        while let Some(x) = next.next_if(|x| *x < t) {
            times.push(x);
        }
        output.push(times.len());
        times.push(t);
    }
    Grid { times, output }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_times_are_multiples_and_knots_split_them() {
        // A coarse pulse: 26 steps of 0.1 s; four knots of the pulse between the saved times.
        let g = grid(26, 0.1, [0.0, 0.035, 0.043, 0.051, 0.079, 0.4, 3.2]);
        assert_eq!(g.output.len(), 27);
        assert_eq!(g.times.len(), 27 + 4);
        assert_eq!(g.times[g.output[3]], 3.0 * 0.1);
        assert_eq!(&g.times[1..5], &[0.035, 0.043, 0.051, 0.079]);
        // A knot within the tolerance of an output time, a repeated knot, a knot past the end: not added.
        let g = grid(10, 0.01, [0.03 + 1e-13, 0.055, 0.055, 0.2]);
        assert_eq!(g.times.len(), 12);
        assert!(g.times.windows(2).all(|w| w[1] > w[0]));
    }
}
