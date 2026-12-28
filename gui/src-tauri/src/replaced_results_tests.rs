//! A second window that shows saved results while their folder is replaced: it
//! reads every value anew from the place its own index gives, so it must find out that another folder lies there.

use serde_json::{json, Value};

use super::late_run_tests::{all_kinds, opened, run};
use super::save_results_tests::{model, ran, tree, Saved};
use super::*;

/// The example with results of every sort the window asks for; `scale` changes the numbers only.
fn rich(scale: f64) -> Value {
    let mut m = model(scale);
    m["load_cases"][0]["frame_loads"][0]["w"] = json!(-15.0 * scale);
    m["load_cases"][1]["node_loads"][0]["fx"] = json!(10.0 * scale);
    m["masses"][0]["ux"] = json!(5.0 * scale);
    m
}

/// What each request of the window gives: its name with the answer, or the kind of its error.
fn asked(store: &ResultsStore, m: &Value) -> Vec<(String, Result<Vec<u8>, &'static str>)> {
    let mut all = Vec::new();
    let mut add = |name: String, r: Result<Vec<u8>, ErrorReport>| {
        all.push((name, r.map_err(|e| e.kind)));
    };
    let text = |v: Value| v.to_string().into_bytes();
    let cases = {
        let kept = store.kept();
        json_of(&kept.as_ref().unwrap().summary)["cases"]
            .as_array()
            .unwrap()
            .clone()
    };
    for (i, case) in cases.iter().enumerate() {
        for kind in kinds::KINDS {
            add(format!("{kind} of {i}"), kind_of(i, kind, store));
        }
        if case["steps"].is_object() {
            let v = steps_of(i, store).map(|t| text(serde_json::to_value(t).unwrap()));
            add(format!("steps of {i}"), v);
            let v = histories_of(i, None, store).map(|t| text(serde_json::to_value(t).unwrap()));
            add(format!("histories of {i}"), v);
            add(format!("step 7 of {i}"), step_displacements_of(i, 7, store));
        }
    }
    add("mode 1".into(), mode_of(0, store));
    // Not a saved step, which is read one by one.
    add(
        "make".into(),
        make_in(&[3, 4], "shells", store, &mut |_, _| {}).map(|_| Vec::new()),
    );
    add(
        "acceptance".into(),
        acceptance_of(Some(m.clone()), store, true).map(text),
    );
    all
}

fn json_of(raw: &RawValue) -> Value {
    serde_json::from_str(raw.get()).unwrap()
}

#[test]
fn a_window_whose_results_were_replaced_shows_none_of_the_new_numbers() {
    // Replaced by a saving, by a run of the saved model, and by a run that is still going on or was stopped.
    for how in ["saved", "run", "stopped"] {
        for looked in [false, true] {
            let s = Saved::of(&rich(1.0));
            let own = asked(&ran(&rich(1.0)).0, &rich(1.0));
            let window = ResultsStore::default();
            saved_results(&s.path, &window).unwrap().unwrap();
            if looked {
                // Values asked before: what the window keeps of them must not mix with the new folder.
                let all = asked(&window, &rich(1.0));
                let none: Vec<_> = all.iter().filter(|(_, r)| r.is_err()).collect();
                assert!(none.is_empty(), "{none:?}");
            }
            // The window that puts them there: by a saving, or by a run straight into the folder.
            let other = ResultsStore::default();
            let to = (how != "saved").then_some(&*s.path);
            run(&rich(2.0), to, &other, || ()).unwrap();
            save_with_results(&s.path, rich(2.0), true, &other).unwrap();
            if how == "stopped" {
                // As a run leaves it that did not finish.
                std::fs::remove_file(s.folder.join("window.json")).unwrap();
                let index = s.folder.join("index.json");
                let text = std::fs::read_to_string(&index).unwrap();
                let mut v: Value = serde_json::from_str(&text).unwrap();
                v["partial"] = json!(true);
                std::fs::write(&index, v.to_string()).unwrap();
            }
            let before = tree(&s.folder);
            let wrong: Vec<String> = asked(&window, &rich(1.0))
                .into_iter()
                .filter(|(_, r)| *r != Err("results_replaced"))
                .map(|(name, r)| match r {
                    Ok(v) if own.contains(&(name.clone(), Ok(v.clone()))) => format!("{name}: old"),
                    Ok(_) => format!("{name}: NEW"),
                    Err(kind) => format!("{name}: {kind}"),
                })
                .collect();
            assert!(wrong.is_empty(), "{how}, {looked}: {wrong:#?}");
            // Saving from this window neither: it would write the old summary beside the new values.
            let e = save_with_results(&s.path, rich(1.0), true, &window).unwrap_err();
            assert_eq!(e.kind, "results_replaced", "{}", e.message);
            let beside = s.dir.0.join("b.osab");
            let e = save_with_results(&beside, rich(1.0), true, &window).unwrap_err();
            assert_eq!(e.kind, "results_replaced", "{}", e.message);
            assert!(!s.dir.0.join("b.results").exists());
            assert!(tree(&s.folder) == before, "{how}: the new results changed");
            // Opened again, the file shows the new results, or none when their run did not finish.
            std::fs::write(&s.path, rich(2.0).to_string()).unwrap();
            let new = if how == "stopped" {
                Vec::new()
            } else {
                all_kinds(&ran(&rich(2.0)).0)
            };
            assert!(opened(&s.path) == new, "{how}");
        }
    }
}

#[test]
fn results_replaced_during_a_request_give_no_value_then_or_later() {
    let s = Saved::of(&rich(1.0));
    let window = ResultsStore::default();
    saved_results(&s.path, &window).unwrap().unwrap();
    let aside = s.dir.0.join("aside");
    // Between the first look at the folder and the reading of the value.
    let given = window.ask(
        || Err(no_results(0)),
        |kept| {
            std::fs::rename(&s.folder, &aside).unwrap();
            let (store, _) = ran(&rich(2.0));
            save_with_results(&s.path, rich(2.0), true, &store).unwrap();
            let value = kept.case_kind(0, "primary", false);
            assert!(value.is_ok(), "the value of the new folder is read");
            value
        },
    );
    assert_eq!(given.unwrap_err().kind, "results_replaced");
    // The old folder comes back: what was read meanwhile may be of either, so the file has to be opened again.
    std::fs::remove_dir_all(&s.folder).unwrap();
    std::fs::rename(&aside, &s.folder).unwrap();
    let e = kind_of(0, "primary", &window).unwrap_err();
    assert_eq!(e.kind, "results_replaced");
    assert!(e.message.contains("open the file again"), "{}", e.message);
    std::fs::write(&s.path, rich(1.0).to_string()).unwrap();
    assert!(opened(&s.path) == all_kinds(&ran(&rich(1.0)).0));
    // Removed.
    saved_results(&s.path, &window).unwrap().unwrap();
    std::fs::remove_dir_all(&s.folder).unwrap();
    let e = kind_of(0, "primary", &window).unwrap_err();
    assert_eq!(e.kind, "results_replaced");
}
