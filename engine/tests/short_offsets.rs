//! End offsets longer than a frame (real-project gap: a short beam between two wide columns, whose
//! automatic offsets reach the column faces): the mesh step shortens both in proportion to fit the frame,
//! lists the frame in a note, and the model runs instead of being refused.

use osab_solver::model::{EndOffsets, OutputStations};
use osab_solver::Model;
use serde_json::json;

#[test]
fn offsets_longer_than_a_short_beam_are_shortened_with_a_note() {
    // Two 0.8 m wide columns 0.5 m apart (centre to centre): the beam's automatic offsets are 0.4 at
    // each end, 0.8 in all.
    let model = Model::from_json(
        &json!({
            "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
            "sections": [
                {"id": "COL", "A": 0.64, "I22": 0.034, "I33": 0.034, "J": 0.058, "depth": 0.8, "width": 0.8},
                {"id": "BM", "A": 0.12, "I22": 0.0009, "I33": 0.0036, "J": 0.002, "depth": 0.4, "width": 0.3}],
            "nodes": [{"id": "1"}, {"id": "2", "z": 3}, {"id": "3", "x": 0.5}, {"id": "4", "x": 0.5, "z": 3}],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "COL"},
                {"id": "C2", "type": "frame", "nodes": ["3", "4"], "material": "C", "section": "COL"},
                {"id": "B", "type": "frame", "nodes": ["2", "4"], "material": "C", "section": "BM", "end_offsets": "auto"}],
            "supports": [{"node": "1", "fix": "fixed"}, {"node": "3", "fix": "fixed"}],
            "load_cases": [{"id": "L", "node_loads": [{"node": "2", "fx": 10}]}],
        })
        .to_string(),
    )
    .unwrap();
    let m = osab_mesh::mesh(&model).unwrap();
    let beam = m.model.frames.iter().find(|f| f.id.0 == "B").unwrap();
    match beam.end_offsets {
        Some(EndOffsets::Lengths { i, j }) => {
            assert!(
                (i + j - 0.5).abs() < 1e-12 && (i - j).abs() < 1e-12,
                "{i} {j}"
            );
        }
        ref other => panic!("{other:?}"),
    }
    assert!(
        m.notes
            .iter()
            .any(|n| n.starts_with("End offsets longer than the frame") && n.ends_with(": B")),
        "{:?}",
        m.notes
    );
    osab_engine::run(&model).expect("the model runs");
}

/// The output stations of a frame object reach every piece the mesh step cuts it into, and the
/// object's end offsets go to the pieces they cover: a 3 m beam cut at joints at 0.5 and 2 m with an offset of
/// 0.8 m at end i (longer than the first piece) and 0.2 m at end j.
#[test]
fn output_stations_and_offsets_reach_the_pieces() {
    let model = Model::from_json(
        &json!({
            "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
            "sections": [{"id": "BM", "A": 0.12, "I22": 0.0009, "I33": 0.0036, "J": 0.002, "depth": 0.4, "width": 0.3}],
            "nodes": [{"id": "1"}, {"id": "2", "x": 3}, {"id": "a", "x": 0.5}, {"id": "b", "x": 2}],
            "frames": [
                {"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "BM",
                 "end_offsets": {"i": 0.8, "j": 0.2}, "output_stations": {"max_spacing": 0.25}}],
            "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"},
                         {"node": "a", "fix": "fixed"}, {"node": "b", "fix": "fixed"}],
            "load_cases": [{"id": "L", "node_loads": [{"node": "a", "fz": -10}]}],
        })
        .to_string(),
    )
    .unwrap();
    let m = osab_mesh::mesh(&model).unwrap();
    let pieces: Vec<_> = m
        .model
        .frames
        .iter()
        .filter(|f| f.object.as_ref().is_some_and(|o| o.0 == "B"))
        .collect();
    assert_eq!(pieces.len(), 3);
    let offsets: Vec<[f64; 2]> = pieces
        .iter()
        .map(|f| match f.end_offsets {
            Some(EndOffsets::Lengths { i, j }) => [i, j],
            _ => [0.0, 0.0],
        })
        .collect();
    let want = [[0.5, 0.0], [0.3, 0.0], [0.0, 0.2]];
    for (got, want) in offsets.iter().zip(want) {
        assert!(
            (got[0] - want[0]).abs() < 1e-9 && (got[1] - want[1]).abs() < 1e-9,
            "{offsets:?}"
        );
    }
    assert!(pieces
        .iter()
        .all(|f| f.output_stations == Some(OutputStations::MaxSpacing(0.25))));
}
