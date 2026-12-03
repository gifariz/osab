//! Pattern live load in the beam design of cracked cases (`cracking.designed` with `crack_beams`), against
//! hand calculations: a beam object whose design combination's live part bends it the hogging way at both ends
//! of its clear length is also designed for the combination with that live part replaced by the pattern live
//! load factor times the live part less the straight line between its end values (the live part as on a simply
//! supported span; whatever brings the live load to the beam: its own loads or its joints).

use osab_design::concrete::flexure::BeamFlexure;
use osab_engine::cracked_floors::analyze;
use osab_solver::Model;
use serde_json::{json, Value};

/// 12 x 20 in beams of 4000 psi concrete (lb, in), covers 2.5 in, no self-weight. `frames`: the beams;
/// `dead`, `live`: the frame loads of the dead and live patterns; `tip`: live point loads on joints.
fn model(frames: Value, dead: Value, live: Value, tip: Value, plf: Option<f64>) -> Model {
    let mut designed = json!({"combos": ["U"], "fy": 60000.0});
    if let Some(p) = plf {
        designed["pattern_live_factor"] = json!(p);
    }
    serde_json::from_value(json!({
        "units": {"force": "lb", "length": "in"},
        "materials": [{"id": "C", "type": "concrete", "fc": 4000.0, "E": 3604996.5, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "R", "A": 240.0, "I33": 8000.0, "I22": 2880.0, "J": 7212.0, "As2": 200.0, "As3": 200.0,
                      "shape": {"type": "rectangle", "depth": 20.0, "width": 12.0},
                      "beam_bars": {"cover_top": 2.5, "cover_bottom": 2.5}}],
        "nodes": [{"id": "A", "x": 0.0, "y": 0.0, "z": 0.0}, {"id": "M", "x": 60.0, "y": 0.0, "z": 0.0},
                  {"id": "B", "x": 120.0, "y": 0.0, "z": 0.0}],
        "frames": frames,
        "supports": [{"node": "A", "fix": ["ux", "uy", "uz", "rx", "ry", "rz"]}],
        "load_patterns": [
            {"id": "D", "type": "dead", "frame_loads": dead},
            {"id": "L", "type": "live", "frame_loads": live},
            {"id": "T", "type": "live", "node_loads": tip}
        ],
        "load_cases": [
            {"id": "D", "loads": [{"pattern": "D"}]},
            {"id": "L", "loads": [{"pattern": "L"}]},
            {"id": "T", "loads": [{"pattern": "T"}]},
            {"id": "NL", "loads": [{"pattern": "D"}], "cracked": {"max_iterations": 1}}
        ],
        "load_combinations": [{"id": "U", "type": "linear-add",
            "items": [{"case": "D", "scale": 1.2}, {"case": "L", "scale": 1.6}, {"case": "T", "scale": 1.6}]}],
        "cracking": {"min_tension_ratio": 0.0018, "cover_top": 0.75, "cover_bottom": 0.75, "bar_diameter": 0.75,
                     "crack_beams": true, "designed": designed}
    }))
    .unwrap()
}

fn flexure() -> BeamFlexure {
    BeamFlexure {
        b: 12.0,
        h: 20.0,
        cover_top: 2.5,
        cover_bottom: 2.5,
        fc: 4000.0,
        fy: 60000.0,
        es: 29.0e6,
        phi: 0.9,
        psi: 1.0,
    }
}

fn uniform(frame: &str, w: f64) -> Value {
    json!({"type": "uniform", "frame": frame, "dir": "Z", "w": w})
}

/// (top, bottom) designed bars of beam `id`.
fn designed(r: &osab_solver::Results, id: &str) -> (f64, f64) {
    let b = r.beam_design.iter().find(|b| b.element.0 == id).unwrap();
    (b.top, b.bottom)
}

/// A 120 in cantilever with a free tip, dead 20 lb/in and live 30 lb/in on it and a live 1000 lb on its tip joint:
/// the live part hogs at the clamp and is zero at the tip, but a cantilever has no simply supported part, so its
/// variant is the combination less its live part, 1.2 (-20 x 60² / 2) = -43,200 lb-in at the middle: no bottom bars,
/// the top bars from the combination's -43,200 - 1.6 (30 x 60² / 2 + 1000 x 60) = -225,600 lb-in.
#[test]
fn a_cantilever_with_a_free_tip_has_no_simply_supported_part() {
    let tip = json!([{"node": "B", "fz": -1000.0}]);
    for plf in [None, Some(0.6)] {
        let m = model(
            json!([{"id": "K", "type": "frame", "nodes": ["A", "B"], "material": "C", "section": "R"}]),
            json!([uniform("K", -20.0)]),
            json!([uniform("K", -30.0)]),
            tip.clone(),
            plf,
        );
        let r = analyze(&m).unwrap();
        let (top, bottom) = designed(&r, "K");
        let want_top = flexure().bars(-225_600.0, 0.0).unwrap()[0];
        assert!(
            (top - want_top).abs() < 1e-9 * want_top,
            "top {top} against {want_top}"
        );
        assert_eq!(bottom, 0.0);
        // The note gives the factor; the live part case is not among the results.
        let f = format!("pattern live load factor {}", plf.unwrap_or(0.75));
        assert!(r.notes.iter().any(|n| n.contains(&f)));
        assert!(r.cases.iter().all(|c| !c.id.0.starts_with('~')));
    }
}

/// Both ends fixed, the beam as eight frames of one object (15 in each, nothing else at its joints), dead 20 and
/// live 30 lb/in. The live part 1.6 x 30 (6 L x - 6 x² - L²) / 12 = 2,880 x - 24 x² - 57,600 is the same on both
/// sides of each joint, so the pieces falling toward the far end close a group at each joint: the first group runs
/// to 105 in (its line -57,600 + 360 x), the last piece is a group of its own (its line from -19,800 to -57,600). Each
/// piece is designed at its middle for the combination and the variant (dead 1,440 x - 12 x² - 28,800 plus 0.75 x
/// (live less line)).
#[test]
fn pieces_falling_into_a_joint_end_their_group_there() {
    let n = 8;
    let h = 15.0;
    let nodes: Vec<Value> = (0..=n)
        .map(|k| json!({"id": format!("N{k}"), "x": k as f64 * h, "y": 0.0, "z": 0.0}))
        .collect();
    let frames: Vec<Value> = (0..n)
        .map(|k| {
            json!({"id": format!("K{}", k + 1), "type": "frame", "nodes": [format!("N{k}"), format!("N{}", k + 1)],
                   "material": "C", "section": "R", "object": "K"})
        })
        .collect();
    let dead: Vec<Value> = (0..n)
        .map(|k| uniform(&format!("K{}", k + 1), -20.0))
        .collect();
    let live: Vec<Value> = (0..n)
        .map(|k| uniform(&format!("K{}", k + 1), -30.0))
        .collect();
    let mut m = model(json!(frames), json!(dead), json!(live), json!([]), None);
    m.nodes = serde_json::from_value(json!(nodes)).unwrap();
    m.supports = serde_json::from_value(json!([
        {"node": "N0", "fix": ["ux", "uy", "uz", "rx", "ry", "rz"]},
        {"node": format!("N{n}"), "fix": ["ux", "uy", "uz", "rx", "ry", "rz"]}
    ]))
    .unwrap();
    let r = analyze(&m).unwrap();
    let dead = |x: f64| 1440.0 * x - 12.0 * x * x - 28_800.0;
    let live = |x: f64| 2880.0 * x - 24.0 * x * x - 57_600.0;
    for k in 0..n {
        let x = h * (k as f64 + 0.5);
        let line = if x < 105.0 {
            -57_600.0 + 360.0 * x
        } else {
            -19_800.0 + (-57_600.0 + 19_800.0) * (x - 105.0) / 15.0
        };
        let full = dead(x) + live(x);
        let variant = dead(x) + 0.75 * (live(x) - line);
        let f = flexure();
        let [t1, b1] = f.bars(full, 0.0).unwrap();
        let [t2, b2] = f.bars(variant, 0.0).unwrap();
        let (top, bottom) = designed(&r, &format!("K{}", k + 1));
        for (got, want, face) in [(top, t1.max(t2), "top"), (bottom, b1.max(b2), "bottom")] {
            assert!(
                (got - want).abs() <= 1e-6 * want.max(1e-6),
                "K{} {face}: {got} against {want}",
                k + 1
            );
        }
    }
}

/// Both ends fixed (120 in), dead 50 lb/in up and live 30 lb/in down: the live part hogs at both ends
/// (-1.6 x 30 x 120² / 12 = -57,600) however it sags between, so the beam gets the variant. At its middle the
/// combination gives 1.2 (-50 x 600) + 1.6 (30 x 600) = -7,200 lb-in (top bars) and the variant
/// -36,000 + 0.75 x 1.6 x 30 x 120² / 8 = +28,800 lb-in (bottom bars).
#[test]
fn a_span_hogging_at_both_ends_gets_the_variant_however_it_sags_between() {
    let m = fixed_fixed(json!([uniform("S", 50.0)]), json!([uniform("S", -30.0)]));
    let (top, bottom) = designed(&analyze(&m).unwrap(), "S");
    let want = flexure().bars(-7_200.0, 0.0).unwrap()[0];
    assert!((top - want).abs() < 1e-6 * want, "top {top} against {want}");
    let want = flexure().bars(28_800.0, 0.0).unwrap()[1];
    assert!(
        (bottom - want).abs() < 1e-6 * want,
        "bottom {bottom} against {want}"
    );
}

/// A live part that sags at an end keeps the combination alone: the same beam with dead 50 lb/in down and live
/// 30 lb/in up (ends +57,600). At its middle the combination gives 1.2 (50 x 600) + 1.6 (-30 x 600) = +7,200 lb-in
/// (bottom bars, no top bars); a variant would have given +36,000 - 0.75 x 1.6 x 30 x 120² / 8 = -28,800 (top bars).
#[test]
fn a_live_part_sagging_at_an_end_keeps_the_combination_alone() {
    let m = fixed_fixed(json!([uniform("S", -50.0)]), json!([uniform("S", 30.0)]));
    let (top, bottom) = designed(&analyze(&m).unwrap(), "S");
    assert_eq!(top, 0.0);
    let want = flexure().bars(7_200.0, 0.0).unwrap()[1];
    assert!(
        (bottom - want).abs() < 1e-6 * want,
        "bottom {bottom} against {want}"
    );
}

/// The live load may reach the beam through its joints, as a floor's does: both ends fixed, the beam as two frames
/// of one object and a live 1000 lb on the middle joint (no load on the frames). At the pieces' middles (30 in
/// from each end) the live part is -1000 x 120 / 8 + 1000 x 30 / 2 = 0 and the line between its ends -15,000, so the
/// combination gives nothing and the variant 0.75 x 1.6 x 15,000 = +18,000 lb-in (bottom bars).
#[test]
fn live_load_brought_by_the_joints_counts() {
    let mut m = model(
        json!([
            {"id": "S1", "type": "frame", "nodes": ["A", "M"], "material": "C", "section": "R", "object": "S"},
            {"id": "S2", "type": "frame", "nodes": ["M", "B"], "material": "C", "section": "R", "object": "S"}
        ]),
        json!([]),
        json!([]),
        json!([{"node": "M", "fz": -1000.0}]),
        None,
    );
    m.supports = both_ends_fixed();
    let r = analyze(&m).unwrap();
    let want = flexure().bars(18_000.0, 0.0).unwrap()[1];
    for id in ["S1", "S2"] {
        let (_, bottom) = designed(&r, id);
        assert!(
            (bottom - want).abs() < 1e-6 * want,
            "{id}: bottom {bottom} against {want}"
        );
    }
}

fn both_ends_fixed() -> Vec<osab_solver::model::Support> {
    serde_json::from_value(json!([
        {"node": "A", "fix": ["ux", "uy", "uz", "rx", "ry", "rz"]},
        {"node": "B", "fix": ["ux", "uy", "uz", "rx", "ry", "rz"]}
    ]))
    .unwrap()
}

/// A 120 in beam S fixed at both ends with the given dead and live frame loads.
fn fixed_fixed(dead: Value, live: Value) -> Model {
    let mut m = model(
        json!([{"id": "S", "type": "frame", "nodes": ["A", "B"], "material": "C", "section": "R"}]),
        dead,
        live,
        json!([]),
        None,
    );
    m.supports = both_ends_fixed();
    m
}
