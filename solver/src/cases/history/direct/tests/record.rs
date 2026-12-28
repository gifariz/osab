use super::*;

fn output_model(nonlinear: bool) -> Model {
    let mut m = column_with_link_model(
        plastic_link("takeda"),
        enveloped_sine(),
        json!([{
            "id":"OUT","type":"direct","nonlinear":nonlinear,
            "loads":[{"dir":"X","function":"HARM","scale":4.0}],
            "steps":{"count":200,"dt":0.01},
            "output":{"snapshots":{"times":[0.,0.5,0.5,2.]}}
        }]),
    );
    m.monitors = serde_json::from_value(json!([
        {"id":"roof","joint":"roof","dof":"UX"},
        {"id":"plastic","link":"L1","measure":"plastic.U1"},
        {"id":"v","joint":"roof","dof":"UX","measure":"velocity"}
    ]))
    .unwrap();
    m
}

#[test]
fn output_selection_counts_actual_recovery_and_keeps_snapshots_and_rows() {
    use crate::recovery::history::COUNTS;
    let run = |m: &Model| {
        COUNTS.set(Some(Vec::new()));
        let (results, _) = run_with_log(m, Default::default());
        let counts = COUNTS.take().unwrap();
        (results, counts)
    };
    for nonlinear in [false, true] {
        let mut model = output_model(nonlinear);
        let (mut full, before) = run(&model);
        assert_eq!(before, vec![6; 201]);
        model.history_cases[0].output.as_mut().unwrap().envelopes = Some(vec!["primary".into()]);
        let (selected, after) = run(&model);
        assert_eq!(after.len(), 201);
        for (k, n) in after.iter().enumerate() {
            assert_eq!(
                *n,
                if matches!(k, 0 | 50 | 200) { 6 } else { 1 },
                "step {k}"
            );
        }
        assert_eq!(full.cases.len(), selected.cases.len());
        for (a, b) in full.cases.iter_mut().zip(&selected.cases) {
            assert_eq!(a.history, b.history);
            if matches!(a.saved, Some(Saved::Bounds { .. })) {
                assert!(!a.frames.is_empty());
                if nonlinear {
                    assert!(!a.components.is_empty());
                }
                a.frames.clear();
                a.components.clear();
                assert!(b.frames.is_empty() && b.components.is_empty());
            }
            assert_eq!(
                serde_json::to_vec(a).unwrap(),
                serde_json::to_vec(b).unwrap()
            );
        }
    }
}

#[test]
fn output_selection_peak_snapshots_and_component_bounds() {
    let mut m = output_model(true);
    m.history_cases[0].output = Some(
        serde_json::from_value(json!({
            "snapshots":{"at_peak_of":["roof","plastic"],"times":[0.]}
        }))
        .unwrap(),
    );
    let (full, _) = run_with_log(&m, Default::default());
    for names in [vec!["components"], vec!["frames"], vec![]] {
        m.history_cases[0].output.as_mut().unwrap().envelopes =
            Some(names.iter().map(|s| s.to_string()).collect());
        let (partial, _) = run_with_log(&m, Default::default());
        assert_eq!(partial.cases.len(), full.cases.len());
        let mut snaps = 0;
        for (a, b) in full.cases.iter().zip(&partial.cases) {
            assert_eq!(a.history, b.history);
            match b.saved {
                Some(Saved::Bounds { .. }) => {
                    assert!(
                        b.displacements.is_empty() && b.reactions.is_empty() && b.links.is_empty()
                    );
                    if names.contains(&"components") {
                        assert_eq!(a.components, b.components);
                    } else {
                        assert!(b.components.is_empty());
                    }
                    if names.contains(&"frames") {
                        assert_eq!(
                            serde_json::to_vec(&a.frames).unwrap(),
                            serde_json::to_vec(&b.frames).unwrap()
                        );
                    } else {
                        assert!(b.frames.is_empty());
                    }
                }
                Some(Saved::Step { .. }) => {
                    snaps += 1;
                    assert_eq!(
                        serde_json::to_vec(a).unwrap(),
                        serde_json::to_vec(b).unwrap()
                    );
                }
                _ => {}
            }
        }
        assert!(snaps >= 2);
    }
}

#[test]
fn output_selection_estimates_once_in_log_only_and_rejects_unknown_kind() {
    let mut model = output_model(true);
    let estimate = |m: &Model| {
        let (log, lines) = kept_log(true);
        let (_, json) = run_with_log(m, log);
        let lines = lines.lock().unwrap();
        let marker = "history case OUT: estimated folder size ";
        assert!(!json.contains(marker));
        let sizes: Vec<_> = lines
            .iter()
            .filter_map(|l| l.strip_prefix(marker))
            .collect();
        assert_eq!(sizes.len(), 1);
        assert!(sizes[0].contains("201 samples, 3 monitors"));
        assert!(sizes[0].contains("up to 3 snapshots"));
        assert!(
            lines.iter().position(|l| l.starts_with(marker)).unwrap()
                < lines
                    .iter()
                    .position(|l| l.starts_with("history case OUT: t "))
                    .unwrap()
        );
        sizes[0]
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    let full = estimate(&model);
    model.history_cases[0].output.as_mut().unwrap().envelopes = Some(vec!["primary".into()]);
    assert!(estimate(&model) < full);
    model.history_cases[0].output.as_mut().unwrap().envelopes = Some(vec!["unknown_kind".into()]);
    let e = crate::analyze(&model).unwrap_err().to_string();
    assert!(e.contains("unknown output envelope unknown_kind"), "{e}");
}
