//! A Membrane floor's load transfer keeps its whole load: the trapezoidal loads on the beams and the shares at
//! the joints add up to the floor's area load, whatever the floor's local axis angle. A one-way floor at 90 or
//! 270 degrees has its plan axes turned by a cosine that is not exactly zero, so an edge drawn along x lies about
//! 1e-16 off it; the strip length at its corner then came out zero and one supported edge took only half its
//! share (real model 12: 167 such floors, 0.75 of their load each; live load -6.3 %).

use osab_solver::model::{FrameLoad, LoadDir};
use osab_solver::Model;
use serde_json::json;

/// One bay `lx` by `ly` at (`x0`, `y0`): four columns, four beams round it and a Membrane floor (one-way or two-way,
/// local axis angle `angle`) with an area load of -2 along Z.
fn bay(x0: f64, y0: f64, lx: f64, ly: f64, angle: f64, one_way: bool) -> Model {
    let c = [[x0, y0], [x0 + lx, y0], [x0 + lx, y0 + ly], [x0, y0 + ly]];
    let mut nodes = Vec::new();
    let mut frames = Vec::new();
    for (i, p) in c.iter().enumerate() {
        nodes.push(json!({"id": format!("b{i}"), "x": p[0], "y": p[1], "z": 0}));
        nodes.push(json!({"id": format!("t{i}"), "x": p[0], "y": p[1], "z": 3.5}));
        frames.push(json!({"id": format!("C{i}"), "type": "frame", "nodes": [format!("b{i}"), format!("t{i}")],
                           "material": "C", "section": "COL"}));
        frames.push(json!({"id": format!("B{i}"), "type": "frame",
                           "nodes": [format!("t{i}"), format!("t{}", (i + 1) % 4)],
                           "material": "C", "section": "BEAM"}));
    }
    serde_json::from_value(json!({
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 25000000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "COL", "A": 0.16, "I22": 0.0021333, "I33": 0.0021333, "J": 0.0036},
                     {"id": "BEAM", "A": 0.12, "I22": 0.0016, "I33": 0.0036, "J": 0.0028}],
        "area_sections": [{"id": "FLOOR", "type": "membrane", "one_way": one_way, "material": "C",
                           "thickness": 0.15}],
        "nodes": nodes, "frames": frames,
        "areas": [{"id": "F", "nodes": ["t0", "t1", "t2", "t3"], "section": "FLOOR", "angle": angle}],
        "supports": (0..4).map(|i| json!({"node": format!("b{i}"), "fix": "fixed"})).collect::<Vec<_>>(),
        "load_cases": [{"id": "L", "area_loads": [{"area": "F", "dir": "Z", "q": -2.0}]}]
    }))
    .unwrap()
}

/// The meshed model's vertical load of case L: joint loads, frame loads and area loads left on elements.
fn vertical_load(m: &Model) -> f64 {
    let at = |id: &osab_solver::model::Id| m.nodes.iter().find(|n| &n.id == id).unwrap();
    let length = |frame: &osab_solver::model::Id| {
        let f = m.frames.iter().find(|f| &f.id == frame).unwrap();
        let (a, b) = (at(&f.nodes[0]), at(&f.nodes[1]));
        ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
    };
    let c = m.load_cases.iter().find(|c| c.id.0 == "L").unwrap();
    let joints: f64 = c.node_loads.iter().map(|l| l.fz).sum();
    let frames: f64 = c
        .frame_loads
        .iter()
        .map(|l| match l {
            FrameLoad::Uniform {
                frame,
                dir: LoadDir::Z,
                w,
                from,
                to,
            } => w * (to.unwrap_or(length(frame)) - from.unwrap_or(0.0)),
            FrameLoad::Trapezoidal {
                frame,
                dir: LoadDir::Z,
                w1,
                w2,
                from,
                to,
            } => 0.5 * (w1 + w2) * (to.unwrap_or(length(frame)) - from.unwrap_or(0.0)),
            FrameLoad::Point {
                dir: LoadDir::Z, p, ..
            } => *p,
            _ => 0.0,
        })
        .sum();
    assert!(
        c.area_loads.iter().all(|l| l.dir != LoadDir::Z),
        "a Membrane floor's vertical load stays on its elements"
    );
    joints + frames
}

#[test]
fn a_membrane_floor_gives_its_whole_load_to_its_beams_at_every_local_axis_angle() {
    let mut off = Vec::new();
    let mut checked = 0;
    for one_way in [true, false] {
        for angle in [0.0, 30.0, 90.0, 180.0, 270.0, -90.0] {
            for (lx, ly) in [
                (8.5, 11.75),
                (5.25, 9.5),
                (6.0, 6.0),
                (10.25, 4.5),
                (3.75, 7.25),
            ] {
                for (x0, y0) in [(0.0, 0.0), (17.5, -6.25)] {
                    let m = osab_mesh::mesh(&bay(x0, y0, lx, ly, angle, one_way)).unwrap();
                    let (got, want) = (vertical_load(&m.model), -2.0 * lx * ly);
                    checked += 1;
                    if (got - want).abs() > 1e-9 * want.abs() {
                        off.push(format!(
                            "one-way {one_way}, angle {angle}, {lx} x {ly} at ({x0}, {y0}): {:.6} of the load",
                            got / want
                        ));
                    }
                }
            }
        }
    }
    assert_eq!(checked, 2 * 6 * 5 * 2);
    assert!(off.is_empty(), "load lost:\n{}", off.join("\n"));
}
