//! A wall in one piece that passes through a floor is not connected to it: the mesh step says so, names both, and changes
//! nothing. A wall divided at the floor, a floor that ends at the wall, an opening around the wall or a beam along the
//! crossing get no warning.

use osab_solver::Model;
use serde_json::{json, Value};

type P = [f64; 3];

#[derive(Default)]
struct Drawing {
    nodes: Vec<Value>,
    at: Vec<P>,
    areas: Vec<Value>,
    frames: Vec<Value>,
}

impl Drawing {
    fn joint(&mut self, p: P) -> String {
        let k = self.at.iter().position(|q| *q == p).unwrap_or_else(|| {
            self.at.push(p);
            self.at.len() - 1
        });
        if k == self.nodes.len() {
            self.nodes
                .push(json!({"id": format!("j{k}"), "x": p[0], "y": p[1], "z": p[2]}));
        }
        format!("j{k}")
    }
    fn area(&mut self, id: &str, pts: &[P], extra: Value) {
        let ids: Vec<String> = pts.iter().map(|p| self.joint(*p)).collect();
        let mut a = json!({"id": id, "nodes": ids});
        // A mesh of "auto" is the model's own: nothing is written.
        for (k, v) in extra.as_object().unwrap() {
            if v != "auto" {
                a[k] = v.clone();
            }
        }
        self.areas.push(a);
    }
    /// A floor of 8 x `depth` at level `z`.
    fn floor(&mut self, id: &str, z: f64, depth: f64, mesh: &str) {
        let c = [[0., 0., z], [8., 0., z], [8., depth, z], [0., depth, z]];
        self.area(id, &c, json!({"section": "S", "mesh": mesh}));
    }
    /// A wall along y = 3 from x = 2 to 6.
    fn wall(&mut self, id: &str, z: [f64; 2], mesh: &str) {
        let c = [
            [2., 3., z[0]],
            [6., 3., z[0]],
            [6., 3., z[1]],
            [2., 3., z[1]],
        ];
        self.area(id, &c, json!({"section": "S", "mesh": mesh}));
    }
    fn beam(&mut self, id: &str, a: P, b: P) {
        let ends = [self.joint(a), self.joint(b)];
        self.frames.push(
            json!({"id": id, "type": "frame", "nodes": ends, "material": "C", "section": "B"}),
        );
    }
    fn model(&self) -> Model {
        let supports: Vec<Value> = (self.at.iter().enumerate())
            .filter(|(_, p)| p[2] == 0.0)
            .map(|(k, _)| json!({"node": format!("j{k}"), "fix": "fixed"}))
            .collect();
        serde_json::from_value(json!({
            "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
            "sections": [{"id": "B", "shape": {"type": "rectangle", "depth": 0.5, "width": 0.3}}],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
            "stories": [{"id": "Base", "z": 0}, {"id": "Story1", "z": 3}, {"id": "Story2", "z": 6}],
            "nodes": self.nodes, "areas": self.areas, "frames": self.frames, "supports": supports,
            "load_cases": [{"id": "Q", "area_loads": [{"area": "F1", "dir": "Z", "q": -10.0}]}]
        }))
        .unwrap()
    }
    fn warning(&self) -> Option<String> {
        let meshed = osab_mesh::mesh(&self.model()).unwrap();
        let mut found =
            (meshed.notes.into_iter()).filter(|n| n.contains("pass through each other"));
        let first = found.next();
        assert!(found.next().is_none(), "one note for all of them");
        first
    }
}

#[test]
fn a_wall_through_a_floor_is_named_meshed_or_not() {
    for floor in ["auto", "none"] {
        for wall in ["auto", "none"] {
            let mut d = Drawing::default();
            d.floor("F1", 3.0, 6.0, floor);
            d.wall("W1", [0.0, 6.0], wall);
            let note = d.warning().expect("a warning");
            assert!(note.starts_with("Warning: "), "{note}");
            assert!(
                note.contains(": wall W1 through floor F1 at Story1. "),
                "{note}"
            );
        }
    }
}

#[test]
fn single_joints_on_the_crossing_do_not_connect_it() {
    // At the wall's two edges, and a column's end in the middle.
    let mut d = Drawing::default();
    d.floor("F1", 3.0, 6.0, "auto");
    d.wall("W1", [0.0, 6.0], "auto");
    d.joint([2.0, 3.0, 3.0]);
    d.joint([6.0, 3.0, 3.0]);
    d.beam("C1", [4.0, 3.0, 0.0], [4.0, 3.0, 3.0]);
    assert!(d.warning().is_some());
}

#[test]
fn connected_walls_and_floors_get_no_warning() {
    let mut divided = Drawing::default();
    divided.floor("F1", 3.0, 6.0, "auto");
    divided.wall("W1", [0.0, 3.0], "auto");
    divided.wall("W2", [3.0, 6.0], "auto");
    let mut ends = Drawing::default();
    ends.floor("F1", 3.0, 3.0, "auto");
    ends.wall("W1", [0.0, 6.0], "auto");
    let mut unmeshed = Drawing::default();
    unmeshed.floor("F1", 3.0, 3.0, "none");
    unmeshed.wall("W1", [0.0, 6.0], "auto");
    let mut beam = Drawing::default();
    beam.floor("F1", 3.0, 6.0, "auto");
    beam.wall("W1", [0.0, 6.0], "auto");
    beam.beam("B1", [2.0, 3.0, 3.0], [6.0, 3.0, 3.0]);
    let mut around = Drawing::default();
    around.floor("F1", 3.0, 6.0, "auto");
    around.wall("W1", [0.0, 6.0], "auto");
    let hole = [[1., 2., 3.], [7., 2., 3.], [7., 4., 3.], [1., 4., 3.]];
    around.area("O1", &hole, json!({"opening": true}));
    for (name, d) in [
        ("divided at the floor", divided),
        ("the floor ends at the wall", ends),
        ("an unmeshed floor ends at the wall", unmeshed),
        ("a beam along the crossing", beam),
        ("an opening around the wall", around),
    ] {
        assert_eq!(d.warning(), None, "{name}");
    }
}

#[test]
fn ten_are_named_and_the_rest_counted() {
    let mut d = Drawing::default();
    for k in 1..=12 {
        d.floor(&format!("F{k}"), 3.0 * f64::from(k), 6.0, "auto");
    }
    d.wall("W1", [0.0, 39.0], "auto");
    let note = d.warning().expect("a warning");
    assert_eq!(note.matches("wall W1 through floor").count(), 10, "{note}");
    assert!(note.contains(" and 2 more. "), "{note}");
}

#[test]
fn a_wall_through_a_wall_is_named_too() {
    // Elements of different sizes on both, so that no joints of the two happen to meet.
    let mut d = Drawing::default();
    d.floor("F1", 3.0, 6.0, "auto");
    d.wall("W1", [0.0, 3.0], "none");
    let c = [[4., 1., 0.], [4., 5., 0.], [4., 5., 3.], [4., 1., 3.]];
    d.area("V1", &c, json!({"section": "S", "mesh": "none"}));
    let note = d.warning().expect("a warning");
    assert!(note.contains(": area W1 through area V1. "), "{note}");
}
