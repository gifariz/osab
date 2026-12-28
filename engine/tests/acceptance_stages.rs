//! D1 acceptance tests with construction stages.

use osab_design::acceptance::{CaseAcceptance, CheckStatus};
use osab_engine::store::{self, RunWriter, Stored};
use osab_solver::model::Model;

fn find_case<'a>(cases: &'a [CaseAcceptance], id: &str) -> &'a CaseAcceptance {
    cases
        .iter()
        .find(|c| c.case.0 == id)
        .unwrap_or_else(|| panic!("case {id} not found in acceptance results"))
}

#[test]
fn d1_hinge_stop_not_run_case_has_no_rows() {
    let json = include_str!("fixtures/d1/hinge_stop.json");
    let model = Model::from_json(json).expect("valid hinge_stop.json");
    let results = osab_engine::run(&model).expect("run hinge_stop.json");
    let acc = osab_engine::acceptance(&model, &results).expect("acceptance hinge_stop.json");

    let build = find_case(&acc.cases, "BUILD");
    assert_eq!(build.status, CheckStatus::Stopped);
    assert_eq!(build.components.len(), 8);

    let after = find_case(&acc.cases, "AFTER");
    assert_eq!(after.status, CheckStatus::Stopped);
    assert!(after.components.is_empty());
    assert_eq!(after.largest_ratio, None);
    assert_eq!(after.above_one, 0);
    assert_eq!(after.step_reached, None);
    assert_eq!(after.time_reached, None);
    assert_eq!(
        after.message.as_deref(),
        Some("Case AFTER was not run: BUILD stopped in stage S3_INC.")
    );

    let inc = find_case(&acc.cases, "INC_UNSTAGED");
    assert_eq!(inc.status, CheckStatus::Ok);
    assert_eq!(inc.components.len(), 8);
}

#[test]
fn d1_hinge_all_staged_cases_ok() {
    let json = include_str!("fixtures/d1/hinge.json");
    let model = Model::from_json(json).expect("valid hinge.json");
    let results = osab_engine::run(&model).expect("run hinge.json");
    let acc = osab_engine::acceptance(&model, &results).expect("acceptance hinge.json");

    for id in ["BUILD", "INC_UNSTAGED", "AFTER"] {
        let c = find_case(&acc.cases, id);
        assert_eq!(c.status, CheckStatus::Ok, "case {id} should be Ok");
        assert_eq!(c.components.len(), 8, "case {id} should have 8 rows");
    }
}

#[test]
fn d1_hinge_stop_folder_acceptance_matches_in_memory() {
    let json = include_str!("fixtures/d1/hinge_stop.json");
    let model = Model::from_json(json).expect("valid hinge_stop.json");
    let results = osab_engine::run(&model).expect("run hinge_stop.json");
    let acc_mem = osab_engine::acceptance(&model, &results).expect("in-memory acceptance");

    let dir =
        std::env::temp_dir().join(format!("osab_d1_hinge_stop_{}.results", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut writer = RunWriter::create(&dir, &model).expect("create results folder");
    let run = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each hinge_stop.json");
    writer.finish(&model, run).expect("finish results folder");

    let mut stored = Stored::open(&dir).expect("open results folder");
    let acc_store = store::acceptance(&mut stored).expect("folder acceptance");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        acc_mem, acc_store,
        "in-memory and folder acceptance must match"
    );
}

#[test]
fn d1_acceptance_nonlinear_stops_reports_short_load_level() {
    let json = include_str!("fixtures/d1/acceptance_nonlinear_stops.json");
    let model = Model::from_json(json).expect("valid acceptance_nonlinear_stops.json");
    let results = osab_engine::run(&model).expect("run acceptance_nonlinear_stops.json");
    let acc_mem = osab_engine::acceptance(&model, &results).expect("in-memory acceptance");

    let inc = find_case(&acc_mem.cases, "INC_UNSTAGED");
    assert_eq!(inc.status, CheckStatus::Stopped);
    assert!(
        !inc.components.is_empty(),
        "stopped unstepped case keeps its component rows"
    );
    assert_eq!(
        inc.message.as_deref(),
        Some("Case INC_UNSTAGED stopped: at load level 0.2251")
    );

    let dir = std::env::temp_dir().join(format!(
        "osab_d1_acceptance_nl_stops_{}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mut writer = RunWriter::create(&dir, &model).expect("create results folder");
    let run = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each acceptance_nonlinear_stops.json");
    writer.finish(&model, run).expect("finish results folder");

    let mut stored = Stored::open(&dir).expect("open results folder");
    let acc_store = store::acceptance(&mut stored).expect("folder acceptance");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        acc_mem, acc_store,
        "in-memory and folder acceptance must match"
    );
}

#[test]
fn d1_acceptance_continues_stopped_case() {
    let json = include_str!("fixtures/d1/acceptance_continues_stopped.json");
    let model = Model::from_json(json).expect("valid acceptance_continues_stopped.json");
    let results = osab_engine::run(&model).expect("run acceptance_continues_stopped.json");
    let acc_mem = osab_engine::acceptance(&model, &results).expect("in-memory acceptance");

    let inc = find_case(&acc_mem.cases, "INC_UNSTAGED");
    assert_eq!(inc.status, CheckStatus::Stopped);
    assert!(
        !inc.components.is_empty(),
        "stopped case keeps its component rows"
    );
    assert_eq!(
        inc.message.as_deref(),
        Some("Case INC_UNSTAGED stopped: at load level 0.2251")
    );

    let next = find_case(&acc_mem.cases, "NEXT");
    assert_eq!(next.status, CheckStatus::Stopped);
    assert!(
        !next.components.is_empty(),
        "continued case keeps its component rows"
    );
    assert_eq!(
        next.message.as_deref(),
        Some("Case NEXT stopped: it continues INC_UNSTAGED, which stopped (at load level 0.2251)")
    );

    let next2 = find_case(&acc_mem.cases, "NEXT2");
    assert_eq!(next2.status, CheckStatus::Stopped);
    assert!(
        !next2.components.is_empty(),
        "transitively continued case keeps its component rows"
    );
    assert_eq!(
        next2.message.as_deref(),
        Some("Case NEXT2 stopped: it continues INC_UNSTAGED, which stopped (at load level 0.2251)")
    );

    let dir = std::env::temp_dir().join(format!(
        "osab_d1_acceptance_continues_stopped_{}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mut writer = RunWriter::create(&dir, &model).expect("create results folder");
    let run = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each acceptance_continues_stopped.json");
    writer.finish(&model, run).expect("finish results folder");

    let mut stored = Stored::open(&dir).expect("open results folder");
    let acc_store = store::acceptance(&mut stored).expect("folder acceptance");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        acc_mem, acc_store,
        "in-memory and folder acceptance must match"
    );
}

#[test]
fn d1_acceptance_cache_recomputes_when_rules_missing_and_reads_when_matching() {
    let json = include_str!("fixtures/d1/acceptance_continues_stopped.json");
    let model = Model::from_json(json).expect("valid acceptance_continues_stopped.json");

    let dir = std::env::temp_dir().join(format!(
        "osab_d1_acceptance_rules_cache_{}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mut writer = RunWriter::create(&dir, &model).expect("create results folder");
    let run = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each acceptance_continues_stopped.json");
    writer.finish(&model, run).expect("finish results folder");

    let mut stored = Stored::open(&dir).expect("open results folder");
    let first = store::acceptance(&mut stored).expect("initial folder acceptance");
    assert_eq!(find_case(&first.cases, "NEXT").status, CheckStatus::Stopped);

    // Strip "rules" and forge NEXT status as "ok"; reopening must derive again and report Stopped.
    let cache_path = dir.join("acceptance.json");
    let mut val: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cache_path).expect("read acceptance.json"))
            .expect("parse acceptance.json");
    val.as_object_mut()
        .expect("acceptance json object")
        .remove("rules");
    for case in val["cases"].as_array_mut().expect("cases array") {
        if case["case"] == "NEXT" {
            case["status"] = serde_json::Value::String("ok".to_string());
        }
    }
    std::fs::write(
        &cache_path,
        serde_json::to_string_pretty(&val).expect("serialize stale cache"),
    )
    .expect("write stale acceptance.json");

    let mut stored = Stored::open(&dir).expect("reopen results folder");
    let recomputed = store::acceptance(&mut stored).expect("recomputed folder acceptance");
    assert_eq!(
        find_case(&recomputed.cases, "NEXT").status,
        CheckStatus::Stopped
    );

    // With matching "rules" kept, the cache is read directly without re-deriving.
    let mut val: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&cache_path).expect("read rewritten acceptance.json"),
    )
    .expect("parse rewritten acceptance.json");
    assert!(
        val.get("rules").and_then(|r| r.as_u64()).is_some(),
        "rewritten acceptance.json must carry rules version"
    );
    for case in val["cases"].as_array_mut().expect("cases array") {
        if case["case"] == "NEXT" {
            case["message"] = serde_json::Value::String("kept".to_string());
        }
    }
    std::fs::write(
        &cache_path,
        serde_json::to_string_pretty(&val).expect("serialize tagged cache"),
    )
    .expect("write tagged acceptance.json");

    let mut stored = Stored::open(&dir).expect("reopen results folder for cache hit");
    let cached = store::acceptance(&mut stored).expect("cached folder acceptance");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        find_case(&cached.cases, "NEXT").message.as_deref(),
        Some("kept")
    );
}
