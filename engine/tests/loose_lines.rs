//! Walls and beams standing inside a floor and touching nothing else (gap 10 of the real-project gaps): their
//! line is joined to the rest of the floor's lines by its straight continuation, so the floor's mesh follows
//! it and shares its joints. Before, such a wall was not tied to the floor at all.

use std::collections::HashSet;

use osab_solver::Model;
use serde_json::{json, Value};

/// A 10 x 10 m floor at z = 3 on four columns, with walls (each a polyline at the floor, 3 m high, given by its
/// plan points), extra beams in the floor (plan segments), openings (plan polygons) and a floor mesh.
struct Floor {
    walls: Vec<Vec<[f64; 2]>>,
    beams: Vec<[[f64; 2]; 2]>,
    openings: Vec<Vec<[f64; 2]>>,
    mesh: &'static str,
    section: &'static str,
}

impl Default for Floor {
    fn default() -> Self {
        Floor {
            walls: Vec::new(),
            beams: Vec::new(),
            openings: Vec::new(),
            mesh: "general",
            section: "SLAB",
        }
    }
}

fn model(f: &Floor) -> Model {
    let mut nodes: Vec<Value> = Vec::new();
    let mut frames: Vec<Value> = Vec::new();
    let mut areas: Vec<Value> = Vec::new();
    let mut supports: Vec<Value> = Vec::new();
    let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    for (i, c) in corners.iter().enumerate() {
        nodes.push(json!({"id": format!("b{i}"), "x": c[0], "y": c[1], "z": 0}));
        nodes.push(json!({"id": format!("t{i}"), "x": c[0], "y": c[1], "z": 3}));
        frames.push(json!({"id": format!("C{i}"), "type": "frame", "nodes": [format!("b{i}"), format!("t{i}")],
                           "material": "C", "section": "COL"}));
        frames.push(json!({"id": format!("E{i}"), "type": "frame", "nodes": [format!("t{i}"), format!("t{}", (i + 1) % 4)],
                           "material": "C", "section": "BEAM"}));
        supports.push(json!({"node": format!("b{i}"), "fix": "fixed"}));
    }
    areas.push(json!({"id": "F", "nodes": ["t0", "t1", "t2", "t3"], "section": f.section}));
    let mut wall_loads: Vec<Value> = Vec::new();
    for (w, line) in f.walls.iter().enumerate() {
        for (k, p) in line.iter().enumerate() {
            nodes.push(json!({"id": format!("w{w}b{k}"), "x": p[0], "y": p[1], "z": 3}));
            nodes.push(json!({"id": format!("w{w}t{k}"), "x": p[0], "y": p[1], "z": 6}));
            wall_loads.push(json!({"node": format!("w{w}t{k}"), "fx": 2.0, "fz": -10.0}));
        }
        for k in 1..line.len() {
            areas.push(json!({"id": format!("W{w}_{k}"), "section": "WALL",
                "nodes": [format!("w{w}b{}", k - 1), format!("w{w}b{k}"), format!("w{w}t{k}"), format!("w{w}t{}", k - 1)]}));
        }
    }
    for (b, s) in f.beams.iter().enumerate() {
        for (k, p) in s.iter().enumerate() {
            nodes.push(json!({"id": format!("x{b}_{k}"), "x": p[0], "y": p[1], "z": 3}));
        }
        frames.push(json!({"id": format!("X{b}"), "type": "frame", "nodes": [format!("x{b}_0"), format!("x{b}_1")],
                           "material": "C", "section": "BEAM"}));
    }
    for (o, poly) in f.openings.iter().enumerate() {
        let ids: Vec<String> = (0..poly.len()).map(|k| format!("o{o}_{k}")).collect();
        for (id, p) in ids.iter().zip(poly) {
            nodes.push(json!({"id": id, "x": p[0], "y": p[1], "z": 3}));
        }
        areas.push(json!({"id": format!("O{o}"), "nodes": ids, "opening": true}));
    }
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "COL", "A": 0.16, "I22": 0.0021, "I33": 0.0021, "J": 0.0036},
                     {"id": "BEAM", "A": 0.12, "I22": 0.0009, "I33": 0.0036, "J": 0.002}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2},
                          {"id": "DECK", "type": "membrane", "material": "C", "thickness": 0.15},
                          {"id": "WALL", "type": "shell-thin", "material": "C", "thickness": 0.25}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "mesh": {"floor": f.mesh, "floor_size": 2.0, "wall_size": 0.5},
        "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -5}], "node_loads": wall_loads}]
    }))
    .unwrap()
}

/// The floor's joints (its elements' corners, and joints tied to an edge of one of its elements), and every
/// analysis joint at the floor's height that a wall element uses.
fn floor_and_wall_joints(m: &osab_mesh::Meshed) -> (HashSet<String>, HashSet<String>) {
    let z: std::collections::HashMap<&str, f64> = m
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), n.z))
        .collect();
    let mut floor = HashSet::new();
    let mut wall = HashSet::new();
    for a in &m.model.areas {
        let parent = m.parent[&a.id].0.as_str();
        for n in &a.nodes {
            if parent == "F" {
                floor.insert(n.0.clone());
            } else if parent.starts_with('W') && (z[n.0.as_str()] - 3.0).abs() < 1e-9 {
                wall.insert(n.0.clone());
            }
        }
    }
    for e in &m.model.edge_constraints {
        if m.parent.get(&e.area).is_some_and(|p| p.0 == "F") {
            floor.insert(e.node.0.clone());
        }
    }
    (floor, wall)
}

/// Meshes and runs the model: every wall joint at the floor is a floor joint, nothing is unstable, the
/// reactions carry the floor's and the walls' loads, and no element edge is under 1 mm.
fn check(f: &Floor, floor_area: f64) -> osab_mesh::Meshed {
    let model = model(f);
    let m = osab_mesh::mesh(&model).expect("meshes");
    let (floor, wall) = floor_and_wall_joints(&m);
    assert!(!wall.is_empty());
    // Wall joints over an opening have no floor to meet.
    let xy: std::collections::HashMap<&str, [f64; 2]> = m
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y]))
        .collect();
    let over_opening = |j: &str| {
        let p = xy[j];
        f.openings.iter().any(|o| {
            let (x0, x1) = o
                .iter()
                .fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[0]), a.1.max(q[0])));
            let (y0, y1) = o
                .iter()
                .fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[1]), a.1.max(q[1])));
            x0 < p[0] && p[0] < x1 && y0 < p[1] && p[1] < y1
        })
    };
    let apart: Vec<&String> = wall
        .iter()
        .filter(|j| !floor.contains(*j) && !over_opening(j))
        .collect();
    assert!(apart.is_empty(), "wall joints not in the floor: {apart:?}");
    assert!(
        !m.notes.iter().any(|n| n.contains("could not be joined")),
        "{:?}",
        m.notes
    );
    let at: std::collections::HashMap<&str, [f64; 3]> = m
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y, n.z]))
        .collect();
    for a in &m.model.areas {
        let p: Vec<[f64; 3]> = a.nodes.iter().map(|n| at[n.0.as_str()]).collect();
        for k in 0..p.len() {
            let q = p[(k + 1) % p.len()];
            let d =
                ((p[k][0] - q[0]).powi(2) + (p[k][1] - q[1]).powi(2) + (p[k][2] - q[2]).powi(2))
                    .sqrt();
            assert!(d >= 1e-3, "{}: edge {d}", a.id.0);
        }
    }
    let r = osab_engine::run(&model).expect("runs");
    assert!(r.instabilities.is_empty(), "{:?}", r.instabilities);
    let tops: usize = f.walls.iter().map(|w| w.len()).sum();
    let want = 5.0 * floor_area + 10.0 * tops as f64;
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!((fz - want).abs() < 1e-6 * want, "{fz} vs {want}");
    m
}

#[test]
fn a_wall_strip_inside_a_floor_is_tied_to_it() {
    check(
        &Floor {
            walls: vec![vec![[4.0, 5.0], [5.0, 5.0]]],
            ..Floor::default()
        },
        100.0,
    );
}

#[test]
fn a_wall_inside_a_rectangular_floor_mesh_along_x_and_turned() {
    let m = check(
        &Floor {
            walls: vec![vec![[4.3, 5.3], [5.3, 5.3]]],
            mesh: "rectangular",
            ..Floor::default()
        },
        100.0,
    );
    // Along X: every floor element is still a rectangle (four corners, right angles).
    let at: std::collections::HashMap<&str, [f64; 2]> = m
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y]))
        .collect();
    for a in m.model.areas.iter().filter(|a| m.parent[&a.id].0 == "F") {
        let p: Vec<[f64; 2]> = a.nodes.iter().map(|n| at[n.0.as_str()]).collect();
        assert_eq!(p.len(), 4, "{}", a.id.0);
        for k in 0..4 {
            let (u, v) = (
                [p[(k + 1) % 4][0] - p[k][0], p[(k + 1) % 4][1] - p[k][1]],
                [
                    p[(k + 2) % 4][0] - p[(k + 1) % 4][0],
                    p[(k + 2) % 4][1] - p[(k + 1) % 4][1],
                ],
            );
            assert!(
                (u[0] * v[0] + u[1] * v[1]).abs() < 1e-9,
                "{}: not a rectangle",
                a.id.0
            );
        }
    }
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    check(
        &Floor {
            walls: vec![vec![[4.3, 5.3], [4.3 + c, 5.3 + s]]],
            mesh: "rectangular",
            ..Floor::default()
        },
        100.0,
    );
}

#[test]
fn a_t_of_walls_and_an_l_of_a_wall_and_a_beam_are_tied() {
    check(
        &Floor {
            walls: vec![
                vec![[3.0, 6.0], [5.0, 6.0]],
                vec![[4.0, 6.0], [4.0, 4.5]],
                vec![[6.5, 3.0], [6.5, 4.5]],
            ],
            beams: vec![[[6.5, 4.5], [8.0, 4.5]]],
            ..Floor::default()
        },
        100.0,
    );
}

#[test]
fn a_wall_through_an_opening_is_tied_on_both_sides() {
    let m = check(
        &Floor {
            walls: vec![vec![[3.0, 5.0], [7.0, 5.0]]],
            openings: vec![vec![[4.5, 4.0], [5.5, 4.0], [5.5, 6.0], [4.5, 6.0]]],
            ..Floor::default()
        },
        98.0,
    );
    // No floor element inside the opening.
    let at: std::collections::HashMap<&str, [f64; 2]> = m
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y]))
        .collect();
    for a in m.model.areas.iter().filter(|a| m.parent[&a.id].0 == "F") {
        let p: Vec<[f64; 2]> = a.nodes.iter().map(|n| at[n.0.as_str()]).collect();
        let c = [
            p.iter().map(|q| q[0]).sum::<f64>() / p.len() as f64,
            p.iter().map(|q| q[1]).sum::<f64>() / p.len() as f64,
        ];
        assert!(
            !(4.5 < c[0] && c[0] < 5.5 && 4.0 < c[1] && c[1] < 6.0),
            "{} in the opening",
            a.id.0
        );
    }
}

#[test]
fn a_deck_with_a_loose_beam_and_wall_loads_them() {
    let f = Floor {
        walls: vec![vec![[3.0, 3.0], [3.0, 5.0]]],
        beams: vec![[[6.0, 4.0], [6.0, 7.0]]],
        section: "DECK",
        ..Floor::default()
    };
    let m = osab_mesh::mesh(&model(&f)).expect("meshes");
    let (floor, wall) = floor_and_wall_joints(&m);
    assert!(wall.iter().all(|j| floor.contains(j)), "{wall:?}");
    // The loose beam is a panel edge: its two ends are panel corners.
    assert!(
        floor.contains("x0_0") && floor.contains("x0_1"),
        "{floor:?}"
    );
    let r = osab_engine::run(&model(&f)).expect("runs");
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!((fz - (500.0 + 20.0)).abs() < 1e-6 * 520.0, "{fz}");
}
