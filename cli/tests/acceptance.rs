//! `osab results <folder> acceptance`: a check that finds nothing to check is named with its reason beside the results,
//! which stay readable by a program.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

#[test]
fn checks_with_nothing_to_check_are_named() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/acceptance.json");
    let mut model: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture).unwrap()).unwrap();
    model.as_object_mut().unwrap().remove("stories");
    let check = |id: &str, quantity: &str| json!({"id": id, "quantity": quantity, "over": "SET-mean", "statistic": "max"});
    let mut checks = [
        check("parts CP", "components"),
        check("parts LS", "components"),
        check("drifts", "story_drift"),
    ];
    checks[0]["limit_state"] = json!("CP");
    checks[1]["limit_state"] = json!("LS");
    checks[2]["limit"] = json!(0.02);
    model["acceptance"]["checks"] = json!(checks);

    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("nothing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("model.json");
    std::fs::write(&file, model.to_string()).unwrap();
    let osab = |args: &[&Path]| -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_osab"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    };
    let results = dir.join("model.results");
    osab(&["solve".as_ref(), &file, "-o".as_ref(), &results]);

    let notes = |out: &Output| -> Vec<String> {
        let text = String::from_utf8(out.stderr.clone()).unwrap();
        text.lines().map(String::from).collect()
    };
    let expected = [
        "note: acceptance check parts LS: nothing to check: no component has a limit for LS",
        "note: acceptance check drifts: nothing to check: the model has no stories",
    ];
    let printed = osab(&["results".as_ref(), &results, "acceptance".as_ref()]);
    assert_eq!(notes(&printed), expected);
    let answer: Value = serde_json::from_slice(&printed.stdout).unwrap();
    let status = |k: usize| answer["checks"][k]["status"].clone();
    assert_eq!(
        [status(0), status(1), status(2)],
        ["ok", "nothing_to_check", "nothing_to_check"]
    );

    let written = dir.join("acceptance.json");
    let out = osab(&[
        "results".as_ref(),
        &results,
        "acceptance".as_ref(),
        "-o".as_ref(),
        &written,
    ]);
    assert_eq!(notes(&out), expected);
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&written).unwrap()).unwrap();
    assert_eq!(file, answer);
    let _ = std::fs::remove_dir_all(&dir);
}
