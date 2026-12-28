use super::*;

/// The kink list rule: lists of 8 or fewer as collected; longer ones sorted, near-equal
/// values dropped, then all of them if 8 or fewer remain, else 8 spread with both ends.
#[test]
fn kink_trials_keep_short_lists_and_spread_long_ones() {
    // 8 or fewer: unchanged, order and duplicates kept.
    let short = [0.5, 0.2, 0.2, 0.9, 0.1];
    assert_eq!(kink_trials(&short), short.to_vec());
    let eight = [0.7, 0.3, 0.3, 0.95, 0.01, 0.5, 0.5 + 1e-12, 0.2];
    assert_eq!(kink_trials(&eight), eight.to_vec());
    assert!(kink_trials(&[]).is_empty());

    // 20 values, 10 with a near-equal partner just above each: sorted, the partners dropped,
    // then 8 of the 10 at round(k 9 / 7) = 0, 1, 3, 4, 5, 6, 8, 9.
    let bases = [0.61, 0.05, 0.93, 0.27, 0.44, 0.12, 0.78, 0.33, 0.52, 0.86];
    let mut twenty: Vec<f64> = Vec::new();
    for (i, &b) in bases.iter().enumerate() {
        if i % 2 == 0 {
            twenty.push(b + 4e-10);
            twenty.push(b);
        } else {
            twenty.push(b);
            twenty.push(b + 9e-10);
        }
    }
    assert_eq!(twenty.len(), 20);
    let mut sorted = bases.to_vec();
    sorted.sort_by(f64::total_cmp);
    let want: Vec<f64> = [0, 1, 3, 4, 5, 6, 8, 9]
        .iter()
        .map(|&i| sorted[i])
        .collect();
    let got = kink_trials(&twenty);
    assert_eq!(got, want);
    assert_eq!(got[0], 0.05, "the smallest fraction is tried");
    assert_eq!(got[7], 0.93, "the largest fraction is tried");

    // 12 values that drop to 7 (5 exact or near-equal repeats): those 7, sorted, each the
    // smaller of its pair.
    let twelve = [
        0.4,
        0.9 + 5e-10,
        0.15,
        0.4,
        0.66,
        0.15 + 0.9e-9,
        0.3,
        0.9,
        0.08,
        0.3 + 2e-10,
        0.66,
        0.5,
    ];
    assert_eq!(
        kink_trials(&twelve),
        vec![0.08, 0.15, 0.3, 0.4, 0.5, 0.66, 0.9]
    );

    // A value is compared with the last value kept, not the last value seen.
    let chain = [
        0.3,
        0.3 + 0.6e-9,
        0.3 + 1.2e-9,
        0.1,
        0.2,
        0.4,
        0.5,
        0.6,
        0.7,
    ];
    assert_eq!(
        kink_trials(&chain),
        vec![0.1, 0.2, 0.3, 0.3 + 1.2e-9, 0.4, 0.5, 0.6, 0.7]
    );
}

/// A yielding link converges on full Newton steps: each substep evaluates the structure at
/// its start and once per iteration, never in a line search.
#[test]
fn evaluations_without_line_search_are_one_plus_iterations() {
    let model = column_with_link_model(
        plastic_link("kinematic"),
        enveloped_sine(),
        json!([{
            "id": "YIELDING",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
            "steps": {"count": 200, "dt": 0.01}
        }]),
    );
    let (substeps, counts, calls) = step_by_step(&model, "YIELDING");
    let n = substeps.len();
    assert_eq!(n, 200);
    let mut iterations = 0;
    for (k, (iters, e)) in substeps.iter().enumerate() {
        let iters = iters.unwrap_or_else(|| panic!("substep {k} failed"));
        iterations += iters;
        let want = Evaluations {
            newton: 1 + iters,
            kink: 0,
            halving: 0,
        };
        assert_eq!(*e, want, "substep {k}");
    }
    assert!(
        iterations > n,
        "the link must yield: {iterations} iterations"
    );
    let want = LineSearchCounts {
        evaluations: Evaluations {
            newton: n + iterations,
            kink: 0,
            halving: 0,
        },
        most_in_iteration: 1,
        lists_cut: 0,
        longest_cut: 0,
    };
    assert_eq!(counts, want);
    assert_eq!(calls, n + iterations);

    let res = crate::analyze(&model).unwrap();
    let line = res
        .notes
        .iter()
        .find(|l| l.starts_with("history case YIELDING: direct nonlinear"))
        .expect("the summary line");
    assert!(
        line.contains(&format!("{n} substeps, {iterations} iteration(s), ")),
        "{line}"
    );
    assert!(
        line.contains(&format!(
            "{iterations} solve(s), {} evaluation(s) (Newton {}, kink 0, halved 0; at most 1 in \
             one iteration)); energy:",
            n + iterations,
            n + iterations
        )),
        "{line}"
    );
}

/// A single active equation. The effective stiffness quadruples at 0.19 of the
/// first Newton move, so g(s)/g(0) = 1.57 - 4s beyond it. The midpoints
/// 1/2, 1/4, 3/8, 7/16, 13/32, 25/64 give absolute work ratios
/// 0.43, 0.57, 0.07, 0.18, 0.055, 0.0075. Both bracket ends must move.
#[test]
fn line_search_stops_at_the_requested_work_ratio() {
    let mass = 20.0;
    let k = 620.5321683876093 + 2000.0 + 400.0 * mass;
    let x = 0.19 * 5.0 * mass / k;
    let f = 2000.0 * x;
    for (search, trials) in [
        (json!({"tolerance": 0.5}), 1),
        (json!({"tolerance": 0.1}), 3),
        (json!({"tolerance": 0.01}), 6),
        (json!({"tolerance": 0.01, "trials": 2}), 2),
    ] {
        let model = column_with_link_model(
            json!({"id": "LP", "stiffness": {"U1": 2000.0},
            "nonlinear": {"U1": {"law": "multilinear", "points": [
                [-1.0, -2000.0], [0.0, 0.0], [x, f],
                [1.0, f + (1.0 - x) * (2000.0 + 3.0 * k)]
            ]}}}),
            json!([{"id": "F", "points": [[0.0, 1.0], [1.0, 1.0]]}]),
            json!([{"id": "WORK", "type": "direct", "nonlinear": true,
                "loads": [{"dir": "X", "function": "F", "scale": -5.0}],
                "steps": {"count": 1, "dt": 0.1}, "line_search": search}]),
        );
        let (summary, progress, _) = summary_and_progress(&model, "WORK");
        assert_eq!(progress.len(), 1, "{summary}");
        assert!(
            progress[0].contains(&format!("kink 0, halved {trials})")),
            "{}",
            progress[0]
        );
        assert_eq!(count_before(&summary, " in one iteration"), 1 + trials);
        assert!(summary.contains("2 iteration(s)"), "{summary}");
    }
}

/// `line_search.trials` caps every trial of an iteration (C3, L1's counters): the stalling attempt's
/// line search takes 30 halvings an iteration by default, at most `trials` with the field.
#[test]
fn line_search_trials_cap_all_trials_of_an_iteration() {
    let most = |fields: serde_json::Value| {
        let (summary, _, _) = summary_and_progress(&stall_model(fields), "STALL");
        count_before(&summary, " in one iteration")
    };
    assert_eq!(most(json!({})), 1 + 30);
    assert_eq!(most(json!({"line_search": {"trials": 5}})), 1 + 5);
    assert_eq!(most(json!({"line_search": {"trials": 1}})), 1 + 1);
}
