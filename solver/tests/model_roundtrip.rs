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
