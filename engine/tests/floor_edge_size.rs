//! The General floor mesh keeps to the set maximum size: no element edge is longer than 1.1 times it, on an
//! irregular floor with skew edges and an opening (B36's floor, at 1 m, 0.5 m and 0.03125 m) and on slabs
//! with a drop panel off the lattice (square, and turned 30 degrees). B36's floor converges evenly as the
//! size is halved.

use std::collections::HashMap;

use osab_solver::Model;
use serde_json::{json, Value};

type P = [f64; 2];

/// Element corners (x, y) of the meshed model, openings left out.
fn elements(m: &Model) -> Vec<Vec<P>> {
    corners(&osab_mesh::mesh(m).unwrap())
}

fn corners(r: &osab_mesh::Meshed) -> Vec<Vec<P>> {
    let at: HashMap<&str, P> = r
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y]))
        .collect();
    r.model
        .areas
        .iter()
        .map(|a| a.nodes.iter().map(|n| at[n.0.as_str()]).collect())
        .collect()
}

fn dist(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Longest element edge over the size.
fn longest(e: &[Vec<P>], size: f64) -> f64 {
    e.iter()
        .flat_map(|p| (0..p.len()).map(move |k| dist(p[k], p[(k + 1) % p.len()])))
        .fold(0.0, f64::max)
        / size
}

/// Smallest corner angle (degrees), largest side over smallest side, and the share of elements with a corner
/// outside 45-135 degrees.
fn quality(e: &[Vec<P>]) -> (f64, f64, f64) {
    let (mut lo, mut asp, mut poor) = (180.0f64, 0.0f64, 0usize);
    for p in e {
        let n = p.len();
        let angles: Vec<f64> = (0..n)
            .map(|k| {
                let (a, b, c) = (p[(k + n - 1) % n], p[k], p[(k + 1) % n]);
                let (u, v) = ([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]]);
                (u[0] * v[1] - u[1] * v[0])
                    .abs()
                    .atan2(u[0] * v[0] + u[1] * v[1])
                    .to_degrees()
            })
            .collect();
        lo = angles.iter().cloned().fold(lo, f64::min);
        poor += angles.iter().any(|&a| !(45.0..=135.0).contains(&a)) as usize;
        let sides: Vec<f64> = (0..n).map(|k| dist(p[k], p[(k + 1) % n])).collect();
        asp = asp.max(
            sides.iter().cloned().fold(0.0, f64::max)
                / sides.iter().cloned().fold(f64::MAX, f64::min),
        );
    }
    (lo, asp, poor as f64 / e.len() as f64)
}

fn b36(size: f64) -> Model {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/benchmarks/b36_irregular_floor/model.json"
    );
    let mut m: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    m["mesh"]["floor_size"] = json!(size);
    serde_json::from_value(m).unwrap()
}

#[test]
fn no_element_edge_over_1_1_times_the_size_on_an_irregular_floor() {
    for size in [1.0, 0.5] {
        let e = elements(&b36(size));
        let l = longest(&e, size);
        println!(
            "size {size}: {} elements, longest edge {l:.3} x the size",
            e.len()
        );
        assert!(l <= 1.1 + 1e-9, "size {size}: longest edge {l} x the size");
    }
}

/// B36's floor at 0.03125 m (about 53,000 elements, some 30 s): every split round triangulates, so no edge is
/// left over 1.1 times the size and no note reports one. With the in-circle test's tolerance set in the floor's
/// size (1e-12 x 9^4) a split round failed here and 41 edges up to 1.21 x the size were left, unreported.
#[test]
fn fine_irregular_floor_keeps_the_size_with_no_note() {
    let size = 0.03125;
    let r = osab_mesh::mesh(&b36(size)).unwrap();
    let e = corners(&r);
    let l = longest(&e, size);
    println!(
        "size {size}: {} elements, longest edge {l:.3} x the size",
        e.len()
    );
    assert!(l <= 1.1 + 1e-9, "longest edge {l} x the size");
    assert!(
        !r.notes.iter().any(|n| n.contains("longer than 1.1")),
        "{:?}",
        r.notes
    );
}

/// B36's floor at 0.5, 0.25 and 0.125 m: the 28 values compared with a reference by convergence
/// (`checks/convergence.py`: the free corners' and p1's displacement and rotations, the opening corners'
/// displacement and the re-entrant corner's reaction, under DEAD and PT) move one way as the size is halved,
/// so each has an observed rate; one may not. With the second mesh's lattice at 0.95 of the size, its rows
/// met the drawn joints differently at each size and 16 of the 28 did not.
#[test]
fn irregular_floor_converges_evenly() {
    let runs: Vec<osab_solver::Results> = [0.5, 0.25, 0.125]
        .iter()
        .map(|&h| osab_engine::run(&b36(h)).unwrap())
        .collect();
    let mut picks: Vec<(&str, &str, &str)> = Vec::new();
    for case in ["DEAD", "PT"] {
        for node in ["c2", "c4", "p1"] {
            for dof in ["uz", "rx", "ry"] {
                picks.push((case, node, dof));
            }
        }
        for node in ["h0", "h1", "h2", "h3"] {
            picks.push((case, node, "uz"));
        }
        picks.push((case, "c3", "fz"));
    }
    let value = |r: &osab_solver::Results, (case, node, dof): (&str, &str, &str)| -> f64 {
        let c = r.cases.iter().find(|c| c.id.0 == case).unwrap();
        if dof == "fz" {
            return c
                .reactions
                .iter()
                .find(|x| x.node.0 == node)
                .unwrap()
                .values
                .fz;
        }
        let v = &c
            .displacements
            .iter()
            .find(|x| x.node.0 == node)
            .unwrap()
            .values;
        match dof {
            "uz" => v.uz,
            "rx" => v.rx,
            _ => v.ry,
        }
    };
    let uneven: Vec<_> = picks
        .iter()
        .filter(|&&p| {
            let f: Vec<f64> = runs.iter().map(|r| value(r, p)).collect();
            (f[0] - f[1]) * (f[1] - f[2]) <= 0.0
        })
        .collect();
    println!(
        "{} of {} values with no clear rate: {uneven:?}",
        uneven.len(),
        picks.len()
    );
    assert!(uneven.len() <= 1, "no clear rate: {uneven:?}");
}

/// An 8 x 6 m slab, General 1 m, with a 1.7 m square drop panel centred at `c`, turned `turn` degrees.
fn drop_floor(c: P, turn: f64) -> Model {
    let (s, co) = turn.to_radians().sin_cos();
    let drop: Vec<P> = [[-0.85, -0.85], [0.85, -0.85], [0.85, 0.85], [-0.85, 0.85]]
        .iter()
        .map(|[x, y]| [c[0] + co * x - s * y, c[1] + s * x + co * y])
        .collect();
    let slab: [P; 4] = [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]];
    let mut nodes = Vec::new();
    let mut add = |id: &str, pts: &[P]| -> Vec<String> {
        let ids: Vec<String> = (0..pts.len()).map(|k| format!("{id}_{k}")).collect();
        for (n, p) in ids.iter().zip(pts) {
            nodes.push(json!({"id": n, "x": p[0], "y": p[1], "z": 3}));
        }
        ids
    };
    let (f, d) = (add("F", &slab), add("P", &drop));
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}], "sections": [],
        "area_sections": [
            {"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2},
            {"id": "D", "type": "shell-thin", "material": "C", "thickness": 0.35, "slab_type": "drop"}],
        "nodes": nodes,
        "areas": [{"id": "F", "nodes": f, "section": "S"}, {"id": "P", "nodes": d, "section": "D"}],
        "supports": (0..4).map(|k| json!({"node": format!("F_{k}"), "fix": "fixed"})).collect::<Vec<_>>(),
        "mesh": {"floor_size": 1.0},
        "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -10.0}]}]
    }))
    .unwrap()
}

#[test]
fn drop_panels_off_the_lattice_keep_the_size_and_fair_shapes() {
    for (c, turn) in [([3.2, 3.0], 0.0), ([5.2, 3.1], 30.0)] {
        let e = elements(&drop_floor(c, turn));
        let area: f64 = e
            .iter()
            .map(|p| {
                (0..p.len())
                    .map(|k| p[k][0] * p[(k + 1) % p.len()][1] - p[(k + 1) % p.len()][0] * p[k][1])
                    .sum::<f64>()
                    .abs()
                    / 2.0
            })
            .sum();
        assert!((area - 48.0).abs() < 1e-6, "area {area}");
        let l = longest(&e, 1.0);
        let (lo, asp, poor) = quality(&e);
        println!(
            "turn {turn}: {} elements, longest edge {l:.3}, angle {lo:.1}, aspect {asp:.2}, {poor:.3} outside 45-135",
            e.len()
        );
        assert!(l <= 1.1 + 1e-9, "turn {turn}: longest edge {l}");
        // Measured 24.4 degrees, aspect 2.40, 0.167 outside 45-135 (17.5 degrees and aspect 3.29 with the
        // second mesh's lattice at 0.95 of the size); the limits sit just under that.
        assert!(
            lo > 23.0 && asp < 2.6 && poor <= 0.18,
            "angle {lo}, aspect {asp}, {poor} outside 45-135"
        );
    }
}
