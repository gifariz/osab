//! A split frame's mass at its object's ends (the default) or at its pieces' ends (`mass_source.frame_mass`
//! `pieces`), each named mass source with its own rule (file format 3): element mass, and mass from a load
//! pattern's self-weight and frame loads. B85's ring with the pieces
//! written out (`object` on each), hand periods both ways.

use osab_solver::{analyze, Model};
use serde_json::{json, Value};

const G: f64 = 9.80665;
const SIDE: f64 = 8.0;
const KX: f64 = 1000.0;
const KY: f64 = 2000.0;
/// Weight per length of the beams (24 kN/m3 x 0.18 m2) and the pattern's added frame load.
const W: f64 = 4.32;
const Q: f64 = 2.0;

/// The ring: four beam objects of 8 m around (4, 4), each written as four pieces of 2 m, in rigid diaphragm
/// D1, held in UZ, RX, RY; corner springs UX 1000, UY 2000. Pattern SDL: self-weight 1 and 2 kN/m down on
/// every piece. Mass sources: element mass by object and by pieces, SDL's mass by object and by pieces.
fn ring() -> Value {
    let corners = [(0.0, 0.0), (SIDE, 0.0), (SIDE, SIDE), (0.0, SIDE)];
    let mut nodes = Vec::new();
    let mut frames = Vec::new();
    let mut loads = Vec::new();
    for (i, (x, y)) in corners.iter().enumerate() {
        nodes.push(json!({"id": format!("C{i}"), "x": x, "y": y, "z": 3.0, "diaphragm": "D1"}));
    }
    for s in 0..4 {
        let ((x0, y0), (x1, y1)) = (corners[s], corners[(s + 1) % 4]);
        let id = |k: usize| match k {
            0 => format!("C{s}"),
            4 => format!("C{}", (s + 1) % 4),
            _ => format!("S{s}_{k}"),
        };
        for k in 1..4 {
            let t = k as f64 / 4.0;
            nodes.push(json!({"id": id(k), "x": x0 + (x1 - x0) * t, "y": y0 + (y1 - y0) * t, "z": 3.0, "diaphragm": "D1"}));
        }
        for k in 0..4 {
            let piece = format!("B{s}_{k}");
            frames.push(
                json!({"id": piece, "type": "frame", "nodes": [id(k), id(k + 1)], "material": "c24",
                "section": "B3060", "object": format!("B{s}")}),
            );
            loads.push(json!({"frame": piece, "type": "uniform", "dir": "Z", "w": -Q}));
        }
    }
    let supports: Vec<Value> = nodes
        .iter()
        .map(|n| json!({"node": n["id"], "fix": ["uz", "rx", "ry"]}))
        .collect();
    let source = |id: &str, elements: bool, pieces: bool| {
        let mut s = json!({"id": id, "elements": elements, "joint_masses": false, "lump_at_stories": false});
        if !elements {
            s["loads"] = json!([{"pattern": "SDL"}]);
        }
        if pieces {
            s["frame_mass"] = json!("pieces");
        }
        s
    };
    json!({
        "version": 3,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "c24", "E": 25e6, "nu": 0.2, "weight": 24.0}],
        "sections": [{"id": "B3060", "A": 0.18, "I22": 0.00135, "I33": 0.0054, "J": 0.003707859375}],
        "diaphragms": [{"id": "D1"}],
        "nodes": nodes,
        "frames": frames,
        "supports": supports,
        "springs": (0..4).map(|i| json!({"node": format!("C{i}"), "ux": KX, "uy": KY})).collect::<Vec<_>>(),
        "load_patterns": [{"id": "SDL", "type": "super-dead", "self_weight": 1.0, "frame_loads": loads}],
        "load_cases": [],
        "mass_sources": [source("OBJ", true, false), source("PCS", true, true), source("SDL_OBJ", false, false),
            source("SDL_PCS", false, true)],
        "modal_cases": [{"id": "M_OBJ", "modes": 3, "mass_source": "OBJ"}, {"id": "M_PCS", "modes": 3, "mass_source": "PCS"},
            {"id": "M_SDL_OBJ", "modes": 3, "mass_source": "SDL_OBJ"}, {"id": "M_SDL_PCS", "modes": 3, "mass_source": "SDL_PCS"}],
        "mesh": "off"
    })
}

/// The three periods by hand with mass `mu` per length: Iz = 1024 mu at the objects' ends, 704 mu at the
/// 2 m pieces' ends (B85's README); total mass 32 mu; rotational stiffness 4 (KX + KY) 16.
fn hand(mu: f64, pieces: bool) -> Vec<f64> {
    let t = |m: f64, k: f64| 2.0 * std::f64::consts::PI * (m / k).sqrt();
    let iz = if pieces { 704.0 } else { 1024.0 } * mu;
    let mut p = vec![
        t(32.0 * mu, 4.0 * KX),
        t(32.0 * mu, 4.0 * KY),
        t(iz, 4.0 * (KX + KY) * 16.0),
    ];
    p.sort_by(|a, b| b.total_cmp(a));
    p
}

#[test]
fn each_mass_source_puts_a_split_frames_mass_by_its_own_rule() {
    let model = Model::from_json(&ring().to_string()).unwrap();
    let r = analyze(&model).unwrap();
    let periods = |case: &str| -> Vec<f64> {
        let m = r.modal_cases().find(|m| m.id.0 == case).unwrap();
        let mut p: Vec<f64> = m.modes.iter().map(|md| md.period).collect();
        p.sort_by(|a, b| b.total_cmp(a));
        p
    };
    for (case, mu, pieces) in [
        ("M_OBJ", W / G, false),
        ("M_PCS", W / G, true),
        ("M_SDL_OBJ", (W + Q) / G, false),
        ("M_SDL_PCS", (W + Q) / G, true),
    ] {
        let (got, want) = (periods(case), hand(mu, pieces));
        for (a, b) in got.iter().zip(&want) {
            assert!(
                (a - b).abs() <= 1e-9 * b,
                "{case}: {got:?} against {want:?}"
            );
        }
    }
    // The default rule is not written; the other is.
    let back = osab_solver::api::model_to_json(&model);
    assert_eq!(back.matches("\"frame_mass\"").count(), 2);
}
