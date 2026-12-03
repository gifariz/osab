use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn a_failed_final_results_write_removes_the_cases_file() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/portal_frame.osab");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("osab-cli-{}-{stamp}.json", std::process::id()));
    let cases = out.with_extension("json.cases.part");
    fs::create_dir(&out).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_osab"))
        .arg("solve")
        .arg(model)
        .arg("-o")
        .arg(&out)
        .args(["--threads", "1"])
        .output();
    let left_over = cases.try_exists().unwrap();
    if left_over {
        fs::remove_file(&cases).unwrap();
    }
    fs::remove_dir(&out).unwrap();

    let result = result.unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with(&format!("{}: ", out.display())),
        "{stderr}"
    );
    assert!(!left_over, "{} was left behind", cases.display());
}

#[test]
fn import_help_lists_extra_and_force() {
    let result = Command::new(env!("CARGO_BIN_EXE_osab"))
        .arg("import")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8(result.stderr).unwrap();
    let line = stderr
        .lines()
        .find(|line| line.trim_start().starts_with("osab import "))
        .expect("import usage line");
    for option in ["[--extra x.json]", "[--force]"] {
        assert!(line.contains(option), "missing {option} in {line}");
    }
}
