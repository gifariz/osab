//! The last run's results, kept for the window: a run makes primary
//! results only and writes them to a results folder (format 8, `osab_engine::store`) in the temporary folder;
//! the window gets a summary (every case's name and checks, the mesh, modal results without the shapes,
//! centres, sections and the cases' [`Geometry`]) and asks for one kind of one case when it shows it. A kind
//! not stored yet is worked out by a kept results context ([`Worker`]) from the case's displacements, and
//! stored in the folder (or kept in memory when the window's setting says not to store). Saving copies the
//! folder next to the model file (`<name>.results`), with the window's summary in it, so reopening an
//! unchanged model needs no run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use osab_engine::store::{self as folder, Stored as Folder, Worker};
use osab_solver::api::ErrorReport;
use osab_solver::later::Kind;
use osab_solver::model::{ComboType, JointMass, Units};
use osab_solver::piers::{PierSection, SpandrelSection};
use osab_solver::results::{
    CaseResults, DiaphragmCentre, Equilibrium, FailedCase, Instability, LateralLoad, MeshInfo,
    ModalResults, Mode, Saved, Step, WindResponse,
};
use osab_solver::{Id, Model, Results};
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::Value;

use crate::case_codec::Geometry;

/// The window's summary inside a saved folder.
const SUMMARY: &str = "window.json";
/// A results folder's index: a folder without it does not open.
const INDEX: &str = "index.json";

/// The results of the model on screen, the folder a stopped run of a model not saved yet can go on from, and a
/// number that goes up, under the results' lock, when a run begins and when another model comes on screen: the
/// window asks for results by their places, so a run that ends later than that must not bring its own.
#[derive(Default)]
pub struct ResultsStore(
    Mutex<Option<Stored>>,
    pub Mutex<Option<PathBuf>>,
    AtomicUsize,
);

impl ResultsStore {
    /// What `read` gives of the results kept, or `none` when there are none. The only way to them: their folder may lie
    /// beside a model file, where another run or saving (another window's, too) can put other results in its place.
    /// Then nothing read is given but the error `results_replaced`.
    pub fn ask<T>(
        &self,
        none: impl FnOnce() -> Result<T, ErrorReport>,
        read: impl FnOnce(&mut Stored) -> Result<T, ErrorReport>,
    ) -> Result<T, ErrorReport> {
        let mut kept = self.0.lock().unwrap();
        let Some(results) = kept.as_mut() else {
            return none();
        };
        results.still_there()?;
        let answer = read(results);
        results.still_there()?;
        answer
    }

    /// The results kept (for tests).
    #[cfg(test)]
    pub fn kept(&self) -> std::sync::MutexGuard<'_, Option<Stored>> {
        self.0.lock().unwrap()
    }

    /// Deletes the results of the cases at `indices` and, with `modal`, the modal results ([`Stored::delete`]).
    pub fn delete(&self, indices: &[usize], modal: bool) {
        if let Some(results) = self.0.lock().unwrap().as_mut() {
            results.delete(indices, modal);
        }
    }

    /// The results kept go, and the number goes up; the new number.
    fn turn(&self) -> usize {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let old = kept.take();
        let turn = self.2.fetch_add(1, Ordering::Relaxed) + 1;
        drop(kept);
        drop(old);
        turn
    }

    /// A run begins: the results kept go. Its end gives the number back to `finish_run`.
    pub fn begin_run(&self) -> usize {
        self.turn()
    }

    /// Keeps the results of the run that began as `turn`; gives them back when its model is not on screen any more.
    pub fn finish_run(&self, turn: usize, results: Stored) -> Option<Stored> {
        let mut kept = self.0.lock().unwrap();
        if self.2.load(Ordering::Relaxed) != turn {
            return Some(results);
        }
        *kept = Some(results);
        None
    }

    /// Whether the model of the run that began as `turn` is still on screen.
    pub fn is_current(&self, turn: usize) -> bool {
        let _kept = self.0.lock().unwrap();
        self.2.load(Ordering::Relaxed) == turn
    }

    /// Another model is on screen, with its saved results or none: what was kept for the one before goes.
    pub fn show(&self, results: Option<Stored>) {
        self.clear();
        *self.0.lock().unwrap() = results;
    }

    /// Lets the kept results go (another model on screen, or the app closing): a run's own folder in the temporary
    /// folder is removed with them; a saved model's results folder is not the run's own and stays.
    pub fn clear(&self) {
        self.turn();
        let pending = match self.1.lock() {
            Ok(mut g) => g.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(d) = pending {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

/// True when `dir` holds a case restart point written by a stopped or periodic-checkpoint run.
#[cfg(test)]
pub fn has_restart_points(dir: &Path) -> bool {
    for sub in ["cases", ".restart"] {
        let base = dir.join(sub);
        let Ok(entries) = std::fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.path().join("restart.bin").is_file() {
                return true;
            }
        }
    }
    false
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
    /// A nonlinear static case: the level of its load its results are at (less than 1: it stopped), so the
    /// window never shows a stopped case as finished.
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<f64>,
    /// A one-valued combination added from its parts' results (it names a nonlinear static case).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    from_parts: bool,
    /// A result of a case with steps: one of its saved steps, or its maximum or minimum over them.
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<Saved>,
    /// A case with steps that stopped before its end: why.
    #[serde(skip_serializing_if = "Option::is_none")]
    stopped: Option<String>,
    /// A case with steps (each of its results): how many saved steps, what their numbers stand for (from the
    /// folder's index, filled at the end of the run).
    #[serde(skip_serializing_if = "Option::is_none")]
    steps: Option<StepsHead>,
}

/// A case with steps as its heads carry it.
#[derive(Serialize, Clone, Debug, PartialEq)]
struct StepsHead {
    count: usize,
    coordinate: folder::Coordinate,
}

/// The steps of a folder entry, as a head carries them.
fn steps_head(entry: &folder::CaseEntry) -> Option<StepsHead> {
    entry.steps.as_ref().map(|s| StepsHead {
        count: s.count,
        coordinate: s.coordinate,
    })
}

/// What a result of the window is in the folder: an index entry, or a saved step of a case with steps (the
/// folder entry of the case's maximum, and the step's place among the case's snapshots).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Entry {
    Case(usize),
    Step { case: usize, snapshot: usize },
}

/// The step table of a case, as the window reads it (`result_steps`).
#[derive(Serialize, Debug, PartialEq)]
pub struct StepTableOut {
    coordinate: folder::Coordinate,
    rows: Vec<StepRowOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stages: Vec<String>,
}

/// A saved step: number, flags (bit 0: a snapshot), load level, time, stage (0: none, else 1-based in
/// `stages`), substep.
#[derive(Serialize, Debug, PartialEq)]
struct StepRowOut {
    number: u32,
    flags: u32,
    level: f64,
    time: f64,
    stage: u32,
    substep: u32,
}

/// Histories of a case (`result_histories`): the columns asked for and, per saved step, their values.
#[derive(Serialize, Debug, PartialEq)]
pub struct HistoriesOut {
    columns: Vec<folder::HistoryColumn>,
    rows: Vec<Vec<f64>>,
}

/// The window's results matched to the folder, in the window's order: each head of a saved step to its case's
/// maximum entry and its snapshot, every other head to the next folder entry with its id (some may have been
/// deleted before saving). None when a head has no place in the folder.
fn entries_of(folder: &Folder, heads: &[Value]) -> Option<Vec<Entry>> {
    let cases = folder.cases();
    let mut out = Vec::with_capacity(heads.len());
    let mut k = 0;
    for head in heads {
        let id = head["id"].as_str()?;
        if head["saved"].get("step").is_some() {
            let number = head["step"].as_u64()?;
            let case = cases.iter().position(|c| {
                c.id == id
                    && c.steps.is_some()
                    && c.step.as_ref().and_then(Value::as_str) == Some("max")
            })?;
            let rows = folder.steps(case).ok()?;
            let snapshot = rows
                .iter()
                .filter(|r| r.snapshot())
                .position(|r| u64::from(r.number) == number)?;
            out.push(Entry::Step { case, snapshot });
            continue;
        }
        while k < cases.len() && cases[k].id != id {
            k += 1;
        }
        if k == cases.len() {
            return None;
        }
        out.push(Entry::Case(k));
        k += 1;
    }
    Some(out)
}

/// The heads with what the folder's index says of their cases: a case with steps' count and coordinate (on
/// every result of the case), and why it stopped. True when a head changed.
fn fill_from_index(folder: &Folder, heads: &mut [Value], entries: &[Entry]) -> bool {
    let mut filled = false;
    for (head, e) in heads.iter_mut().zip(entries) {
        let k = match *e {
            Entry::Case(k) | Entry::Step { case: k, .. } => k,
        };
        let entry = &folder.cases()[k];
        if let (None, Some(s)) = (head.get("steps"), steps_head(entry)) {
            head["steps"] = serde_json::to_value(s).expect("steps head");
            filled = true;
        }
        if let (None, Some(why), Entry::Case(_)) = (head.get("stopped"), &entry.stopped, e) {
            head["stopped"] = why.clone().into();
            filled = true;
        }
        if let (None, Some(envs), Entry::Case(_)) = (head.get("envelopes"), &entry.envelopes, e) {
            head["envelopes"] = serde_json::to_value(envs).expect("envelopes head");
            filled = true;
        }
    }
    filled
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
    /// The modal cases after the first, without their shapes (asked for by case and mode).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    other_modal: Vec<ModalHead<'a>>,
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
    /// The buckling cases' factors, and the joints of their shapes (each shape asked for by case and mode: the
    /// results folder's `buckling/<k>.bin`).
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    buckling: &'a [BucklingHead],
    geometry: &'a Geometry,
    /// The cases have story results, pier forces, spandrel forces (the tables offer themselves by these).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_stories: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_piers: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_spandrels: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_components: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    has_fiber_walls: bool,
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

/// A modal case's results without the shapes, with the joints of its shapes.
fn modal_head<'a>(m: &'a ModalResults, joints: &[Id]) -> ModalHead<'a> {
    ModalHead {
        id: &m.id,
        modes: m.modes.iter().map(mode_head).collect(),
        masses: &m.masses,
        free_mass: &m.free_mass,
        centre_of_mass: &m.centre_of_mass,
        load_participation: &m.load_participation,
        joints: joints.to_vec(),
    }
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

fn no_case(index: usize) -> ErrorReport {
    ErrorReport::io(format!(
        "no results for case {index}: run the analysis again"
    ))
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

fn head_of(c: &CaseResults) -> CaseHead {
    CaseHead {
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
        level: c.level,
        from_parts: c.from_parts,
        saved: c.saved,
        stopped: c.stopped.clone(),
        steps: None,
    }
}

#[derive(Default)]
struct CollectorState {
    heads: Vec<CaseHead>,
    has_components: bool,
    has_fiber_walls: bool,
    failed: Option<String>,
    restart_notes: Vec<String>,
}

struct GuiHistorySink {
    sink: Arc<folder::FolderSink>,
    state: Arc<Mutex<CollectorState>>,
    log: osab_solver::log::RunLog,
}

impl osab_solver::HistorySink for GuiHistorySink {
    fn begin(
        &self,
        id: &str,
        columns: &[osab_solver::results::HistoryColumn],
    ) -> Result<
        (
            Box<dyn osab_solver::HistoryCaseSink>,
            Option<osab_solver::HistoryRestart>,
        ),
        osab_solver::Error,
    > {
        let (stream, restart) = self.sink.begin(id, columns)?;
        if let Some(ref r) = restart {
            let time = f64::from_bits(r.time);
            self.log
                .line(|| format!("History case {id}: resuming from its restart point at {time} s"));
        }
        Ok((stream, restart))
    }

    fn finish(
        &self,
        stream: Box<dyn osab_solver::HistoryCaseSink>,
        max: CaseResults,
        min: CaseResults,
    ) -> Result<(), osab_solver::Error> {
        let has_comp = max
            .components
            .iter()
            .chain(&min.components)
            .any(|x| !x.direction.starts_with("fiber."));
        let has_fw = !max.fiber_walls.is_empty() || !min.fiber_walls.is_empty();
        let max_head = head_of(&max);
        let min_head = head_of(&min);
        osab_solver::HistorySink::finish(&*self.sink, stream, max, min)?;
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.has_components |= has_comp;
        st.has_fiber_walls |= has_fw;
        st.heads.push(max_head);
        st.heads.push(min_head);
        Ok(())
    }
}

/// Collects a run's cases into a results folder as the solver hands them on (`push`), then the summary
/// (`finish`). A run that fails or is refused leaves no temporary folder unless marked to keep for resume.
pub struct Collector {
    dir: PathBuf,
    own_dir: bool,
    keep_on_drop: bool,
    sink: Option<Arc<folder::FolderSink>>,
    state: Arc<Mutex<CollectorState>>,
    log: osab_solver::log::RunLog,
}

impl Collector {
    /// A new folder at `dir` (replacing what is there), begun now, for the results of `model`.
    #[cfg(test)]
    pub fn new(dir: PathBuf, model: &Model) -> Result<Collector, ErrorReport> {
        let writer = folder::RunWriter::create(&dir, model).map_err(report)?;
        let options = osab_solver::RunOptions::default();
        Ok(Self::with(
            folder::FolderSink::new(writer),
            dir,
            &options,
            true,
        ))
    }

    /// For a run of `model` into the folder `dir` (going on from the restart points there when `options.resume` is
    /// true): what is there stays until the run's first results are written.
    pub fn new_with(
        dir: PathBuf,
        model: &Model,
        options: &osab_solver::RunOptions,
        own_dir: bool,
    ) -> Result<Collector, ErrorReport> {
        let sink = folder::FolderSink::waiting(&dir, model, options.resume).map_err(report)?;
        Ok(Self::with(sink, dir, options, own_dir))
    }

    fn with(
        sink: folder::FolderSink,
        dir: PathBuf,
        options: &osab_solver::RunOptions,
        own_dir: bool,
    ) -> Collector {
        let state = Arc::new(Mutex::new(CollectorState::default()));
        let notice_state = state.clone();
        let sink = Arc::new(sink.with_options(options).with_restart_notice(move |line| {
            notice_state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .restart_notes
                .push(line.to_owned());
        }));
        Collector {
            dir,
            own_dir,
            keep_on_drop: false,
            sink: Some(sink),
            state,
            log: options.log.clone(),
        }
    }

    pub fn history_sink(&self) -> Arc<dyn osab_solver::HistorySink> {
        Arc::new(GuiHistorySink {
            sink: self.sink.as_ref().expect("writing").clone(),
            state: self.state.clone(),
            log: self.log.clone(),
        })
    }

    /// Returns any restart-refusal notices recorded while opening history cases for this run.
    pub fn take_restart_notes(&self) -> Vec<String> {
        std::mem::take(
            &mut self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .restart_notes,
        )
    }

    /// Keeps `dir` on disk when dropped after a user Stop so the next Run can resume from its restart point.
    pub fn keep_for_restart(&mut self) {
        self.keep_on_drop = true;
    }

    pub fn push(&mut self, c: CaseResults) {
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.failed.is_some() {
                return;
            }
            if c.components
                .iter()
                .any(|x| !x.direction.starts_with("fiber."))
            {
                st.has_components = true;
            }
            if !c.fiber_walls.is_empty() {
                st.has_fiber_walls = true;
            }
        }
        if let Err(e) = self.sink.as_ref().expect("writing").case(&c) {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.failed = Some(e);
            return;
        }
        // A history case's head (its step table, histories and modal coordinates) goes into its case folder;
        // the window lists its snapshots and its maximum and minimum.
        if c.saved == Some(Saved::History) {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.heads.push(head_of(&c));
    }

    /// Whether every case so far could be written: a run whose results cannot be kept ends there.
    pub fn written(&self) -> Result<(), osab_solver::Error> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.failed
            .clone()
            .map_or(Ok(()), |e| Err(osab_solver::Error::Write(e)))
    }

    /// The results kept for the window: `rest` is the run's results without the cases, `model` the model
    /// as analysed. The first load case's frames, shells, stories and piers are worked out (and stored)
    /// here: they give every case's objects (the summary's geometry).
    pub fn finish(mut self, model: &Model, rest: Results) -> Result<Stored, ErrorReport> {
        let (mut heads, has_components, has_fiber_walls) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(e) = st.failed.take() {
                return Err(report(e));
            }
            (
                std::mem::take(&mut st.heads),
                st.has_components,
                st.has_fiber_walls,
            )
        };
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
            other_modal: rest.other_modal.clone(),
            joints,
            diaphragm_centers: rest.diaphragm_centers.clone(),
            pier_sections: rest.pier_sections.clone(),
            spandrel_sections: rest.spandrel_sections.clone(),
            slab_design: rest.slab_design.clone(),
            beam_design: rest.beam_design.clone(),
            instabilities: rest.instabilities.clone(),
            failed: rest.failed.clone(),
            buckling: Vec::new(),
        };
        let buckling_heads: Vec<(Id, Vec<BucklingModeHead>)> = rest
            .buckling
            .iter()
            .map(|b| {
                let modes = b
                    .modes
                    .iter()
                    .map(|m| BucklingModeHead {
                        mode: m.mode,
                        factor: m.factor,
                    })
                    .collect();
                (b.id.clone(), modes)
            })
            .collect();
        let pdelta = rest.run_state.clone();
        self.sink
            .take()
            .expect("writing")
            .finish(model, rest)
            .map_err(report)?;
        let mut folder = Folder::open(&self.dir).map_err(report)?;
        // Streamed direct histories write snapshots directly into their case folder: add a CaseHead for each
        // snapshot right before the case's Max head so the window lists them just like non-streamed runs.
        let mut expanded = Vec::with_capacity(heads.len());
        for h in heads.drain(..) {
            if matches!(h.saved, Some(Saved::Bounds { .. }))
                && h.step == Some(Step::Max)
                && !expanded
                    .iter()
                    .any(|p: &CaseHead| p.id == h.id && matches!(p.saved, Some(Saved::Step { .. })))
            {
                if let Some(case_idx) = folder.cases().iter().position(|c| {
                    c.id == h.id.0
                        && c.steps.is_some()
                        && c.step.as_ref().and_then(Value::as_str) == Some("max")
                }) {
                    if let Ok(rows) = folder.steps(case_idx) {
                        for r in rows.iter().filter(|r| r.snapshot()) {
                            expanded.push(CaseHead {
                                id: h.id.clone(),
                                combination: None,
                                step: Some(Step::Number(r.number as usize)),
                                spectrum: false,
                                equilibrium: None,
                                base_reaction: None,
                                lateral_loads: Vec::new(),
                                wind_response: Vec::new(),
                                has_shells: false,
                                has_frames: false,
                                has_links: h.has_links,
                                level: None,
                                from_parts: false,
                                saved: Some(Saved::Step { snapshot: true }),
                                stopped: None,
                                steps: None,
                            });
                        }
                    }
                }
            }
            expanded.push(h);
        }
        heads = expanded;
        let mut parts = parts;
        if !buckling_heads.is_empty() {
            let joints = folder.joint_ids().map_err(report)?;
            parts.buckling = buckling_heads
                .into_iter()
                .map(|(id, modes)| BucklingHead {
                    id,
                    modes,
                    joints: joints.clone(),
                })
                .collect();
        }
        let worker = Worker::start(model.clone(), pdelta);
        let first = first_case(&mut folder, &worker)?;
        for h in &mut heads {
            h.has_frames = first.frames;
            h.has_shells = first.shells;
            h.has_links = h.has_links || first.links;
        }
        let summary = parts.summary(&heads, &first, has_components, has_fiber_walls);
        // The heads matched to the folder: a saved step is in its case's folder, not an index entry.
        let mut window: Value = serde_json::from_str(&summary).expect("summary is JSON");
        let heads = window["cases"].as_array_mut().expect("cases");
        let cases = entries_of(&folder, heads).ok_or_else(|| {
            ErrorReport::io("the run's results do not match its results folder".into())
        })?;
        let summary = if fill_from_index(&folder, heads, &cases) {
            window.to_string()
        } else {
            summary
        };
        let own_dir = self.own_dir.then(|| std::mem::take(&mut self.dir));
        self.dir.clear();
        Ok(Stored {
            summary: raw(summary),
            folder,
            worker: Some(worker),
            cases,
            modes: parts.modal.is_some(),
            memory: HashMap::new(),
            step_memory: HashMap::new(),
            step_basis: Mutex::new(None),
            own_dir,
        })
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        // Still the collector's (not handed to the kept results): remove temporary folder unless kept for resume.
        if self.own_dir && !self.keep_on_drop && !self.dir.as_os_str().is_empty() {
            self.sink.take();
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
    other_modal: Vec<ModalResults>,
    joints: Vec<Id>,
    diaphragm_centers: Vec<DiaphragmCentre>,
    pier_sections: Vec<PierSection>,
    spandrel_sections: Vec<SpandrelSection>,
    slab_design: Vec<osab_solver::results::DesignedSteel>,
    beam_design: Vec<osab_solver::results::DesignedBeam>,
    instabilities: Vec<Instability>,
    failed: Vec<FailedCase>,
    buckling: Vec<BucklingHead>,
}

/// A buckling case without its shapes: its factors, and the joints of its shapes (their order in each shape's bytes).
#[derive(Serialize)]
struct BucklingHead {
    id: Id,
    modes: Vec<BucklingModeHead>,
    joints: Vec<String>,
}

#[derive(Serialize)]
struct BucklingModeHead {
    mode: usize,
    factor: f64,
}

impl WindowParts {
    fn summary(
        &self,
        heads: &[CaseHead],
        first: &FirstCase,
        has_components: bool,
        has_fiber_walls: bool,
    ) -> String {
        let modal = self.modal.as_ref().map(|m| modal_head(m, &self.joints));
        let other_modal = self
            .other_modal
            .iter()
            .map(|m| modal_head(m, &self.joints))
            .collect();
        serde_json::to_string(&Summary {
            title: &self.title,
            units: &self.units,
            notes: &self.notes,
            cases: heads,
            mesh: self.mesh.as_ref(),
            modal,
            other_modal,
            diaphragm_centers: &self.diaphragm_centers,
            pier_sections: &self.pier_sections,
            spandrel_sections: &self.spandrel_sections,
            slab_design: &self.slab_design,
            beam_design: &self.beam_design,
            instabilities: &self.instabilities,
            failed: &self.failed,
            buckling: &self.buckling,
            geometry: &first.geometry,
            has_stories: first.stories,
            has_piers: first.piers,
            has_spandrels: first.spandrels,
            has_components,
            has_fiber_walls,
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
        // No load case (spectrum cases, or a history case's maximum and minimum only): no objects but the
        // joints, in the folder's order (a saved step's displacements come in it).
        return Ok(FirstCase {
            geometry: Geometry::joints(folder.joint_ids().map_err(report)?),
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
    /// The window's result `i` is the folder's `cases[i]`: an entry, or a saved step of a case with steps
    /// (deleted results close up).
    cases: Vec<Entry>,
    modes: bool,
    /// Kinds worked out while storing them is off.
    memory: HashMap<(usize, Kind), Value>,
    /// Kinds of saved steps worked out from their snapshots: (case, snapshot, kind).
    step_memory: HashMap<(usize, usize, Kind), Value>,
    /// What the saved steps of the case last asked for are made from (its modes' shapes and coordinates), read once:
    /// the time slider and the playback ask for step after step.
    step_basis: Mutex<Option<(usize, std::sync::Arc<folder::StepBasis>)>>,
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
    /// An error of its own kind when other results lie in the folder now.
    fn still_there(&self) -> Result<(), ErrorReport> {
        let same = self.folder.still_there();
        same.map_err(|e| ErrorReport::new("results_replaced", e))
    }

    /// Adds a note to the summary's.
    pub fn note(&mut self, text: &str) {
        let mut summary: Value = serde_json::from_str(self.summary.get()).expect("summary is JSON");
        match summary["notes"].as_array_mut() {
            Some(notes) => notes.push(text.into()),
            None => summary["notes"] = Value::from(vec![text]),
        }
        self.summary = raw(summary.to_string());
    }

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

    fn entry(&self, index: usize) -> Result<Entry, ErrorReport> {
        self.cases.get(index).copied().ok_or_else(|| no_case(index))
    }

    /// The folder entry of the window's result `index`, which is not a saved step.
    fn folder_case(&self, index: usize) -> Result<usize, ErrorReport> {
        match self.entry(index)? {
            Entry::Case(k) => Ok(k),
            Entry::Step { .. } => Err(ErrorReport::io(format!(
                "result {index} is a saved step: its values are read one by one"
            ))),
        }
    }

    /// The folder entry of the case with steps of the window's result `index` (any of its results).
    fn steps_case(&self, index: usize) -> Result<usize, ErrorReport> {
        let k = match self.entry(index)? {
            Entry::Case(k) | Entry::Step { case: k, .. } => k,
        };
        if self.folder.cases()[k].steps.is_none() {
            return Err(ErrorReport::io(format!(
                "case {} has no steps",
                self.folder.cases()[k].id
            )));
        }
        Ok(k)
    }

    /// The step table of the case with steps of the window's result `index` (`result_steps`).
    pub fn step_table(&self, index: usize) -> Result<StepTableOut, ErrorReport> {
        let k = self.steps_case(index)?;
        let info = self.folder.cases()[k].steps.as_ref().expect("steps");
        let rows = self.folder.steps(k).map_err(report)?;
        // A staged case's stage names (`steps.json`, docs/RESULTS_FORMAT.md).
        let names =
            std::fs::read_to_string(self.folder.dir().join(&info.folder).join("steps.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| serde_json::from_value::<Vec<String>>(v["stages"].clone()).ok())
                .unwrap_or_default();
        Ok(StepTableOut {
            coordinate: info.coordinate,
            rows: rows
                .iter()
                .map(|r| StepRowOut {
                    number: r.number,
                    flags: r.flags,
                    level: r.level,
                    time: r.time,
                    stage: r.stage,
                    substep: r.substep,
                })
                .collect(),
            stages: names,
        })
    }

    /// The histories of the case with steps of the window's result `index` (`result_histories`): the columns
    /// of `monitors` in that order (all when none are named).
    pub fn histories(
        &self,
        index: usize,
        monitors: Option<&[String]>,
    ) -> Result<HistoriesOut, ErrorReport> {
        let k = self.steps_case(index)?;
        let (columns, rows) = self.folder.history(k).map_err(report)?;
        let at: Vec<usize> = match monitors {
            None => (0..columns.len()).collect(),
            Some(names) => names
                .iter()
                .map(|m| {
                    columns.iter().position(|c| &c.monitor == m).ok_or_else(|| {
                        ErrorReport::io(format!(
                            "case {} has no history of monitor {m}",
                            self.folder.cases()[k].id
                        ))
                    })
                })
                .collect::<Result<_, _>>()?,
        };
        Ok(HistoriesOut {
            columns: at.iter().map(|&i| columns[i].clone()).collect(),
            rows: rows
                .iter()
                .map(|r| at.iter().map(|&i| r[i]).collect())
                .collect(),
        })
    }

    /// The displacements of saved step `number` of the case with steps of the window's result `index` (the time
    /// slider): its snapshot's, or a history case's modes times their coordinates at that step
    /// (`Stored::step_displacements`); UX..RZ of each joint of the summary's geometry, as a mode's shape.
    pub fn step_displacements(&self, index: usize, number: usize) -> Result<Vec<u8>, ErrorReport> {
        let k = self.steps_case(index)?;
        let basis = {
            let mut kept = self.step_basis.lock().unwrap();
            match kept.as_ref() {
                Some((case, b)) if *case == k => b.clone(),
                _ => {
                    let b = std::sync::Arc::new(self.folder.step_basis(k).map_err(report)?);
                    *kept = Some((k, b.clone()));
                    b
                }
            }
        };
        let v = basis
            .displacements(&self.folder, k, number)
            .map_err(report)?;
        let mut out = crate::case_codec::BINARY.to_vec();
        for x in v {
            out.extend(x.to_le_bytes());
        }
        Ok(out)
    }

    /// A kind of a saved step as JSON: stored with the step (its primary kind always), else worked out from its
    /// snapshot at its step's level (`store::snapshot_kind`) and kept in memory (never written into the case's
    /// folder: a run's steps are its own).
    fn step_value(
        &mut self,
        case: usize,
        snapshot: usize,
        kind: Kind,
    ) -> Result<Value, ErrorReport> {
        if let Some(v) = self.step_memory.get(&(case, snapshot, kind)) {
            return Ok(v.clone());
        }
        if let Some(v) = self
            .folder
            .snapshot_block(case, snapshot, kind)
            .map_err(report)?
        {
            return Ok(v);
        }
        self.start_worker()?;
        let v = folder::snapshot_kind(
            &self.folder,
            self.worker.as_ref().expect("started"),
            case,
            snapshot,
            kind,
        )
        .map_err(report)?;
        self.step_memory.insert((case, snapshot, kind), v.clone());
        Ok(v)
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
        crate::kinds::number(kind)?;
        let kind = folder::kind_named(kind).expect("a kind");
        if let Entry::Step { case, snapshot } = self.entry(index)? {
            return self.step_kind(case, snapshot, kind);
        }
        let k = self.folder_case(index)?;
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

    /// One kind of a saved step's values for the window, as [`Stored::case_kind`] gives a case's: its
    /// displacements are the step's snapshot.
    fn step_kind(
        &mut self,
        case: usize,
        snapshot: usize,
        kind: Kind,
    ) -> Result<Vec<u8>, ErrorReport> {
        let mut v = self.step_value(case, snapshot, kind)?;
        if kind == Kind::Frames {
            let mut primary = self.step_value(case, snapshot, Kind::Primary)?;
            if let (Some(fields), Some(links)) = (v.as_object_mut(), primary.get_mut("links")) {
                fields.insert("links".into(), links.take());
            }
        }
        let u = if kind == Kind::Primary {
            Some(self.folder.snapshot(case, snapshot).map_err(report)?)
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
        let Entry::Case(k) = self.cases[index] else {
            return false;
        };
        self.folder
            .stored(k, folder::kind_named(kind).expect("a kind"))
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

    /// One mode's shape (its index in that case's modes) of the `case`-th modal case after the first (from 0,
    /// the summary's `other_modal` order): UX..RZ of each of the modal `joints`, as [`Stored::mode`].
    pub fn other_mode(&self, case: usize, index: usize) -> Result<Vec<u8>, ErrorReport> {
        let cases = self.folder.other_modal_cases();
        if cases.get(case).is_none_or(|(_, n)| index >= *n) {
            return Err(ErrorReport::io(format!(
                "no shape for mode {} of modal case number {}: run the analysis again",
                index + 1,
                case + 2
            )));
        }
        let v = self.folder.other_mode_shape(case, index).map_err(report)?;
        let mut out = crate::case_codec::BINARY.to_vec();
        for x in v {
            out.extend(x.to_le_bytes());
        }
        Ok(out)
    }

    /// Mode `mode` (from 0) of the `case`-th buckling case (from 0, the summary's order): UX..RZ of each joint of
    /// that case's `joints`, as a mode's shape.
    pub fn buckling_shape(&self, case: usize, mode: usize) -> Result<Vec<u8>, ErrorReport> {
        let v = self.folder.buckling_shape(case, mode).map_err(report)?;
        let mut out = crate::case_codec::BINARY.to_vec();
        for x in v {
            out.extend(x.to_le_bytes());
        }
        Ok(out)
    }

    /// Deletes the kinds worked out after the run (primary results kept).
    pub fn delete_derived(&mut self) -> Result<(), ErrorReport> {
        self.memory.clear();
        self.step_memory.clear();
        *self.step_basis.lock().unwrap() = None;
        self.folder.delete_derived().map_err(report)
    }

    /// Evaluates acceptance ratios on the stored results (using `model` if given, else the run's stored model).
    /// When `model` matches the stored model's acceptance inputs and `store_derived` is true, caches `acceptance.json`
    /// in the results folder (removed by `delete_derived`); if limits/checks were edited without a new run, recomputes
    /// fresh ratios from the stored results without returning stale cached values.
    pub fn acceptance(
        &mut self,
        model: Option<&Model>,
        store_derived: bool,
    ) -> Result<Value, ErrorReport> {
        let out = match model {
            Some(m) => {
                let stored_model = self.folder.model().map_err(report)?;
                let same = acceptance_inputs_key(m) == acceptance_inputs_key(&stored_model);
                folder::acceptance_for_model(&mut self.folder, m, same, same && store_derived)
                    .map_err(report)?
            }
            None => {
                if store_derived {
                    folder::acceptance(&mut self.folder).map_err(report)?
                } else {
                    let stored_model = self.folder.model().map_err(report)?;
                    folder::acceptance_for_model(&mut self.folder, &stored_model, false, false)
                        .map_err(report)?
                }
            }
        };
        serde_json::to_value(out).map_err(|e| ErrorReport::io(e.to_string()))
    }

    /// Directory of the underlying results folder (for tests).
    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        self.folder.dir()
    }
}

/// Canonical JSON key of the model fields that affect acceptance evaluation (limits, limit_states, acceptance checks).
fn acceptance_inputs_key(m: &Model) -> Value {
    serde_json::json!({
        "limit_states": m.limit_states,
        "acceptance": m.acceptance,
        "link_limits": m.link_properties.iter().map(|p| (
            &p.id,
            p.nonlinear.iter().map(|(d, l)| (d, &l.limits)).collect::<Vec<_>>()
        )).collect::<Vec<_>>(),
        "hinge_limits": m.hinge_properties.iter().map(|p| (&p.id, &p.limits)).collect::<Vec<_>>(),
        "material_limits": m.materials.iter().map(|mat| (
            &mat.id,
            mat.nonlinear.as_ref().and_then(|n| n.limits.as_ref())
        )).collect::<Vec<_>>(),
    })
}

/// Writes the results next to the model file, for `model` (the model as saved): the run's folder is copied
/// to a new folder of this program's own, which then replaces the old one when it is whole
/// (`osab_engine::store::replace_folder`; two programs may save at once), and the results go on from
/// there (kinds worked out later are stored next to the model). Results of a model changed since the run are
/// not saved (`false`). On an error the results go on from where they were, and those saved before stay: kind
/// `results_held` when another program has a file of theirs open.
pub fn save(model_path: &Path, model: &Model, results: &mut Stored) -> Result<bool, ErrorReport> {
    results.still_there()?;
    if folder::model_hash(model) != results.folder.model_hash() {
        return Ok(false);
    }
    let dir = results_dir(model_path);
    let from = results.folder.dir().to_path_buf();
    if from == dir {
        folder::replace_file(&dir.join(SUMMARY), results.summary.get().as_bytes())
            .map_err(|e| refused(&dir, e))?;
        folder::clear_leftovers(&dir);
        return Ok(true);
    }
    folder::settle(&dir);
    if dir.exists() && !folder::is_results(&dir).map_err(|e| refused(&dir, e))? {
        return Err(ErrorReport::io(format!(
            "{}: this folder is not a results folder; it is not replaced",
            dir.display()
        )));
    }
    let new = folder::fresh(&dir);
    copy_results(&from, &new, results.summary.get())
        .and_then(|()| results.still_there())
        .inspect_err(|_| {
            let _ = folder::discard(&new);
        })?;
    folder::replace_folder(&dir).map_err(|e| refused(&dir, e))?;
    // Opened in its place, with every folder in it. When a file is in use just now, the results go on from where they
    // were: they are saved all the same.
    let Ok(saved) = Folder::open(&dir) else {
        return Ok(true);
    };
    // What still reads the run's own folder ends before that is removed.
    results.worker.take();
    results.folder = saved;
    if let Some(d) = results.own_dir.take() {
        let _ = std::fs::remove_dir_all(d);
    }
    Ok(true)
}

/// Results that could not take the place of those in `dir`.
fn refused(dir: &Path, e: std::io::Error) -> ErrorReport {
    let kind = if folder::held(&e) {
        "results_held"
    } else {
        "results_not_saved"
    };
    ErrorReport::new(kind, io("replace", dir, e).message)
}

/// The results folder `from` copied to `to`, with the window's `summary`: its own index last, so that a copy in part
/// is not taken for a whole one.
fn copy_results(from: &Path, to: &Path, summary: &str) -> Result<(), ErrorReport> {
    folder::discard(to).map_err(|e| refused(to, e))?;
    std::fs::create_dir_all(to).map_err(|e| io("make", to, e))?;
    let own_index = from.join(INDEX);
    copy_dir(from, to, &own_index)?;
    std::fs::write(to.join(SUMMARY), summary).map_err(|e| io("write", to, e))?;
    let index = to.join(INDEX);
    folder::again(|| std::fs::copy(&own_index, &index)).map_err(|e| io("write", &index, e))?;
    Folder::open(to).map(drop).map_err(report)
}

/// Copies a results folder's files into `to` (made already), with its folders (`cases/<n>/` of the cases with steps,
/// format 9), all but the file `but`: a results folder inside keeps its own index.
fn copy_dir(from: &Path, to: &Path, but: &Path) -> Result<(), ErrorReport> {
    for entry in std::fs::read_dir(from).map_err(|e| io("read", from, e))? {
        let entry = entry.map_err(|e| io("read", from, e))?;
        let target = to.join(entry.file_name());
        if entry.file_type().map_err(|e| io("read", from, e))?.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| io("make", &target, e))?;
            copy_dir(&entry.path(), &target, but)?;
        } else if entry.path() != but {
            folder::again(|| std::fs::copy(entry.path(), &target))
                .map_err(|e| io("write", &target, e))?;
        }
    }
    Ok(())
}

/// The saved results of `model` (read from `model_path`), when the folder is there, made by this program
/// version, and belongs to it.
pub fn load(model_path: &Path, model: &Model) -> Option<Stored> {
    let dir = results_dir(model_path);
    folder::settle(&dir);
    let folder = Folder::open(&dir).ok()?;
    if folder.model_hash() != folder::model_hash(model) {
        return None;
    }
    let mut summary = raw(std::fs::read_to_string(dir.join(SUMMARY)).ok()?);
    let mut window: Value = serde_json::from_str(summary.get()).ok()?;
    // The window's cases (some may have been deleted before saving), matched to the folder's in order; a saved
    // step to its case's folder.
    let cases = entries_of(&folder, window["cases"].as_array()?)?;
    let mut filled = fill_from_index(&folder, window["cases"].as_array_mut()?, &cases);
    // A window summary saved before its heads carried the automatic lateral loads takes them from the folder's
    // own summary (the run's heads, in the folder's order).
    let run = folder.summary().ok();
    for (head, e) in window["cases"].as_array_mut()?.iter_mut().zip(&cases) {
        let Entry::Case(k) = *e else { continue };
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
    // A window summary saved before its heads carried a nonlinear static case's level takes it from the folder's
    // case entry (a stopped case must not reopen looking finished).
    for (head, e) in window["cases"].as_array_mut()?.iter_mut().zip(&cases) {
        let Entry::Case(k) = *e else { continue };
        let entry = &folder.cases()[k];
        if head.get("level").is_none() {
            if let Some(level) = entry.level {
                head["level"] = level.into();
                filled = true;
            }
        }
        if entry.from_parts && head.get("from_parts").is_none() {
            head["from_parts"] = true.into();
            filled = true;
        }
    }
    if filled {
        summary = raw(window.to_string());
    }
    let modes = !window["modal"].is_null();
    folder.still_there().ok()?;
    Some(Stored {
        summary,
        folder,
        worker: None,
        cases,
        modes,
        memory: HashMap::new(),
        step_memory: HashMap::new(),
        step_basis: Mutex::new(None),
        own_dir: None,
    })
}

#[cfg(test)]
#[path = "result_contract_tests.rs"]
mod result_contract_tests;
