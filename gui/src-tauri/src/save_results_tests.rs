//! Saving results over those saved before: while another program has a file of them open, and what the next opening
//! finds when a saving did not come to its end.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use osab_engine::store::Stored;
use serde_json::{json, Value};

use super::late_run_tests::{all_kinds, opened, run, Dir};
use super::{save_with_results, ResultsStore};

/// The example portal with a history case under a ground acceleration times `scale`: its results folder has files and
/// the case's own folder.
pub(super) fn model(scale: f64) -> Value {
    let mut model: Value =
        serde_json::from_str(include_str!("../../../examples/portal_frame.osab")).unwrap();
    model["version"] = json!(3);
    let mass = |node: &str| json!({ "node": node, "ux": 5, "uy": 5 });
    let values: Vec<f64> = (0..30).map(|i| (f64::from(i) * 0.3).sin() * 0.2).collect();
    model["masses"] = json!([mass("2"), mass("3")]);
    model["modal"] = json!({ "id": "Modal", "modes": 3 });
    model["time_functions"] = json!([{ "id": "H", "dt": 0.01, "values": values }]);
    model["history_cases"] = json!([{
        "id": "TH", "type": "modal", "loads": [{ "dir": "X", "function": "H", "scale": scale }],
        "steps": { "count": 20, "dt": 0.01 }, "output": { "snapshots": { "times": [0.1] } }
    }]);
    model
}

/// Every file below `dir` with its bytes.
pub(super) fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn add(dir: &Path, under: &str, all: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let name = format!("{under}{}", e.file_name().to_string_lossy());
            if e.path().is_dir() {
                add(&e.path(), &format!("{name}/"), all);
            } else {
                all.insert(name, std::fs::read(e.path()).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    add(dir, "", &mut all);
    all
}

fn names(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().collect()
}

fn write_tree(dir: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

/// The first half of a folder's files, as a copying or a removal that was ended leaves them.
fn half(files: &BTreeMap<String, Vec<u8>>, first: bool) -> BTreeMap<String, Vec<u8>> {
    let n = files.len() / 2;
    let all = files.iter().map(|(k, v)| (k.clone(), v.clone()));
    if first {
        all.take(n).collect()
    } else {
        all.skip(n).collect()
    }
}

/// A results store with the results of a run of `m`, not saved yet, and the files they have to be saved as: the run's
/// own, and the window's summary.
pub(super) fn ran(m: &Value) -> (ResultsStore, BTreeMap<String, Vec<u8>>) {
    let store = ResultsStore::default();
    run(m, None, &store, || ()).unwrap();
    all_kinds(&store);
    let files = {
        let kept = store.kept();
        let kept = kept.as_ref().unwrap();
        let mut files = tree(kept.dir());
        let summary = kept.summary.get().as_bytes().to_vec();
        assert!(files.insert("window.json".into(), summary).is_none());
        files
    };
    (store, files)
}

/// A model file with saved results.
pub(super) struct Saved {
    pub(super) dir: Dir,
    pub(super) path: PathBuf,
    pub(super) folder: PathBuf,
    pub(super) old: BTreeMap<String, Vec<u8>>,
}

impl Saved {
    pub(super) fn new() -> Saved {
        Saved::of(&model(1.0))
    }

    pub(super) fn of(m: &Value) -> Saved {
        let dir = Dir::new();
        let path = dir.0.join("a.osab");
        let (store, old) = ran(m);
        save_with_results(&path, m.clone(), true, &store).unwrap();
        let folder = dir.0.join("a.results");
        Saved {
            dir,
            path,
            folder,
            old,
        }
    }

    /// What lies beside the model file, without the file itself.
    pub(super) fn beside(&self) -> Vec<String> {
        let all = std::fs::read_dir(&self.dir.0).unwrap();
        let mut names: Vec<String> = all
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n != "a.osab")
            .collect();
        names.sort();
        names
    }
}

/// Files of the example's results: the index, one among the others, one in a case's own folder.
#[cfg(windows)]
const HELD: [&str; 3] = ["index.json", "u.bin", "cases/0/steps.bin"];

/// `file` open here so that no other opening, renaming or removal of it is allowed.
#[cfg(windows)]
fn hold(file: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut how = std::fs::OpenOptions::new();
    how.read(true).share_mode(0).open(file).unwrap()
}

#[test]
fn saved_results_are_the_runs_files_byte_for_byte() {
    let s = Saved::new();
    assert!(tree(&s.folder) == s.old, "saved where no results were");
    assert!(s.old.keys().any(|n| n.starts_with("cases/")));
    let (store, new) = ran(&model(2.0));
    assert!(new != s.old);
    save_with_results(&s.path, model(2.0), true, &store).unwrap();
    assert!(tree(&s.folder) == new, "saved over the old results");
    // Saved once more, from the folder they lie in now.
    save_with_results(&s.path, model(2.0), true, &store).unwrap();
    assert!(tree(&s.folder) == new);
    assert_eq!(s.beside(), ["a.results"]);
}

#[cfg(windows)]
#[test]
fn a_file_of_the_old_results_held_for_a_moment_does_not_stop_saving() {
    for name in HELD {
        let s = Saved::new();
        let (store, new) = ran(&model(2.0));
        let shown = all_kinds(&store);
        // Held only now: the computation takes longer than the holding.
        let held = hold(&s.folder.join(name));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(held);
        });
        let saved = save_with_results(&s.path, model(2.0), true, &store);
        release.join().unwrap();
        assert_eq!(saved, Ok(()), "{name}");
        assert!(tree(&s.folder) == new, "{name}");
        assert!(all_kinds(&store) == shown && opened(&s.path) == shown);
        assert_eq!(s.beside(), ["a.results"]);
    }
}

#[cfg(windows)]
#[test]
fn results_that_cannot_be_replaced_leave_the_old_ones_and_those_on_screen() {
    for name in HELD {
        let s = Saved::new();
        let of_old = opened(&s.path);
        let (store, new) = ran(&model(2.0));
        let shown = all_kinds(&store);
        let held = hold(&s.folder.join(name));
        let began = Instant::now();
        let e = save_with_results(&s.path, model(2.0), true, &store).unwrap_err();
        // It gives up after a while (2 s for a step; a full computer takes longer over the rest).
        assert!(began.elapsed() < Duration::from_secs(60), "{name}");
        assert_eq!(e.kind, "results_held", "{name}: {}", e.message);
        assert!(e.message.contains("a.results"), "{}", e.message);
        drop(held);
        // The old ones: every file as it was, and they open with their model.
        assert!(tree(&s.folder) == s.old, "{name}: the old results changed");
        assert_eq!(s.beside(), ["a.results"]);
        // The model itself is saved: the old results are not opened as its own.
        assert!(opened(&s.path).is_empty());
        save_with_results(&s.path, model(1.0), false, &store).unwrap();
        assert!(!of_old.is_empty() && opened(&s.path) == of_old, "{name}");
        // Those on screen still give every value, and are saved once the file is free.
        assert!(all_kinds(&store) == shown, "{name}");
        save_with_results(&s.path, model(2.0), true, &store).unwrap();
        assert!(tree(&s.folder) == new && opened(&s.path) == shown, "{name}");
    }
}

#[test]
fn what_an_ended_saving_left_does_not_disturb_the_next() {
    let (_, new) = ran(&model(2.0));
    // A copy that was not finished, beside old results that were not touched yet; a removal that was not finished,
    // beside new ones that are in place.
    for (side, first) in [("a.results-new", true), ("a.results-replaced", false)] {
        let s = Saved::new();
        let of_old = opened(&s.path);
        write_tree(&s.dir.0.join(side), &half(&new, first));
        write_tree(
            &s.dir.0.join(side),
            &[("of_no_run.bin".to_string(), vec![1; 9])].into(),
        );
        assert!(!of_old.is_empty() && opened(&s.path) == of_old, "{side}");
        let (store, files) = ran(&model(2.0));
        let shown = all_kinds(&store);
        save_with_results(&s.path, model(2.0), true, &store).unwrap();
        assert!(tree(&s.folder) == files && opened(&s.path) == shown);
        assert_eq!(s.beside(), ["a.results"], "{side}");
    }
}

#[test]
fn a_saving_ended_part_way_leaves_one_whole_folder_or_none() {
    let (store, new) = ran(&model(2.0));
    let of_new = all_kinds(&store);
    // The old folder is aside and the new one not in its place yet: the new one is whole, and taken.
    let s = Saved::new();
    std::fs::rename(&s.folder, s.dir.0.join("a.results-replaced")).unwrap();
    write_tree(&s.dir.0.join("a.results-new"), &new);
    std::fs::write(&s.path, model(2.0).to_string()).unwrap();
    assert!(opened(&s.path) == of_new);
    assert!(tree(&s.folder) == new);
    // Only the old one is left, aside: it comes back.
    let s = Saved::new();
    let of_old = opened(&s.path);
    std::fs::rename(&s.folder, s.dir.0.join("a.results-replaced")).unwrap();
    assert!(!of_old.is_empty() && opened(&s.path) == of_old);
    assert!(tree(&s.folder) == s.old);
    // No old one, and a copy that was not finished, at any file: none is opened, and the next saving is not disturbed.
    for n in [1, new.len() / 2, new.len() - 1] {
        let s = Saved::new();
        std::fs::remove_dir_all(&s.folder).unwrap();
        std::fs::write(&s.path, model(2.0).to_string()).unwrap();
        let part = new.iter().filter(|(k, _)| *k != "index.json").take(n);
        let part = part.map(|(k, v)| (k.clone(), v.clone())).collect();
        write_tree(&s.dir.0.join("a.results-new"), &part);
        assert!(opened(&s.path).is_empty(), "{n} files");
        let (store, files) = ran(&model(2.0));
        save_with_results(&s.path, model(2.0), true, &store).unwrap();
        assert!(tree(&s.folder) == files);
        assert_eq!(s.beside(), ["a.results"]);
    }
}

/// The folder a program started by the test below saves in, over and over, until it is ended.
const UNTIL_ENDED: &str = "OSAB_TEST_SAVE_UNTIL_ENDED";

#[test]
fn saves_until_it_is_ended() {
    let Some(dir) = std::env::var_os(UNTIL_ENDED) else {
        return;
    };
    let path = PathBuf::from(dir).join("a.osab");
    for scale in [2.0, 1.0].into_iter().cycle() {
        let m = model(scale);
        let store = ResultsStore::default();
        run(&m, None, &store, || ()).unwrap();
        all_kinds(&store);
        save_with_results(&path, m, true, &store).unwrap();
    }
}

#[test]
fn a_program_ended_while_it_saves_leaves_a_model_and_one_whole_folder() {
    let whole = [ran(&model(1.0)).1, ran(&model(2.0)).1];
    let ends = std::env::var("OSAB_TEST_ENDS").map_or(6, |n| n.parse().unwrap());
    let s = Saved::new();
    for k in 0..ends {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "save_results_tests::saves_until_it_is_ended"])
            .env(UNTIL_ENDED, &s.dir.0)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(250 + 37 * (k % 23)));
        assert!(child.try_wait().unwrap().is_none(), "it stopped by itself");
        child.kill().unwrap();
        child.wait().unwrap();
        let text = std::fs::read_to_string(&s.path).unwrap();
        let file: Value = serde_json::from_str(&text).expect("the model file is whole");
        let own = usize::from(file["history_cases"][0]["loads"][0]["scale"] == 2.0);
        let shown = !opened(&s.path).is_empty();
        // Opened or not, what lies there is one of the two saved, whole.
        let there = tree(&s.folder);
        let which = whole.iter().position(|w| *w == there);
        assert!(which.is_some(), "end {k}: {:?}", s.beside());
        assert_eq!(shown, which == Some(own), "end {k}");
    }
}

/// The folder two programs started by the test below save results in at the same time, until they are ended.
const TWO_UNTIL_ENDED: &str = "OSAB_TEST_TWO_SAVE_UNTIL_ENDED";

#[test]
fn saves_results_beside_another_until_it_is_ended() {
    let Some(dir) = std::env::var_os(TWO_UNTIL_ENDED) else {
        return;
    };
    let path = PathBuf::from(dir).join("a.osab");
    for scale in [2.0, 1.0].into_iter().cycle() {
        let (store, _) = ran(&model(scale));
        let own: osab_solver::Model = serde_json::from_value(model(scale)).unwrap();
        let saved = store.ask(
            || panic!("no results"),
            |results| crate::results_store::save(&path, &own, results),
        );
        // The other program may be reading or replacing them just now; nothing else may go wrong.
        match saved {
            Ok(saved) => assert!(saved),
            Err(e) => assert!(
                ["results_held", "results_replaced"].contains(&e.kind),
                "{}: {}",
                e.kind,
                e.message
            ),
        }
    }
}

#[test]
fn two_programs_that_save_at_once_leave_one_whole_folder() {
    let whole = [ran(&model(1.0)).1, ran(&model(2.0)).1];
    let ends = std::env::var("OSAB_TEST_ENDS").map_or(4, |n| n.parse().unwrap());
    let s = Saved::new();
    for k in 0..ends {
        let mut children = [0, 1].map(|_| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "save_results_tests::saves_results_beside_another_until_it_is_ended",
                ])
                .env(TWO_UNTIL_ENDED, &s.dir.0)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        });
        std::thread::sleep(Duration::from_millis(1500 + 37 * (k % 23)));
        for child in &mut children {
            assert!(child.try_wait().unwrap().is_none(), "one stopped by itself");
        }
        for child in &mut children {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        // The next opening puts a whole folder in the place where the end came between two steps.
        opened(&s.path);
        let there = tree(&s.folder);
        assert!(whole.contains(&there), "end {k}: {:?}", s.beside());
    }
    // What the ended programs left is cleared by the next saving.
    let (store, new) = ran(&model(2.0));
    save_with_results(&s.path, model(2.0), true, &store).unwrap();
    assert!(tree(&s.folder) == new);
    assert_eq!(s.beside(), ["a.results"]);
}

/// A copy that is not whole does not take the place of saved results, and what another running program copies there is
/// not touched.
#[test]
fn a_copy_of_another_running_program_is_left_alone() {
    let s = Saved::new();
    let (store, new) = ran(&model(2.0));
    // The system's own process: it runs as long as this does.
    let runs = if cfg!(windows) { 4 } else { 1 };
    let theirs = s.dir.0.join(format!("a.results-new-{runs}"));
    write_tree(&theirs, &half(&s.old, true));
    save_with_results(&s.path, model(2.0), true, &store).unwrap();
    assert!(tree(&s.folder) == new);
    assert!(tree(&theirs) == half(&s.old, true));
}

#[test]
fn a_model_file_is_replaced_as_a_whole() {
    let s = Saved::new();
    let store = ResultsStore::default();
    let old = std::fs::read(&s.path).unwrap();
    save_with_results(&s.path, model(2.0), false, &store).unwrap();
    let text = serde_json::to_string_pretty(&model(2.0)).unwrap() + "\n";
    assert_eq!(std::fs::read_to_string(&s.path).unwrap(), text);
    assert!(text.as_bytes() != old);
    assert_eq!(s.beside(), ["a.results"]);
}

#[cfg(windows)]
#[test]
fn a_model_file_another_program_has_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let s = Saved::new();
    let store = ResultsStore::default();
    let old = std::fs::read(&s.path).unwrap();
    // All the time: the file stays as it was, and the message names it.
    let held = hold(&s.path);
    let e = save_with_results(&s.path, model(2.0), false, &store).unwrap_err();
    assert_eq!(e.kind, "io");
    assert!(e.message.contains("a.osab"), "{}", e.message);
    drop(held);
    assert!(std::fs::read(&s.path).unwrap() == old);
    assert_eq!(s.beside(), ["a.results"]);
    // For a moment.
    let held = hold(&s.path);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        drop(held);
    });
    let saved = save_with_results(&s.path, model(2.0), false, &store);
    release.join().unwrap();
    assert_eq!(saved, Ok(()));
    // By a program that lets others write it but not take it away, all the time.
    let mut how = std::fs::OpenOptions::new();
    let held = how.read(true).share_mode(3).open(&s.path).unwrap();
    save_with_results(&s.path, model(1.0), false, &store).unwrap();
    drop(held);
    assert!(std::fs::read(&s.path).unwrap() == old);
    assert_eq!(s.beside(), ["a.results"]);
}

#[test]
fn results_folders_inside_the_results_are_saved_with_their_own_index() {
    let s = Saved::new();
    let (store, mut files) = ran(&model(2.0));
    let shown = all_kinds(&store);
    let own = store.kept().as_ref().unwrap().dir().to_owned();
    let (_, inner) = ran(&model(1.0));
    for under in ["sources/0", "sources/1", "combined/0"] {
        write_tree(&own.join(under), &inner);
        let named = |(k, v): (&String, &Vec<u8>)| (format!("{under}/{k}"), v.clone());
        files.extend(inner.iter().map(named));
    }
    save_with_results(&s.path, model(2.0), true, &store).unwrap();
    assert_eq!(names(&tree(&s.folder)), names(&files));
    assert!(tree(&s.folder) == files);
    assert!(Stored::open(&s.folder.join("combined/0")).is_ok());
    assert!(all_kinds(&store) == shown && opened(&s.path) == shown);
    // Under another name, from the folder they lie in now.
    let other = s.dir.0.join("b.osab");
    save_with_results(&other, model(2.0), true, &store).unwrap();
    assert!(tree(&s.dir.0.join("b.results")) == files && tree(&s.folder) == files);
    assert!(all_kinds(&store) == shown && opened(&other) == shown);
    // Results without such folders in their place: nothing of them is left.
    let (store, plain) = ran(&model(1.0));
    save_with_results(&s.path, model(1.0), true, &store).unwrap();
    assert!(tree(&s.folder) == plain);
}
