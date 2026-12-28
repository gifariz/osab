//! Capacity-only acceptance checks (`quantity: "capacity"`):
//! - pier capacity list vs migrated capacity-only V2 entries (`over: "pier"`) give equal ratios;
//! - beam with backbone M3 ends + capacity-only V2 along it reports the peak station;
//! - zero analysis, mesh, and fingerprint impact;
//! - refusals by name (pier disagreement/missing, wall over "wall", bad check fields).

use std::collections::BTreeMap;

use osab_design::acceptance::{
    self as design_acc, migrate_acceptance_force_checks, CaseData, CheckStatus, ForceTargetKind,
    FrameForceData,
};
use osab_engine::store::{self, RunWriter, Stored};
use osab_engine::{acceptance, run as solve};
use osab_solver::model::acceptance::{
    Acceptance, AcceptanceAt, AcceptanceCheck, AcceptanceQuantity, AcceptanceStatistic,
    CapacitySpec, FactorOn, PierCapacity,
};
use osab_solver::model::{
    AreaHinge, BeyondLast, CapacityOver, FrameHinge, HingeBehaviour, HingeDirection, HingeKind,
    HingeProperty, Hysteresis, Id, Model, RuleValue, WallHingeAt,
};
use osab_solver::results::Mesher;

/// Two-story two-pier shear wall model (each pier has 2 wall panels per story) with a gravity
/// direct history (`G`) and two opposite-sign lateral earthquake histories (`EQ1`, `EQ2`) in
/// record set `SET-mean`.
fn two_pier_wall_model() -> Model {
    serde_json::from_str(
        r#"{
  "version": 5,
  "units": { "length": "m", "force": "kN" },
  "stories": [
    { "id": "Base", "z": 0.0 },
    { "id": "L1", "z": 3.0 },
    { "id": "L2", "z": 6.0 }
  ],
  "materials": [
    { "id": "C30", "E": 25000000.0, "nu": 0.2, "weight": 24.0 }
  ],
  "sections": [],
  "frames": [],
  "load_cases": [],
  "area_sections": [
    { "id": "W200", "material": "C30", "thickness": 0.2, "type": "shell-thin" }
  ],
  "pier_labels": [{ "id": "P1" }, { "id": "P2" }],
  "nodes": [
    { "id": "P1_0", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "P1_1", "x": 1.5, "y": 0.0, "z": 0.0 },
    { "id": "P1_2", "x": 3.0, "y": 0.0, "z": 0.0 },
    { "id": "P1_3", "x": 0.0, "y": 0.0, "z": 3.0 },
    { "id": "P1_4", "x": 1.5, "y": 0.0, "z": 3.0 },
    { "id": "P1_5", "x": 3.0, "y": 0.0, "z": 3.0 },
    { "id": "P1_6", "x": 0.0, "y": 0.0, "z": 6.0 },
    { "id": "P1_7", "x": 1.5, "y": 0.0, "z": 6.0 },
    { "id": "P1_8", "x": 3.0, "y": 0.0, "z": 6.0 },

    { "id": "P2_0", "x": 6.0, "y": 0.0, "z": 0.0 },
    { "id": "P2_1", "x": 7.5, "y": 0.0, "z": 0.0 },
    { "id": "P2_2", "x": 9.0, "y": 0.0, "z": 0.0 },
    { "id": "P2_3", "x": 6.0, "y": 0.0, "z": 3.0 },
    { "id": "P2_4", "x": 7.5, "y": 0.0, "z": 3.0 },
    { "id": "P2_5", "x": 9.0, "y": 0.0, "z": 3.0 },
    { "id": "P2_6", "x": 6.0, "y": 0.0, "z": 6.0 },
    { "id": "P2_7", "x": 7.5, "y": 0.0, "z": 6.0 },
    { "id": "P2_8", "x": 9.0, "y": 0.0, "z": 6.0 }
  ],
  "supports": [
    { "node": "P1_0", "fix": "fixed" },
    { "node": "P1_1", "fix": "fixed" },
    { "node": "P1_2", "fix": "fixed" },
    { "node": "P2_0", "fix": "fixed" },
    { "node": "P2_1", "fix": "fixed" },
    { "node": "P2_2", "fix": "fixed" }
  ],
  "areas": [
    { "id": "W1A", "nodes": ["P1_0", "P1_1", "P1_4", "P1_3"], "section": "W200", "pier": "P1" },
    { "id": "W1B", "nodes": ["P1_1", "P1_2", "P1_5", "P1_4"], "section": "W200", "pier": "P1" },
    { "id": "W1C", "nodes": ["P1_3", "P1_4", "P1_7", "P1_6"], "section": "W200", "pier": "P1" },
    { "id": "W1D", "nodes": ["P1_4", "P1_5", "P1_8", "P1_7"], "section": "W200", "pier": "P1" },
    { "id": "W2A", "nodes": ["P2_0", "P2_1", "P2_4", "P2_3"], "section": "W200", "pier": "P2" },
    { "id": "W2B", "nodes": ["P2_1", "P2_2", "P2_5", "P2_4"], "section": "W200", "pier": "P2" },
    { "id": "W2C", "nodes": ["P2_3", "P2_4", "P2_7", "P2_6"], "section": "W200", "pier": "P2" },
    { "id": "W2D", "nodes": ["P2_4", "P2_5", "P2_8", "P2_7"], "section": "W200", "pier": "P2" }
  ],
  "masses": [
    { "node": "P1_3", "m": [10.0, 10.0, 10.0, 0.0, 0.0, 0.0] },
    { "node": "P1_6", "m": [10.0, 10.0, 10.0, 0.0, 0.0, 0.0] },
    { "node": "P2_3", "m": [10.0, 10.0, 10.0, 0.0, 0.0, 0.0] },
    { "node": "P2_6", "m": [10.0, 10.0, 10.0, 0.0, 0.0, 0.0] }
  ],
  "load_patterns": [
    {
      "id": "G_PAT",
      "type": "dead",
      "self_weight": 0.0,
      "node_loads": [
        { "node": "P1_6", "fx": 20.0, "fz": -100.0 },
        { "node": "P2_6", "fx": -10.0, "fz": -80.0 }
      ]
    },
    {
      "id": "H_PAT",
      "type": "seismic",
      "self_weight": 0.0,
      "node_loads": [
        { "node": "P1_6", "fx": 100.0 },
        { "node": "P2_6", "fx": 60.0 }
      ]
    }
  ],
  "time_functions": [
    { "id": "RAMP", "points": [[0.0, 0.0], [0.2, 1.0], [1.0, 1.0]] },
    { "id": "PULSE_P", "points": [[0.0, 0.0], [0.1, 1.0], [0.2, 0.0]] },
    { "id": "PULSE_N", "points": [[0.0, 0.0], [0.1, -0.8], [0.2, 0.0]] }
  ],
  "ground_motions": [
    { "id": "GM1", "h1": "PULSE_P" },
    { "id": "GM2", "h1": "PULSE_N" }
  ],
  "history_cases": [
    {
      "id": "G",
      "type": "direct",
      "nonlinear": true,
      "steps": { "count": 4, "dt": 0.05 },
      "loads": [{ "pattern": "G_PAT", "function": "RAMP", "scale": 1.0 }]
    },
    {
      "id": "EQ1",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "G",
      "steps": { "count": 4, "dt": 0.05 },
      "loads": [{ "pattern": "H_PAT", "function": "PULSE_P", "scale": 1.0 }]
    },
    {
      "id": "EQ2",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "G",
      "steps": { "count": 4, "dt": 0.05 },
      "loads": [{ "pattern": "H_PAT", "function": "PULSE_N", "scale": 1.0 }]
    }
  ],
  "load_combinations": [
    {
      "id": "SET-mean",
      "type": "mean",
      "of": "peaks",
      "items": [
        { "case": "EQ1", "scale": 1.0 },
        { "case": "EQ2", "scale": 1.0 }
      ]
    }
  ],
  "spectrum_functions": [
    { "id": "TARGET", "points": [[0.0, 1.0], [4.0, 1.0]] }
  ],
  "record_sets": [
    {
      "id": "SET",
      "target": { "function": "TARGET", "scale": 1.0 },
      "periods": [0.2, 2.0],
      "motions": ["GM1", "GM2"],
      "mean": "SET-mean"
    }
  ]
}"#,
    )
    .expect("two_pier_wall_model JSON")
}

#[test]
fn pier_list_and_migrated_capacity_only_entries_give_equal_ratios_and_store_parity() {
    let mut m_force = two_pier_wall_model();
    m_force.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("wall-shear".into()),
            quantity: AcceptanceQuantity::Force,
            at: Some(AcceptanceAt::Bottom),
            limit_state: None,
            limit: None,
            force: Some("V2".into()),
            gamma: Some(1.5),
            phi: Some(0.75),
            factor_on: Some(FactorOn::Earthquake),
            piers: vec![
                PierCapacity {
                    pier: Id("P1".into()),
                    story: "L1".into(),
                    capacity: CapacitySpec::Value(300.0),
                },
                PierCapacity {
                    pier: Id("P1".into()),
                    story: "L2".into(),
                    capacity: CapacitySpec::Value(200.0),
                },
                PierCapacity {
                    pier: Id("P2".into()),
                    story: "L1".into(),
                    capacity: CapacitySpec::Value(200.0),
                },
                PierCapacity {
                    pier: Id("P2".into()),
                    story: "L2".into(),
                    capacity: CapacitySpec::Value(150.0),
                },
            ],
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });

    // Migrate into capacity-only V2 entries over the pier (3 distinct capacities: 300, 200, 150).
    let m_cap = migrate_acceptance_force_checks(&m_force).expect("migrate force checks");
    assert_eq!(
        m_cap.hinge_properties.len(),
        3,
        "distinct capacities 300, 200, 150 must become 3 shared capacity-only entries"
    );
    assert_eq!(
        m_cap.acceptance.as_ref().unwrap().checks[0].quantity,
        AcceptanceQuantity::Capacity
    );

    let res_force = solve(&m_force).expect("solve force model");
    let res_cap = solve(&m_cap).expect("solve cap model");
    let acc_force = acceptance(&m_force, &res_force).expect("acceptance force");
    let acc_cap = acceptance(&m_cap, &res_cap).expect("acceptance cap");

    let f_rows = &acc_force.checks[0].forces;
    let c_rows = &acc_cap.checks[0].forces;
    assert_eq!(f_rows.len(), 4);
    assert_eq!(c_rows.len(), 4);
    for (fr, cr) in f_rows.iter().zip(c_rows.iter()) {
        assert_eq!(fr.kind, ForceTargetKind::Pier);
        assert_eq!(cr.kind, ForceTargetKind::Pier);
        assert_eq!(fr.element, cr.element);
        assert_eq!(fr.story, cr.story);
        assert_eq!(fr.at, cr.at);
        assert_eq!(fr.force, cr.force);
        assert!((fr.gravity - cr.gravity).abs() < 1e-12);
        assert!((fr.demand - cr.demand).abs() < 1e-12);
        assert!((fr.capacity - cr.capacity).abs() < 1e-12);
        assert!((fr.usage_ratio - cr.usage_ratio).abs() < 1e-12);
        assert_eq!(fr.governing_case, cr.governing_case);
        assert!(cr.property.is_some(), "capacity row must carry property id");
        assert!(fr.property.is_none());
    }

    // Stored-folder parity for quantity: "capacity".
    let tmp = std::env::temp_dir().join("osab_test_n4_cap_store");
    let _ = std::fs::remove_dir_all(&tmp);
    let mut writer = RunWriter::create(&tmp, &m_cap).expect("writer");
    let rest = osab_engine::run_each(&m_cap, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each");
    writer.finish(&m_cap, rest).expect("finish");
    let mut stored = Stored::open(&tmp).expect("open stored");
    let acc_stored = store::acceptance(&mut stored).expect("store acceptance");
    assert_eq!(acc_stored.checks[0].forces, acc_cap.checks[0].forces);
    assert_eq!(acc_stored.summary, acc_cap.summary);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn beam_with_backbone_m3_ends_and_capacity_v2_reports_peak_station_and_zero_analysis_impact() {
    // Simple portal/cantilever beam: fixed at N1 (0,0,0), roller/pinned at N2 (4,0,0),
    // with backbone M3 hinges at both ends (at: 0 and at: 1) and a capacity-only V2 along the
    // whole member (at omitted), loaded asymmetrically so shear peaks at station 0.
    let base: Model = serde_json::from_str(
        r#"{
  "version": 5,
  "units": { "length": "m", "force": "kN" },
  "stories": [{ "id": "Base", "z": 0.0 }],
  "materials": [
    { "id": "C30", "E": 30000000.0, "nu": 0.2, "weight": 24.0 }
  ],
  "sections": [
    { "id": "B", "A": 0.15, "I22": 0.001125, "I33": 0.003125, "As2": 0.125, "As3": 0.125, "J": 0.002 }
  ],
  "nodes": [
    { "id": "N1", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "N2", "x": 4.0, "y": 0.0, "z": 0.0 }
  ],
  "supports": [
    { "node": "N1", "fix": "fixed" },
    { "node": "N2", "fix": ["uy", "uz", "rx"] }
  ],
  "hinge_properties": [
    {
      "id": "BM3",
      "type": "single",
      "direction": "M3",
      "points": [[0.0, 500.0], [0.02, 550.0]],
      "hysteresis": "kinematic"
    }
  ],
  "frames": [
    {
      "id": "F1",
      "type": "frame",
      "nodes": ["N1", "N2"],
      "material": "C30",
      "section": "B",
      "hinges": [
        { "property": "BM3", "at": 0.0 },
        { "property": "BM3", "at": 1.0 }
      ]
    }
  ],
  "load_cases": [],
  "masses": [
    { "node": "N2", "ux": 1.0, "uy": 1.0, "uz": 1.0 }
  ],
  "load_patterns": [
    {
      "id": "G_PAT",
      "type": "dead",
      "self_weight": 0.0,
      "frame_loads": [
        { "frame": "F1", "type": "point", "at": 1.0, "dir": "Z", "p": -40.0 }
      ]
    },
    {
      "id": "E_PAT",
      "type": "seismic",
      "self_weight": 0.0,
      "frame_loads": [
        { "frame": "F1", "type": "point", "at": 1.0, "dir": "Z", "p": -20.0 }
      ]
    }
  ],
  "time_functions": [
    { "id": "RAMP", "points": [[0.0, 0.0], [0.2, 1.0], [1.0, 1.0]] },
    { "id": "PULSE", "points": [[0.0, 0.0], [0.1, 1.0], [0.2, 0.0]] }
  ],
  "ground_motions": [
    { "id": "GM1", "h1": "PULSE" }
  ],
  "history_cases": [
    {
      "id": "G",
      "type": "direct",
      "nonlinear": true,
      "steps": { "count": 4, "dt": 0.05 },
      "loads": [{ "pattern": "G_PAT", "function": "RAMP", "scale": 1.0 }]
    },
    {
      "id": "EQ1",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "G",
      "steps": { "count": 4, "dt": 0.05 },
      "loads": [{ "pattern": "E_PAT", "function": "PULSE", "scale": 1.0 }]
    }
  ],
  "load_combinations": [
    { "id": "SET-mean", "type": "mean", "of": "peaks", "items": [{ "case": "EQ1", "scale": 1.0 }] }
  ],
  "spectrum_functions": [
    { "id": "TARGET", "points": [[0.0, 1.0], [4.0, 1.0]] }
  ],
  "record_sets": [
    {
      "id": "SET",
      "target": { "function": "TARGET", "scale": 1.0 },
      "periods": [0.2, 2.0],
      "motions": ["GM1"],
      "mean": "SET-mean"
    }
  ]
}"#,
    )
    .expect("beam model");

    let mut with_cap = base.clone();
    with_cap.hinge_properties.push(HingeProperty {
        id: Id("BV2".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(50.0)),
        ..HingeProperty::default()
    });
    with_cap.frames[0].hinges.push(FrameHinge {
        property: Id("BV2".into()),
        at: f64::NAN, // whole member
        yield_values: None,
    });
    with_cap.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("beam-cap".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: Some(1.2),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });

    // 1. Zero mesh impact: same nodes, frames, links, hinge_links.
    let mesh_base = osab_mesh::StandardMesher.mesh(&base).expect("mesh base");
    let mesh_cap = osab_mesh::StandardMesher
        .mesh(&with_cap)
        .expect("mesh with_cap");
    assert_eq!(mesh_base.model.nodes.len(), mesh_cap.model.nodes.len());
    assert_eq!(mesh_base.model.frames.len(), mesh_cap.model.frames.len());
    assert_eq!(mesh_base.model.links.len(), mesh_cap.model.links.len());
    assert_eq!(mesh_base.hinge_links, mesh_cap.hinge_links);

    // 2. Zero analysis result impact: identical serialized results (except acceptance-driven snapshot
    // if G didn't have one; add end snapshot on base so both are byte-identical).
    let mut base_snap = base.clone();
    base_snap.history_cases[0]
        .output
        .get_or_insert_with(Default::default)
        .snapshots
        .get_or_insert_with(Default::default)
        .times
        .push(0.2);
    let res_base = solve(&base_snap).expect("solve base");
    let res_cap = solve(&with_cap).expect("solve with_cap");
    assert_eq!(
        serde_json::to_string(&res_base).unwrap(),
        serde_json::to_string(&res_cap).unwrap(),
        "capacity-only hinge must have zero effect on analysis results"
    );

    // 3. Zero fingerprint impact via Stored folder.
    let d1 = std::env::temp_dir().join("osab_test_n4_fp_base");
    let d2 = std::env::temp_dir().join("osab_test_n4_fp_cap");
    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);
    let mut w1 = RunWriter::create(&d1, &base_snap).expect("w1");
    let r1 = osab_engine::run_each(&base_snap, None, &mut |c| {
        w1.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run1");
    w1.finish(&base_snap, r1).expect("f1");
    let mut w2 = RunWriter::create(&d2, &with_cap).expect("w2");
    let r2 = osab_engine::run_each(&with_cap, None, &mut |c| {
        w2.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run2");
    w2.finish(&with_cap, r2).expect("f2");
    let idx1: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d1.join("index.json")).unwrap()).unwrap();
    let idx2: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d2.join("index.json")).unwrap()).unwrap();
    assert_eq!(idx1["fingerprints"], idx2["fingerprints"]);
    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);

    // 4. Capacity check reports V2 at station 0 (where shear peaks for load at 0.25 L).
    let acc = acceptance(&with_cap, &res_cap).expect("acceptance");
    assert_eq!(acc.checks.len(), 1);
    assert_eq!(acc.checks[0].status, CheckStatus::Ok);
    assert_eq!(acc.checks[0].forces.len(), 1);
    let row = &acc.checks[0].forces[0];
    assert_eq!(row.kind, ForceTargetKind::Frame);
    assert_eq!(row.element.0, "F1");
    assert_eq!(row.force, "V2");
    assert_eq!(row.property, Some(Id("BV2".into())));
    assert_eq!(
        row.station,
        Some(0),
        "shear must peak at station 0 (left end)"
    );
    assert!(row.demand > 0.0);
    assert!((row.usage_ratio - row.demand / 50.0).abs() < 1e-12);
}

#[test]
fn capacity_check_refusals_by_name() {
    // 1. Two walls of pier P1 at L1 carry different V2 capacities.
    let mut m_diff = two_pier_wall_model();
    m_diff.hinge_properties.push(HingeProperty {
        id: Id("SH1".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(300.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    m_diff.hinge_properties.push(HingeProperty {
        id: Id("SH2".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(400.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    m_diff.areas[0].hinges.push(AreaHinge {
        property: Id("SH1".into()),
        at: Some(WallHingeAt::Bottom),
    });
    m_diff.areas[1].hinges.push(AreaHinge {
        property: Id("SH2".into()),
        at: Some(WallHingeAt::Bottom),
    });
    let err = m_diff.validate().unwrap_err().to_string();
    assert!(
        err.contains("pier P1 at L1") && err.contains("carry different V2 capacities"),
        "expected a disagreement error, got: {err}"
    );

    // 2. One wall of pier P1 at L1 carries V2 capacity, the other carries none.
    let mut m_miss = two_pier_wall_model();
    m_miss.hinge_properties.push(HingeProperty {
        id: Id("SH1".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(300.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    m_miss.areas[0].hinges.push(AreaHinge {
        property: Id("SH1".into()),
        at: None,
    });
    let err = m_miss.validate().unwrap_err().to_string();
    assert!(
        err.contains("pier P1 at L1") && err.contains("carries no V2 capacity"),
        "expected a missing capacity error, got: {err}"
    );

    // 3. Wall with over: "wall" under a quantity: "capacity" check is refused by name.
    let mut m_wall_over = two_pier_wall_model();
    m_wall_over.hinge_properties.push(HingeProperty {
        id: Id("SH_W".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(300.0)),
        over: Some(CapacityOver::Wall),
        ..HingeProperty::default()
    });
    m_wall_over.areas[0].hinges.push(AreaHinge {
        property: Id("SH_W".into()),
        at: None,
    });
    m_wall_over.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("cap".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: None,
            phi: None,
            factor_on: None,
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let err = m_wall_over.validate().unwrap_err().to_string();
    assert!(
        err.contains("wall area capacity check") && err.contains("not built yet"),
        "expected over \"wall\" refusal, got: {err}"
    );

    // 4. Disallowed fields on quantity: "capacity" check (`at`, `limit`, `force`).
    let mut m_bad = two_pier_wall_model();
    m_bad.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("cap".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: Some(AcceptanceAt::Bottom),
            limit_state: None,
            limit: None,
            force: None,
            gamma: None,
            phi: None,
            factor_on: None,
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let err = m_bad.validate().unwrap_err().to_string();
    assert!(
        err.contains("\"at\" is set on each hinge assignment"),
        "expected at refusal, got: {err}"
    );

    // 5. Capacity check on a model with no capacity-only assignment is refused by name.
    let mut m_empty = two_pier_wall_model();
    m_empty.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("empty_cap".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: None,
            phi: None,
            factor_on: None,
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let err = m_empty.validate().unwrap_err().to_string();
    assert!(
        err.contains("empty_cap") && err.contains("at least one capacity-only"),
        "expected empty capacity check refusal naming check, got: {err}"
    );

    // 6. Frame capacity-only entry whose forces are missing returns an error naming the frame.
    let mut m_no_forces = two_pier_wall_model();
    let b_miss: osab_solver::model::Frame = serde_json::from_str(
        r#"{
  "id": "B_MISS",
  "type": "frame",
  "nodes": ["N1", "N2"],
  "material": "C30",
  "section": "S",
  "hinges": [{ "property": "CAP_V2", "at": 0.5 }]
}"#,
    )
    .expect("parse frame");
    m_no_forces.frames.push(b_miss);
    m_no_forces.hinge_properties.push(HingeProperty {
        id: Id("CAP_V2".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(100.0)),
        ..HingeProperty::default()
    });
    m_no_forces.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("cap_miss".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: None,
            phi: None,
            factor_on: None,
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let grav = CaseData {
        id: Id("G".into()),
        finished: true,
        ..Default::default()
    };
    let eq1 = CaseData {
        id: Id("EQ1".into()),
        finished: true,
        ..Default::default()
    };
    let eq2 = CaseData {
        id: Id("EQ2".into()),
        finished: true,
        ..Default::default()
    };
    let err = design_acc::evaluate(&m_no_forces, &BTreeMap::new(), vec![grav, eq1, eq2])
        .expect_err("missing frame forces must error");
    assert!(
        err.contains("B_MISS") && err.contains("cap_miss"),
        "expected missing frame forces error naming frame and check, got: {err}"
    );

    // Silence unused imports if any future refactor removes them.
    let _ = (
        BeyondLast::Extrapolate,
        Hysteresis::Kinematic,
        BTreeMap::<String, f64>::new(),
        FrameForceData::default(),
    );
}

#[test]
fn cut_beam_interior_capacity_reads_station_by_x_and_doubled_station_takes_larger_ratio() {
    // Simply supported beam of length L = 10 m, cut by intermediate joint NC at x = 2 m (0.2 L).
    // With output_stations min_number = 3, stations are x = [0, 2, 2, 5, 10] m (5 stations total).
    // Under a downward point load P = 150 kN at x = 2 m (a = 2 m, b = 8 m):
    //   R_1 = 0.8 P = 120 kN, R_2 = 0.2 P = 30 kN
    //   At at = 0.5 (target_x = 5.0 m): station 3 at x = 5.0 m, where
    //     |M3(5)| = R_2 * (10 - 5) = 150 kN*m (ratio = 150 / 200 = 0.75).
    //     (Old round(0.5 * 4) = 2 picked x = 2.0 m where |M3(2)| = 240 kN*m — 60% wrong!)
    //   At at = 0.2 (target_x = 2.0 m, doubled stations 1 & 2):
    //     left of cut (station 1):  |V2| = 0.8 * P = 120 kN (ratio 1.20)
    //     right of cut (station 2): |V2| = 0.2 * P = 30 kN  (ratio 0.30)
    //     doubled station must take the larger ratio (1.20).
    let model: Model = serde_json::from_str(
        r#"{
  "version": 5,
  "units": { "length": "m", "force": "kN" },
  "stories": [{ "id": "Base", "z": 0.0 }],
  "materials": [
    { "id": "C30", "E": 30000000.0, "nu": 0.2, "weight": 0.0 }
  ],
  "sections": [
    { "id": "B", "A": 0.2, "I22": 0.002, "I33": 0.008, "As2": 0.16, "As3": 0.16, "J": 0.003 }
  ],
  "nodes": [
    { "id": "N1", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "NC", "x": 2.0, "y": 0.0, "z": 0.0 },
    { "id": "N2", "x": 10.0, "y": 0.0, "z": 0.0 }
  ],
  "supports": [
    { "node": "N1", "fix": ["ux", "uy", "uz", "rx"] },
    { "node": "N2", "fix": ["uy", "uz", "rx"] }
  ],
  "hinge_properties": [
    { "id": "CAP_M3_MID", "type": "single", "behaviour": "capacity", "direction": "M3", "capacity": 200.0 },
    { "id": "CAP_V2_CUT", "type": "single", "behaviour": "capacity", "direction": "V2", "capacity": 100.0 }
  ],
  "frames": [
    {
      "id": "F1",
      "type": "frame",
      "nodes": ["N1", "N2"],
      "material": "C30",
      "section": "B",
      "output_stations": { "min_number": 3 },
      "hinges": [
        { "property": "CAP_M3_MID", "at": 0.5 },
        { "property": "CAP_V2_CUT", "at": 0.2 }
      ]
    }
  ],
  "load_cases": [],
  "masses": [
    { "node": "NC", "ux": 1e-6, "uy": 1e-6, "uz": 1e-6 }
  ],
  "load_patterns": [
    {
      "id": "G_PAT",
      "type": "dead",
      "self_weight": 0.0,
      "node_loads": [{ "node": "NC", "fz": -100.0 }]
    },
    {
      "id": "E_PAT",
      "type": "seismic",
      "self_weight": 0.0,
      "node_loads": [{ "node": "NC", "fz": -50.0 }]
    }
  ],
  "time_functions": [
    { "id": "RAMP", "points": [[0.0, 0.0], [1.0, 1.0]] },
    { "id": "SLOW", "points": [[0.0, 0.0], [1.0, 1.0]] }
  ],
  "ground_motions": [
    { "id": "GM1", "h1": "SLOW" }
  ],
  "history_cases": [
    {
      "id": "G",
      "type": "direct",
      "nonlinear": true,
      "steps": { "count": 4, "dt": 0.25 },
      "loads": [{ "pattern": "G_PAT", "function": "RAMP", "scale": 1.0 }]
    },
    {
      "id": "EQ1",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "G",
      "steps": { "count": 4, "dt": 0.25 },
      "loads": [{ "pattern": "E_PAT", "function": "SLOW", "scale": 1.0 }]
    }
  ],
  "load_combinations": [
    { "id": "SET-mean", "type": "mean", "of": "peaks", "items": [{ "case": "EQ1", "scale": 1.0 }] }
  ],
  "spectrum_functions": [
    { "id": "TARGET", "points": [[0.0, 1.0], [4.0, 1.0]] }
  ],
  "record_sets": [
    {
      "id": "SET",
      "target": { "function": "TARGET", "scale": 1.0 },
      "periods": [0.2, 2.0],
      "motions": ["GM1"],
      "mean": "SET-mean"
    }
  ],
  "acceptance": {
    "checks": [
      {
        "id": "cap_cut",
        "quantity": "capacity",
        "gamma": 1.0,
        "phi": 1.0,
        "factor_on": "total",
        "over": "SET-mean",
        "statistic": "mean"
      }
    ]
  }
}"#,
    )
    .expect("parse cut beam model");

    model.validate().expect("cut beam model must validate");
    let res = solve(&model).expect("solve cut beam model");
    let acc = acceptance(&model, &res).expect("acceptance on cut beam");
    let rows = &acc.checks[0].forces;
    assert_eq!(rows.len(), 2);

    // Total load at end of EQ1 is P = 100 + 50 = 150 kN (tiny mass -> quasi-static).
    // M3 at at = 0.5 (target_x = 5.0 m): station 3 (x = 5.0 m),
    // where |M3(5)| = 0.2 * 150 * 5 = 150 kN*m, ratio = 150 / 200 = 0.75.
    let m3_row = rows
        .iter()
        .find(|r| r.property.as_ref().map(|p| p.0.as_str()) == Some("CAP_M3_MID"))
        .expect("M3 row");
    assert_eq!(m3_row.station, Some(3));
    assert!((m3_row.x.expect("x present") - 5.0).abs() < 1e-9);
    assert!(
        (m3_row.demand - 150.0).abs() < 1e-2,
        "expected M3(5 m) = 150.0 kN*m, got {}",
        m3_row.demand
    );
    assert!(
        (m3_row.usage_ratio - 0.75).abs() < 1e-4,
        "expected M3 usage ratio 0.75, got {}",
        m3_row.usage_ratio
    );

    // V2 at doubled station x = 2.0 m (stations 8 & 9): larger side is |V2| = 0.8 * 150 = 120 kN,
    // ratio = 120 / 100 = 1.20 (smaller side would be 0.2 * 150 = 30 kN, ratio 0.30).
    let v2_row = rows
        .iter()
        .find(|r| r.property.as_ref().map(|p| p.0.as_str()) == Some("CAP_V2_CUT"))
        .expect("V2 row");
    assert!((v2_row.x.expect("x present") - 2.0).abs() < 1e-9);
    assert!(
        (v2_row.demand - 120.0).abs() < 1e-2,
        "expected larger doubled-station V2(2 m) = 120.0 kN, got {}",
        v2_row.demand
    );
    assert!(
        (v2_row.usage_ratio - 1.20).abs() < 1e-4,
        "expected V2 usage ratio 1.20, got {}",
        v2_row.usage_ratio
    );

    // Store parity: x and station match when read from a saved results folder.
    let dir = std::env::temp_dir().join(format!("osab_cut_beam_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut writer = RunWriter::create(&dir, &model).expect("writer");
    let rest = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each");
    writer.finish(&model, rest).expect("finish");
    let mut stored = Stored::open(&dir).expect("open stored");
    let stored_acc = store::acceptance(&mut stored).expect("store acceptance");
    assert_eq!(stored_acc.checks[0].forces.len(), 2);
    for (mem, st) in rows.iter().zip(stored_acc.checks[0].forces.iter()) {
        assert_eq!(mem.station, st.station);
        assert!((mem.x.unwrap() - st.x.unwrap()).abs() < 1e-9);
        assert!((mem.usage_ratio - st.usage_ratio).abs() < 1e-9);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_acceptance_force_checks_exactness_and_refusals() {
    // 1. Force check without `at` defaults to "bottom" (A3): migrated entries must get at = Bottom,
    //    NOT None (which checks max of top and bottom).
    let mut m_no_at = two_pier_wall_model();
    m_no_at.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("pier_v2".into()),
            quantity: AcceptanceQuantity::Force,
            at: None,
            limit_state: None,
            limit: None,
            force: Some("V2".into()),
            gamma: Some(1.0),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: vec![PierCapacity {
                pier: Id("P1".into()),
                story: "L1".into(),
                capacity: CapacitySpec::Value(300.0),
            }],
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let migrated = migrate_acceptance_force_checks(&m_no_at).expect("migrate without at");
    let assigned: Vec<Option<WallHingeAt>> = migrated
        .areas
        .iter()
        .filter(|a| a.pier.as_ref().map(|p| p.0.as_str()) == Some("P1"))
        .flat_map(|a| a.hinges.iter().map(|h| h.at))
        .collect();
    assert!(!assigned.is_empty());
    assert!(
        assigned.iter().all(|&a| a == Some(WallHingeAt::Bottom)),
        "force check without `at` must migrate with at = Bottom, got: {assigned:?}"
    );

    // 2a. Unmatched pier row returns Err with reason (not silently dropped).
    let mut m_bad_pier = m_no_at.clone();
    m_bad_pier.acceptance.as_mut().unwrap().checks[0]
        .piers
        .push(PierCapacity {
            pier: Id("P_MISSING".into()),
            story: "L1".into(),
            capacity: CapacitySpec::Value(100.0),
        });
    let err =
        migrate_acceptance_force_checks(&m_bad_pier).expect_err("unmatched pier must return Err");
    assert!(
        err.contains("P_MISSING") && err.contains("matches no wall"),
        "expected unmatched pier reason, got: {err}"
    );

    // 2b. Unmatched frame target returns Err with reason (not silently dropped).
    let mut m_bad_frame = m_no_at.clone();
    m_bad_frame.acceptance.as_mut().unwrap().checks[0]
        .piers
        .clear();
    m_bad_frame.acceptance.as_mut().unwrap().checks[0]
        .targets
        .push(osab_solver::model::acceptance::ForceTarget::Frame {
            frame: Id("B_NOPE".into()),
            station: 0,
            force: "V2".into(),
            capacity: CapacitySpec::Value(100.0),
        });
    let err = migrate_acceptance_force_checks(&m_bad_frame)
        .expect_err("unmatched frame target must return Err");
    assert!(
        err.contains("B_NOPE") && err.contains("not found"),
        "expected unmatched frame reason, got: {err}"
    );

    // 3a. Two force checks with pier/frame targets return Err (each capacity check covers all entries).
    let mut m_two = m_no_at.clone();
    let mut second = m_no_at.acceptance.as_ref().unwrap().checks[0].clone();
    second.id = Id("pier_v2_second".into());
    m_two.acceptance.as_mut().unwrap().checks.push(second);
    let err = migrate_acceptance_force_checks(&m_two)
        .expect_err("two migratable force checks must return Err");
    assert!(
        err.contains("2 force checks") && err.contains("every capacity-only"),
        "expected two-force-checks reason, got: {err}"
    );

    // 3b. A force check beside an existing capacity-only entry returns Err.
    let mut m_existing = m_no_at.clone();
    m_existing.hinge_properties.push(HingeProperty {
        id: Id("EXISTING_CAP".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::M3,
        has_direction: true,
        capacity: Some(RuleValue::Typed(500.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    m_existing.areas[0].hinges.push(AreaHinge {
        property: Id("EXISTING_CAP".into()),
        at: Some(WallHingeAt::Bottom),
    });
    let err = migrate_acceptance_force_checks(&m_existing)
        .expect_err("force check beside existing capacity entry must return Err");
    assert!(
        err.contains("already has capacity-only"),
        "expected existing-capacity reason, got: {err}"
    );
}

#[test]
fn migrate_acceptance_force_checks_refuses_interior_frame_station_and_migrates_ends() {
    // Simply supported beam L = 10 m, output_stations min_number = 3 (stations 0, 1, 2).
    // Asymmetric distributed load via two point loads? Simpler: uniform gravity/EQ frame load
    // or asymmetric end loads; use a single cantilever or simply supported beam with uniform load
    // (or point load at an uncut frame with different end shears? No, even with uniform load
    // V2 at ends 0 and 2 is nonzero and equal/opposite; or two different capacities at ends 0 and 2).
    let base_json = r#"{
  "version": 5,
  "units": { "length": "m", "force": "kN" },
  "stories": [{ "id": "Base", "z": 0.0 }],
  "materials": [
    { "id": "C30", "E": 30000000.0, "nu": 0.2, "weight": 0.0 }
  ],
  "sections": [
    { "id": "B", "A": 0.2, "I22": 0.002, "I33": 0.008, "As2": 0.16, "As3": 0.16, "J": 0.003 }
  ],
  "nodes": [
    { "id": "N1", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "N2", "x": 10.0, "y": 0.0, "z": 0.0 }
  ],
  "supports": [
    { "node": "N1", "fix": ["ux", "uy", "uz", "rx", "ry", "rz"] }
  ],
  "frames": [
    {
      "id": "F1",
      "type": "frame",
      "nodes": ["N1", "N2"],
      "material": "C30",
      "section": "B",
      "output_stations": { "min_number": 3 }
    }
  ],
  "load_cases": [],
  "masses": [
    { "node": "N2", "ux": 1e-6, "uy": 1e-6, "uz": 1e-6 }
  ],
  "load_patterns": [
    {
      "id": "G_PAT",
      "type": "dead",
      "self_weight": 0.0,
      "node_loads": [{ "node": "N2", "fz": -40.0 }]
    },
    {
      "id": "E_PAT",
      "type": "seismic",
      "self_weight": 0.0,
      "node_loads": [{ "node": "N2", "fz": -20.0 }]
    }
  ],
  "time_functions": [
    { "id": "RAMP", "points": [[0.0, 0.0], [1.0, 1.0]] },
    { "id": "SLOW", "points": [[0.0, 0.0], [1.0, 1.0]] }
  ],
  "ground_motions": [
    { "id": "GM1", "h1": "SLOW" }
  ],
  "history_cases": [
    {
      "id": "G",
      "type": "direct",
      "nonlinear": true,
      "steps": { "count": 4, "dt": 0.25 },
      "loads": [{ "pattern": "G_PAT", "function": "RAMP", "scale": 1.0 }]
    },
    {
      "id": "EQ1",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "G",
      "steps": { "count": 4, "dt": 0.25 },
      "loads": [{ "pattern": "E_PAT", "function": "SLOW", "scale": 1.0 }]
    }
  ],
  "load_combinations": [
    { "id": "SET-mean", "type": "mean", "of": "peaks", "items": [{ "case": "EQ1", "scale": 1.0 }] }
  ],
  "spectrum_functions": [
    { "id": "TARGET", "points": [[0.0, 1.0], [4.0, 1.0]] }
  ],
  "record_sets": [
    {
      "id": "SET",
      "target": { "function": "TARGET", "scale": 1.0 },
      "periods": [0.2, 2.0],
      "motions": ["GM1"],
      "mean": "SET-mean"
    }
  ]
}"#;

    // 1. Interior station (station = 1 of 3) must be refused with a reason.
    let mut m_interior: Model = serde_json::from_str(base_json).unwrap();
    m_interior.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("beam_v2".into()),
            quantity: AcceptanceQuantity::Force,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: Some(1.0),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: Vec::new(),
            targets: vec![osab_solver::model::acceptance::ForceTarget::Frame {
                frame: Id("F1".into()),
                station: 1,
                force: "V2".into(),
                capacity: CapacitySpec::Value(100.0),
            }],
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let err = migrate_acceptance_force_checks(&m_interior)
        .expect_err("interior frame station must be refused");
    assert!(
        err.contains("F1") && err.contains("interior station 1"),
        "expected interior station refusal reason, got: {err}"
    );

    // 2. Both ends (station = 0 and station = 2) migrate cleanly with equal ratios.
    let mut m_ends: Model = serde_json::from_str(base_json).unwrap();
    m_ends.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("beam_ends".into()),
            quantity: AcceptanceQuantity::Force,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: Some(1.0),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: Vec::new(),
            targets: vec![
                osab_solver::model::acceptance::ForceTarget::Frame {
                    frame: Id("F1".into()),
                    station: 0,
                    force: "V2".into(),
                    capacity: CapacitySpec::Value(100.0),
                },
                osab_solver::model::acceptance::ForceTarget::Frame {
                    frame: Id("F1".into()),
                    station: 2,
                    force: "V2".into(),
                    capacity: CapacitySpec::Value(120.0),
                },
            ],
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let m_cap = migrate_acceptance_force_checks(&m_ends).expect("migrate frame ends");
    let ats: Vec<f64> = m_cap.frames[0].hinges.iter().map(|h| h.at).collect();
    assert_eq!(ats, vec![0.0, 1.0], "ends must migrate to at = 0.0 and 1.0");

    let res_force = solve(&m_ends).expect("solve force ends");
    let res_cap = solve(&m_cap).expect("solve cap ends");
    let acc_force = acceptance(&m_ends, &res_force).expect("acceptance force ends");
    let acc_cap = acceptance(&m_cap, &res_cap).expect("acceptance cap ends");

    let f_rows = &acc_force.checks[0].forces;
    let c_rows = &acc_cap.checks[0].forces;
    assert_eq!(f_rows.len(), 2);
    assert_eq!(c_rows.len(), 2);
    for (fr, cr) in f_rows.iter().zip(c_rows.iter()) {
        assert_eq!(fr.kind, ForceTargetKind::Frame);
        assert_eq!(cr.kind, ForceTargetKind::Frame);
        assert_eq!(fr.element, cr.element);
        assert_eq!(fr.station, cr.station);
        assert_eq!(fr.force, cr.force);
        assert!((fr.gravity - cr.gravity).abs() < 1e-12);
        assert!((fr.demand - cr.demand).abs() < 1e-12);
        assert!((fr.capacity - cr.capacity).abs() < 1e-12);
        assert!((fr.usage_ratio - cr.usage_ratio).abs() < 1e-12);
        assert!(
            cr.usage_ratio > 0.4,
            "expected non-trivial ratio, got {}",
            cr.usage_ratio
        );
    }
}

#[test]
fn data_only_horizontal_v2_entry_does_not_disturb_capacity_checks() {
    // 1. A capacity check on a model whose ONLY capacity-only entries are data-only
    //    (horizontal: Some(0.0025), capacity: None) must be refused as
    //    "needs at least one capacity-only hinge assignment".
    let mut m_only_data = two_pier_wall_model();
    m_only_data.hinge_properties.push(HingeProperty {
        id: Id("WALL-V2-HORZ-0.0025".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        horizontal: Some(0.0025),
        capacity: None,
        ..HingeProperty::default()
    });
    m_only_data.areas[0].hinges.push(AreaHinge {
        property: Id("WALL-V2-HORZ-0.0025".into()),
        at: None,
    });
    m_only_data.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("cap_only_data".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: Some(1.0),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let err = m_only_data
        .validate()
        .expect_err("data-only entry alone must not satisfy a capacity check");
    assert!(
        err.to_string()
            .contains("needs at least one capacity-only hinge assignment"),
        "unexpected error: {err}"
    );

    // 2. A data-only wall entry (no `over`, defaulting to "wall") beside a real pier capacity
    //    entry on ANOTHER wall must NOT trigger "wall area capacity check (over \"wall\"): not built yet",
    //    and the capacity check must neither count it nor fail because of it.
    let mut m_beside_other = m_only_data.clone();
    m_beside_other.hinge_properties.push(HingeProperty {
        id: Id("CAP-P2-V2".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(200.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    for a in &mut m_beside_other.areas {
        if a.pier.as_ref().map(|p| p.0.as_str()) == Some("P2") {
            a.hinges.push(AreaHinge {
                property: Id("CAP-P2-V2".into()),
                at: Some(WallHingeAt::Bottom),
            });
        }
    }
    m_beside_other
        .validate()
        .expect("data-only wall entry beside pier capacity on another wall must validate");
    let res_other = solve(&m_beside_other).expect("solve with data-only beside other pier");
    let acc_other = acceptance(&m_beside_other, &res_other).expect("acceptance beside other pier");
    let rows_other = &acc_other.checks[0].forces;
    // Only P2 L1 and P2 L2 rows exist; the data-only entry on P1 L1 is not counted.
    assert_eq!(rows_other.len(), 2);
    assert!(rows_other.iter().all(|r| r.element.0 == "P2"));
    assert!(
        rows_other
            .iter()
            .all(|r| r.property.as_ref().map(|p| p.0.as_str()) == Some("CAP-P2-V2")),
        "data-only entry must not appear in capacity rows: {rows_other:?}"
    );

    // 3. A wall carrying BOTH a data-only V2 entry AND a V2 capacity over its pier must NOT be
    //    refused as "both claim V2" (a data-only entry claims no action), and must produce the
    //    exact pier V2 ratio without counting the data-only entry.
    let mut m_same_wall = m_only_data.clone();
    m_same_wall.hinge_properties.push(HingeProperty {
        id: Id("CAP-P1-V2".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(300.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    for a in &mut m_same_wall.areas {
        if a.pier.as_ref().map(|p| p.0.as_str()) == Some("P1") {
            a.hinges.push(AreaHinge {
                property: Id("CAP-P1-V2".into()),
                at: Some(WallHingeAt::Bottom),
            });
        }
    }
    m_same_wall
        .validate()
        .expect("data-only V2 beside pier V2 capacity on same wall must not conflict");
    let res_same = solve(&m_same_wall).expect("solve same wall");
    let acc_same = acceptance(&m_same_wall, &res_same).expect("acceptance same wall");
    let rows_same = &acc_same.checks[0].forces;
    assert_eq!(rows_same.len(), 2, "only P1 L1 and P1 L2 pier V2 rows");
    assert!(rows_same.iter().all(|r| r.element.0 == "P1"));
    assert!(
        rows_same
            .iter()
            .all(|r| r.property.as_ref().map(|p| p.0.as_str()) == Some("CAP-P1-V2")),
        "data-only V2 must not appear in rows: {rows_same:?}"
    );
}

/// Base model with a fiber-hinged concrete wall (pier `P1`) and a separate concrete column (`C1`,
/// rectangular section `COL400`) under gravity + lateral direct history so wall forces are
/// independent of column hinge assignments.
fn wall_and_column_model() -> Model {
    serde_json::from_str(
        r#"{
  "version": 5,
  "units": { "length": "m", "force": "kN" },
  "stories": [
    { "id": "Base", "z": 0.0 },
    { "id": "L1", "z": 3.0 }
  ],
  "materials": [
    {
      "id": "C30",
      "type": "concrete",
      "E": 30000000.0,
      "nu": 0.2,
      "weight": 0.0,
      "nonlinear": {
        "hysteresis": "concrete",
        "energy_factor": 0.0,
        "points": [[-0.005, -20000.0], [-0.002, -30000.0], [0.0, 0.0], [0.0001, 3000.0], [0.001, 0.0]]
      }
    },
    {
      "id": "R400",
      "type": "steel",
      "E": 200000000.0,
      "nu": 0.3,
      "weight": 0.0,
      "nonlinear": {
        "hysteresis": "kinematic",
        "points": [[-0.05, -450000.0], [-0.002, -400000.0], [0.0, 0.0], [0.002, 400000.0], [0.05, 450000.0]]
      }
    }
  ],
  "sections": [
    {
      "id": "COL400",
      "A": 0.16,
      "I22": 0.0021333333,
      "I33": 0.0021333333,
      "J": 0.0036,
      "As2": 0.1333333333,
      "As3": 0.1333333333,
      "width": 0.4,
      "depth": 0.4
    }
  ],
  "area_sections": [
    { "id": "W250", "material": "C30", "thickness": 0.25, "type": "shell-thin" }
  ],
  "pier_labels": [{ "id": "P1" }],
  "nodes": [
    { "id": "W0", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "W1", "x": 2.0, "y": 0.0, "z": 0.0 },
    { "id": "W2", "x": 2.0, "y": 0.0, "z": 3.0 },
    { "id": "W3", "x": 0.0, "y": 0.0, "z": 3.0 },
    { "id": "C0", "x": 8.0, "y": 0.0, "z": 0.0 },
    { "id": "C1", "x": 8.0, "y": 0.0, "z": 3.0 }
  ],
  "supports": [
    { "node": "W0", "fix": "fixed" },
    { "node": "W1", "fix": "fixed" },
    { "node": "C0", "fix": "fixed" }
  ],
  "frames": [
    {
      "id": "COL1",
      "type": "frame",
      "nodes": ["C0", "C1"],
      "material": "C30",
      "section": "COL400"
    }
  ],
  "areas": [
    {
      "id": "WALL1",
      "nodes": ["W0", "W1", "W2", "W3"],
      "section": "W250",
      "pier": "P1",
      "hinges": [{ "property": "FW1" }]
    }
  ],
  "hinge_properties": [
    {
      "id": "FW1",
      "type": "fiber-wall",
      "thickness": 0.25,
      "concrete": "C30",
      "steel": "R400",
      "vertical": 0.01,
      "strips": { "concrete": 5, "steel": 4 },
      "bars_out_of_concrete": true
    }
  ],
  "masses": [
    { "node": "W2", "ux": 10.0, "uy": 10.0, "uz": 10.0 },
    { "node": "W3", "ux": 10.0, "uy": 10.0, "uz": 10.0 },
    { "node": "C1", "ux": 5.0, "uy": 5.0, "uz": 5.0 }
  ],
  "load_patterns": [
    {
      "id": "G_PAT",
      "type": "dead",
      "self_weight": 0.0,
      "node_loads": [
        { "node": "W2", "fz": -100.0 },
        { "node": "W3", "fz": -100.0 },
        { "node": "C1", "fz": -50.0 }
      ]
    },
    {
      "id": "E_PAT",
      "type": "seismic",
      "self_weight": 0.0,
      "node_loads": [
        { "node": "W2", "fx": 80.0 },
        { "node": "C1", "fx": 20.0 }
      ]
    }
  ],
  "time_functions": [
    { "id": "RAMP", "points": [[0.0, 0.0], [1.0, 1.0]] },
    { "id": "PULSE", "points": [[0.0, 0.0], [0.5, 1.0], [1.0, 0.0]] }
  ],
  "ground_motions": [
    { "id": "GM1", "h1": "PULSE" }
  ],
  "load_cases": [],
  "history_cases": [
    {
      "id": "G",
      "type": "direct",
      "nonlinear": true,
      "steps": { "count": 4, "dt": 0.25 },
      "loads": [{ "pattern": "G_PAT", "function": "RAMP", "scale": 1.0 }]
    },
    {
      "id": "EQ1",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "G",
      "steps": { "count": 4, "dt": 0.25 },
      "loads": [{ "pattern": "E_PAT", "function": "PULSE", "scale": 1.0 }]
    }
  ],
  "load_combinations": [
    { "id": "SET-mean", "type": "mean", "of": "peaks", "items": [{ "case": "EQ1", "scale": 1.0 }] }
  ],
  "spectrum_functions": [
    { "id": "TARGET", "points": [[0.0, 1.0], [4.0, 1.0]] }
  ],
  "record_sets": [
    {
      "id": "SET",
      "target": { "function": "TARGET", "scale": 1.0 },
      "periods": [0.2, 2.0],
      "motions": ["GM1"],
      "mean": "SET-mean"
    }
  ]
}"#,
    )
    .expect("parse wall_and_column_model")
}

fn add_backbone_m3_hinge(m: &mut Model) {
    m.hinge_properties.push(HingeProperty {
        id: Id("BM3".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Backbone,
        direction: HingeDirection::M3,
        has_direction: true,
        points: vec![[0.0, 500.0], [0.005, 510.0], [0.03, 520.0]],
        hysteresis: Hysteresis::Kinematic,
        beyond_last: BeyondLast::Extrapolate,
        ..HingeProperty::default()
    });
    m.frames[0].hinges.push(FrameHinge {
        property: Id("BM3".into()),
        at: 0.05,
        yield_values: None,
    });
}

fn add_data_only_horz_v2(m: &mut Model) {
    m.hinge_properties.push(HingeProperty {
        id: Id("WALL-V2-HORZ-0.0025".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        horizontal: Some(0.0025),
        capacity: None,
        ..HingeProperty::default()
    });
    m.areas[0].hinges.push(AreaHinge {
        property: Id("WALL-V2-HORZ-0.0025".into()),
        at: None,
    });
}

#[test]
fn frame_hinge_with_wall_capacity_entries_meshes_validates_and_solves() {
    // 1a. Frame with a backbone hinge + wall with a data-only entry beside its fiber hinge.
    let mut m_1a_without = wall_and_column_model();
    add_backbone_m3_hinge(&mut m_1a_without);
    let mut m_1a_with = m_1a_without.clone();
    add_data_only_horz_v2(&mut m_1a_with);

    let meshed_1a_without = osab_mesh::mesh(&m_1a_without).expect("mesh 1a without");
    let meshed_1a_with = osab_mesh::mesh(&m_1a_with).expect("mesh 1a with");
    meshed_1a_without
        .model
        .validate()
        .expect("validate meshed 1a without");
    meshed_1a_with
        .model
        .validate()
        .expect("validate meshed 1a with");
    assert_eq!(
        serde_json::to_vec(&meshed_1a_with.model).unwrap(),
        serde_json::to_vec(&meshed_1a_without.model).unwrap(),
        "1a: meshed model with data-only entry must equal the one without to the byte"
    );
    solve(&m_1a_with).expect("solve 1a with");

    // 1b. Frame with a fiber-frame hinge (from hinge_rules) + the same wall with data-only entry.
    let mut m_1b_without = wall_and_column_model();
    let rule: osab_solver::model::HingeRule = serde_json::from_str(
        r#"{
  "id": "FF_COL",
  "type": "fiber-frame",
  "actions": ["P", "M2", "M3"],
  "length": 0.3,
  "section": {
    "rectangle": {
      "b": { "from": "section" },
      "h": { "from": "section" },
      "concrete": { "from": "section" },
      "steel": "R400",
      "cover": 0.05,
      "bars": { "area": 0.000314, "count": [3, 3] },
      "bars_out_of_concrete": true
    }
  }
}"#,
    )
    .expect("parse fiber-frame HingeRule");
    m_1b_without.hinge_rules.push(rule);
    m_1b_without.frames[0].hinges.push(FrameHinge {
        property: Id("FF_COL".into()),
        at: 0.05,
        yield_values: None,
    });
    let mut m_1b_with = m_1b_without.clone();
    add_data_only_horz_v2(&mut m_1b_with);

    let meshed_1b_without = osab_mesh::mesh(&m_1b_without).expect("mesh 1b without");
    let meshed_1b_with = osab_mesh::mesh(&m_1b_with).expect("mesh 1b with");
    meshed_1b_without
        .model
        .validate()
        .expect("validate meshed 1b without");
    meshed_1b_with
        .model
        .validate()
        .expect("validate meshed 1b with");
    assert_eq!(
        serde_json::to_vec(&meshed_1b_with.model).unwrap(),
        serde_json::to_vec(&meshed_1b_without.model).unwrap(),
        "1b: meshed model with data-only entry must equal the one without to the byte"
    );
    solve(&m_1b_with).expect("solve 1b with");

    // 1c. Frame with a backbone hinge + wall with a typed pier capacity and a capacity check:
    //     runs and gives the same ratios as without the frame's hinge assignment.
    let mut m_1c_no_frame_hinge = wall_and_column_model();
    m_1c_no_frame_hinge.hinge_properties.push(HingeProperty {
        id: Id("CAP-P1-V2".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(200.0)),
        over: Some(CapacityOver::Pier),
        ..HingeProperty::default()
    });
    m_1c_no_frame_hinge.areas[0].hinges.push(AreaHinge {
        property: Id("CAP-P1-V2".into()),
        at: Some(WallHingeAt::Bottom),
    });
    m_1c_no_frame_hinge.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("pier_cap".into()),
            quantity: AcceptanceQuantity::Capacity,
            at: None,
            limit_state: None,
            limit: None,
            force: None,
            gamma: Some(1.0),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: Vec::new(),
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });
    let mut m_1c_with_frame_hinge = m_1c_no_frame_hinge.clone();
    add_backbone_m3_hinge(&mut m_1c_with_frame_hinge);

    m_1c_no_frame_hinge
        .validate()
        .expect("validate drawn 1c without frame hinge");
    m_1c_with_frame_hinge
        .validate()
        .expect("validate drawn 1c with frame hinge");
    let mut meshed_1c_no = osab_mesh::mesh(&m_1c_no_frame_hinge).expect("mesh 1c without");
    meshed_1c_no.model.acceptance = None;
    meshed_1c_no
        .model
        .validate()
        .expect("validate meshed 1c without frame hinge");
    let mut meshed_1c_yes = osab_mesh::mesh(&m_1c_with_frame_hinge).expect("mesh 1c with");
    meshed_1c_yes.model.acceptance = None;
    meshed_1c_yes
        .model
        .validate()
        .expect("validate meshed 1c with frame hinge");

    let res_no = solve(&m_1c_no_frame_hinge).expect("solve 1c without frame hinge");
    let res_yes = solve(&m_1c_with_frame_hinge).expect("solve 1c with frame hinge");
    let acc_no = acceptance(&m_1c_no_frame_hinge, &res_no).expect("acceptance 1c without");
    let acc_yes = acceptance(&m_1c_with_frame_hinge, &res_yes).expect("acceptance 1c with");

    let rows_no = &acc_no.checks[0].forces;
    let rows_yes = &acc_yes.checks[0].forces;
    assert_eq!(rows_no.len(), 1);
    assert_eq!(rows_yes.len(), 1);
    assert_eq!(rows_no[0].element, rows_yes[0].element);
    assert_eq!(rows_no[0].story, rows_yes[0].story);
    assert!((rows_no[0].gravity - rows_yes[0].gravity).abs() < 1e-12);
    assert!((rows_no[0].demand - rows_yes[0].demand).abs() < 1e-12);
    assert!((rows_no[0].capacity - rows_yes[0].capacity).abs() < 1e-12);
    assert!((rows_no[0].usage_ratio - rows_yes[0].usage_ratio).abs() < 1e-12);
    assert!(
        rows_yes[0].usage_ratio > 0.1,
        "expected non-trivial pier ratio, got {}",
        rows_yes[0].usage_ratio
    );
}

#[test]
fn migrate_acceptance_force_checks_ignores_data_only_wall_entry() {
    let mut m_clean = two_pier_wall_model();
    m_clean.acceptance = Some(Acceptance {
        checks: vec![AcceptanceCheck {
            id: Id("pier_v2".into()),
            quantity: AcceptanceQuantity::Force,
            at: Some(AcceptanceAt::Bottom),
            limit_state: None,
            limit: None,
            force: Some("V2".into()),
            gamma: Some(1.0),
            phi: Some(1.0),
            factor_on: Some(FactorOn::Earthquake),
            piers: vec![
                PierCapacity {
                    pier: Id("P1".into()),
                    story: "L1".into(),
                    capacity: CapacitySpec::Value(200.0),
                },
                PierCapacity {
                    pier: Id("P2".into()),
                    story: "L1".into(),
                    capacity: CapacitySpec::Value(150.0),
                },
            ],
            targets: Vec::new(),
            over: Id("SET-mean".into()),
            statistic: AcceptanceStatistic::Mean,
        }],
    });

    let mut m_with_data = m_clean.clone();
    add_data_only_horz_v2(&mut m_with_data);

    let mig_clean =
        migrate_acceptance_force_checks(&m_clean).expect("migrate clean model pier list");
    let mig_with_data = migrate_acceptance_force_checks(&m_with_data)
        .expect("data-only entry must not refuse force-check migration");

    // Active capacity entries and migrated acceptance checks match.
    let active_props = |m: &Model| -> Vec<HingeProperty> {
        m.hinge_properties
            .iter()
            .filter(|p| p.is_capacity() && p.capacity.is_some())
            .cloned()
            .collect()
    };
    assert_eq!(active_props(&mig_clean), active_props(&mig_with_data));
    assert_eq!(mig_clean.acceptance, mig_with_data.acceptance);

    // Solving and running acceptance on both yields identical ratios.
    let res_clean = solve(&mig_clean).expect("solve migrated clean");
    let res_data = solve(&mig_with_data).expect("solve migrated with data-only");
    let acc_clean = acceptance(&mig_clean, &res_clean).expect("acceptance clean");
    let acc_data = acceptance(&mig_with_data, &res_data).expect("acceptance with data-only");

    let rows_clean = &acc_clean.checks[0].forces;
    let rows_data = &acc_data.checks[0].forces;
    assert_eq!(rows_clean.len(), 2);
    assert_eq!(rows_data.len(), 2);
    for (rc, rd) in rows_clean.iter().zip(rows_data.iter()) {
        assert_eq!(rc.element, rd.element);
        assert_eq!(rc.story, rd.story);
        assert_eq!(rc.force, rd.force);
        assert_eq!(rc.property, rd.property);
        assert!((rc.gravity - rd.gravity).abs() < 1e-12);
        assert!((rc.demand - rd.demand).abs() < 1e-12);
        assert!((rc.capacity - rd.capacity).abs() < 1e-12);
        assert!((rc.usage_ratio - rd.usage_ratio).abs() < 1e-12);
    }
}
