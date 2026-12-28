//! The serialized bytes of representative benchmark inputs before the model-module split.
use osab_solver::{api::model_to_json, Error, Model};

#[test]
fn benchmark_json_keeps_its_bytes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/benchmarks");
    for (name, size, hash) in [
        ("b01_cantilever_tip_load", 1105, 0xecd60443fd2a96ea),
        ("b57_load_patterns", 8503, 0x631fb5647b199cf4),
        ("b63_spectrum_columns", 8935, 0x28e70176ed8ae723),
        ("b77_partly_fixed_links", 50887, 0xe0bd15c353aae2ca),
        ("b78_nonprismatic_sections", 17238, 0xb5a3ce673cd40327),
        ("b79_orthotropic_materials", 37577, 0x9c6039929317c3e9),
    ] {
        let input = std::fs::read_to_string(root.join(name).join("model.json")).unwrap();
        let json = model_to_json(&Model::from_json(&input).unwrap());
        let actual = json.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, byte| {
            (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        assert_eq!((json.len(), actual), (size, hash), "{name}");
        assert_eq!(model_to_json(&Model::from_json(&json).unwrap()), json);
    }
}

#[test]
fn the_first_error_follows_the_validation_order() {
    let mut m = Model::from_json(include_str!(
        "../../tests/benchmarks/b01_cantilever_tip_load/model.json"
    ))
    .unwrap();
    let material = m.frames[0].material.clone();
    m.frames[0].material = "missing".into();
    m.supports[0].node = "missing".into();
    m.nodes.push(m.nodes[0].clone());
    let first = |m: &Model| match m.validate() {
        Err(Error::Invalid(message)) => message,
        other => panic!("expected an invalid model, got {other:?}"),
    };
    assert_eq!(first(&m), format!("duplicate node id {}", m.nodes[0].id));
    m.nodes.pop();
    assert_eq!(
        first(&m),
        format!("frame {}: unknown material missing", m.frames[0].id)
    );
    m.frames[0].material = material;
    assert_eq!(first(&m), "support: unknown node missing");
}

#[test]
fn all_benchmarks_keep_their_material_bytes() {
    let mut count = 0;
    for d in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/benchmarks")).unwrap()
    {
        let file = d.unwrap().path().join("model.json");
        if !file.is_file() {
            continue;
        }
        // Drawn polygons are validated as elements only after meshing.
        let m: Model = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        m.check_format().unwrap();
        assert!(m.materials.iter().all(|m| m.nonlinear.is_none()));
        let bytes = model_to_json(&m);
        let again: Model = serde_json::from_str(&bytes).unwrap();
        assert_eq!(model_to_json(&again), bytes, "{}", file.display());
        assert!(serde_json::to_value(&again.materials)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m.get("nonlinear").is_none()));
        count += 1;
    }
    eprintln!("{count} benchmark files");
    assert!(count >= 79);
}

#[test]
fn format_five_signed_material_curves_and_refusals() {
    use serde_json::{json, Value};
    let mut m: Value = serde_json::from_str(include_str!(
        "../../tests/benchmarks/b01_cantilever_tip_load/model.json"
    ))
    .unwrap();
    let original = Model::from_json(&m.to_string()).unwrap();
    m["limit_states"] = json!([{"id":"IO"},{"id":"CP"}]);
    m["materials"][0]["type"] = json!("steel");
    m["materials"][0]["nonlinear"] = json!({"points":[[-0.002,-400000.0],[0.0,0.0],[0.002,400000.0]],
        "from":{"curve":"bilinear","fy":123,"metadata":[true,"test"]},"hysteresis":"pivot",
        "pivot":{"alpha1":10.0,"alpha2":10.0,"beta1":0.7,"beta2":0.7,"eta":0.0},
        "limits":{"IO":{"compression":-0.005,"tension":0.01},"CP":{"compression":-0.02}}});
    let refuse = |v: &Value, why: &str| {
        let err = Model::from_json(&v.to_string()).unwrap_err().to_string();
        assert!(err.contains(why), "{err} expected {why}");
    };
    refuse(&m, "format 5");
    m["version"] = json!(5);
    let model = Model::from_json(&m.to_string()).unwrap();
    assert_eq!(model.format_needed(), 5);
    assert_eq!(
        serde_json::to_value(&model).unwrap()["materials"],
        m["materials"]
    );
    let bytes = model_to_json(&model);
    assert_eq!(model_to_json(&Model::from_json(&bytes).unwrap()), bytes);
    for (key, val, why) in [
        ("points", json!([[0, 0], [1, 1]]), "both sides"),
        ("points", json!([[-1, -1], [0, 1], [1, 1]]), "(0, 0)"),
        ("points", json!([[-1, -1], [1, 1]]), "zero"),
        ("hysteresis", json!("concrete"), "concrete"),
        ("hysteresis", json!("degrading"), "degrading"),
        ("hysteresis", json!("BRB"), "BRB"),
        ("energy_factor", json!(1), "energy_factor"),
        ("limits", json!({"IO":{"compression":0.1}}), "IO"),
        (
            "pivot",
            json!({"alpha1":10,"alpha2":10,"beta1":0.7,"beta2":0.7,"eta":0.2}),
            "eta",
        ),
    ] {
        let mut bad = m.clone();
        bad["materials"][0]["nonlinear"][key] = val;
        refuse(&bad, why);
    }
    m["materials"][0]
        .as_object_mut()
        .unwrap()
        .remove("nonlinear");
    assert_eq!(
        Model::from_json(&m.to_string()).unwrap().format_needed(),
        original.format_needed()
    );
}
