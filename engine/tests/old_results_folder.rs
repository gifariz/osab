#![cfg(not(target_arch = "wasm32"))]

use std::path::Path;

use osab_engine::store::{self, Stored};
use osab_solver::later::Kind;

#[test]
fn opens_a_results_folder_written_before_the_engine_move() {
    // The folder's format is what is checked, not the program version that wrote it: a copy carries this
    // version's name, so the test still opens it after a version change.
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/portal-v8.results");
    let dir = std::env::temp_dir().join(format!("osab-old-results-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(&fixture).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
    }
    let index = std::fs::read_to_string(dir.join("index.json")).unwrap();
    let index = index.replace(
        "\"engine\": \"osab 0.2.0\"",
        &format!("\"engine\": \"osab {}\"", env!("CARGO_PKG_VERSION")),
    );
    std::fs::write(dir.join("index.json"), index).unwrap();
    let mut folder = Stored::open(&dir).unwrap();
    assert_eq!(folder.joints(), 4);
    let cases: Vec<_> = folder.cases().iter().map(|c| c.id.as_str()).collect();
    assert_eq!(cases, ["DEAD", "WIND"]);

    let primary = store::get(&mut folder, 0, Kind::Primary).unwrap();
    assert_eq!(primary["base_reaction"][2], 90.0);
    assert_eq!(primary["displacements"][2]["node"], "3");
    assert_eq!(primary["displacements"][2]["uz"], -0.00007500000000000001);

    let frames = folder.block(0, Kind::Frames).unwrap().unwrap();
    assert_eq!(frames["frames"].as_array().unwrap().len(), 3);
    assert_eq!(frames["frames"][0]["element"], "1");
    assert_eq!(
        frames["frames"][0]["stations"][0]["M3"],
        -14.309852021950404
    );
    drop(folder);
    let _ = std::fs::remove_dir_all(&dir);
}
