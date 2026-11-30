//! What the slab program does with walls otherwise than OSAB, named in the report of a SAFE text read or written
//! (measured 2026-11-25 by the program's own analysis tables; docs/SOURCES.md): a Membrane floor's share on a
//! wall's top edge goes to the edge's two end joints (B39, B56), and a wall's height is cut into the nearest whole
//! number of rows of the mesh size where OSAB rounds up (B34, B56: 3 m at 1.25 m gives 2 rows, not 3; B39: 3.5 m
//! gives 3 in both).

mod common;

use common::repo;
use osab_convert::{import, safe, ImportOptions};
use osab_solver::Model;

fn bench(name: &str) -> Model {
    serde_json::from_str(
        &std::fs::read_to_string(
            repo()
                .join("tests/benchmarks")
                .join(name)
                .join("model.json"),
        )
        .unwrap(),
    )
    .unwrap()
}

/// The wall notes of the export and of its text read back.
fn notes(name: &str) -> (Vec<String>, Vec<String>) {
    let (text, report) = safe::export::export(&bench(name), &Default::default());
    let back = import(&text, &ImportOptions::default()).unwrap();
    let pick = |n: &[String]| -> Vec<String> {
        n.iter()
            .filter(|x| x.starts_with("walls "))
            .cloned()
            .collect()
    };
    (pick(&report.notes), pick(&back.report.notes))
}

#[test]
fn walls_under_a_membrane_floor_are_named() {
    let (out, back) = notes("b39_membrane_floor");
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].starts_with("walls under a Membrane floor's edge (W1)"),
        "{}",
        out[0]
    );
    assert_eq!(back.len(), 1, "{back:?}");
    let (out, _) = notes("b56_one_way_floors");
    assert!(out.iter().any(
        |n| n.starts_with("walls under a Membrane floor's edge (WW1, WW3, VW1, VW3, SW1, SW3)")
    ));
}

#[test]
fn walls_meshed_into_other_rows_are_named() {
    let (out, back) = notes("b34_wall_core_floors");
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].ends_with("W1x (3 rows, that program 2), W1y (3 rows, that program 2), W2x (3 rows, that program 2), W2y (3 rows, that program 2)"), "{}", out[0]);
    assert_eq!(back.len(), 1, "{back:?}");
    // B39's wall: 3.5 m at 1.25 m is 3 rows both ways.
    let (out, _) = notes("b39_membrane_floor");
    assert!(!out.iter().any(|n| n.contains("rows")), "{out:?}");
}

#[test]
fn a_floor_without_walls_gets_no_note() {
    let (out, back) = notes("b24_slab_on_columns");
    assert!(out.is_empty() && back.is_empty());
}
