//! Members cut inside a rigid end zone, at a joint on them or beside a hinge at the end of the clear length: a frame of
//! three stories and one bay under side forces. The piece inside the zone must neither be taken for a mechanism nor hold
//! the frame.

use osab_engine::run;
use osab_solver::model::Model;
use osab_solver::results::Results;
use serde_json::{json, Value};

const E: f64 = 30e6;

/// `zone`: the columns' rigid length at the beams; `hinge`: the property at both ends of every column.
fn frame(zone: f64, hinge: Option<Value>) -> Value {
    let (mut nodes, mut supports, mut frames, mut loads) = (vec![], vec![], vec![], vec![]);
    for f in 0..=3 {
        for (c, x) in [("L", 0.0), ("R", 6.0)] {
            nodes.push(json!({"id": format!("{c}{f}"), "x": x, "y": 0.0, "z": 3.0 * f as f64}));
            let fix = if f == 0 {
                json!("fixed")
            } else {
                json!(["uy", "rx", "rz"])
            };
            supports.push(json!({"node": format!("{c}{f}"), "fix": fix}));
        }
    }
    for f in 1..=3 {
        for c in ["L", "R"] {
            let low = if f > 1 { zone } else { 0.0 };
            let mut column = json!({"id": format!("C{c}{f}"), "type": "frame", "nodes": [format!("{c}{}", f - 1), format!("{c}{f}")],
                "material": "EL", "section": "COL", "end_offsets": {"i": low, "j": zone}, "rigid_zone": 1.0});
            if let Some(h) = &hinge {
                column["hinges"] =
                    json!([{"property": h["id"], "at": 0.0}, {"property": h["id"], "at": 1.0}]);
            }
            frames.push(column);
        }
        frames.push(json!({"id": format!("B{f}"), "type": "frame", "nodes": [format!("L{f}"), format!("R{f}")],
            "material": "EL", "section": "BEAM", "end_offsets": {"i": 0.25, "j": 0.25}, "rigid_zone": 1.0}));
        loads.push(json!({"node": format!("L{f}"), "fx": 20.0 * f as f64}));
    }
    json!({
        "version": 5, "units": {"force": "kN", "length": "m"}, "mesh": "off", "on_instability": "stop",
        "materials": [
            {"id": "EL", "E": E, "nu": 0.2, "weight": 0.0},
            {"id": "C", "E": E, "nu": 0.2, "weight": 0.0, "nonlinear": {"hysteresis": "concrete",
                "points": [[-0.03, -30e3], [-0.002, -30e3], [-0.0006, -18e3], [0.0, 0.0], [1.0, 0.0]]}},
            {"id": "S", "E": 200e6, "nu": 0.3, "weight": 0.0, "nonlinear": {"hysteresis": "kinematic",
                "points": [[-0.1, -440e3], [-0.022, -440e3], [-0.002, -400e3], [0.0, 0.0], [0.002, 400e3], [0.022, 440e3], [0.1, 440e3]]}}],
        "sections": [
            {"id": "COL", "A": 0.25, "I22": 0.5f64.powi(4) / 12.0, "I33": 0.5f64.powi(4) / 12.0, "J": 0.0088},
            {"id": "BEAM", "A": 0.18, "I22": 0.0054, "I33": 0.0054, "J": 0.01}],
        "hinge_properties": hinge.map_or(vec![], |h| vec![h]),
        "nodes": nodes, "supports": supports, "frames": frames,
        "load_patterns": [{"id": "LAT", "type": "other", "node_loads": loads, "frame_loads": [], "self_weight": 0.0}],
        "load_cases": [{"id": "LAT", "loads": [{"pattern": "LAT", "scale": 1.0}]}]
    })
}

fn moment_hinge() -> Value {
    json!({"id": "MH", "type": "moment-rotation", "direction": "M3", "relative": {"moment": false, "rotation": false},
        "yield": {"moment": 600.0, "rotation": 0.004}, "points": [[0, 600.0], [0.03, 660.0], [0.03, 120.0], [0.05, 120.0]]})
}

fn fibers() -> Value {
    let mut fibers = vec![];
    for y in [-0.2, -0.1, 0.0, 0.1, 0.2] {
        for z in [-0.2, -0.1, 0.0, 0.1, 0.2] {
            fibers.push(json!({"y": y, "z": z, "area": 0.01, "material": "C"}));
        }
    }
    let bars = [-0.19, -0.19 / 3.0, 0.19 / 3.0, 0.19];
    for (i, y) in bars.into_iter().enumerate() {
        for (j, z) in bars.into_iter().enumerate() {
            if [0, 3].contains(&i) || [0, 3].contains(&j) {
                fibers.push(json!({"y": y, "z": z, "area": 0.0005, "material": "S"}));
            }
        }
    }
    json!({"id": "FIB", "type": "fiber-frame", "actions": ["P", "M2", "M3"], "length": 0.25, "section": {"fibers": fibers}})
}

fn solved(m: &Value) -> Results {
    let model: Model = serde_json::from_value(m.clone()).expect("a model");
    run(&model).expect("the run goes through, with no mechanism")
}

/// ux, uz and ry of L1 to R3 in the case.
fn moves(r: &Results, case: &str) -> Vec<[f64; 3]> {
    let c = r.cases.iter().rfind(|c| c.id.0 == case).expect("the case");
    let at = |n: String| {
        let d = c
            .displacements
            .iter()
            .find(|d| d.node.0 == n)
            .expect("the joint");
        [d.values.ux, d.values.uz, d.values.ry]
    };
    (1..=3)
        .flat_map(|f| [at(format!("L{f}")), at(format!("R{f}"))])
        .collect()
}

/// Largest difference of each direction, as a share of its largest value.
fn apart(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    (0..3)
        .map(|k| {
            let top = b.iter().map(|v| v[k].abs()).fold(0.0, f64::max);
            let off = a.iter().zip(b).map(|(x, y)| (x[k] - y[k]).abs());
            off.fold(0.0, f64::max) / top
        })
        .fold(0.0, f64::max)
}

fn warned(r: &Results) -> bool {
    r.notes
        .iter()
        .any(|n| n.contains("unstable") || n.contains("Ill-conditioned"))
}

#[test]
fn moment_hinges_beside_a_rigid_zone_leave_the_linear_frame_as_it_is() {
    for zone in [0.05, 0.15, 0.3, 0.5] {
        let plain = moves(&solved(&frame(zone, None)), "LAT");
        let r = solved(&frame(zone, Some(moment_hinge())));
        let off = apart(&moves(&r, "LAT"), &plain);
        assert!(
            off < 2e-4,
            "zone {zone}: {off:.2e} from the frame without hinges"
        );
        assert!(!warned(&r), "zone {zone}: {:?}", r.notes);
    }
}

#[test]
fn moment_hinges_beside_a_rigid_zone_leave_the_p_delta_frame_as_it_is() {
    // 3,000 kN on every joint, 9,000 kN in the base columns.
    let heavy = |hinge: Option<Value>, stiffness: &str| {
        let mut m = frame(0.3, hinge);
        let loads: Vec<Value> = (1..=3)
            .flat_map(|f| ["L", "R"].map(|c| json!({"node": format!("{c}{f}"), "fz": -3000.0})))
            .collect();
        m["load_patterns"].as_array_mut().unwrap().push(
            json!({"id": "PD", "type": "dead", "node_loads": loads, "frame_loads": [], "self_weight": 0.0}),
        );
        m["p_delta"] = json!({"method": "loads", "loads": [{"pattern": "PD", "scale": 1.0}], "geometric_stiffness": stiffness});
        m
    };
    let first = moves(&solved(&frame(0.3, None)), "LAT");
    // Cut at its hinges, a column has a chord per piece: from joint to joint that is the chord of the flexible length.
    for (stiffness, uncut) in [
        ("consistent", "consistent"),
        ("chord-only", "chord-only"),
        ("chord-joint-to-joint", "chord-only"),
    ] {
        let plain = moves(&solved(&heavy(None, uncut)), "LAT");
        assert!(
            plain[4][0] > 1.05 * first[4][0],
            "{stiffness}: the axial forces must count"
        );
        let r = solved(&heavy(Some(moment_hinge()), stiffness));
        let off = apart(&moves(&r, "LAT"), &plain);
        assert!(!warned(&r), "{stiffness}: {:?}", r.notes);
        assert!(
            off < 2e-4,
            "{stiffness}: {off:.2e} from the frame without hinges"
        );
    }
}

#[test]
fn fibers_at_the_face_of_a_rigid_zone_match_the_hand_solution() {
    // By hand: exactly rigid zones, the fibers' first stiffness over 0.25 m at the faces, the rest elastic (mm, mm, 1/1000).
    let hand = [
        [1.69433, 0.03926, 0.6356],
        [1.68343, -0.03926, 0.63132],
        [3.84996, 0.06153, 0.54663],
        [3.82766, -0.06153, 0.54321],
        [5.36942, 0.06943, 0.31309],
        [5.33615, -0.06943, 0.30982],
    ]
    .map(|v| v.map(|x| x * 1e-3));
    let off = apart(&moves(&solved(&frame(0.3, Some(fibers()))), "LAT"), &hand);
    assert!(off < 2e-4, "{off:.2e} from the hand solution");
}

#[test]
fn a_pushover_with_moment_hinges_beside_a_rigid_zone_matches_the_hand_solution() {
    // Seven times the side forces: both base hinges and others yield. ux of L3 and L1 by hand (exactly rigid zones).
    let mut m = frame(0.3, Some(moment_hinge()));
    m["load_cases"] = json!([{"id": "PUSH", "loads": [{"pattern": "LAT", "scale": 7.0}], "nonlinear": {"events": "on"}}]);
    let r = solved(&m);
    let at = moves(&r, "PUSH");
    for (got, hand) in [(at[4][0], 0.04684359), (at[0][0], 0.01934918)] {
        assert!(
            (got / hand - 1.0).abs() < 5e-4,
            "{got} by the run, {hand} by hand"
        );
    }
    assert!(
        !r.notes.iter().any(|n| n.contains("stopped at load level")),
        "{:?}",
        r.notes
    );
}

/// A joint on every member whose name starts with `kind`, `s` from its second end.
fn cut(m: &mut Value, kind: &str, s: f64) {
    let at = |m: &Value, n: &Value| {
        let p = m["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == *n)
            .unwrap()
            .clone();
        ["x", "z"].map(|k| p[k].as_f64().unwrap())
    };
    for f in m["frames"].as_array().unwrap().clone() {
        let id = f["id"].as_str().unwrap();
        if id.starts_with(kind) {
            let (a, b) = (at(m, &f["nodes"][0]), at(m, &f["nodes"][1]));
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            let p = [0, 1].map(|k| b[k] + (a[k] - b[k]) * s / l);
            m["nodes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id": format!("X{id}"), "x": p[0], "y": 0.0, "z": p[1]}));
        }
    }
}

/// The frame with zones of `zone` at the ends `kind` has, all of them rigid by `factor`.
fn zoned(kind: &str, zone: f64, factor: f64, hinge: Option<Value>) -> Value {
    let mut m = frame(zone, hinge);
    for f in m["frames"].as_array_mut().unwrap() {
        f["rigid_zone"] = json!(factor);
        if kind == "B" && f["id"].as_str().unwrap().starts_with('B') {
            f["end_offsets"] = json!({"i": zone, "j": zone});
        }
    }
    m
}

#[test]
fn members_cut_inside_a_rigid_zone_move_and_carry_as_uncut() {
    for kind in ["B", "C"] {
        for zone in [0.05, 0.15, 0.3, 0.5] {
            let plain = solved(&zoned(kind, zone, 1.0, None));
            for part in [0.1, 0.5, 0.9] {
                let what = format!("{kind}, zone {zone}, cut at {part} of it");
                let mut m = zoned(kind, zone, 1.0, None);
                cut(&mut m, kind, part * zone);
                let r = solved(&m);
                let off = apart(&moves(&r, "LAT"), &moves(&plain, "LAT"));
                assert!(off < 2e-4, "{what}: {off:.2e} from the uncut frame");
                assert!(
                    !r.notes.iter().any(|n| n.contains("unstable")),
                    "{what}: {:?}",
                    r.notes
                );
                // The moments at both ends of every member, the zones' far ends included.
                let ends = |r: &Results, id: &str| {
                    let c = r.cases.iter().rfind(|c| c.id.0 == "LAT").unwrap();
                    let s = &c
                        .frames
                        .iter()
                        .find(|f| f.element.0 == id)
                        .unwrap()
                        .stations;
                    [s[0].M3, s[s.len() - 1].M3]
                };
                let mut all = vec![];
                for id in ["CL1", "CR1", "CL2", "CR2", "CL3", "CR3", "B1", "B2", "B3"] {
                    let (a, b) = (ends(&r, id), ends(&plain, id));
                    all.extend([0, 1].map(|k| (a[k], b[k])));
                }
                let top = all.iter().map(|x| x.1.abs()).fold(0.0, f64::max);
                let off = all.iter().map(|x| (x.0 - x.1).abs()).fold(0.0, f64::max) / top;
                assert!(off < 2e-4, "{what}: moments {off:.2e} apart");
            }
        }
    }
}

#[test]
fn nothing_jumps_where_a_zone_becomes_rigid() {
    let mut last: Option<f64> = None;
    for factor in [0.99, 0.995, 0.998, 0.999, 0.9999, 1.0] {
        let plain = moves(&solved(&zoned("C", 0.3, factor, None)), "LAT");
        let r = solved(&zoned("C", 0.3, factor, Some(moment_hinge())));
        let off = moves(&r, "LAT")[4][0] / plain[4][0] - 1.0;
        assert!(off.abs() < 2e-4, "factor {factor}: roof {off:.2e} off");
        if let Some(l) = last {
            assert!(
                (off - l).abs() < 3e-4,
                "factor {factor}: {l:.2e} before, {off:.2e} now"
            );
        }
        last = Some(off);
    }
}

#[test]
fn a_short_piece_of_a_zone_almost_rigid_is_no_mechanism() {
    for kind in ["B", "C"] {
        for (piece, factor) in [(0.005, 0.99), (0.005, 0.998), (0.025, 0.99), (0.025, 0.998)] {
            let plain = moves(&solved(&zoned(kind, 0.05, factor, None)), "LAT");
            let mut m = zoned(kind, 0.05, factor, None);
            cut(&mut m, kind, piece);
            let off = apart(&moves(&solved(&m), "LAT"), &plain);
            assert!(
                off < 2e-4,
                "{kind}, piece {piece}, factor {factor}: {off:.2e}"
            );
        }
    }
}

#[test]
fn periods_and_buckling_factors_stay_with_hinges_and_cuts() {
    let with = |mut m: Value| {
        let joints = || (1..=3).flat_map(|f| ["L", "R"].map(|c| format!("{c}{f}")));
        m["masses"] = joints()
            .map(|n| json!({"node": n, "ux": 30.0, "uz": 30.0}))
            .collect();
        m["modal"] = json!({"id": "MODAL", "modes": 3});
        let down: Value = joints()
            .map(|n| json!({"node": n, "fz": -1000.0}))
            .collect();
        m["load_patterns"].as_array_mut().unwrap().push(
            json!({"id": "PD", "type": "dead", "node_loads": down, "frame_loads": [], "self_weight": 0.0}),
        );
        m["buckling_cases"] =
            json!([{"id": "BUCK", "loads": [{"pattern": "PD", "scale": 1.0}], "modes": 2}]);
        let r = solved(&m);
        let mut v: Vec<f64> = r
            .modal
            .as_ref()
            .unwrap()
            .modes
            .iter()
            .map(|m| m.period)
            .collect();
        v.extend(r.buckling[0].modes.iter().map(|m| m.factor));
        assert_eq!(v.len(), 5);
        v
    };
    let mut beams = zoned("B", 0.3, 1.0, None);
    cut(&mut beams, "B", 0.15);
    let mut columns = zoned("C", 0.3, 1.0, None);
    cut(&mut columns, "C", 0.15);
    for (what, m, plain) in [
        (
            "hinges",
            zoned("C", 0.3, 1.0, Some(moment_hinge())),
            zoned("C", 0.3, 1.0, None),
        ),
        ("cut beams", beams, zoned("B", 0.3, 1.0, None)),
        ("cut columns", columns, zoned("C", 0.3, 1.0, None)),
    ] {
        for (k, (a, b)) in with(m).into_iter().zip(with(plain)).enumerate() {
            assert!(
                (a / b - 1.0).abs() < 3e-4,
                "{what}, value {k}: {a} against {b}"
            );
        }
    }
}

#[test]
fn a_real_mechanism_with_cut_members_is_still_found() {
    // Every column pinned at both ends: nothing holds the frame sideways.
    let mut m = zoned("B", 0.3, 1.0, None);
    cut(&mut m, "B", 0.15);
    for f in m["frames"].as_array_mut().unwrap() {
        if f["id"].as_str().unwrap().starts_with('C') {
            f["releases"] = json!({"i": ["M3"], "j": ["M3"]});
        }
    }
    let model: Model = serde_json::from_value(m.clone()).unwrap();
    assert!(run(&model).is_err(), "\"stop\" must refuse it");
    m["on_instability"] = json!("continue");
    let r = solved(&m);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("the structure is unstable")),
        "{:?}",
        r.notes
    );
}
