//! Nonlinear static `tolerance` and `iterations` on text export: stripped in `prepared` with one
//! `not_written` row each (for both ETABS and SAFE text), so exported models round-trip cleanly
//! against `prepared`.

use osab_convert::etabs::export::{export as export_etabs, prepared as prepared_etabs};
use osab_convert::etabs::import::import as import_etabs;
use osab_convert::safe::export::{export as export_safe, prepared as prepared_safe};
use osab_convert::safe::import::import as import_safe;
use osab_convert::text::keyword::parse as parse_etabs;
use osab_convert::text::table::parse as parse_safe;
use osab_convert::ExportOptions;
use osab_solver::model::Model;

fn static_nl_model() -> Model {
    serde_json::from_str(
        r#"{
  "version": 5,
  "units": { "length": "m", "force": "kN" },
  "stories": [{ "id": "Base", "z": 0.0 }, { "id": "L1", "z": 3.0 }],
  "materials": [{ "id": "C30", "E": 30000000.0, "nu": 0.2, "weight": 0.0 }],
  "sections": [{ "id": "C1", "A": 0.16, "I22": 0.002133, "I33": 0.002133, "As2": 0.133, "As3": 0.133, "J": 0.0036 }],
  "nodes": [
    { "id": "N1", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "N2", "x": 0.0, "y": 0.0, "z": 3.0 }
  ],
  "supports": [{ "node": "N1", "fix": "fixed" }],
  "frames": [{ "id": "F1", "type": "frame", "nodes": ["N1", "N2"], "material": "C30", "section": "C1" }],
  "load_patterns": [{
    "id": "DEAD",
    "type": "dead",
    "self_weight": 0.0,
    "node_loads": [{ "node": "N2", "fz": -100.0 }]
  }],
  "load_cases": [{
    "id": "NL_GRAV",
    "loads": [{ "pattern": "DEAD", "scale": 1.0 }],
    "nonlinear": {
      "geometry": "p-delta",
      "tolerance": 1e-6,
      "iterations": { "newton": 60, "constant": 15 }
    }
  }]
}"#,
    )
    .expect("parse model")
}

#[test]
fn etabs_export_strips_static_tolerance_and_iterations_with_not_written_rows() {
    let m = static_nl_model();
    let opts = ExportOptions::default();
    let (prep, _, _) = prepared_etabs(&m, &opts);
    let (text, report) = export_etabs(&m, &opts);

    let nw_tol = report
        .not_written
        .iter()
        .find(|w| w.what == "load_cases[].nonlinear.tolerance")
        .expect("tolerance not_written row");
    assert_eq!(nw_tol.count, 1);

    let nw_it = report
        .not_written
        .iter()
        .find(|w| w.what == "load_cases[].nonlinear.iterations")
        .expect("iterations not_written row");
    assert_eq!(nw_it.count, 1);

    let prep_nl = prep.load_cases[0]
        .nonlinear
        .as_ref()
        .expect("prepared nonlinear");
    assert!(prep_nl.tolerance.is_none());
    assert!(prep_nl.iterations.is_none());

    let doc = parse_etabs(&text);
    let (reimported, _) = import_etabs(&doc).expect("reimport e2k");
    let re_nl = reimported.load_cases[0]
        .nonlinear
        .as_ref()
        .expect("reimported nonlinear");
    assert!(re_nl.tolerance.is_none());
    assert!(re_nl.iterations.is_none());
}

#[test]
fn safe_export_strips_static_tolerance_and_iterations_with_not_written_rows() {
    let m = static_nl_model();
    let opts = ExportOptions::default();
    let (prep, _) = prepared_safe(&m, &opts);
    let (text, report) = export_safe(&m, &opts);

    let nw_tol = report
        .not_written
        .iter()
        .find(|w| w.what == "load_cases[].nonlinear.tolerance")
        .expect("SAFE tolerance not_written row");
    assert_eq!(nw_tol.count, 1);

    let nw_it = report
        .not_written
        .iter()
        .find(|w| w.what == "load_cases[].nonlinear.iterations")
        .expect("SAFE iterations not_written row");
    assert_eq!(nw_it.count, 1);

    let prep_nl = prep.load_cases[0]
        .nonlinear
        .as_ref()
        .expect("prepared nonlinear");
    assert!(prep_nl.tolerance.is_none());
    assert!(prep_nl.iterations.is_none());

    let doc = parse_safe(&text);
    let (reimported, _) = import_safe(&doc).expect("reimport f2k");
    let re_nl = reimported.load_cases[0]
        .nonlinear
        .as_ref()
        .expect("reimported nonlinear");
    assert!(re_nl.tolerance.is_none());
    assert!(re_nl.iterations.is_none());
}

/// A case with large displacements is written as one in both texts, never as a first-order case.
#[test]
fn large_displacements_are_written() {
    let mut m = static_nl_model();
    let nonlinear = m.load_cases[0].nonlinear.as_mut().unwrap();
    nonlinear.geometry = osab_solver::model::Geometry::Large;
    let etabs = osab_convert::export(&m, osab_convert::Format::Etabs, &ExportOptions::default());
    let text = etabs.unwrap().text;
    assert!(
        text.contains(r#"LOADCASE  "NL_GRAV"  NLGEOMTYPE  "LargeDispl""#),
        "{text}"
    );
    let safe = osab_convert::export(&m, osab_convert::Format::Safe, &ExportOptions::default());
    let text = safe.unwrap().text;
    assert!(
        text.contains(r#""Geometric Nonlinearity"="P-Delta plus Large Displacements""#),
        "{text}"
    );
}
