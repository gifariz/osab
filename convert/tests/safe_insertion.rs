//! SAFE export of insertion points (b62): frames keep their cardinal point, mirrors and joint offsets, floors
//! their cardinal point; the stiffness transform is not written (the program's analysis keeps the stiffness at
//! the axis or mid-plane, measured 2026-11-22) and the report counts every member and floor that had it. The
//! text reads back to the insertion points of the benchmark as the export prepares it.

mod common;

use std::collections::BTreeMap;

use common::repo;
use osab_convert::{import, safe, ExportOptions, ImportOptions};
use osab_solver::Model;
use serde_json::{json, Value};

fn r(v: f64) -> f64 {
    if v == 0.0 {
        return 0.0;
    }
    let p = 10f64.powi(8 - v.abs().log10().floor() as i32);
    (v * p).round() / p
}

/// Each frame's and area's insertion point, keyed by its joints' positions.
fn insertions(m: &Model) -> Value {
    let pos: BTreeMap<&str, [f64; 3]> = m
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [r(n.x), r(n.y), r(n.z)]))
        .collect();
    let key = |nodes: &[osab_solver::Id]| {
        let mut e: Vec<[f64; 3]> = nodes.iter().map(|n| pos[n.0.as_str()]).collect();
        e.sort_by(|a, b| a.partial_cmp(b).unwrap());
        json!(e).to_string()
    };
    let frames: BTreeMap<String, Value> = m
        .frames
        .iter()
        .filter(|f| f.insertion.is_some())
        .map(|f| (key(&f.nodes), serde_json::to_value(f.insertion).unwrap()))
        .collect();
    let areas: BTreeMap<String, Value> = m
        .areas
        .iter()
        .filter(|a| a.insertion.is_some())
        .map(|a| (key(&a.nodes), serde_json::to_value(a.insertion).unwrap()))
        .collect();
    json!({ "frames": frames, "areas": areas })
}

#[test]
fn insertion_points_are_written_without_the_stiffness_transform_and_read_back() {
    let model: Model = serde_json::from_str(
        &std::fs::read_to_string(
            repo()
                .join("tests")
                .join("benchmarks")
                .join("b62_insertion_points")
                .join("model.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let transformed = model
        .frames
        .iter()
        .filter(|f| f.insertion.as_ref().is_some_and(|i| i.transform))
        .count()
        + model
            .areas
            .iter()
            .filter(|a| a.insertion.as_ref().is_some_and(|i| i.transform))
            .count();
    assert!(
        transformed > 0,
        "b62 has members and floors with the transform"
    );

    let opts = ExportOptions::default();
    let (text, report) = safe::export::export(&model, &opts);
    let entry = report
        .not_written
        .iter()
        .find(|w| w.what == "insertion transform (frames and areas)")
        .unwrap_or_else(|| panic!("no not-written entry for the transform: {}", report.text()));
    assert_eq!(entry.count, transformed);
    assert!(text.contains("FRAME ASSIGNMENTS - INSERTION POINT"));
    assert!(text.contains("AREA ASSIGNMENTS - INSERTION POINT"));
    assert!(text.contains("8 (Top Center)"));

    let (prepared, _) = safe::export::prepared(&model, &opts);
    let back = import(&text, &ImportOptions::default()).expect("the export reads back");
    assert!(back.report.unknown.is_empty(), "{}", back.report.text());
    let (a, b) = (insertions(&prepared), insertions(&back.model));
    assert!(!a["frames"].as_object().unwrap().is_empty());
    assert!(!a["areas"].as_object().unwrap().is_empty());
    assert_eq!(a, b, "\n prepared:  {a}\n read back: {b}");
}
