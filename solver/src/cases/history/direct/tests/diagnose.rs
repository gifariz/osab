use super::*;

/// The progress lines come while the case runs, before its summary line: one per accepted
/// substep and one per failed attempt; none without progress on. `--timing` shows the history's parts.
#[test]
fn progress_lines_arrive_while_the_case_runs() {
    crate::timing::record();
    let (log, lines) = kept_log(true);
    let (results, _) = run_with_log(&yielding_model(), log);
    let timing = crate::timing::report(&crate::timing::take());
    let summary = results
        .notes
        .iter()
        .find(|l| l.starts_with("history case YIELDING: direct nonlinear"))
        .expect("the summary line");
    let substeps = count_before(summary, " substeps");
    let lines = lines.lock().unwrap();
    let at_summary = lines
        .iter()
        .position(|l| l.contains("history case YIELDING: direct nonlinear"))
        .expect("the summary in the log");
    let progress: Vec<usize> = (0..lines.len())
        .filter(|&k| lines[k].starts_with("history case YIELDING: t "))
        .collect();
    assert_eq!(progress.len(), substeps, "no halving: one line a substep");
    assert!(progress.iter().all(|&k| k < at_summary));
    assert!(
        lines[progress[0]].contains("accepted iterations 0 + "),
        "{}",
        lines[progress[0]]
    );
    for part in [
        "history: laws and fibers",
        "history: solves",
        "history: other",
    ] {
        assert!(timing.contains(part), "{part} in\n{timing}");
    }

    // With halvings: a line per accepted substep and per failed attempt (each halving, and the one
    // that stops the case).
    let (log, lines) = kept_log(true);
    let spans = run_spans(&ramp_model(0.01 / 64.0), "RAMP", Some(1), None, log);
    let lines = lines.lock().unwrap();
    let progress = lines
        .iter()
        .filter(|l| l.starts_with("history case RAMP: t "))
        .count();
    let failed = lines
        .iter()
        .filter(|l| l.starts_with("history case RAMP: t ") && l.contains(" failed "))
        .count();
    assert!(spans.halvings > 0);
    assert_eq!(
        failed,
        spans.halvings + usize::from(spans.stopped.is_some())
    );
    assert_eq!(progress, spans.substeps + failed);

    // Progress off: no line, and the same counts.
    let (log, lines) = kept_log(false);
    let off = run_spans(&ramp_model(0.01 / 64.0), "RAMP", Some(1), None, log);
    assert!(lines.lock().unwrap().is_empty());
    assert_eq!(
        (off.substeps, off.halvings, off.factorizations),
        (spans.substeps, spans.halvings, spans.factorizations)
    );
}

/// A substep that fails at the smallest size (one Newton iteration on the yielding link) writes
/// why: the components that changed branch in it, at most five, each really on another branch,
/// and the largest damping and restoring forces with their joints.
#[test]
fn a_failed_substep_names_the_components_that_changed_branch() {
    let (log, lines) = kept_log(true);
    let spans = run_spans(&ramp_model(0.01), "RAMP", Some(1), None, log);
    let stopped = spans
        .stopped
        .expect("one iteration fails at the first yield");
    assert!(stopped.contains("min substep"), "{stopped}");
    let lines = lines.lock().unwrap();
    check_why_block(&lines, "history case RAMP", "link L1 U1");
}

/// The block after the failed attempt in `lines` (the last): a "why" line, one to five named
/// components starting with `named`, each with its branch before and after differing, then the
/// forces line.
fn check_why_block(lines: &[String], what: &str, named: &str) {
    let failed = lines
        .iter()
        .rposition(|l| l.starts_with(&format!("{what}: t ")) && l.contains(" failed "))
        .expect("a failed attempt's line");
    let why = &lines[failed + 1];
    assert!(why.starts_with("  why: "), "{why}");
    let count = count_before(why, " component(s) changed branch");
    let names: Vec<&String> = lines[failed + 2..]
        .iter()
        .take_while(|l| l.starts_with("    ") && l.contains(": unbalance "))
        .collect();
    assert!(!names.is_empty() && names.len() <= 5 && names.len() <= count);
    assert_eq!(names.len(), count.min(5));
    for line in &names {
        assert!(line.trim_start().starts_with(named), "{line}");
        let branch = line.rsplit("branch ").next().unwrap();
        let (before, after) = branch.split_once(" -> ").unwrap();
        assert_ne!(before.trim(), after.trim(), "{line}");
    }
    let forces = &lines[failed + 2 + names.len()];
    assert!(
        forces.contains("the largest damping force") && forces.contains("restoring force"),
        "{forces}"
    );
}

/// Log only: the results, notes included, are the same to the last byte with the log
/// off, on, and on with its progress lines.
#[test]
fn the_progress_log_changes_no_result() {
    let model = yielding_model();
    let (_, off) = run_with_log(&model, Default::default());
    let (log, _) = kept_log(false);
    let (_, on) = run_with_log(&model, log);
    let (log, lines) = kept_log(true);
    let (_, progress) = run_with_log(&model, log);
    assert!(!lines.lock().unwrap().is_empty());
    assert_eq!(off, on);
    assert_eq!(off, progress);
}

#[test]
fn period_warning_below_ten_substeps_at_one_percent_mass() {
    let mut model = stall_model(json!({}));
    model.history_cases.clear();
    model.modal = Some(serde_json::from_value(json!({"id":"M","modes":1})).unwrap());
    let mut modal = crate::analyze(&model).unwrap().modal.unwrap();
    let mode = &mut modal.modes[0];
    mode.period = 0.5;
    mode.mass_ratio = [0.01, 0., 0., 0., 0., 0.];
    let mut light = mode.clone();
    light.mode = 2;
    light.period = 0.125;
    light.mass_ratio[0] = 0.009;
    modal.modes.push(light);

    let mut notes = Vec::new();
    check_period_substeps(Some(&modal), 0.05, "TH", &mut notes);
    assert!(notes.is_empty(), "{notes:?}");
    check_period_substeps(Some(&modal), 0.0625, "TH", &mut notes);
    assert_eq!(notes, ["Warning: TH: mode 1 (period 0.5000 s, >= 1 % mass) gets 8.0 substeps per period at max substep 0.0625 s (fewer than 10)"]);
}
