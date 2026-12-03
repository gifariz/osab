//! Rigid vertical elements in cracked cases (`cracking.rigid_vertical`): columns, sloping columns and walls do
//! not shorten in cracked cases (axial stiffness times 1000), while the other cases keep their stiffness.

use osab_engine::cracked_floors::analyze;
use osab_solver::{Model, Results};
use serde_json::{json, Value};

const E: f64 = 3_604_996.5;
const A: f64 = 256.0;
const H: f64 = 120.0;

/// A 240 x 240 in slab of four 8 in elements (lb, in) on a vertical 16 x 16 in column at (0, 0), a column
/// sloping from (-60, 240) at the base to (0, 240), and an 8 in wall under the edge y = 0 from x = 120 to 240
/// (two elements); the fourth corner (240, 240) held vertically. 1 psi down on the slab, no self-weight. LIN is
/// linear, CR the same load as a cracked case of one analysis (its first analysis is uncracked).
fn model(rigid: bool) -> Model {
    let n = |id: &str, x: f64, y: f64, z: f64| json!({"id": id, "x": x, "y": y, "z": z});
    let mut nodes = vec![];
    for (i, y) in [0.0, 120.0, 240.0].iter().enumerate() {
        for (j, x) in [0.0, 120.0, 240.0].iter().enumerate() {
            nodes.push(n(&format!("s{i}{j}"), *x, *y, 0.0));
        }
    }
    nodes.extend([
        n("c1", 0.0, 0.0, -H),
        n("c2", -60.0, 240.0, -H),
        n("w0", 120.0, 0.0, -H),
        n("w1", 180.0, 0.0, -H),
        n("w2", 240.0, 0.0, -H),
        n("wm", 180.0, 0.0, 0.0),
    ]);
    let area = |id: &str, ns: [&str; 4], sec: &str| json!({"id": id, "nodes": ns, "section": sec});
    let mut cracking = json!({"min_tension_ratio": 0.0018, "cover_top": 0.75, "cover_bottom": 0.75, "bar_diameter": 0.75});
    if rigid {
        cracking["rigid_vertical"] = json!(true);
    }
    let loads: Vec<Value> = ["F1", "F2", "F3", "F4"]
        .iter()
        .map(|a| json!({"area": a, "dir": "Z", "q": -1.0}))
        .collect();
    serde_json::from_value(json!({
        "units": {"force": "lb", "length": "in"},
        "materials": [{"id": "C", "type": "concrete", "fc": 4000.0, "E": E, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "COL", "A": A, "As2": 213.3, "As3": 213.3, "J": 9000.0, "I22": 5461.3, "I33": 5461.3}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 8},
                          {"id": "WALL", "type": "shell-thin", "material": "C", "thickness": 8}],
        "nodes": nodes,
        "frames": [{"id": "C1", "type": "frame", "nodes": ["c1", "s00"], "material": "C", "section": "COL"},
                   {"id": "C2", "type": "frame", "nodes": ["c2", "s20"], "material": "C", "section": "COL"}],
        "areas": [area("F1", ["s00", "s01", "s11", "s10"], "SLAB"), area("F2", ["s01", "s02", "s12", "s11"], "SLAB"),
                  area("F3", ["s10", "s11", "s21", "s20"], "SLAB"), area("F4", ["s11", "s12", "s22", "s21"], "SLAB"),
                  area("W1", ["w0", "w1", "wm", "s01"], "WALL"), area("W2", ["w1", "w2", "s02", "wm"], "WALL")],
        "supports": [{"node": "c1", "fix": "fixed"}, {"node": "c2", "fix": "fixed"}, {"node": "w0", "fix": "fixed"},
                     {"node": "w1", "fix": "fixed"}, {"node": "w2", "fix": "fixed"}, {"node": "s22", "fix": ["uz"]}],
        "load_patterns": [{"id": "D", "type": "dead", "area_loads": loads}],
        "load_cases": [{"id": "LIN", "loads": [{"pattern": "D"}]},
                       {"id": "CR", "loads": [{"pattern": "D"}], "cracked": {"max_iterations": 1}}],
        "cracking": cracking
    }))
    .unwrap()
}

/// Shortening of column `col` (base `base`, top `top`) along its axis, and its axial force (compression +).
fn shortening(
    r: &Results,
    case: &str,
    col: &str,
    base: [f64; 3],
    top_node: &str,
    top: [f64; 3],
) -> (f64, f64, f64) {
    let c = r.case(&case.into()).unwrap();
    let u = c.displacement(&top_node.into()).unwrap().as_array();
    let d = [top[0] - base[0], top[1] - base[1], top[2] - base[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let s = -(u[0] * d[0] + u[1] * d[1] + u[2] * d[2]) / len;
    let n = -c.frame(&col.into()).unwrap().stations[0].P;
    (s, n, len)
}

#[test]
fn columns_and_walls_do_not_shorten_in_cracked_cases() {
    let r = analyze(&model(true)).unwrap();
    for (col, base, top_node, top) in [
        ("C1", [0.0, 0.0, -H], "s00", [0.0, 0.0, 0.0]),
        ("C2", [-60.0, 240.0, -H], "s20", [0.0, 240.0, 0.0]),
    ] {
        // Linear: N L / (E A); cracked with rigid vertical elements: N L / (1000 E A).
        let (s, n, len) = shortening(&r, "LIN", col, base, top_node, top);
        assert!(n > 0.0);
        let want = n * len / (E * A);
        assert!(
            (s - want).abs() < 1e-6 * want,
            "{col} LIN {s} against {want}"
        );
        let (s, n, len) = shortening(&r, "CR", col, base, top_node, top);
        let want = n * len / (1000.0 * E * A);
        assert!(
            (s - want).abs() < 1e-6 * want,
            "{col} CR {s} against {want}"
        );
    }
    // The wall's top: a small part of its linear settlement.
    let uz = |r: &Results, case: &str| {
        r.case(&case.into())
            .unwrap()
            .displacement(&"wm".into())
            .unwrap()
            .as_array()[2]
    };
    let (lin, cr) = (uz(&r, "LIN"), uz(&r, "CR"));
    assert!(
        lin < 0.0 && cr.abs() < 0.01 * lin.abs(),
        "wall top {cr} against {lin}"
    );
    // Without the option the cracked case's first analysis is the linear one.
    let r = analyze(&model(false)).unwrap();
    let (lin, cr) = (uz(&r, "LIN"), uz(&r, "CR"));
    assert!((cr - lin).abs() < 1e-9 * lin.abs());
}
