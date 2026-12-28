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

#[test]
fn solve_writes_the_run_log_beside_the_model_or_where_named() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/portal_frame.osab");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("osab-cli-log-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let model = dir.join("portal.osab");
    fs::copy(&example, &model).unwrap();
    let solve = |extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_osab"))
            .arg("solve")
            .arg(&model)
            .args(extra)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let plain = solve(&[]);
    assert!(!dir.join("portal.log").exists());
    // Beside the model: the summary is the same.
    assert_eq!(solve(&["--log"]), plain);
    let beside = fs::read_to_string(dir.join("portal.log")).unwrap();
    // Where named.
    let named = dir.join("named.log");
    solve(&["--log", named.to_str().unwrap(), "--threads", "1"]);
    let text = fs::read_to_string(&named).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    for log in [&beside, &text] {
        assert!(log.starts_with("model file: "), "{log}");
        assert!(log.contains("Conditioning"), "{log}");
        assert!(
            log.trim_end()
                .lines()
                .last()
                .unwrap()
                .starts_with("Run finished"),
            "{log}"
        );
    }
}

#[test]
fn solve_runs_frame_hinge_monitors_and_writes_history() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("osab-cli-hinges-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let model = dir.join("hinge_push.osab");
    let results = dir.join("hinge_push.results");
    fs::write(
        &model,
        r#"{
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "C25", "E": 25000000.0, "nu": 0.2}],
            "sections": [{
                "id": "S300", "A": 0.09, "I22": 0.000675, "I33": 0.000675,
                "J": 0.0011390625, "As2": 0.075, "As3": 0.075
            }],
            "nodes": [{"id": "1"}, {"id": "2", "z": 4.0}],
            "supports": [{"node": "1", "fix": "fixed"}],
            "hinge_properties": [{
                "id": "H-M3", "type": "moment-rotation", "direction": "M3",
                "points": [[0.002, 20.0], [0.022, 30.0], [0.042, 12.0], [0.102, 10.0]],
                "beyond_last": "extrapolate", "hysteresis": "kinematic"
            }],
            "frames": [{
                "id": "C1", "type": "frame", "nodes": ["1", "2"],
                "material": "C25", "section": "S300",
                "hinges": [{"property": "H-M3", "at": 0.05}]
            }],
            "monitors": [
                {"id": "h_m3", "frame": "C1", "hinge": 0, "measure": "force.M3"},
                {"id": "h_r3", "frame": "C1", "hinge": 0, "measure": "deformation.R3"},
                {"id": "h_pr3", "frame": "C1", "hinge": 0, "measure": "plastic.R3"}
            ],
            "load_patterns": [{"id": "LAT", "node_loads": [{"node": "2", "fx": 1.0}]}],
            "load_cases": [{
                "id": "PUSH",
                "loads": [{"pattern": "LAT"}],
                "nonlinear": {
                    "control": {"type": "displacement", "joint": "2", "dof": "UX", "target": 0.44},
                    "save": {"min_steps": 20, "max_steps": 200}
                }
            }]
        }"#,
    )
    .unwrap();

    let solve = Command::new(env!("CARGO_BIN_EXE_osab"))
        .arg("solve")
        .arg(&model)
        .arg("-o")
        .arg(&results)
        .args(["--threads", "1"])
        .output()
        .unwrap();
    assert!(
        solve.status.success(),
        "osab solve failed: {}",
        String::from_utf8_lossy(&solve.stderr)
    );

    let hist = Command::new(env!("CARGO_BIN_EXE_osab"))
        .arg("results")
        .arg(&results)
        .args(["history", "--case", "PUSH"])
        .output()
        .unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        hist.status.success(),
        "osab results history failed: {}",
        String::from_utf8_lossy(&hist.stderr)
    );
    let csv = String::from_utf8(hist.stdout).unwrap();
    let mut lines = csv.lines();
    let header = lines.next().expect("csv header");
    assert!(
        header.contains("h_m3") && header.contains("h_r3") && header.contains("h_pr3"),
        "{header}"
    );
    let last_line = lines.last().expect("last history row");
    let cols: Vec<&str> = last_line.split(',').collect();
    let m3: f64 = cols[cols.len() - 3].parse().unwrap();
    let r3: f64 = cols[cols.len() - 2].parse().unwrap();
    let pr3: f64 = cols[cols.len() - 1].parse().unwrap();
    let rel_m3 = (m3 - 9.5683872).abs() / 9.5683872;
    let rel_r3 = (r3 - 0.11494838).abs() / 0.11494838;
    eprintln!(
        "9a osab solve hinge monitors: header=\"{header}\", last_row=\"{last_line}\", \
         rel_m3={rel_m3:.3e}, rel_r3={rel_r3:.3e}"
    );
    assert!(rel_m3 < 5.85e-5, "m3={m3} rel={rel_m3:.3e}");
    assert!(rel_r3 < 5.85e-5, "r3={r3} rel={rel_r3:.3e}");
    assert!((pr3 - (r3 - m3 * 5.1e-9)).abs() < 1e-11, "pr3={pr3}");
}

#[test]
fn solve_runs_nonlinear_direct_history_folder_history_get_and_units() {
    use serde_json::Value;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("osab-cli-nl-direct-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir).unwrap();

    let make_model_json = |n_mm: bool| -> String {
        let fl: f64 = if n_mm { 1000.0 } else { 1.0 };
        let ll: f64 = if n_mm { 1000.0 } else { 1.0 };
        let ml = fl * ll;
        let el = fl / (ll * ll);
        let al = ll * ll;
        let il = ll.powi(4);
        let kl = fl / ll;
        let pulse: Vec<[f64; 2]> = (0..=40)
            .map(|k| {
                let t = k as f64 * 0.01;
                let v = (2.0 * std::f64::consts::PI * t / 0.4).sin();
                [t, v]
            })
            .collect();
        let units = if n_mm {
            serde_json::json!({"force": "N", "length": "mm"})
        } else {
            serde_json::json!({"force": "kN", "length": "m"})
        };
        serde_json::json!({
            "version": 5,
            "units": units,
            "materials": [{"id": "C25", "E": 25_000_000.0 * el, "nu": 0.2, "weight": 0.0}],
            "sections": [{
                "id": "S300",
                "A": 0.09 * al,
                "I22": 0.000675 * il,
                "I33": 0.000675 * il,
                "J": 0.0011390625 * il,
                "As2": 0.075 * al,
                "As3": 0.075 * al
            }],
            "nodes": [
                {"id": "base", "z": 0.0},
                {"id": "tip",  "z": 4.0 * ll},
                {"id": "anc",  "x": -ll, "z": 4.0 * ll}
            ],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "anc",  "fix": "fixed"},
                {"node": "tip",  "fix": ["uy", "rx", "rz"]}
            ],
            "hinge_properties": [{
                "id": "H_M3",
                "type": "moment-rotation",
                "direction": "M3",
                "points": [[0.0, 20.0 * ml], [0.02, 30.0 * ml], [0.04, 15.0 * ml], [0.08, 12.0 * ml]],
                "hysteresis": "kinematic"
            }],
            "frames": [{
                "id": "C1",
                "type": "frame",
                "nodes": ["base", "tip"],
                "material": "C25",
                "section": "S300",
                "hinges": [{"property": "H_M3", "at": 0.05}]
            }],
            "link_properties": [{
                "id": "PL",
                "stiffness": {"U1": 200.0 * kl},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [
                            [-0.08 * ll, -7.0 * fl],
                            [-0.02 * ll, -4.0 * fl],
                            [0.0, 0.0],
                            [0.02 * ll, 4.0 * fl],
                            [0.08 * ll, 7.0 * fl]
                        ]
                    }
                }
            }],
            "links": [{"id": "L1", "type": "linear", "nodes": ["anc", "tip"], "property": "PL"}],
            "masses": [{"node": "tip", "ux": 10.0 * kl}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "modal": {"id": "Modal", "modes": 1},
            "monitors": [
                {"id": "tip_ux", "joint": "tip", "dof": "UX"},
                {"id": "link_p", "link": "L1", "measure": "force.P"},
                {"id": "h_m3",   "frame": "C1", "hinge": 0, "measure": "force.M3"}
            ],
            "load_patterns": [
                {"id": "GRAV", "node_loads": [{"node": "tip", "fz": -50.0 * fl}]},
                {"id": "LAT",  "node_loads": [{"node": "tip", "fx": 5.0 * fl}]}
            ],
            "load_cases": [
                {"id": "G",    "loads": [{"pattern": "GRAV"}], "nonlinear": {"geometry": "p-delta"}},
                {"id": "STAT", "loads": [{"pattern": "LAT"}]}
            ],
            "time_functions": [{"id": "PULSE", "points": pulse}],
            "history_cases": [
                {
                    "id": "MOD_H",
                    "type": "modal",
                    "modal": "Modal",
                    "loads": [{"dir": "X", "function": "PULSE", "scale": 2.0 * ll}],
                    "steps": {"count": 40, "dt": 0.01},
                    "damping": {"modal": {"ratio": 0.05}}
                },
                {
                    "id": "NL_DH",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "G",
                    "geometry": "p-delta",
                    "loads": [{"dir": "X", "function": "PULSE", "scale": 6.0 * ll}],
                    "steps": {"count": 40, "dt": 0.01},
                    "integration": {"method": "newmark"},
                    "damping": {"rayleigh": {"mass": 0.1, "stiffness": 0.002}}
                }
            ],
            "load_combinations": [
                {"id": "LA_SN", "type": "linear-add", "items": [{"case": "STAT", "scale": 1.0}, {"case": "NL_DH", "scale": 1.0}]},
                {"id": "LA_NS", "type": "linear-add", "items": [{"case": "NL_DH", "scale": 1.0}, {"case": "STAT", "scale": 1.0}]},
                {"id": "ENV_SN", "type": "envelope",  "items": [{"case": "STAT", "scale": 1.0}, {"case": "NL_DH", "scale": 1.0}]}
            ]
        })
        .to_string()
    };

    let model_knm = dir.join("nl_knm.osab");
    let model_nmm = dir.join("nl_nmm.osab");
    let res_folder = dir.join("nl_knm.results");
    let res_json = dir.join("nl_knm.json");
    let res_nmm = dir.join("nl_nmm.results");
    fs::write(&model_knm, make_model_json(false)).unwrap();
    fs::write(&model_nmm, make_model_json(true)).unwrap();

    let run_cli = |args: &[&str]| -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_osab"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "osab {:?} failed:\n{}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };

    // 1. Solve into a results folder with --only displacements, and also into single JSON.
    run_cli(&[
        "solve",
        model_knm.to_str().unwrap(),
        "-o",
        res_folder.to_str().unwrap(),
        "--only",
        "displacements",
        "--threads",
        "1",
    ]);
    run_cli(&[
        "solve",
        model_knm.to_str().unwrap(),
        "-o",
        res_json.to_str().unwrap(),
        "--threads",
        "1",
    ]);

    // Check folder version is 12 (components written).
    let idx: Value =
        serde_json::from_str(&fs::read_to_string(res_folder.join("index.json")).unwrap()).unwrap();
    assert_eq!(idx["version"], serde_json::json!(12));

    // 2. Read back with `osab results <dir> history` and `osab results <dir> get` (including replay for MOD_H).
    let csv_knm = run_cli(&[
        "results",
        res_folder.to_str().unwrap(),
        "history",
        "--case",
        "NL_DH",
    ]);
    let lines_knm: Vec<&str> = csv_knm.lines().collect();
    assert_eq!(lines_knm[0], "number,level,time,tip_ux,link_p,h_m3");
    assert_eq!(lines_knm.len(), 42); // header + 41 steps (0..=40)

    let nl_max_pri: Value = serde_json::from_str(&run_cli(&[
        "results",
        res_folder.to_str().unwrap(),
        "get",
        "--case",
        "NL_DH",
        "--step",
        "max",
        "--kind",
        "primary",
    ]))
    .unwrap();
    assert!(
        !nl_max_pri["components"].as_array().unwrap().is_empty(),
        "NL_DH primary must carry components"
    );

    let la_sn_fr: Value = serde_json::from_str(&run_cli(&[
        "results",
        res_folder.to_str().unwrap(),
        "get",
        "--case",
        "LA_SN",
        "--step",
        "max",
        "--kind",
        "frames",
    ]))
    .unwrap();
    let la_ns_fr: Value = serde_json::from_str(&run_cli(&[
        "results",
        res_folder.to_str().unwrap(),
        "get",
        "--case",
        "LA_NS",
        "--step",
        "max",
        "--kind",
        "frames",
    ]))
    .unwrap();
    assert_eq!(la_sn_fr["frames"], la_ns_fr["frames"]);

    let env_fr: Value = serde_json::from_str(&run_cli(&[
        "results",
        res_folder.to_str().unwrap(),
        "get",
        "--case",
        "ENV_SN",
        "--step",
        "max",
        "--kind",
        "frames",
    ]))
    .unwrap();
    assert!(!env_fr["frames"].as_array().unwrap().is_empty());

    // Replay MOD_H frames from the displacements-only folder (must succeed alongside G and NL_DH).
    let mod_fr: Value = serde_json::from_str(&run_cli(&[
        "results",
        res_folder.to_str().unwrap(),
        "get",
        "--case",
        "MOD_H",
        "--step",
        "max",
        "--kind",
        "frames",
    ]))
    .unwrap();
    let full_json: Value = serde_json::from_str(&fs::read_to_string(&res_json).unwrap()).unwrap();
    let ref_mod_max = full_json["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "MOD_H" && c["step"] == "max")
        .unwrap();
    assert_eq!(mod_fr["frames"], ref_mod_max["frames"]);

    // 3. Solve the (N, mm) model via `osab solve` and verify `history` and `get` match scaled (kN, m).
    run_cli(&[
        "solve",
        model_nmm.to_str().unwrap(),
        "-o",
        res_nmm.to_str().unwrap(),
        "--threads",
        "1",
    ]);
    let csv_nmm = run_cli(&[
        "results",
        res_nmm.to_str().unwrap(),
        "history",
        "--case",
        "NL_DH",
    ]);
    let lines_nmm: Vec<&str> = csv_nmm.lines().collect();
    assert_eq!(lines_nmm.len(), lines_knm.len());
    let parse_row = |s: &str| -> Vec<f64> {
        s.split(',')
            .skip(3)
            .map(|x| x.parse::<f64>().unwrap())
            .collect()
    };
    let last_knm = parse_row(lines_knm.last().unwrap());
    let last_nmm = parse_row(lines_nmm.last().unwrap());
    for (i, &sc) in [1e3_f64, 1e3, 1e6].iter().enumerate() {
        let want = last_knm[i] * sc;
        let rel = (last_nmm[i] - want).abs() / want.abs().max(sc * 1e-6);
        assert!(
            rel < 1e-9,
            "CLI N/mm history col {i}: got={} want={want} rel={rel:.3e}",
            last_nmm[i]
        );
    }

    let nl_max_nmm_pri: Value = serde_json::from_str(&run_cli(&[
        "results",
        res_nmm.to_str().unwrap(),
        "get",
        "--case",
        "NL_DH",
        "--step",
        "max",
        "--kind",
        "primary",
    ]))
    .unwrap();
    let tip_ux_of = |v: &Value| -> f64 {
        v["displacements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["node"] == "tip")
            .unwrap()["ux"]
            .as_f64()
            .unwrap()
    };
    let ux_knm = tip_ux_of(&nl_max_pri);
    let ux_nmm = tip_ux_of(&nl_max_nmm_pri);
    assert!(
        (ux_nmm - ux_knm * 1e3).abs() <= 1e-9 * (ux_knm.abs() * 1e3),
        "CLI N/mm tip ux={ux_nmm} vs 1000*kN/m={}",
        ux_knm * 1e3
    );

    fs::remove_dir_all(&dir).unwrap();
}
