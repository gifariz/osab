//! The last run's results, kept for the window (docs/phases/RESULTS_DESIGN.md, step 5): a run makes primary
//! results only and writes them to a results folder (format 8, `osab_engine::store`) in the temporary folder;
//! the window gets a summary (every case's name and checks, the mesh, modal results without the shapes,
//! centres, sections and the cases' [`Geometry`]) and asks for one kind of one case when it shows it. A kind
//! not stored yet is worked out by a kept results context ([`Worker`]) from the case's displacements, and
//! stored in the folder (or kept in memory when the window's setting says not to store). Saving copies the
//! folder next to the model file (`<name>.results`), with the window's summary in it, so reopening an
//! unchanged model needs no run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use osab_engine::store::{self as folder, Stored as Folder, Worker};
use osab_solver::api::ErrorReport;
use osab_solver::later::Kind;
use osab_solver::model::{ComboType, JointMass, Units};
use osab_solver::piers::{PierSection, SpandrelSection};
use osab_solver::results::{
    CaseResults, DiaphragmCentre, Equilibrium, FailedCase, Instability, LateralLoad, MeshInfo,
    ModalResults, Mode, Step, WindResponse,
};
use osab_solver::{Id, Model, Results};
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::Value;

use crate::case_codec::Geometry;

/// The window's summary inside a saved folder.
const SUMMARY: &str = "window.json";

#[derive(Default)]
pub struct ResultsStore(pub Mutex<Option<Stored>>);

impl ResultsStore {
    /// Lets the kept results go (the app closing): a run's own folder in the temporary folder is removed with
    /// them; a saved model's results folder is not the run's own and stays.
    pub fn clear(&self) {
        let kept = match self.0.lock() {
            Ok(mut g) => g.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        drop(kept);
    }
}

/// One case without its values: the name, the combination step, the equilibrium check and what it has.
#[derive(Serialize)]
struct CaseHead {
    id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    combination: Option<ComboType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<Step>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    spectrum: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    equilibrium: Option<Equilibrium>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_reaction: Option<[f64; 6]>,
    /// The automatic lateral loads the case applied (a row per pattern, story and diaphragm): made by the run
    /// only, so they come with the head.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    lateral_loads: Vec<LateralLoad>,
    /// The KDS 41 12 00 wind response per pattern and story (patterns with `response`): made by the run only and
    /// a row per story, so it comes with the head too.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    wind_response: Vec<WindResponse>,
    /// The case has shell, frame and link results (the window asks for those kinds only then).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_shells: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_frames: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_links: bool,
}

/// The results without the cases' values, and the objects every case has (for reading the blocks).
#[derive(Serialize)]
struct Summary<'a> {
    title: &'a str,
    units: &'a Units,
    notes: &'a [String],
    cases: &'a [CaseHead],
    #[serde(skip_serializing_if = "Option::is_none")]
    mesh: Option<&'a MeshInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modal: Option<ModalHead<'a>>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    diaphragm_centers: &'a [DiaphragmCentre],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pier_sections: &'a [PierSection],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    spandrel_sections: &'a [SpandrelSection],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    slab_design: &'a [osab_solver::results::DesignedSteel],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    beam_design: &'a [osab_solver::results::DesignedBeam],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    instabilities: &'a [Instability],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    failed: &'a [FailedCase],
    geometry: &'a Geometry,
    /// The cases have story results, pier forces, spandrel forces (the tables offer themselves by these).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_stories: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_piers: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_spandrels: bool,
}

/// One mode without its shape.
#[derive(Serialize)]
struct ModeHead<'a> {
    mode: usize,
    period: f64,
    frequency: f64,
    circular_frequency: f64,
    eigenvalue: f64,
    participation: &'a [f64; 6],
    mass_ratio: &'a [f64; 6],
    sum_mass_ratio: &'a [f64; 6],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    static_mode: bool,
}

/// The modal results without the shapes, and the joints of the shapes (their order in each shape's bytes).
#[derive(Serialize)]
struct ModalHead<'a> {
    id: &'a Id,
    modes: Vec<ModeHead<'a>>,
    masses: &'a [JointMass],
    free_mass: &'a [f64; 6],
    centre_of_mass: &'a [f64; 3],
    load_participation: &'a [osab_solver::results::LoadParticipation],
    joints: Vec<Id>,
}

fn mode_head(m: &Mode) -> ModeHead<'_> {
    ModeHead {
        mode: m.mode,
        period: m.period,
        frequency: m.frequency,
        circular_frequency: m.circular_frequency,
        eigenvalue: m.eigenvalue,
        participation: &m.participation,
        mass_ratio: &m.mass_ratio,
        sum_mass_ratio: &m.sum_mass_ratio,
        static_mode: m.static_mode,
    }
}

fn raw(text: String) -> Box<RawValue> {
    RawValue::from_string(text).expect("valid JSON")
}

fn io(what: &str, path: &Path, e: std::io::Error) -> ErrorReport {
    ErrorReport::io(format!("cannot {what} {}: {e}", path.display()))
}

fn report(e: String) -> ErrorReport {
    ErrorReport::io(e)
}

/// Fingerprint of a model's analysis data (`osab_engine::store::model_hash`).
#[cfg(test)]
pub fn model_hash(model: &Model) -> String {
    folder::model_hash(model)
}

/// The results folder of a model file: `frame.json` -> `frame.results`.
pub fn results_dir(model_path: &Path) -> PathBuf {
    let stem = model_path.file_stem().unwrap_or_default().to_string_lossy();
    model_path.with_file_name(format!("{stem}.results"))
}

/// Collects a run's cases into a results folder as the solver hands them on (`push`), then the summary
/// (`finish`). A run that fails or is refused leaves no folder: dropped before `finish` hands the folder to the
/// kept results, the collector removes it.
pub struct Collector {
    dir: PathBuf,
    writer: Option<folder::RunWriter>,
    heads: Vec<CaseHead>,
    failed: Option<String>,
}

impl Collector {
    /// A new folder at `dir` (replacing what is there) for the results of `model`.
    pub fn new(dir: PathBuf, model: &Model) -> Result<Collector, ErrorReport> {
        let writer = folder::RunWriter::create(&dir, model).map_err(report)?;
        Ok(Collector {
            dir,
            writer: Some(writer),
            heads: Vec::new(),
            failed: None,
        })
    }

    pub fn push(&mut self, c: CaseResults) {
        if self.failed.is_some() {
            return;
        }
        if let Err(e) = self.writer.as_mut().expect("writing").case(&c) {
            self.failed = Some(e);
            return;
        }
        self.heads.push(CaseHead {
            id: c.id.clone(),
            combination: c.combination,
            step: c.step,
            spectrum: c.spectrum,
            equilibrium: c.equilibrium.clone(),
            base_reaction: c.base_reaction,
            lateral_loads: c.lateral_loads.clone(),
            wind_response: c.wind_response.clone(),
            has_shells: false,
            has_frames: false,
            has_links: !c.links.is_empty(),
        });
    }

    /// The results kept for the window: `rest` is the run's results without the cases, `model` the model
    /// as analysed. The first load case's frames, shells, stories and piers are worked out (and stored)
    /// here: they give every case's objects (the summary's geometry).
    pub fn finish(mut self, model: &Model, rest: Results) -> Result<Stored, ErrorReport> {
        if let Some(e) = self.failed.take() {
            return Err(report(e));
        }
        let joints: Vec<Id> = rest
            .modal
            .as_ref()
            .and_then(|m| m.modes.first())
            .map(|m| m.shape.iter().map(|d| d.node.clone()).collect())
            .unwrap_or_default();
        let parts = WindowParts {
            title: rest.title.clone(),
            units: rest.units.clone(),
            notes: rest.notes.clone(),
            mesh: rest.mesh.clone(),
            modal: rest.modal.clone(),
            joints,
            diaphragm_centers: rest.diaphragm_centers.clone(),
            pier_sections: rest.pier_sections.clone(),
            spandrel_sections: rest.spandrel_sections.clone(),
            slab_design: rest.slab_design.clone(),
            beam_design: rest.beam_design.clone(),
            instabilities: rest.instabilities.clone(),
            failed: rest.failed.clone(),
        };
        let pdelta = rest.run_state.clone();
        self.writer
            .take()
            .expect("writing")
            .finish(model, rest)
            .map_err(report)?;
        let mut folder = Folder::open(&self.dir).map_err(report)?;
        let worker = Worker::start(model.clone(), pdelta);
        let first = first_case(&mut folder, &worker)?;
        for h in &mut self.heads {
            h.has_frames = first.frames;
            h.has_shells = first.shells;
            h.has_links = h.has_links || first.links;
        }
        let summary = parts.summary(&self.heads, &first);
        let n = folder.cases().len();
        Ok(Stored {
            summary: raw(summary),
            folder,
            worker: Some(worker),
            cases: (0..n).collect(),
            modes: parts.modal.is_some(),
            memory: HashMap::new(),
            own_dir: Some(std::mem::take(&mut self.dir)),
        })
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        // Still the collector's (not handed to the kept results): the run did not finish.
        if !self.dir.as_os_str().is_empty() {
            self.writer.take();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// What the window's summary needs from the run besides the cases.
struct WindowParts {
    title: String,
    units: Units,
    notes: Vec<String>,
    mesh: Option<MeshInfo>,
    modal: Option<ModalResults>,
    joints: Vec<Id>,
    diaphragm_centers: Vec<DiaphragmCentre>,
    pier_sections: Vec<PierSection>,
    spandrel_sections: Vec<SpandrelSection>,
    slab_design: Vec<osab_solver::results::DesignedSteel>,
    beam_design: Vec<osab_solver::results::DesignedBeam>,
    instabilities: Vec<Instability>,
    failed: Vec<FailedCase>,
}

impl WindowParts {
    fn summary(&self, heads: &[CaseHead], first: &FirstCase) -> String {
        let modal = self.modal.as_ref().map(|m| ModalHead {
            id: &m.id,
            modes: m.modes.iter().map(mode_head).collect(),
            masses: &m.masses,
            free_mass: &m.free_mass,
            centre_of_mass: &m.centre_of_mass,
            load_participation: &m.load_participation,
            joints: self.joints.clone(),
        });
        serde_json::to_string(&Summary {
            title: &self.title,
            units: &self.units,
            notes: &self.notes,
            cases: heads,
            mesh: self.mesh.as_ref(),
            modal,
            diaphragm_centers: &self.diaphragm_centers,
            pier_sections: &self.pier_sections,
            spandrel_sections: &self.spandrel_sections,
            slab_design: &self.slab_design,
            beam_design: &self.beam_design,
            instabilities: &self.instabilities,
            failed: &self.failed,
            geometry: &first.geometry,
            has_stories: first.stories,
            has_piers: first.piers,
            has_spandrels: first.spandrels,
        })
        .expect("results serialize")
    }
}

/// The objects every case has, from the first load case's results of every kind.
struct FirstCase {
    geometry: Geometry,
    frames: bool,
    shells: bool,
    links: bool,
    stories: bool,
    piers: bool,
    spandrels: bool,
}

fn first_case(folder: &mut Folder, worker: &Worker) -> Result<FirstCase, ErrorReport> {
    let Some(k) = folder.cases().iter().position(|c| c.from_displacements()) else {
        // No load case (spectrum cases only): no objects but the joints.
        return Ok(FirstCase {
            geometry: Geometry::default(),
            frames: false,
            shells: false,
            links: false,
            stories: false,
            piers: false,
            spandrels: false,
        });
    };
    let id = folder.cases()[k].run_id().0;
    let u = folder.displacements(k).map_err(report)?;
    let mut c = worker
        .derive(&id, Kind::Primary, u.clone())
        .map_err(report)?;
    for kind in [Kind::Frames, Kind::Shells, Kind::Stories, Kind::Piers] {
        let d = worker.derive(&id, kind, u.clone()).map_err(report)?;
        folder.put(k, kind, &d).map_err(report)?;
        match kind {
            Kind::Frames => c.frames = d.frames,
            Kind::Shells => c.shells = d.shells,
            Kind::Stories => {
                c.joint_drifts = d.joint_drifts;
                c.story_drifts = d.story_drifts;
                c.story_forces = d.story_forces;
                c.diaphragm_cm = d.diaphragm_cm;
            }
            _ => {
                c.pier_forces = d.pier_forces;
                c.spandrel_forces = d.spandrel_forces;
            }
        }
    }
    Ok(FirstCase {
        geometry: Geometry::of(&c),
        frames: !c.frames.is_empty(),
        shells: !c.shells.is_empty(),
        links: !c.links.is_empty(),
        stories: !(c.story_forces.is_empty()
            && c.story_drifts.is_empty()
            && c.diaphragm_cm.is_empty()),
        piers: !c.pier_forces.is_empty(),
        spandrels: !c.spandrel_forces.is_empty(),
    })
}

/// Results as the window takes them: the summary (JSON), and each kind of each case from the folder.
pub struct Stored {
    pub summary: Box<RawValue>,
    folder: Folder,
    /// The kept results context (started at the first request after reopening).
    worker: Option<Worker>,
    /// The window's case `i` is the folder's case `cases[i]` (deleted results close up).
    cases: Vec<usize>,
    modes: bool,
    /// Kinds worked out while storing them is off.
    memory: HashMap<(usize, Kind), Value>,
    /// The run's own folder (in the temporary folder), removed with the results.
    own_dir: Option<PathBuf>,
}

impl Drop for Stored {
    fn drop(&mut self) {
        self.worker.take();
        if let Some(d) = &self.own_dir {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

impl Stored {
    /// Deletes the results of the cases at `indices` (the summary's order) and, with `modal`, the modal
    /// results; the other cases keep their values, their indices close up.
    pub fn delete(&mut self, indices: &[usize], modal: bool) {
        let mut summary: Value = serde_json::from_str(self.summary.get()).expect("summary is JSON");
        let mut k = 0;
        self.cases.retain(|_| {
            k += 1;
            !indices.contains(&(k - 1))
        });
        if let Some(cases) = summary["cases"].as_array_mut() {
            let mut k = 0;
            cases.retain(|_| {
                k += 1;
                !indices.contains(&(k - 1))
            });
        }
        if modal {
            summary["modal"] = Value::Null;
            self.modes = false;
        }
        self.summary = raw(summary.to_string());
    }

    fn folder_case(&self, index: usize) -> Result<usize, ErrorReport> {
        self.cases.get(index).copied().ok_or_else(|| {
            ErrorReport::io(format!(
                "no results for case {index}: run the analysis again"
            ))
        })
    }

    /// Starts the results context when there is none (after reopening).
    fn start_worker(&mut self) -> Result<(), ErrorReport> {
        if self.worker.is_none() {
            let model = self.folder.model().map_err(report)?;
            let pdelta = self.folder.run_state().map_err(report)?;
            self.worker = Some(Worker::start(model, pdelta));
        }
        Ok(())
    }

    /// A kind of a folder case as JSON: stored, kept, or worked out (and stored when `store` says so). A
    /// derived kind whose stored block cannot be read (damaged on disk) is worked out again and stored
    /// (logged in the folder); a damaged primary block, or a cracked case's, stays an error.
    fn kind_value(&mut self, k: usize, kind: Kind, store: bool) -> Result<Value, ErrorReport> {
        if let Some(v) = self.memory.get(&(k, kind)) {
            return Ok(v.clone());
        }
        let damaged = self.folder.stored(k, kind);
        if let Some(v) = self.folder.readable_block(k, kind).map_err(report)? {
            return Ok(v);
        }
        self.start_worker()?;
        let from_u = self.folder.cases()[k].from_displacements();
        if store || !from_u || damaged {
            // Combinations with a maximum and a minimum and spectrum cases are made for every case at
            // once (a replay of the run) and stored.
            folder::make_with(&mut self.folder, &[k], kind, self.worker.as_ref())
                .map_err(report)?;
            return self
                .folder
                .block(k, kind)
                .map_err(report)?
                .ok_or_else(|| ErrorReport::io("results not stored".into()));
        }
        let id = self.folder.cases()[k].run_id().0;
        let u = self.folder.displacements(k).map_err(report)?;
        let c = self
            .worker
            .as_ref()
            .expect("started")
            .derive(&id, kind, u)
            .map_err(report)?;
        let v = folder::fields(&c, kind);
        self.memory.insert((k, kind), v.clone());
        Ok(v)
    }

    /// One kind of a case's values for the window (`kinds`), worked out when not there yet.
    pub fn case_kind(
        &mut self,
        index: usize,
        kind: &str,
        store: bool,
    ) -> Result<Vec<u8>, ErrorReport> {
        let k = self.folder_case(index)?;
        crate::kinds::number(kind)?;
        let kind = folder::kind_named(kind).expect("a kind");
        let mut v = self.kind_value(k, kind, store)?;
        if kind == Kind::Frames {
            // The window's frames response includes link stations from the primary disk block.
            let mut primary = self.kind_value(k, Kind::Primary, store)?;
            if let (Some(fields), Some(links)) = (v.as_object_mut(), primary.get_mut("links")) {
                fields.insert("links".into(), links.take());
            }
        }
        let u = if kind == Kind::Primary {
            Some(self.folder.displacements(k).map_err(report)?)
        } else {
            None
        };
        let summary: Value = serde_json::from_str(self.summary.get()).expect("summary is JSON");
        Ok(crate::kinds::from_value(
            kind,
            &v,
            u.as_deref(),
            &summary["geometry"],
        ))
    }

    /// Works a kind of a case out when it is not there yet (`make_results`).
    pub fn make(&mut self, index: usize, kind: &str, store: bool) -> Result<(), ErrorReport> {
        let k = self.folder_case(index)?;
        crate::kinds::number(kind)?;
        self.kind_value(k, folder::kind_named(kind).expect("a kind"), store)
            .map(|_| ())
    }

    /// Whether a kind of a case is stored in the folder (for tests).
    #[cfg(test)]
    pub fn in_folder(&self, index: usize, kind: &str) -> bool {
        self.folder
            .stored(self.cases[index], folder::kind_named(kind).expect("a kind"))
    }

    /// The results folder (for tests).
    #[cfg(test)]
    pub fn folder_dir(&self) -> PathBuf {
        self.folder.dir().to_path_buf()
    }

    /// One mode's shape (its index in the summary's modes): UX..RZ of each of the modal `joints`.
    pub fn mode(&self, index: usize) -> Result<Vec<u8>, ErrorReport> {
        if !self.modes || index >= self.folder.modes() {
            return Err(ErrorReport::io(format!(
                "no shape for mode {}: run the analysis again",
                index + 1
            )));
        }
        let v = self.folder.mode_shape(index).map_err(report)?;
        let mut out = crate::case_codec::BINARY.to_vec();
        for x in v {
            out.extend(x.to_le_bytes());
        }
        Ok(out)
    }

    /// Deletes the kinds worked out after the run (primary results kept).
    pub fn delete_derived(&mut self) -> Result<(), ErrorReport> {
        self.memory.clear();
        self.folder.delete_derived().map_err(report)
    }
}

/// Writes the results next to the model file, for `model` (the model as saved): the run's folder is copied
/// to a new folder, which then replaces the old one, and the results go on from there (kinds worked out
/// later are stored next to the model). Results of a model changed since the run are not saved.
pub fn save(model_path: &Path, model: &Model, results: &mut Stored) -> Result<(), ErrorReport> {
    if folder::model_hash(model) != results.folder.model_hash() {
        return Ok(());
    }
    let dir = results_dir(model_path);
    let from = results.folder.dir().to_path_buf();
    if from == dir {
        return std::fs::write(dir.join(SUMMARY), results.summary.get())
            .map_err(|e| io("write", &dir, e));
    }
    let tmp = dir.with_extension("results-new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| io("make", &tmp, e))?;
    for entry in std::fs::read_dir(&from).map_err(|e| io("read", &from, e))? {
        let entry = entry.map_err(|e| io("read", &from, e))?;
        let to = tmp.join(entry.file_name());
        std::fs::copy(entry.path(), &to).map_err(|e| io("write", &to, e))?;
    }
    std::fs::write(tmp.join(SUMMARY), results.summary.get()).map_err(|e| io("write", &tmp, e))?;
    // The old folder's files may be open here (the results read from it): reading them is done.
    results.worker.take();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| io("save", &dir, e))?;
    results.folder = Folder::open(&dir).map_err(report)?;
    if let Some(d) = results.own_dir.take() {
        let _ = std::fs::remove_dir_all(d);
    }
    Ok(())
}

/// The saved results of `model` (read from `model_path`), when the folder is there, made by this program
/// version, and belongs to it.
pub fn load(model_path: &Path, model: &Model) -> Option<Stored> {
    let dir = results_dir(model_path);
    let folder = Folder::open(&dir).ok()?;
    if folder.model_hash() != folder::model_hash(model) {
        return None;
    }
    let mut summary = raw(std::fs::read_to_string(dir.join(SUMMARY)).ok()?);
    let mut window: Value = serde_json::from_str(summary.get()).ok()?;
    // The window's cases (some may have been deleted before saving), matched to the folder's in order.
    let mut cases = Vec::new();
    let mut k = 0;
    for head in window["cases"].as_array()? {
        while k < folder.cases().len() && head["id"].as_str() != Some(folder.cases()[k].id.as_str())
        {
            k += 1;
        }
        if k == folder.cases().len() {
            return None;
        }
        cases.push(k);
        k += 1;
    }
    // A window summary saved before its heads carried the automatic lateral loads takes them from the folder's
    // own summary (the run's heads, in the folder's order).
    let run = folder.summary().ok();
    let mut filled = false;
    for (head, &k) in window["cases"].as_array_mut()?.iter_mut().zip(&cases) {
        if head.get("lateral_loads").is_some() {
            continue;
        }
        if let Some(rows) = run
            .as_ref()
            .and_then(|s| s["cases"][k].get("lateral_loads"))
        {
            head["lateral_loads"] = rows.clone();
            filled = true;
        }
    }
    if filled {
        summary = raw(window.to_string());
    }
    let modes = !window["modal"].is_null();
    Some(Stored {
        summary,
        folder,
        worker: None,
        cases,
        modes,
        memory: HashMap::new(),
        own_dir: None,
    })
}

#[cfg(test)]
#[path = "result_contract_tests.rs"]
mod result_contract_tests;
