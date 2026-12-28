use super::*;
use crate::store::{FolderSink, RunWriter, Stored};
use std::fs;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osab-swap-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn model() -> osab_solver::Model {
    serde_json::from_str(include_str!("../../../examples/portal_frame.osab")).unwrap()
}

/// The results folder of a run of the example.
fn results(dir: &Path) {
    let mut w = RunWriter::create(dir, &model()).unwrap();
    let rest = crate::run_each(&model(), None, &mut |c| {
        w.case(&c).map_err(osab_solver::Error::Write)
    });
    w.finish(&model(), rest.unwrap()).unwrap();
    assert!(Stored::open(dir).is_ok());
}

fn names(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

#[test]
fn a_folder_of_the_user_is_not_taken_for_results() {
    let root = temp("users");
    assert!(is_results(&root).unwrap(), "an empty one");
    fs::write(root.join("notes.txt"), "mine").unwrap();
    assert!(!is_results(&root).unwrap());
    assert!(RunWriter::create(&root, &model()).is_err());
    assert_eq!(names(&root), ["notes.txt"]);
    fs::rename(root.join("notes.txt"), root.join("model.json.old")).unwrap();
    assert!(!is_results(&root).unwrap());
    // What a run that ended at its very first file leaves.
    fs::rename(root.join("model.json.old"), root.join("model.json.123")).unwrap();
    assert!(is_results(&root).unwrap());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_replaced_file_is_the_new_one_and_nothing_lies_beside_it() {
    let root = temp("file");
    let file = root.join("a.osab");
    // What an ended writing left beside it does not disturb.
    fs::write(root.join("a.osab.saving"), "half of an old writing, longer").unwrap();
    for text in ["first", "2", "the third"] {
        replace_file(&file, text.as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(names(&root), ["a.osab"]);
    }
    // One that may not be written stays, and the error is the disk's.
    let set = |read_only| {
        let mut p = fs::metadata(&file).unwrap().permissions();
        p.set_readonly(read_only);
        fs::set_permissions(&file, p).unwrap();
    };
    set(true);
    if fs::OpenOptions::new().write(true).open(&file).is_err() {
        assert!(replace_file(&file, b"4").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "the third");
    }
    set(false);
    assert_eq!(names(&root), ["a.osab"]);
    assert!(replace_file(&root.join("no such folder/a.osab"), b"5").is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_error_that_is_no_holding_is_not_waited_for() {
    let began = Instant::now();
    let missing = again(|| fs::rename("no such file", "nor this folder/x"));
    assert!(missing.is_err_and(|e| e.kind() == io::ErrorKind::NotFound));
    assert!(began.elapsed() < PATIENCE);
}

#[cfg(windows)]
fn hold(file: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut how = fs::OpenOptions::new();
    how.read(true).share_mode(0).open(file).unwrap()
}

#[cfg(windows)]
#[test]
fn a_run_over_results_with_a_file_held() {
    let root = temp("run");
    let dir = root.join("a.results");
    for name in ["index.json", "model.json", "u.bin", "summary.json"] {
        results(&dir);
        let held = hold(&dir.join(name));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(held);
        });
        results(&dir);
        release.join().unwrap();
        // All the time: the run does not begin, and what is left is whole or does not open; the next run is not
        // disturbed by it.
        let before = names(&dir);
        let held = hold(&dir.join(name));
        assert!(RunWriter::create(&dir, &model()).is_err(), "{name}");
        drop(held);
        assert!(
            Stored::open(&dir).is_err() || names(&dir) == before,
            "{name}"
        );
        results(&dir);
        assert_eq!(names(&dir), before);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_removal_ended_at_any_file_leaves_a_folder_that_does_not_open() {
    let root = temp("discard");
    let whole = root.join("whole.results");
    results(&whole);
    let all = names(&whole);
    for kept in 1..all.len() {
        // The order of `discard`: the index first, the model last.
        let mut left: Vec<&String> = all.iter().filter(|n| *n != FIRST && *n != LAST).collect();
        left.drain(..left.len() + 1 - kept);
        left.extend(all.iter().filter(|n| *n == LAST));
        let dir = root.join(format!("{kept}.results"));
        fs::create_dir_all(&dir).unwrap();
        for n in &left {
            fs::copy(whole.join(n), dir.join(n)).unwrap();
        }
        assert_eq!(names(&dir).len(), kept);
        assert!(Stored::open(&dir).is_err() && is_results(&dir).unwrap());
        // Aside, it does not come back in the place of a folder that is gone.
        fs::rename(&dir, replaced(&dir)).unwrap();
        settle(&dir);
        assert!(!dir.exists());
        discard(&replaced(&dir)).unwrap();
        assert!(!replaced(&dir).exists());
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn a_new_folder_that_cannot_take_its_place_leaves_the_old_one() {
    let root = temp("new");
    let dir = root.join("a.results");
    results(&dir);
    fs::write(dir.join("of_the_old"), "1").unwrap();
    let old = names(&dir);
    results(&fresh(&dir));
    // The scanner of the files just written.
    let held = hold(&fresh(&dir).join("u.bin"));
    let e = replace_folder(&dir).unwrap_err();
    assert!(super::held(&e), "{e}");
    assert!(names(&dir) == old && Stored::open(&dir).is_ok());
    assert!(!replaced(&dir).exists());
    assert!(Stored::open(&fresh(&dir)).is_err(), "what is left of it");
    drop(held);
    // The next one is not disturbed.
    discard(&fresh(&dir)).unwrap();
    results(&fresh(&dir));
    replace_folder(&dir).unwrap();
    assert!(Stored::open(&dir).is_ok() && !dir.join("of_the_old").exists());
    assert_eq!(names(&root), ["a.results"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_the_outermost_index_tells_whether_a_folder_is_whole() {
    let root = temp("inner");
    let dir = root.join("a.results");
    // A folder of the user with results somewhere in it is still the user's.
    results(&dir.join("sources/0"));
    assert!(!is_results(&dir).unwrap());
    assert!(RunWriter::create(&dir, &model()).is_err());
    assert!(Stored::open(&dir.join("sources/0")).is_ok());
    fs::remove_dir_all(&dir).unwrap();
    // A new or an old folder without its own index is not put in the place, whatever lies in it.
    for side in [fresh(&dir), replaced(&dir)] {
        results(&side);
        results(&side.join("sources/0"));
        fs::remove_file(side.join(FIRST)).unwrap();
        settle(&dir);
        assert!(!dir.exists());
        discard(&side).unwrap();
        assert!(!side.exists());
    }
    // Whole, it goes in with all that lies in it, and takes the place of one that has such folders too.
    for inner in ["sources/0", "combined/0"] {
        results(&fresh(&dir));
        results(&fresh(&dir).join(inner));
        replace_folder(&dir).unwrap();
        assert!(Stored::open(&dir).is_ok() && Stored::open(&dir.join(inner)).is_ok());
        assert_eq!(names(&root), ["a.results"]);
    }
    assert!(!dir.join("sources").exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_held_in_an_inner_folder() {
    let root = temp("inner-held");
    let dir = root.join("a.results");
    results(&dir);
    results(&dir.join("sources/0"));
    results(&fresh(&dir));
    // The old folder stays as it was.
    let held = hold(&dir.join("sources/0/u.bin"));
    assert!(replace_folder(&dir).is_err_and(|e| super::held(&e)));
    assert!(Stored::open(&dir).is_ok());
    // A removal that is refused there leaves a folder that does not open, and is known as results.
    assert!(discard(&dir).is_err());
    drop(held);
    assert!(Stored::open(&dir).is_err() && is_results(&dir).unwrap());
    assert!(dir.join("sources/0/u.bin").is_file());
    results(&dir);
    assert!(Stored::open(&dir).is_ok() && !dir.join("sources").exists());
    fs::remove_dir_all(root).unwrap();
}

/// Every file below `dir` with its bytes.
fn tree(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut all = std::collections::BTreeMap::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                left.push(path);
            } else {
                all.insert(path.clone(), fs::read(path).unwrap());
            }
        }
    }
    all
}

#[test]
fn a_run_changes_nothing_in_its_folder_before_its_first_result() {
    let root = temp("waiting");
    let dir = root.join("a.results");
    results(&dir);
    let old = tree(&dir);
    for resume in [false, true] {
        let sink = FolderSink::waiting(&dir, &model(), resume).unwrap();
        assert!(osab_solver::EndPointStore::load(&sink, "DEAD").is_none());
        drop(sink);
        assert!(tree(&dir) == old);
    }
    let sink = FolderSink::waiting(&dir, &model(), true).unwrap();
    let rest = crate::run_each(&model(), None, &mut |c| {
        assert_eq!(tree(&dir) == old, c.id.0 == "DEAD", "{}", c.id);
        sink.case(&c).map_err(osab_solver::Error::Write)?;
        // From here on the folder says that its run did not finish.
        let e = Stored::open(&dir).err().unwrap();
        assert!(e.contains("the run did not finish"), "{e}");
        Ok(())
    });
    sink.finish(&model(), rest.unwrap()).unwrap();
    assert!(Stored::open(&dir).is_ok());
    // Where no folder is, none is made.
    let none = root.join("b.results");
    drop(FolderSink::waiting(&none, &model(), false).unwrap());
    assert!(!none.exists());
    // Results left aside by an ended saving are put back first, so a refused run does not lose them either.
    fs::rename(&dir, root.join("a.results-replaced")).unwrap();
    drop(FolderSink::waiting(&dir, &model(), false).unwrap());
    assert!(Stored::open(&dir).is_ok());
    // The user's own folder, refused before the computation.
    fs::create_dir_all(&none).unwrap();
    fs::write(none.join("notes.txt"), "mine").unwrap();
    let e = FolderSink::waiting(&none, &model(), false).err().unwrap();
    assert!(e.contains("not a results folder"), "{e}");
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_that_cannot_be_removed_refuses_a_run_before_the_computation() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = temp("waiting-held");
    let dir = root.join("a.results");
    results(&dir);
    let old = tree(&dir);
    // Open elsewhere, and not to be removed meanwhile.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(dir.join("u.bin"))
        .unwrap();
    let e = FolderSink::waiting(&dir, &model(), true).err().unwrap();
    assert!(e.contains("a.results"), "{e}");
    drop(held);
    // Open in another window that lets others remove it.
    let read = fs::File::open(dir.join("u.bin")).unwrap();
    drop(FolderSink::waiting(&dir, &model(), true).unwrap());
    drop(read);
    assert!(tree(&dir) == old);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_folder_knows_that_another_lies_in_its_place() {
    use osab_solver::later::Kind;
    let root = temp("stamp");
    let dir = root.join("a.results");
    results(&dir);
    let mut s = Stored::open(&dir).unwrap();
    // Its own values worked out later change nothing about it.
    crate::store::make_all(&mut s, Kind::Frames).unwrap();
    s.delete_derived().unwrap();
    s.still_there().unwrap();
    // The same results again: another folder all the same.
    results(&fresh(&dir));
    replace_folder(&dir).unwrap();
    let new = tree(&dir);
    assert!(s.still_there().is_err());
    let e = crate::store::make_all(&mut s, Kind::Frames).unwrap_err();
    assert!(e.contains("open the file again"), "{e}");
    assert!(s.delete_derived().is_err());
    s.log("of the old folder");
    assert!(
        tree(&dir) == new,
        "the old reader wrote into the new folder"
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_folder_read_while_its_run_goes_on_stays_the_same() {
    let root = temp("stamp-partial");
    let dir = root.join("a.results");
    let mut w = RunWriter::create(&dir, &model()).unwrap();
    w.index_every(Duration::ZERO);
    let mut first = None;
    crate::run_each(&model(), None, &mut |c| {
        w.case(&c).map_err(osab_solver::Error::Write)?;
        let s = first.get_or_insert_with(|| Stored::open_partial(&dir).unwrap());
        s.still_there().map_err(osab_solver::Error::Write)
    })
    .unwrap();
    drop(w);
    let s = first.unwrap();
    s.still_there().unwrap();
    // Another run in the same folder.
    drop(RunWriter::create(&dir, &model()).unwrap());
    assert!(s.still_there().is_err());
    fs::remove_dir_all(&root).unwrap();
}

/// A process number of a program that runs as long as the system does.
const RUNS: u32 = if cfg!(windows) { 4 } else { 1 };

#[test]
fn a_program_is_known_to_run_or_not() {
    assert!(alive(std::process::id()) && alive(RUNS));
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "no such test"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let id = child.id();
    child.wait().unwrap();
    // Its handle is still open here: that alone does not make it run.
    assert!(!alive(id));
    drop(child);
    assert!(!alive(id) && !alive(u32::MAX - 2));
}

#[test]
fn what_another_running_program_writes_is_left_alone() {
    let root = temp("others");
    let dir = root.join("a.results");
    let others = beside(&dir, &format!("-new-{RUNS}"));
    results(&dir);
    results(&others);
    let theirs = tree(&others);
    // Names that no replacing makes are not touched.
    for name in [
        "a.results-new-1x",
        "a.results-newer",
        "a.results-replaced-by",
    ] {
        fs::create_dir_all(root.join(name)).unwrap();
    }
    let before = names(&root);
    results(&fresh(&dir));
    replace_folder(&dir).unwrap();
    assert!(tree(&others) == theirs && names(&root) == before);
    // It is not put in an empty place either: its program does that.
    fs::remove_dir_all(&dir).unwrap();
    settle(&dir);
    assert!(!dir.exists() && tree(&others) == theirs);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_replacing_waits_for_that_of_another_program() {
    let root = temp("between");
    let dir = root.join("a.results");
    let side = |what: &str| beside(&dir, &format!("-{what}-{RUNS}"));
    let begin = || {
        // The other program is between its two steps, and does the second a moment later.
        results(&side("replaced"));
        results(&side("new"));
        fs::write(side("new").join("of_the_other"), "1").unwrap();
        let (new, dir) = (side("new"), dir.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            fs::rename(new, dir).unwrap();
        })
    };
    let other = begin();
    settle(&dir);
    other.join().unwrap();
    assert!(dir.join("of_the_other").is_file());
    fs::remove_dir_all(&dir).unwrap();
    discard(&side("replaced")).unwrap();
    // A saving puts its own in the place after that.
    results(&fresh(&dir));
    let other = begin();
    replace_folder(&dir).unwrap();
    other.join().unwrap();
    assert!(Stored::open(&dir).is_ok() && !dir.join("of_the_other").exists());
    fs::remove_dir_all(&dir).unwrap();
    discard(&side("replaced")).unwrap();
    // One that stands still there, or whose number is another program's now, does not hold the results back.
    results(&side("replaced"));
    results(&side("new"));
    settle(&dir);
    assert!(Stored::open(&dir).is_ok() && !side("new").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_newest_whole_folder_is_put_in_an_empty_place() {
    let root = temp("newest");
    let dir = root.join("a.results");
    // Numbers of programs that ended.
    let ended = |k: u32| beside(&dir, &format!("-new-{}", u32::MAX - 2 - k));
    for k in [2, 0, 1] {
        results(&ended(k));
        fs::write(ended(k).join("number"), k.to_string()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
    }
    fs::remove_file(ended(1).join(FIRST)).unwrap();
    settle(&dir);
    assert_eq!(fs::read_to_string(dir.join("number")).unwrap(), "0");
    clear_leftovers(&dir);
    assert_eq!(names(&root), ["a.results"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_folder_put_there_meanwhile_stays_when_a_run_adds() {
    let root = temp("opened");
    let dir = root.join("a.results");
    results(&dir);
    let opened = Stored::open(&dir).unwrap().opened();
    // Its own folder, with values worked out later: still the one that was opened.
    crate::store::make_all(
        &mut Stored::open(&dir).unwrap(),
        osab_solver::later::Kind::Frames,
    )
    .unwrap();
    results(&fresh(&dir));
    replace_opened(&dir, &opened).unwrap();
    // Now another lies there.
    let there = tree(&dir);
    results(&fresh(&dir));
    let e = replace_opened(&dir, &opened).unwrap_err();
    assert!(e.to_string().contains("another run or saving"), "{e}");
    assert!(tree(&dir) == there);
    assert_eq!(names(&root), ["a.results"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_one_run_at_a_time_writes_into_a_folder() {
    let root = temp("taken");
    let dir = root.join("a.results");
    let begin = || {
        let mut w = RunWriter::create(&dir, &model()).unwrap();
        let rest = crate::run_each(&model(), None, &mut |c| {
            w.case(&c).map_err(osab_solver::Error::Write)
        });
        (w, rest.unwrap())
    };
    let (first, rest) = begin();
    let there = tree(&dir);
    // Refused before its computation, and at its first result when the other began in between.
    for e in [
        FolderSink::waiting(&dir, &model(), false).err(),
        RunWriter::create(&dir, &model()).err(),
        RunWriter::resume(&dir, &model()).err(),
    ] {
        let e = e.unwrap();
        assert!(e.contains("another run is writing"), "{e}");
    }
    assert!(tree(&dir) == there);
    first.finish(&model(), rest).unwrap();
    assert!(Stored::open(&dir).is_ok());
    assert_eq!(names(&root), ["a.results"]);
    // One that is dropped before its end, or ends a moment later, does not hold the next one back.
    drop(begin());
    results(&dir);
    let (first, _) = begin();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(first);
    });
    results(&dir);
    release.join().unwrap();
    assert_eq!(names(&root), ["a.results"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_run_whose_files_another_run_removes_says_so() {
    let root = temp("removed");
    let dir = root.join("a.results");
    let mut w = RunWriter::create(&dir, &model()).unwrap();
    let rest = crate::run_each(&model(), None, &mut |c| {
        w.case(&c).map_err(osab_solver::Error::Write)
    });
    // The first step of another run that replaces the folder; its model is not there yet.
    fs::remove_file(dir.join(FIRST)).unwrap();
    let e = w.finish(&model(), rest.unwrap()).unwrap_err();
    assert!(e.contains("another run"), "{e}");
    assert!(!dir.join(FIRST).exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_opened_elsewhere_during_the_computation_leaves_the_old_results() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = temp("held-later");
    let dir = root.join("a.results");
    results(&dir);
    let old = tree(&dir);
    for resume in [false, true] {
        let sink = FolderSink::waiting(&dir, &model(), resume).unwrap();
        let mut how = fs::OpenOptions::new();
        let held = how.read(true).share_mode(3).open(dir.join("u.bin"));
        let run = crate::run_each(&model(), None, &mut |c| {
            sink.case(&c).map_err(osab_solver::Error::Write)
        });
        let e = run.err().unwrap().to_string();
        assert!(e.contains("nothing in it was changed"), "{e}");
        drop((held, sink));
        assert!(tree(&dir) == old);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_new_folder_in_part_does_not_replace_a_whole_one() {
    let root = temp("in-part");
    let dir = root.join("a.results");
    results(&dir);
    let old = tree(&dir);
    // A run has begun the new folder and ended before its results.
    drop(RunWriter::create(&fresh(&dir), &model()).unwrap());
    let e = replace_folder(&dir).unwrap_err().to_string();
    assert!(e.contains("not whole"), "{e}");
    assert!(tree(&dir) == old);
    assert_eq!(names(&root), ["a.results"]);
    fs::remove_dir_all(root).unwrap();
}

/// What a program that ended, or a computer without power, left behind does not keep the folder from the next run,
/// whatever is in it: also when its number is another program's now.
#[test]
fn a_file_left_behind_keeps_no_run_from_its_folder() {
    let root = temp("left-behind");
    let dir = root.join("a.results");
    let in_use = root.join("a.results-in-use");
    for text in [String::new(), RUNS.to_string(), "?".to_string()] {
        fs::write(&in_use, &text).unwrap();
        drop(FolderSink::waiting(&dir, &model(), false).unwrap());
        fs::write(&in_use, &text).unwrap();
        results(&dir);
        assert!(Stored::open(&dir).is_ok(), "{text}");
        assert_eq!(names(&root), ["a.results"], "{text}");
    }
    fs::remove_dir_all(root).unwrap();
}

/// The folder a program started by the test below holds until it is ended.
const HOLD: &str = "OSAB_TEST_HOLD_UNTIL_ENDED";

#[test]
fn holds_a_folder_until_it_is_ended() {
    let Some(dir) = std::env::var_os(HOLD) else {
        return;
    };
    let _held = RunWriter::create(Path::new(&dir), &model()).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_program_ended_while_it_writes_keeps_no_run_from_its_folder() {
    let root = temp("ended");
    let dir = root.join("a.results");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "store::swap::tests::holds_a_folder_until_it_is_ended",
        ])
        .env(HOLD, &dir)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let began = Instant::now();
    while !dir.join(LAST).exists() && began.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(WAIT);
    }
    // Another program's run holds it, not only one of this program.
    let refused = FolderSink::waiting(&dir, &model(), false).err();
    child.kill().unwrap();
    child.wait().unwrap();
    let e = refused.unwrap();
    assert!(e.contains("another run is writing"), "{e}");
    results(&dir);
    assert!(Stored::open(&dir).is_ok());
    assert_eq!(names(&root), ["a.results"]);
    fs::remove_dir_all(root).unwrap();
}
