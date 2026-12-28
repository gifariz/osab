use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use osab_solver::later::Kind;
use osab_solver::results::{CaseResults, Saved, Step};
use osab_solver::{Model, Results};
use serde_json::{json, Value};

use super::format::{
    encode, engine, fields, has, io, kind_name, model_hash, record_head, seal, CaseEntry, Index,
    OtherModes, M_TAG, P_TAG, T_TAG, U_TAG, VERSION, VERSION_COMPONENTS, VERSION_HISTORY,
    VERSION_STEPS,
};
use super::steps::{Coordinate, HistoryColumn, StepRow, StepWriter, SNAPSHOT};

fn write_floats(
    path: &Path,
    tag: &[u8; 4],
    per: usize,
    records: &[Vec<f64>],
) -> Result<(), String> {
    let mut f =
        std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| io("write", path, e))?);
    let mut bytes = tag.to_vec();
    bytes.extend([0u8; 4]);
    bytes.extend((per as u64).to_le_bytes());
    for (k, r) in records.iter().enumerate() {
        let values: Vec<u8> = r.iter().flat_map(|x| x.to_le_bytes()).collect();
        bytes.extend(record_head(tag, k, &values));
        bytes.extend(values);
    }
    f.write_all(&bytes).map_err(|e| io("write", path, e))
}

/// Writes a run's results into a folder case by case, as the run hands them on: the displacements, the
/// primary block and every other kind the run made.
pub struct RunWriter {
    dir: PathBuf,
    cases: Vec<CaseEntry>,
    heads: Vec<CaseResults>,
    joints: Option<Vec<String>>,
    u: std::io::BufWriter<std::fs::File>,
    per: usize,
    blocks: HashMap<Kind, (std::fs::File, std::fs::File, u64)>,
    /// The folder's `model.json` and its last index as this run wrote them: another run that begins in the folder writes
    /// its own model, and removes the index before any other file.
    begun: super::stamp::Written,
    indexed: Option<super::stamp::Written>,
    /// The model's fingerprint, for the index written while the run goes on.
    model_hash: String,
    end_keys: std::collections::BTreeMap<String, String>,
    /// When the index was last written while the run goes on, and how often it is.
    index_at: Option<std::time::Instant>,
    index_every: std::time::Duration,
    /// `finish` wrote the whole folder (a writer dropped before that writes a last partial index).
    finished: bool,
    /// The cases with steps begun so far (their folders `cases/0`, `cases/1` ...).
    pub(super) step_cases: usize,
    /// The model, kept when it has cases with steps (their histories' monitors).
    model: Option<Model>,
    /// The meshed model used to evaluate frame hinge monitors (present only when `model` has them).
    eval_model: Option<Model>,
    /// The case with steps being written (its id and writer) and, once handed on, its maximum.
    open: Option<(String, StepWriter)>,
    max: Option<CaseResults>,
    /// The case open is a history case (`history_modal`: modal coordinates were written and bounds can be
    /// replayed from them; false for direct histories whose bounds are made by the run and kept); a history
    /// case's modal coordinates were written (format 10).
    history_open: bool,
    history_modal: bool,
    modal_written: bool,
    /// Whether a case with the components of laws with memory was written.
    components_written: bool,
    /// The folder is this run's alone until the writer is gone.
    _claim: super::claim::Claim,
}

impl RunWriter {
    /// A new folder (an old one at `dir` is replaced) for the results of `model`.
    pub fn create(dir: &Path, model: &Model) -> Result<RunWriter, String> {
        Self::start(dir, model, false)
    }

    /// Keep private history prefixes while rebuilding the public files in case order.
    pub fn resume(dir: &Path, model: &Model) -> Result<RunWriter, String> {
        Self::start(dir, model, true)
    }

    /// Only a results folder (or an empty one) is replaced: any other folder of that name is the user's.
    fn may_replace(dir: &Path) -> Result<(), String> {
        // Asked a few times: a run that begins there at this moment gives its first file its name between two looks.
        for wait in [10, 40, 0] {
            if !dir.exists() || super::swap::is_results(dir).map_err(|e| io("read", dir, e))? {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(wait));
        }
        Err(format!(
            "{}: this folder is not a results folder; it is not replaced (give another name)",
            dir.display()
        ))
    }

    fn write_own_index(&mut self, index: &Index) -> Result<(), String> {
        // Without the model this run wrote, the folder is another run's, whatever the disk says of the index.
        let written = write_index(&self.dir, index).and_then(|()| {
            let path = self.dir.join("index.json");
            super::stamp::Written::of(path.clone()).map_err(|e| io("read", &path, e))
        });
        match written {
            Ok(w) => self.indexed = Some(w),
            Err(_) if !self.begun.same() => return Err(self.lost()),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// Whether a run can begin the folder `dir` as things are now, asked before a long computation: nothing is changed.
    pub(super) fn may_begin(dir: &Path) -> Result<(), String> {
        super::claim::claim(dir)?;
        Self::free_to_replace(dir)
    }

    fn free_to_replace(dir: &Path) -> Result<(), String> {
        Self::may_replace(dir)?;
        super::swap::removable(dir).map_err(|e| {
            if super::held(&e) {
                format!(
                    "{}: a file in this folder is open in another program, so the run cannot replace it; nothing in it \
                     was changed ({e})",
                    dir.display()
                )
            } else {
                io("replace", dir, e)
            }
        })
    }

    /// An error when another run began in the folder since: what is there is that run's.
    fn still_mine(&self) -> Result<(), String> {
        if self.begun.same() && self.indexed.as_ref().is_none_or(|i| i.same()) {
            return Ok(());
        }
        Err(self.lost())
    }

    fn lost(&self) -> String {
        format!(
            "{}: another run replaced or removed this folder while this one went on: the results of this run are not \
             saved",
            self.dir.display()
        )
    }

    fn start(dir: &Path, model: &Model, resume: bool) -> Result<RunWriter, String> {
        // Before anything is replaced: a refused run must not cost the results that are there.
        model.check_drawn().map_err(|e| e.to_string())?;
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io("make", parent, e))?;
        }
        let claim = super::claim::claim(dir)?;
        if dir.exists() {
            // Asked again, now that the computation is done up to the first result.
            Self::free_to_replace(dir)?;
            if resume {
                super::restart::prepare(dir)?;
            } else {
                super::discard(dir).map_err(|e| io("replace", dir, e))?;
            }
        }
        std::fs::create_dir_all(dir).map_err(|e| io("make", dir, e))?;
        let model_path = dir.join("model.json");
        let text = osab_solver::api::model_to_json(model);
        let begun = super::stamp::Written::write(model_path.clone(), &text)
            .map_err(|e| io("write", &model_path, e))?;
        let u_path = dir.join("u.bin");
        let u = std::io::BufWriter::new(
            std::fs::File::create(&u_path).map_err(|e| io("write", &u_path, e))?,
        );
        let has_steps = model
            .load_cases
            .iter()
            .any(|c| c.nonlinear.as_ref().is_some_and(|n| n.has_steps()));
        let keep_model = has_steps
            || model.has_memory_laws()
            || model.staged_field().is_some()
            || model.has_cracked_dependents()
            || model
                .history_cases
                .iter()
                .any(|c| c.kind == osab_solver::model::history::HistoryType::Direct);
        let eval_model = if has_steps && model.monitors.iter().any(|m| m.frame.is_some()) {
            Some(
                osab_mesh::mesh(model)
                    .map_err(|e| format!("mesh for hinge monitors: {e}"))?
                    .model,
            )
        } else {
            None
        };
        let mut writer = RunWriter {
            dir: dir.to_path_buf(),
            cases: Vec::new(),
            heads: Vec::new(),
            joints: None,
            u,
            per: 0,
            blocks: HashMap::new(),
            begun,
            indexed: None,
            model_hash: model_hash(model),
            end_keys: if model.load_cases.iter().any(|c| c.nonlinear.is_some())
                || model.history_cases.iter().any(|c| c.is_nonlinear())
            {
                super::fingerprints(model).cases
            } else {
                Default::default()
            },
            index_at: None,
            index_every: std::time::Duration::from_secs(1),
            finished: false,
            step_cases: 0,
            model: keep_model.then(|| model.clone()),
            eval_model,
            open: None,
            max: None,
            history_open: false,
            history_modal: false,
            modal_written: false,
            components_written: false,
            _claim: claim,
        };
        // The folder says from its beginning that its run did not finish.
        writer.write_partial_index()?;
        writer.index_at = None;
        Ok(writer)
    }

    /// How often the index is written while the run goes on (after a case, when this long has passed since the
    /// last time; default one second). Zero: after every case.
    pub fn index_every(&mut self, every: std::time::Duration) {
        self.index_every = every;
    }

    /// Writes the index of the cases handed on so far, marked partial: beside the old one, then over it, so a
    /// reader sees one whole index or the other. The displacements are flushed first (the blocks and their
    /// index lines already are).
    fn write_partial_index(&mut self) -> Result<(), String> {
        let u_path = self.dir.join("u.bin");
        self.u.flush().map_err(|e| io("write", &u_path, e))?;
        let index = Index {
            version: self.version(&[], false),
            engine: engine(),
            model_hash: self.model_hash.clone(),
            joints: self.joints.as_ref().map_or(0, Vec::len),
            cases: self.cases.clone(),
            modes: 0,
            other_modes: Vec::new(),
            buckling: Vec::new(),
            partial: true,
        };
        self.still_mine()?;
        self.write_own_index(&index)?;
        self.index_at = Some(std::time::Instant::now());
        Ok(())
    }

    /// The folder's format: [`VERSION_COMPONENTS`] once a case with the components of laws with memory is in
    /// it, [`VERSION_HISTORY`] once a history case's modal coordinates or a buckling case's shapes are, [`VERSION_STEPS`]
    /// once a case with steps is, else [`VERSION`] as before.
    fn version(&self, other_modes: &[OtherModes], buckling: bool) -> u32 {
        if self.components_written {
            VERSION_COMPONENTS
        } else if self.modal_written || buckling {
            VERSION_HISTORY
        } else if !other_modes.is_empty() || self.cases.iter().any(|c| c.steps.is_some()) {
            VERSION_STEPS
        } else {
            VERSION
        }
    }

    /// Begins a case with steps, in its folder `cases/<n>`: its steps are written as the run saves them
    /// ([`StepWriter::step`]), then the writer is handed back with the case's maximum and minimum
    /// ([`RunWriter::case_with_steps`]).
    pub fn steps(
        &mut self,
        coordinate: Coordinate,
        columns: &[HistoryColumn],
        stages: &[String],
    ) -> Result<StepWriter, String> {
        let n = self.step_cases;
        self.step_cases += 1;
        StepWriter::create(&self.dir, n, coordinate, columns, stages)
    }

    pub(super) fn end_key(&self, id: &str) -> Option<(PathBuf, &str, &str)> {
        let fingerprint = self.end_keys.get(id)?;
        Some((
            self.dir
                .join("endpoints")
                .join(format!("{fingerprint}.bin")),
            &self.model_hash,
            fingerprint,
        ))
    }

    pub(super) fn restart_key(&self, id: &str) -> Result<(PathBuf, usize, String, String), String> {
        let model = self
            .model
            .as_ref()
            .filter(|m| {
                m.history_cases.iter().any(|c| {
                    c.id.0 == id && c.kind == osab_solver::model::history::HistoryType::Direct
                })
            })
            .ok_or_else(|| format!("unknown direct history {id}"))?;
        Ok((
            self.dir.clone(),
            self.step_cases,
            self.model_hash.clone(),
            super::fingerprints(model).cases[id].clone(),
        ))
    }

    /// Publish only the next case, after all earlier cases have reached the index.
    pub fn finish_history(
        &mut self,
        mut stream: super::HistoryStream,
        max: &CaseResults,
        min: &CaseResults,
    ) -> Result<(), String> {
        let w = stream.writer.as_ref().expect("open");
        let next = self.cases.iter().filter(|c| c.steps.is_some()).count() / 2;
        let folder = format!("cases/{next}");
        if self.open.is_some()
            || w.dir != self.dir.join(&folder)
            || w.folder != folder
            || stream.id != max.id.0
            || max.id != min.id
            || max.step != Some(Step::Max)
            || min.step != Some(Step::Min)
            || [max, min]
                .iter()
                .any(|c| c.saved != Some(Saved::Bounds { count: w.count }))
        {
            return Err(format!(
                "history {}: expected matching bounds in {folder} in case order",
                stream.id
            ));
        }
        self.components_written |=
            stream.components || !max.components.is_empty() || !min.components.is_empty();
        let dir = w.dir.clone();
        self.case_with_steps(stream.writer.take().expect("open"), max, min)?;
        super::restart::completed(&dir)
    }

    /// A case with steps, ended: its maximum and minimum over its saved steps, as two entries (step `max` and
    /// `min`) made by the run and kept, with every kind, and its steps' folder.
    pub fn case_with_steps(
        &mut self,
        steps: StepWriter,
        max: &CaseResults,
        min: &CaseResults,
    ) -> Result<(), String> {
        if max.id != min.id {
            return Err(format!(
                "a case with steps: its maximum ({}) and minimum ({}) are of different cases",
                max.id, min.id
            ));
        }
        self.with_steps(steps, max, min, true)
    }

    /// [`RunWriter::case_with_steps`]; `stored`: the entries are made by the run and kept (a pushover's), or
    /// made again from the modes later (a history case's).
    fn with_steps(
        &mut self,
        steps: StepWriter,
        max: &CaseResults,
        min: &CaseResults,
        stored: bool,
    ) -> Result<(), String> {
        // A snapshot can supply the joint order before any displacement bounds.
        if self.joints.is_none() && max.displacements.is_empty() {
            if let Some(ids) = steps.snapshot_joints() {
                self.set_joints(&max.id.0, ids.to_vec())?;
            }
        }
        let info = steps.info();
        drop(steps);
        for (c, step) in [(max, "max"), (min, "min")] {
            self.entry(c, Some(json!(step)), Some(info.clone()), stored)?;
        }
        Ok(())
    }

    /// One case of the run, in the run's order. The results of a case with steps
    /// come as its saved steps, then its maximum and minimum: the steps go into the case's folder
    /// (its step table, its histories by the model's monitors, its snapshots), the maximum and minimum
    /// end it.
    pub fn case(&mut self, c: &CaseResults) -> Result<(), String> {
        if !c.components.is_empty() {
            self.components_written = true;
        }
        match c.saved {
            // A memory case, or a combination that takes a case with steps, a direct history or a memory
            // case: made by the run with every kind and kept.
            None => {
                let stored = self.model.as_ref().is_some_and(|m| {
                    if c.combination.is_some() {
                        osab_solver::results::combine::takes_steps(m, &c.id)
                            || m.takes_direct_history(&c.id)
                            || m.takes_memory_case(&c.id)
                    } else {
                        m.is_memory_case(&c.id)
                    }
                });
                self.entry(c, None, None, stored)
            }
            Some(Saved::History) => self.history_head(c),
            Some(Saved::Step { .. }) if self.history_open => {
                let (id, w) = self
                    .open
                    .as_mut()
                    .ok_or_else(|| format!("case {}: a snapshot without its history", c.id))?;
                if *id != c.id.0 {
                    return Err(format!("case {}: a snapshot of another history case", c.id));
                }
                w.snapshot(c)
            }
            Some(Saved::Step { snapshot }) => {
                let Some(model) = self.model.take() else {
                    return Err(format!(
                        "case {}: a saved step of a model without cases with steps",
                        c.id
                    ));
                };
                let eval = self.eval_model.take();
                let written = self.step(&model, eval.as_ref(), c, snapshot);
                self.model = Some(model);
                self.eval_model = eval;
                written
            }
            Some(Saved::Bounds { .. }) => match c.step {
                Some(Step::Max) => {
                    if matches!(c.saved, Some(Saved::Bounds { count: 0 })) && self.open.is_none() {
                        if let Some(model) = self.model.as_ref() {
                            let names = crate::stage_names(model, &c.id);
                            // A skipped case has bounds but no head or first step.
                            let history = model.is_history(&c.id);
                            if history || !names.is_empty() || model.has_steps(&c.id) {
                                let (coordinate, columns) = if history {
                                    (Coordinate::Time, super::history_columns(model))
                                } else {
                                    (
                                        if names.is_empty() {
                                            Coordinate::Level
                                        } else {
                                            Coordinate::Stage
                                        },
                                        super::history_columns_without_kinematics(model),
                                    )
                                };
                                let w = self.steps(coordinate, &columns, &names)?;
                                self.open = Some((c.id.0.clone(), w));
                            }
                        }
                    }
                    self.max = Some(c.clone());
                    Ok(())
                }
                Some(Step::Min) => {
                    let max = self
                        .max
                        .take()
                        .ok_or_else(|| format!("case {}: its minimum before its maximum", c.id))?;
                    let (id, w) = self
                        .open
                        .take()
                        .ok_or_else(|| format!("case {}: its bounds without its steps", c.id))?;
                    if id != c.id.0 {
                        return Err(format!("case {}: the bounds of another case's steps", c.id));
                    }
                    self.history_open = false;
                    let stored = !std::mem::take(&mut self.history_modal);
                    self.with_steps(w, &max, c, stored)
                }
                _ => Err(format!(
                    "case {}: bounds that are not a maximum or a minimum",
                    c.id
                )),
            },
        }
    }

    /// A history case's head: its folder begun with every step, the histories
    /// and the modal coordinates; its snapshots and its bounds follow.
    fn history_head(&mut self, c: &CaseResults) -> Result<(), String> {
        let h = c
            .history
            .as_ref()
            .ok_or_else(|| format!("case {}: a history head without its record", c.id))?;
        if self.open.is_some() {
            return Err(format!(
                "case {}: a history case before the case with steps before it ended",
                c.id
            ));
        }
        let mut w = self.steps(Coordinate::Time, &h.columns, &[])?;
        for (r, values) in h.rows.iter().zip(&h.history) {
            w.row((*r).into(), values)?;
        }
        let has_modal = !h.modes.is_empty();
        if has_modal {
            w.modal(&h.modes, &h.q, &h.rate, &h.acceleration)?;
            self.modal_written = true;
        }
        self.open = Some((c.id.0.clone(), w));
        self.history_open = true;
        self.history_modal = has_modal;
        Ok(())
    }

    /// A saved step of a case with steps into its folder (begun with its first step).
    fn step(
        &mut self,
        model: &Model,
        eval: Option<&Model>,
        c: &CaseResults,
        snapshot: bool,
    ) -> Result<(), String> {
        if self.open.as_ref().is_some_and(|(id, _)| *id != c.id.0) {
            return Err(format!(
                "case {}: a saved step before the case with steps before it ended",
                c.id
            ));
        }
        if self.open.is_none() {
            let columns = super::history_columns_without_kinematics(model);
            let names = crate::stage_names(model, &c.id);
            let coordinate = if c.stage.is_some() {
                Coordinate::Stage
            } else {
                Coordinate::Level
            };
            let w = self.steps(coordinate, &columns, &names)?;
            self.open = Some((c.id.0.clone(), w));
        }
        let number = match c.step {
            Some(Step::Number(n)) => n as u32,
            _ => return Err(format!("case {}: a saved step without its number", c.id)),
        };
        let history = super::monitor_values_without_kinematics(eval.unwrap_or(model), c)?;
        let row = StepRow {
            number,
            flags: if snapshot { SNAPSHOT } else { 0 },
            level: c.level.unwrap_or(0.0),
            time: c.stage.as_ref().map_or(0.0, |s| s.days),
            stage: c.stage.as_ref().map_or(0, |s| s.number),
            substep: c.stage.as_ref().map_or(0, |s| s.substep),
        };
        let (_, w) = self.open.as_mut().expect("opened above");
        w.step(row, &history, snapshot.then_some(c))
    }

    fn set_joints(&mut self, id: &str, ids: Vec<String>) -> Result<(), String> {
        let u_path = self.dir.join("u.bin");
        match &self.joints {
            None => {
                self.per = ids.len() * 6;
                let mut head = U_TAG.to_vec();
                head.extend([0u8; 4]);
                head.extend((self.per as u64).to_le_bytes());
                self.u
                    .write_all(&head)
                    .map_err(|e| io("write", &u_path, e))?;
                // With the first case, so a partial folder's displacements can be read by joint.
                let joints_path = self.dir.join("joints.json");
                std::fs::write(&joints_path, serde_json::to_string(&ids).expect("ids"))
                    .map_err(|e| io("write", &joints_path, e))?;
                self.joints = Some(ids);
            }
            Some(j) if *j != ids => {
                return Err(format!(
                    "case {}: its joints differ from the first case's",
                    id
                ));
            }
            Some(_) => {}
        }
        Ok(())
    }

    /// An entry: a case of the run, or (`steps` given) the maximum or minimum of a case with steps, `step`
    /// its step.
    fn entry(
        &mut self,
        c: &CaseResults,
        step: Option<serde_json::Value>,
        steps: Option<super::steps::StepInfo>,
        stored: bool,
    ) -> Result<(), String> {
        let envelopes = if stored && steps.is_some() {
            self.model
                .as_ref()
                .and_then(|m| m.history_cases.iter().find(|h| h.id == c.id))
                .and_then(|h| h.output.as_ref()?.envelopes.clone())
        } else {
            None
        };
        let keeps = |name: &str| {
            envelopes
                .as_ref()
                .is_none_or(|names| names.iter().any(|k| k == name))
        };
        let n = self.cases.len();
        if keeps("primary") {
            let u_path = self.dir.join("u.bin");
            self.set_joints(
                &c.id.0,
                c.displacements.iter().map(|d| d.node.0.clone()).collect(),
            )?;
            // Preserve case-number offsets across omitted bounds. No displacement
            // record is written or read for those entries.
            if self.cases.last().is_some_and(|c| !c.keeps("primary")) {
                self.u
                    .seek(SeekFrom::Start(16 + n as u64 * (8 + 8 * self.per as u64)))
                    .map_err(|e| io("seek", &u_path, e))?;
            }
            let mut values = Vec::with_capacity(8 * self.per);
            for d in &c.displacements {
                for x in d.values.as_array() {
                    values.extend(x.to_le_bytes());
                }
            }
            self.u
                .write_all(&record_head(U_TAG, n, &values))
                .and_then(|()| self.u.write_all(&values))
                .map_err(|e| io("write", &u_path, e))?;
        }
        // A cracked case's kinds are all kept, empty ones too: one missing later was lost (it cannot be worked
        // out again with the model's stiffness). So are those of a stored case with steps (made over its steps);
        // a history case's are made again from its modes.
        let cracked = !c.cracked.is_empty() || !c.cracked_beams.is_empty();
        let on_cracked = self.model.as_ref().is_some_and(|m| {
            if c.combination.is_some() {
                m.takes_on_cracked(&c.id)
            } else {
                m.on_cracked(&c.id).is_some()
            }
        });
        let all = cracked || stored || on_cracked;
        for kind in Kind::ALL.into_iter().filter(|k| all || has(c, *k)) {
            if keeps(kind_name(kind)) {
                put_block(&self.dir, &mut self.blocks, n, kind, fields(c, kind))?;
            } else if kind == Kind::Primary && keeps("components") {
                put_block(
                    &self.dir,
                    &mut self.blocks,
                    n,
                    kind,
                    json!({"components":c.components}),
                )?;
            }
        }
        self.cases.push(CaseEntry {
            stage_names: vec![],
            id: c.id.0.clone(),
            combination: c.combination.map(|k| json!(k)),
            step: step.or_else(|| c.step.map(|s| json!(s))),
            spectrum: c.spectrum,
            cracked: !c.cracked.is_empty() || !c.cracked_beams.is_empty(),
            level: c.level,
            from_parts: c.from_parts,
            stopped: c.stopped.clone(),
            stored,
            on_cracked,
            envelopes,
            steps,
        });
        let mut head = c.clone();
        head.displacements.clear();
        head.reactions.clear();
        head.frames.clear();
        head.links.clear();
        head.link_deformations.clear();
        head.soil_pressures.clear();
        head.components.clear();
        head.fiber_walls.clear();
        head.shells.clear();
        head.joint_drifts.clear();
        head.story_drifts.clear();
        head.story_forces.clear();
        head.diaphragm_cm.clear();
        head.diaphragm_accelerations.clear();
        head.pier_forces.clear();
        head.spandrel_forces.clear();
        head.cracked.clear();
        head.cracked_beams.clear();
        self.heads.push(head);
        if self
            .index_at
            .is_none_or(|at| at.elapsed() >= self.index_every)
        {
            self.write_partial_index()?;
        }
        Ok(())
    }

    /// The rest of the run (`cases` empty): the summary, the mode shapes, the P-Delta state and the index.
    pub fn finish(mut self, model: &Model, mut rest: Results) -> Result<(), String> {
        self.finished = true;
        self.still_mine()?;
        let u_path = self.dir.join("u.bin");
        self.u.flush().map_err(|e| io("write", &u_path, e))?;
        // A run with only non-primary bounds can still have mode shapes.
        if self.joints.is_none() && self.cases.iter().any(|c| !c.keeps("primary")) {
            if let Some(mode) = rest.modal.as_ref().and_then(|m| m.modes.first()) {
                self.joints = Some(mode.shape.iter().map(|d| d.node.0.clone()).collect());
            }
        }
        let joints = self.joints.take().unwrap_or_default();
        let joints_path = self.dir.join("joints.json");
        std::fs::write(&joints_path, serde_json::to_string(&joints).expect("ids"))
            .map_err(|e| io("write", &joints_path, e))?;
        let mut modes = Vec::new();
        if let Some(m) = &mut rest.modal {
            for md in &mut m.modes {
                modes.push(
                    md.shape
                        .iter()
                        .flat_map(|d| d.values.as_array())
                        .collect::<Vec<f64>>(),
                );
                md.shape.clear();
            }
        }
        if !modes.is_empty() {
            let per = modes[0].len();
            write_floats(&self.dir.join("modes.bin"), M_TAG, per, &modes)?;
        }
        // The modal cases after the first: each one's shapes in modes/<k>.bin, k from 1 in their order.
        let mut other_modes = Vec::new();
        for (k, m) in rest.other_modal.iter_mut().enumerate() {
            let shapes: Vec<Vec<f64>> = m
                .modes
                .iter_mut()
                .map(|md| {
                    let s = md.shape.iter().flat_map(|d| d.values.as_array()).collect();
                    md.shape.clear();
                    s
                })
                .collect();
            if let Some(first) = shapes.first() {
                let dir = self.dir.join("modes");
                std::fs::create_dir_all(&dir).map_err(|e| io("make", &dir, e))?;
                write_floats(
                    &dir.join(format!("{}.bin", k + 1)),
                    M_TAG,
                    first.len(),
                    &shapes,
                )?;
            }
            other_modes.push(OtherModes {
                id: m.id.0.clone(),
                modes: shapes.len(),
            });
        }
        // The buckling cases: each one's shapes in buckling/<k>.bin, k from 1 in their order; the summary keeps
        // their factors.
        let mut buckling = Vec::new();
        for (k, b) in rest.buckling.iter_mut().enumerate() {
            let shapes: Vec<Vec<f64>> = b
                .modes
                .iter_mut()
                .map(|m| {
                    let s = m.shape.iter().flat_map(|d| d.values.as_array()).collect();
                    m.shape.clear();
                    s
                })
                .collect();
            if let Some(first) = shapes.first() {
                let dir = self.dir.join("buckling");
                std::fs::create_dir_all(&dir).map_err(|e| io("make", &dir, e))?;
                write_floats(
                    &dir.join(format!("{}.bin", k + 1)),
                    M_TAG,
                    first.len(),
                    &shapes,
                )?;
            }
            buckling.push(OtherModes {
                id: b.id.0.clone(),
                modes: shapes.len(),
            });
        }
        let torques = std::mem::take(&mut rest.torques);
        if !torques.is_empty() {
            let ids: Vec<&str> = torques.iter().map(|(id, _)| id.0.as_str()).collect();
            let path = self.dir.join("torques.json");
            std::fs::write(&path, serde_json::to_string(&ids).expect("ids"))
                .map_err(|e| io("write", &path, e))?;
            let records: Vec<Vec<f64>> = torques.into_iter().map(|(_, u)| u).collect();
            write_floats(
                &self.dir.join("torques.bin"),
                T_TAG,
                records[0].len(),
                &records,
            )?;
        }
        if let Some(p) = rest.run_state.take() {
            if !p.u.is_empty() {
                let mut rest = (p.axial.len() as u64).to_le_bytes().to_vec();
                for x in p.axial.iter().chain(&p.u) {
                    rest.extend(x.to_le_bytes());
                }
                let mut crc = flate2::Crc::new();
                crc.update(&rest);
                let mut bytes = P_TAG.to_vec();
                bytes.extend(crc.sum().to_le_bytes());
                bytes.extend(rest);
                let path = self.dir.join("pdelta.bin");
                std::fs::write(&path, bytes).map_err(|e| io("write", &path, e))?;
            }
            if !p.plated.is_empty() {
                let path = self.dir.join("plated.json");
                std::fs::write(&path, serde_json::to_string(&p.plated).expect("indices"))
                    .map_err(|e| io("write", &path, e))?;
            }
        }
        rest.cases = std::mem::take(&mut self.heads);
        let summary_path = self.dir.join("summary.json");
        std::fs::write(
            &summary_path,
            serde_json::to_string(&rest).expect("results"),
        )
        .map_err(|e| io("write", &summary_path, e))?;
        let index = Index {
            version: self.version(&other_modes, !buckling.is_empty()),
            engine: engine(),
            model_hash: model_hash(model),
            joints: joints.len(),
            cases: std::mem::take(&mut self.cases),
            modes: modes.len(),
            other_modes,
            buckling,
            partial: false,
        };
        // Before and after: a run that begins in between writes its own index again at its end.
        self.still_mine()?;
        self.write_own_index(&index)?;
        self.still_mine()?;
        super::restart::cleanup(&self.dir)
    }
}

/// A run that adds to a folder (`super::add`): the cases kept from the earlier folder are copied first, then
/// the cases run now are written as usual, then [`RunWriter::finish_added`] puts the run's summary together.
impl RunWriter {
    /// Copies entry `k` of an earlier folder of the same structure: its displacements and every kind stored of
    /// it, as they are (a case whose fingerprint did not change).
    pub(super) fn copy_entry(&mut self, old: &super::Stored, k: usize) -> Result<(), String> {
        let u_path = self.dir.join("u.bin");
        if self.joints.is_none() {
            let ids = old.joint_ids()?;
            self.per = ids.len() * 6;
            let mut head = U_TAG.to_vec();
            head.extend([0u8; 4]);
            head.extend((self.per as u64).to_le_bytes());
            self.u
                .write_all(&head)
                .map_err(|e| io("write", &u_path, e))?;
            let joints_path = self.dir.join("joints.json");
            std::fs::write(&joints_path, serde_json::to_string(&ids).expect("ids"))
                .map_err(|e| io("write", &joints_path, e))?;
            self.joints = Some(ids);
        }
        let n = self.cases.len();
        let values: Vec<u8> = old
            .displacements(k)?
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        if values.len() != 8 * self.per {
            return Err(format!(
                "case {}: the earlier folder's joints differ",
                old.cases()[k].name()
            ));
        }
        self.u
            .write_all(&record_head(U_TAG, n, &values))
            .and_then(|()| self.u.write_all(&values))
            .map_err(|e| io("write", &u_path, e))?;
        for kind in Kind::ALL {
            if let Some(v) = old.block(k, kind)? {
                put_block(&self.dir, &mut self.blocks, n, kind, v)?;
            }
        }
        self.cases.push(old.cases()[k].clone());
        Ok(())
    }

    /// The end of a run that added to the folder `old`: the summary's case heads are the kept cases' (from
    /// `old`, first) then the run's; the modes, when the run made none, `old`'s; the run's notes, then those of
    /// `old` that name none of the cases run now (`run`). Without a run (`rest` None: nothing changed but what
    /// changes no result) every run-wide part is `old`'s.
    pub(super) fn finish_added(
        mut self,
        model: &Model,
        rest: Option<Results>,
        old: &super::Stored,
        kept: &[usize],
        run: &std::collections::HashSet<String>,
    ) -> Result<(), String> {
        let dir = self.dir.clone();
        let old_summary = old.summary()?;
        let kept_ids: std::collections::HashSet<&str> =
            kept.iter().map(|&k| old.cases()[k].id.as_str()).collect();
        let old_torques: Vec<(osab_solver::Id, Vec<f64>)> = old
            .torques()?
            .into_iter()
            .filter(|(id, _)| kept_ids.contains(id.0.as_str()))
            .collect();
        let modal_from_old = rest
            .as_ref()
            .is_none_or(|r| r.modal.is_none() && r.other_modal.is_empty());
        let mut summary = match rest {
            Some(mut rest) => {
                let mut torques = old_torques;
                torques.extend(std::mem::take(&mut rest.torques));
                rest.torques = torques;
                self.finish(model, rest)?;
                let path = dir.join("summary.json");
                let text = std::fs::read_to_string(&path).map_err(|e| io("read", &path, e))?;
                serde_json::from_str::<Value>(&text)
                    .map_err(|e| format!("{}: {e}", path.display()))?
            }
            None => {
                self.finished = true;
                self.u
                    .flush()
                    .map_err(|e| io("write", &dir.join("u.bin"), e))?;
                if !old_torques.is_empty() {
                    let ids: Vec<&str> = old_torques.iter().map(|(id, _)| id.0.as_str()).collect();
                    let path = dir.join("torques.json");
                    std::fs::write(&path, serde_json::to_string(&ids).expect("ids"))
                        .map_err(|e| io("write", &path, e))?;
                    let records: Vec<Vec<f64>> = old_torques.into_iter().map(|(_, u)| u).collect();
                    write_floats(&dir.join("torques.bin"), T_TAG, records[0].len(), &records)?;
                }
                for name in ["pdelta.bin", "plated.json"] {
                    let from = old.dir().join(name);
                    if from.is_file() {
                        std::fs::copy(&from, dir.join(name)).map_err(|e| io("copy", &from, e))?;
                    }
                }
                let mut s = old_summary.clone();
                s["cases"] = Value::Array(Vec::new());
                write_index(
                    &dir,
                    &Index {
                        version: VERSION,
                        engine: engine(),
                        model_hash: model_hash(model),
                        joints: self.joints.as_ref().map_or(0, Vec::len),
                        cases: std::mem::take(&mut self.cases),
                        modes: 0,
                        other_modes: Vec::new(),
                        buckling: Vec::new(),
                        partial: false,
                    },
                )?;
                s
            }
        };
        // The case heads: the kept cases' first, in the index's order.
        let mut heads: Vec<Value> = kept
            .iter()
            .map(|&k| old_summary["cases"][k].clone())
            .collect();
        if let Some(Value::Array(new)) = summary.get_mut("cases").map(std::mem::take) {
            heads.extend(new);
        }
        summary["cases"] = Value::Array(heads);
        // The notes: the run's, then the earlier ones that name no case run now.
        let mut notes: Vec<Value> = summary["notes"].as_array().cloned().unwrap_or_default();
        for n in old_summary["notes"].as_array().into_iter().flatten() {
            let text = n.as_str().unwrap_or_default();
            let names_run = run.iter().any(|id| {
                text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
                    .any(|w| w == id)
            });
            if !names_run && !notes.contains(n) {
                notes.push(n.clone());
            }
        }
        summary["notes"] = Value::Array(notes);
        let index_path = dir.join("index.json");
        let mut index: Index = serde_json::from_str(
            &std::fs::read_to_string(&index_path).map_err(|e| io("read", &index_path, e))?,
        )
        .map_err(|e| format!("{}: {e}", index_path.display()))?;
        if modal_from_old {
            for key in ["modal", "other_modal"] {
                match old_summary.get(key) {
                    Some(v) => summary[key] = v.clone(),
                    None => {
                        if let Some(o) = summary.as_object_mut() {
                            o.remove(key);
                        }
                    }
                }
            }
            let from = old.dir().join("modes.bin");
            if from.is_file() {
                std::fs::copy(&from, dir.join("modes.bin")).map_err(|e| io("copy", &from, e))?;
            }
            let others = old.other_modal_cases();
            if !others.is_empty() {
                std::fs::create_dir_all(dir.join("modes")).map_err(|e| io("make", &dir, e))?;
                for k in 1..=others.len() {
                    let from = old.dir().join(format!("modes/{k}.bin"));
                    std::fs::copy(&from, dir.join(format!("modes/{k}.bin")))
                        .map_err(|e| io("copy", &from, e))?;
                }
            }
            index.modes = old.modes();
            index.other_modes = others
                .into_iter()
                .map(|(id, modes)| OtherModes { id, modes })
                .collect();
        }
        index.version =
            if !index.other_modes.is_empty() || index.cases.iter().any(|c| c.steps.is_some()) {
                VERSION_STEPS
            } else {
                VERSION
            };
        let path = dir.join("summary.json");
        std::fs::write(&path, serde_json::to_string(&summary).expect("summary"))
            .map_err(|e| io("write", &path, e))?;
        write_index(&dir, &index)
    }
}

impl Drop for RunWriter {
    /// A run that stopped before `finish` (an error): the last partial index names every case handed on, so
    /// what is left on the disk does not depend on when the index was last written.
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.write_partial_index();
        }
    }
}

/// Writes `index.json` beside (`index.json.tmp`), then renames it over the old one.
pub(super) fn write_index(dir: &Path, index: &Index) -> Result<(), String> {
    let (path, tmp) = (dir.join("index.json"), dir.join("index.json.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(index).expect("index"))
        .map_err(|e| io("write", &tmp, e))?;
    super::again(|| std::fs::rename(&tmp, &path)).map_err(|e| io("write", &path, e))
}

/// Whether a file is empty (or not there) or ends with a line end.
fn ends_with_newline(path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return true;
    };
    let mut last = [0u8; 1];
    match f.seek(SeekFrom::End(-1)) {
        Ok(_) => f.read_exact(&mut last).is_err() || last[0] == b'\n',
        Err(_) => true,
    }
}

/// Appends a block, then its index line.
pub(super) fn put_block(
    dir: &Path,
    open: &mut HashMap<Kind, (std::fs::File, std::fs::File, u64)>,
    case: usize,
    kind: Kind,
    v: Value,
) -> Result<(), String> {
    let name = kind_name(kind);
    let (bin_path, idx_path) = (
        dir.join(format!("{name}.bin")),
        dir.join(format!("{name}.idx")),
    );
    if let std::collections::hash_map::Entry::Vacant(slot) = open.entry(kind) {
        let opts = || {
            let mut o = std::fs::OpenOptions::new();
            o.create(true).append(true);
            o
        };
        let bin = opts()
            .open(&bin_path)
            .map_err(|e| io("write", &bin_path, e))?;
        let mut idx = opts()
            .open(&idx_path)
            .map_err(|e| io("write", &idx_path, e))?;
        // A last line cut short (a crash while it was written) is closed, so the next line does not run
        // into it and read as another case's block.
        if !ends_with_newline(&idx_path) {
            idx.write_all(b"\n")
                .map_err(|e| io("write", &idx_path, e))?;
        }
        let len = bin.metadata().map_err(|e| io("read", &bin_path, e))?.len();
        slot.insert((bin, idx, len));
    }
    let (bin, idx, len) = open.get_mut(&kind).expect("opened");
    let bytes = seal(case, kind, &encode(v));
    bin.write_all(&bytes)
        .map_err(|e| io("write", &bin_path, e))?;
    bin.flush().map_err(|e| io("write", &bin_path, e))?;
    writeln!(idx, "{case} {} {}", *len, bytes.len()).map_err(|e| io("write", &idx_path, e))?;
    *len += bytes.len() as u64;
    Ok(())
}
