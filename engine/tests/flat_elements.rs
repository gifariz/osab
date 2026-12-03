//! A mesh element whose corners lie in one line has no area (the real model 03: a triangle of three mesh points on
//! one slanted floor edge, where a neighbouring floor's mesh point lies on it). The analysis refused the model
//! ("its corners are in one line"); such an element is left out with a note, and the joint on its line is tied
//! to the edge of the element beside it. Here a stored mesh holds one: a 2 x 2 m floor of two triangles and a
//! flat triangle on its bottom edge through the edge's midpoint.

use osab_solver::Model;
use serde_json::json;

fn floor(flat: bool) -> Model {
    let mut elements = vec![json!([0, 2, 3]), json!([0, 3, 4])];
    if flat {
        elements.push(json!([0, 1, 2]));
    }
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 2}, {"id": "3", "x": 2, "y": 2}, {"id": "4", "y": 2}],
        "areas": [{"id": "F", "nodes": ["1", "2", "3", "4"], "section": "S", "user_mesh": {
            "joints": [[0, 0, 0], [1, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0]],
            "elements": elements}}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"},
                     {"node": "3", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
        "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -10}]}]
    }))
    .unwrap()
}

#[test]
fn an_element_with_its_corners_in_one_line_is_left_out_with_a_note() {
    let m = osab_mesh::mesh(&floor(true)).expect("meshes");
    assert!(
        m.notes.iter().any(|n| n
            .starts_with("Mesh elements with their corners in one line left out")
            && n.ends_with(": 1")),
        "{:?}",
        m.notes
    );
    assert_eq!(m.model.areas.len(), 2);
    let (a, b) = (
        osab_engine::run(&floor(true)).expect("runs"),
        osab_engine::run(&floor(false)).expect("runs"),
    );
    let (ra, rb) = (
        a.cases[0].base_reaction.unwrap(),
        b.cases[0].base_reaction.unwrap(),
    );
    assert!((ra[2] - 40.0).abs() < 1e-9, "{ra:?}");
    for (x, y) in ra.iter().zip(rb) {
        assert!((x - y).abs() <= 1e-9, "{ra:?} {rb:?}");
    }
}
