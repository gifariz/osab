use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use osab_solver::later::{Kind, ModeState, RunState};
use osab_solver::results::CaseResults;
use osab_solver::Model;
use serde_json::Value;

use super::format::{
    decode, engine, fields, floats, io, kind_name, model_hash, record_crc, unseal, CaseEntry,
    Index, Unsealed, M_TAG, P_TAG, T_TAG, U_TAG, VERSION, VERSION_COMPONENTS, VERSION_HISTORY,
    VERSION_STEPS,
};
use super::steps::{HistoryColumn, StepInfo, StepRow, H_TAG, S_TAG};
use super::writer::put_block;

/// A results folder opened for reading, and for storing kinds worked out later.
pub struct Stored {
    dir: PathBuf,
    pub(super) stamp: super::stamp::Stamp,
    pub(super) index: Index,
    /// Per kind: each case's stored block (offset, length).
    blocks: HashMap<Kind, HashMap<usize, (u64, u64)>>,
    open: HashMap<Kind, (std::fs::File, std::fs::File, u64)>,
}

impl Stored {
    /// Opens a folder made by this program version for the model it holds. A folder whose run did not finish
    /// (its index written while the run went on) is refused: [`Stored::open_partial`] reads what it stored.
    pub fn open(dir: &Path) -> Result<Stored, String> {
        let s = Stored::open_partial(dir)?;
        if s.index.partial {
            return Err(format!(
                "{}: the run did not finish ({} of its cases stored): run the analysis again",
                dir.display(),
                s.index.cases.len()
            ));
        }
        Ok(s)
    }

    /// [`Stored::open`], also for a folder whose run did not finish (a crash, a run stopped by an error): the
    /// cases its index lists can be read (their displacements and stored blocks); what needs the end of the
    /// run (its summary, its modes and P-Delta state, kinds worked out later) is refused.
    pub fn open_partial(dir: &Path) -> Result<Stored, String> {
        Self::stamped(dir, Self::read_folder)
    }

    fn read_folder(dir: &Path) -> Result<Stored, String> {
        let index_path = dir.join("index.json");
        let text = std::fs::read_to_string(&index_path).map_err(|e| io("read", &index_path, e))?;
        let index: Index = serde_json::from_str(&text)
            .map_err(|_| format!("{}: not a results folder of this format", dir.display()))?;
        if ![VERSION, VERSION_STEPS, VERSION_HISTORY, VERSION_COMPONENTS].contains(&index.version) {
            return Err(format!(
                "{}: results folder format {} (made by another version of OSAB), this version reads formats {VERSION} to {VERSION_HISTORY} and {VERSION_COMPONENTS} only: run the analysis again",
                dir.display(),
                index.version
            ));
        }
        if index.engine != engine() {
            return Err(format!(
                "{}: results of {}, this is {}: run the analysis again",
                dir.display(),
                index.engine,
                engine()
            ));
        }
        let mut s = Stored {
            dir: dir.to_path_buf(),
            stamp: Default::default(),
            index,
            blocks: HashMap::new(),
            open: HashMap::new(),
        };
        let model = s.model()?;
        if model_hash(&model) != s.index.model_hash {
            return Err(format!(
                "{}: the model was changed: run the analysis again",
                dir.display()
            ));
        }
        for case in &mut s.index.cases {
            if let Some(info) = case
                .steps
                .as_ref()
                .filter(|i| i.coordinate == super::Coordinate::Stage)
            {
                #[derive(serde::Deserialize)]
                struct Names {
                    stages: Vec<String>,
                }
                let path = dir.join(&info.folder).join("steps.json");
                // Snapshot rows remain usable even if their optional labels are lost.
                let count = model
                    .load_cases
                    .iter()
                    .find(|c| c.id.0 == case.id)
                    .map_or(0, |c| c.stages().len());
                case.stage_names = std::fs::read(path)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Names>(&bytes).ok())
                    .map(|names| names.stages)
                    .filter(|names| {
                        names.len() == count && names.iter().all(|s| !s.trim().is_empty())
                    })
                    .unwrap_or_else(|| (1..=count).map(|i| format!("stage {i}")).collect());
            }
        }
        for kind in Kind::ALL {
            s.blocks.insert(kind, s.read_index(kind));
        }
        Ok(s)
    }

    /// A kind's index: blocks wholly in its file (a later line wins). A last line without its line end
    /// was cut short by a crash (its numbers may be cut too): not read.
    fn read_index(&self, kind: Kind) -> HashMap<usize, (u64, u64)> {
        let name = kind_name(kind);
        let len = std::fs::metadata(self.dir.join(format!("{name}.bin"))).map_or(0, |m| m.len());
        let text =
            std::fs::read_to_string(self.dir.join(format!("{name}.idx"))).unwrap_or_default();
        let whole = text.rfind('\n').map_or("", |end| &text[..end]);
        let mut out = HashMap::new();
        for line in whole.lines() {
            let p: Vec<u64> = line.split(' ').filter_map(|x| x.parse().ok()).collect();
            if let [case, at, n] = p[..] {
                if at + n <= len && (case as usize) < self.index.cases.len() {
                    out.insert(case as usize, (at, n));
                }
            }
        }
        out
    }

    pub fn cases(&self) -> &[CaseEntry] {
        &self.index.cases
    }

    /// The fingerprint of the model the results belong to.
    pub fn model_hash(&self) -> &str {
        &self.index.model_hash
    }

    pub fn case_number(&self, id: &str) -> Option<usize> {
        self.index.cases.iter().position(|c| c.id == id)
    }

    /// The case number of `id` at `step` (`osab results get --case --step`): a combination with a maximum and a minimum has the steps
    /// `max` and `min` (no numbered steps), a multi-step case numbered steps; a case with one entry takes no step.
    pub fn entry(&self, id: &str, step: Option<&str>) -> Result<usize, String> {
        let all: Vec<usize> = (0..self.index.cases.len())
            .filter(|&i| self.index.cases[i].id == id)
            .collect();
        if all.is_empty() {
            return Err(format!("no case {id}"));
        }
        let step_of = |i: usize| {
            self.index.cases[i]
                .step
                .as_ref()
                .map(|s| s.as_str().map_or_else(|| s.to_string(), str::to_string))
        };
        let steps: Vec<String> = all.iter().filter_map(|&i| step_of(i)).collect();
        let max_min = steps.iter().any(|s| s == "max" || s == "min");
        match step {
            None if all.len() == 1 => Ok(all[0]),
            None if max_min => Err(format!(
                "{id} is a combination with a maximum and a minimum: give --step max or --step min"
            )),
            None => Err(format!(
                "{id} has {} steps: give --step with one of {}",
                all.len(),
                steps.join(", ")
            )),
            Some(s) if steps.is_empty() => Err(format!(
                "--step {s}: {id} has no steps (leave --step out)"
            )),
            Some(s) => match all.iter().find(|&&i| step_of(i).as_deref() == Some(s)) {
                Some(&i) => Ok(i),
                None if max_min => Err(format!(
                    "--step {s}: {id} is a combination with a maximum and a minimum, which has no numbered steps: give --step max or --step min"
                )),
                None => Err(format!(
                    "--step {s}: {id} has the steps {}",
                    steps.join(", ")
                )),
            },
        }
    }

    /// Per index entry, whether its case's results still hold for `model` (an edit of the model the folder
    /// was made for): its fingerprint ([`super::fingerprints`]) is the same in both. A case `model` lacks does not.
    pub fn kept(&self, model: &Model) -> Result<Vec<bool>, String> {
        let old = super::fingerprints(&self.model()?);
        let new = super::fingerprints(model);
        Ok(self
            .index
            .cases
            .iter()
            .map(|c| {
                old.cases
                    .get(&c.id)
                    .is_some_and(|f| new.cases.get(&c.id) == Some(f))
            })
            .collect())
    }

    /// The steps of the case of entry `case` (one of its two entries, maximum or minimum), when it has steps.
    fn step_info(&self, case: usize) -> Result<&StepInfo, String> {
        self.index
            .cases
            .get(case)
            .and_then(|c| c.steps.as_ref())
            .ok_or_else(|| format!("case {}: it has no steps", self.case_name(case)))
    }

    /// The step table of a case with steps (`case`: either of its entries), in the order the run saved them.
    pub fn steps(&self, case: usize) -> Result<Vec<StepRow>, String> {
        let info = self.step_info(case)?;
        let id = &self.index.cases[case].id;
        let name = |k: usize| format!("saved step {} of case {id}", k + 1);
        let file = format!("{}/steps.bin", info.folder);
        (0..info.count)
            .map(|k| {
                let v = self.record(&file, S_TAG, Some(6), k, &name)?;
                StepRow::from_values(&v).ok_or_else(|| {
                    format!(
                        "{}: {}: not a step (the file is damaged)",
                        self.dir.join(&file).display(),
                        name(k)
                    )
                })
            })
            .collect()
    }

    /// The histories of a case with steps: their columns and, per saved step, one value per column (none
    /// when the case has no histories).
    pub fn history(&self, case: usize) -> Result<(Vec<HistoryColumn>, Vec<Vec<f64>>), String> {
        let info = self.step_info(case)?;
        let path = self.dir.join(&info.folder).join("hist.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok((Vec::new(), Vec::new()));
        };
        let columns: Vec<HistoryColumn> =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let id = &self.index.cases[case].id;
        let name = |k: usize| format!("the histories of saved step {} of case {id}", k + 1);
        let file = format!("{}/hist.bin", info.folder);
        let rows = (0..info.count)
            .map(|k| self.record(&file, H_TAG, Some(columns.len()), k, &name))
            .collect::<Result<_, _>>()?;
        Ok((columns, rows))
    }

    /// A history case's modal coordinates: the modes' numbers, then per saved
    /// step q, its rate and its acceleration of each mode (3 x modes values). None for another case with steps.
    #[allow(clippy::type_complexity)]
    pub fn modal(&self, case: usize) -> Result<Option<(Vec<usize>, Vec<Vec<f64>>)>, String> {
        let info = self.step_info(case)?;
        let path = self.dir.join(&info.folder).join("modal.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(None);
        };
        #[derive(serde::Deserialize)]
        struct Modes {
            modes: Vec<usize>,
        }
        let modes: Modes =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let id = &self.index.cases[case].id;
        let name = |k: usize| format!("the modal coordinates of saved step {} of case {id}", k + 1);
        let file = format!("{}/modal.bin", info.folder);
        let rows = (0..info.count)
            .map(|k| {
                self.record(
                    &file,
                    super::steps::Q_TAG,
                    Some(3 * modes.modes.len()),
                    k,
                    &name,
                )
            })
            .collect::<Result<_, _>>()?;
        Ok(Some((modes.modes, rows)))
    }

    /// The displacements of saved step `n` of a history case (every joint DOF of the analysis model): its
    /// snapshot's when it has one, else the shapes of the modes it used times its modal coordinates there
    ///.
    pub fn step_displacements(&self, case: usize, n: usize) -> Result<Vec<f64>, String> {
        // A snapshot is read as it is (nothing else of the case needed).
        let rows = self.steps(case)?;
        if rows.get(n).is_some_and(StepRow::snapshot) {
            let k = rows[..n].iter().filter(|r| r.snapshot()).count();
            return self.snapshot(case, k);
        }
        self.step_basis(case)?.displacements(self, case, n)
    }

    /// What every saved step of a case with steps is made from, read once (a window showing many steps keeps it):
    /// its rows, and for a history case the modes it used, their modal coordinates per row and their shapes.
    pub fn step_basis(&self, case: usize) -> Result<StepBasis, String> {
        let rows = self.steps(case)?;
        let id = self.index.cases[case].id.clone();
        let Some((modes, q)) = self.modal(case)? else {
            return Ok(StepBasis {
                id,
                rows,
                q: Vec::new(),
                shapes: Vec::new(),
                joints: self.index.joints,
                modal: false,
            });
        };
        let model = self.run_model()?;
        let hc = model
            .history_cases
            .iter()
            .find(|c| c.id.0 == id)
            .ok_or_else(|| format!("case {id}: not a history case"))?;
        let modal = match &hc.modal {
            Some(m) => model.modal_case(m),
            None => model.first_modal(),
        }
        .ok_or_else(|| format!("case {id}: its modal case is not in the model"))?;
        let states = if model.first_modal().is_some_and(|f| f.id == modal.id) {
            self.mode_states()?
        } else {
            self.other_mode_states()?
                .into_iter()
                .find(|(m, _)| *m == modal.id)
                .map(|(_, s)| s)
                .unwrap_or_default()
        };
        let shapes = modes
            .iter()
            .map(|number| {
                states
                    .get(number - 1)
                    .map(|s| s.shape.clone())
                    .ok_or_else(|| {
                        format!("case {id}: the shapes of its modes are not in the folder")
                    })
            })
            .collect::<Result<_, _>>()?;
        Ok(StepBasis {
            id,
            rows,
            q,
            shapes,
            joints: self.index.joints,
            modal: true,
        })
    }

    /// The displacements of snapshot `k` (the k-th saved step with a snapshot, from 0) of a case with steps.
    pub fn snapshot(&self, case: usize, k: usize) -> Result<Vec<f64>, String> {
        let info = self.step_info(case)?;
        let id = &self.index.cases[case].id;
        let name = |k: usize| format!("the displacements of snapshot {} of case {id}", k + 1);
        let file = format!("{}/u.bin", info.folder);
        self.record(&file, U_TAG, Some(6 * self.index.joints), k, &name)
    }

    /// A stored kind of snapshot `k` of a case with steps, as JSON (None when not stored).
    pub fn snapshot_block(
        &self,
        case: usize,
        k: usize,
        kind: Kind,
    ) -> Result<Option<Value>, String> {
        let info = self.step_info(case)?;
        let dir = self.dir.join(&info.folder);
        let name = kind_name(kind);
        let (bin, idx) = (
            dir.join(format!("{name}.bin")),
            dir.join(format!("{name}.idx")),
        );
        let len = std::fs::metadata(&bin).map_or(0, |m| m.len());
        let text = std::fs::read_to_string(&idx).unwrap_or_default();
        let whole = text.rfind('\n').map_or("", |end| &text[..end]);
        let mut at = None;
        for line in whole.lines() {
            let p: Vec<u64> = line.split(' ').filter_map(|x| x.parse().ok()).collect();
            if let [s, a, n] = p[..] {
                if s as usize == k && a + n <= len {
                    at = Some((a, n));
                }
            }
        }
        let Some((a, n)) = at else {
            return Ok(None);
        };
        let mut f = std::fs::File::open(&bin).map_err(|e| io("read", &bin, e))?;
        f.seek(SeekFrom::Start(a))
            .map_err(|e| io("read", &bin, e))?;
        let mut bytes = vec![0u8; n as usize];
        f.read_exact(&mut bytes).map_err(|e| io("read", &bin, e))?;
        let what = format!(
            "{}: the {name} block of snapshot {} of case {}",
            bin.display(),
            k + 1,
            self.index.cases[case].id
        );
        match unseal(&bytes, k, kind) {
            Unsealed::Payload(p) => decode(p).map(Some).map_err(|e| format!("{what}: {e}")),
            Unsealed::Damaged => Err(format!(
                "{what}: its check sum does not match (the file is damaged)"
            )),
            _ => Err(format!(
                "{what}: not the block of that snapshot (the folder is damaged)"
            )),
        }
    }

    pub fn joints(&self) -> usize {
        self.index.joints
    }

    pub fn modes(&self) -> usize {
        self.index.modes
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The model the results belong to.
    pub fn model(&self) -> Result<Model, String> {
        let path = self.dir.join("model.json");
        let text = std::fs::read_to_string(&path).map_err(|e| io("read", &path, e))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The model as the run analysed it: when its modal case failed, the run went on without that case
    /// and the response spectrum cases (`osab_solver::analyze_each`); cases the run did not analyse
    /// (`osab_solver::not_analysed`) were left out; the cases listed here are that run's. Results worked
    /// out later replay this model, so they meet the same cases in the same order.
    pub fn run_model(&self) -> Result<Model, String> {
        let mut model = self.model()?;
        let summary = self.summary()?;
        for f in summary["failed"].as_array().into_iter().flatten() {
            if let Some(case) = f["case"].as_str() {
                model = osab_solver::without_failed(&model, &osab_solver::Id(case.to_string()));
            }
        }
        Ok(model)
    }

    /// Whether the run did not finish (opened by [`Stored::open_partial`]).
    pub fn partial(&self) -> bool {
        self.index.partial
    }

    /// An error for what needs the end of the run, in a folder whose run did not finish.
    fn finished(&self) -> Result<(), String> {
        if self.index.partial {
            return Err(format!(
                "{}: the run did not finish: its stored cases can be read, nothing else (run the analysis again)",
                self.dir.display()
            ));
        }
        Ok(())
    }

    /// The run's summary (cases with their heads only).
    pub fn summary(&self) -> Result<Value, String> {
        self.finished()?;
        let path = self.dir.join("summary.json");
        let text = std::fs::read_to_string(&path).map_err(|e| io("read", &path, e))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn joint_ids(&self) -> Result<Vec<String>, String> {
        let path = self.dir.join("joints.json");
        let text = std::fs::read_to_string(&path).map_err(|e| io("read", &path, e))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Record `k` of a file of records, after checking the file's tag and length (`per`: the values per
    /// record it must hold, when known) and the record's check sum and number. `name` names a record in
    /// messages ("the displacements of case C1").
    fn record(
        &self,
        file: &str,
        tag: &[u8; 4],
        per: Option<usize>,
        k: usize,
        name: &dyn Fn(usize) -> String,
    ) -> Result<Vec<f64>, String> {
        let path = self.dir.join(file);
        let damaged = |why: &str| {
            format!(
                "{}: {}: {why} (the file is damaged)",
                path.display(),
                name(k)
            )
        };
        let mut f = std::fs::File::open(&path).map_err(|e| io("read", &path, e))?;
        let len = f.metadata().map_err(|e| io("read", &path, e))?.len();
        let mut head = [0u8; 16];
        if len < 16 || f.read_exact(&mut head).is_err() {
            return Err(damaged("the file has no head"));
        }
        if &head[..4] != tag {
            return Err(damaged("the file's head is not that of this file"));
        }
        let stored_per = u64::from_le_bytes(head[8..16].try_into().unwrap());
        if per.is_some_and(|p| p as u64 != stored_per) {
            return Err(damaged(
                "its records do not hold the values of the analysis joints",
            ));
        }
        // The length is checked before anything is read, so a damaged head never asks for a record
        // larger than the file.
        let stride = stored_per
            .checked_mul(8)
            .and_then(|b| b.checked_add(8))
            .filter(|_| stored_per > 0)
            .ok_or_else(|| damaged("the file's head is damaged"))?;
        // A run that did not finish may have left part of a record after the last case its index names.
        if !self.index.partial && !(len - 16).is_multiple_of(stride) {
            return Err(damaged(
                "the file's length does not fit its records (it was cut short)",
            ));
        }
        if k as u64 >= (len - 16) / stride {
            return Err(damaged("the file holds fewer records"));
        }
        f.seek(SeekFrom::Start(16 + stride * k as u64))
            .map_err(|e| io("read", &path, e))?;
        let mut bytes = vec![0u8; stride as usize];
        f.read_exact(&mut bytes).map_err(|e| io("read", &path, e))?;
        if record_crc(tag, &bytes[..4], &bytes[8..]) != bytes[4..8] {
            return Err(damaged("its check sum does not match"));
        }
        let number = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        if number != k {
            return Err(damaged(&format!("the record there is {}", name(number))));
        }
        Ok(floats(&bytes[8..]))
    }

    /// A case as messages name it (by its number when the index has no such case).
    fn case_name(&self, k: usize) -> String {
        self.index
            .cases
            .get(k)
            .map_or_else(|| format!("number {k}"), CaseEntry::name)
    }

    /// A case's displacements: UX..RZ of every analysis joint, in `joint_ids` order.
    pub fn displacements(&self, case: usize) -> Result<Vec<f64>, String> {
        if self
            .index
            .cases
            .get(case)
            .is_some_and(|c| !c.keeps("primary"))
        {
            return Ok(Vec::new());
        }
        let name = |k: usize| format!("the displacements of case {}", self.case_name(k));
        self.record("u.bin", U_TAG, Some(6 * self.index.joints), case, &name)
    }

    /// The displacements at the end of a case, from which the cases go on that continue it or use its stiffness. The
    /// entries of a case with saved steps are its largest and smallest values, so its last step is the end.
    pub fn end_displacements(&self, id: &str) -> Result<Vec<f64>, String> {
        let k = self
            .case_number(id)
            .ok_or_else(|| format!("{id}: no stored displacements"))?;
        let c = &self.index.cases[k];
        match &c.steps {
            Some(s) if s.count > 0 && c.keeps("primary") => self.step_displacements(k, s.count - 1),
            _ => self.displacements(k),
        }
    }

    /// A mode's shape, as the displacements.
    pub fn mode_shape(&self, mode: usize) -> Result<Vec<f64>, String> {
        let name = |k: usize| format!("the shape of mode {}", k + 1);
        self.record("modes.bin", M_TAG, Some(6 * self.index.joints), mode, &name)
    }

    /// The run's state for results worked out later (P-Delta from loads, floors plated after the
    /// factorization, the modes when its wind loads need them, the levels of nonlinear static cases that
    /// stopped short), when it has one.
    pub fn run_state(&self) -> Result<Option<RunState>, String> {
        self.finished()?;
        let mut state = RunState::default();
        let path = self.dir.join("pdelta.bin");
        let pdelta = std::fs::read(&path).ok();
        if let Some(bytes) = &pdelta {
            let damaged = |why: &str| {
                format!(
                    "{}: the P-Delta state (the frames' axial forces and the P-Delta load's displacements): {why} (the file is damaged)",
                    path.display()
                )
            };
            if bytes.len() < 16 || &bytes[..4] != P_TAG {
                return Err(damaged("the file's head is not that of this file"));
            }
            let mut crc = flate2::Crc::new();
            crc.update(&bytes[8..]);
            if crc.sum().to_le_bytes() != bytes[4..8] {
                return Err(damaged("its check sum does not match"));
            }
            let n = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
            let all = floats(&bytes[16..]);
            if !(bytes.len() - 16).is_multiple_of(8) || (all.len() as u64) < n {
                return Err(damaged("its length does not fit its values"));
            }
            let n = n as usize;
            state.axial = all[..n].to_vec();
            state.u = all[n..].to_vec();
        }
        let plated = std::fs::read_to_string(self.dir.join("plated.json")).ok();
        if let Some(text) = &plated {
            state.plated = serde_json::from_str(text).map_err(|_| "plated.json damaged")?;
        }
        // Wind loads that need the modes (KDS 41 12 00 flexible, high-rise, response) and seismic loads with the
        // period from the modes: the run's, from `modes.bin`.
        let model = self.model()?;
        if osab_solver::wind::needs_modes(&model) || osab_solver::seismic::needs_modes(&model) {
            state.modes = self.mode_states()?;
        }
        // Nonlinear static cases that stopped short: their level (their loads in recovery).
        for c in &self.index.cases {
            if let Some(level) = c.level.filter(|l| *l != 1.0) {
                state.levels.push((osab_solver::Id(c.id.clone()), level));
            }
        }
        // The end displacements of the nonlinear static cases later cases continue: the stored ones.
        for id in osab_solver::named_cases(&model) {
            if self.case_number(&id.0).is_some() {
                let u = self.end_displacements(&id.0)?;
                state.named.push((id, u));
            }
        }
        Ok((pdelta.is_some()
            || plated.is_some()
            || !state.modes.is_empty()
            || !state.levels.is_empty()
            || !state.named.is_empty())
        .then_some(state))
    }

    /// The run's modes as spectrum cases need them (shapes from `modes.bin`, the rest from the summary).
    pub fn mode_states(&self) -> Result<Vec<ModeState>, String> {
        let summary = self.summary()?;
        let Some(modes) = summary["modal"]["modes"].as_array() else {
            return Ok(Vec::new());
        };
        let num = |v: &Value| v.as_f64().unwrap_or(0.0);
        modes
            .iter()
            .enumerate()
            .map(|(i, m)| {
                Ok(ModeState {
                    period: num(&m["period"]),
                    eigenvalue: num(&m["eigenvalue"]),
                    participation: std::array::from_fn(|d| num(&m["participation"][d])),
                    static_mode: m["static_mode"].as_bool().unwrap_or(false),
                    shape: self.mode_shape(i)?,
                })
            })
            .collect()
    }

    /// The modal cases after the first, by id, with their modes' count (the index's order).
    pub fn other_modal_cases(&self) -> Vec<(String, usize)> {
        self.index
            .other_modes
            .iter()
            .map(|o| (o.id.clone(), o.modes))
            .collect()
    }

    /// Mode `mode` (from 0) of the `k`-th modal case after the first (from 0, the index's order): its shape,
    /// as the displacements.
    pub fn other_mode_shape(&self, k: usize, mode: usize) -> Result<Vec<f64>, String> {
        let id = self
            .index
            .other_modes
            .get(k)
            .map_or_else(|| format!("number {}", k + 2), |o| o.id.clone());
        let name = |m: usize| format!("the shape of mode {} of modal case {id}", m + 1);
        let file = format!("modes/{}.bin", k + 1);
        self.record(&file, M_TAG, Some(6 * self.index.joints), mode, &name)
    }

    /// The buckling cases, by id, with their modes' count (the index's order).
    pub fn buckling_cases(&self) -> Vec<(String, usize)> {
        self.index
            .buckling
            .iter()
            .map(|o| (o.id.clone(), o.modes))
            .collect()
    }

    /// Mode `mode` (from 0) of the `k`-th buckling case (from 0, the index's order): its shape, as the
    /// displacements.
    pub fn buckling_shape(&self, k: usize, mode: usize) -> Result<Vec<f64>, String> {
        let id = self
            .index
            .buckling
            .get(k)
            .map_or_else(|| format!("number {}", k + 1), |o| o.id.clone());
        let name = |m: usize| format!("the shape of mode {} of buckling case {id}", m + 1);
        let file = format!("buckling/{}.bin", k + 1);
        self.record(&file, M_TAG, Some(6 * self.index.joints), mode, &name)
    }

    /// The modes of the modal cases after the first, by modal case, as spectrum cases on them need them
    /// (shapes from `modes/<k>.bin`, the rest from the summary's `other_modal`).
    pub fn other_mode_states(&self) -> Result<Vec<(osab_solver::Id, Vec<ModeState>)>, String> {
        if self.index.other_modes.is_empty() {
            return Ok(Vec::new());
        }
        let summary = self.summary()?;
        let num = |v: &Value| v.as_f64().unwrap_or(0.0);
        self.index
            .other_modes
            .iter()
            .enumerate()
            .map(|(k, o)| {
                let head = summary["other_modal"]
                    .as_array()
                    .and_then(|a| a.iter().find(|m| m["id"] == o.id.as_str()))
                    .ok_or_else(|| {
                        format!(
                            "{}: modal case {} is not in the summary (the folder is damaged)",
                            self.dir.display(),
                            o.id
                        )
                    })?;
                let modes = head["modes"].as_array().map_or(&[][..], Vec::as_slice);
                let states = modes
                    .iter()
                    .enumerate()
                    .map(|(i, m)| {
                        Ok(ModeState {
                            period: num(&m["period"]),
                            eigenvalue: num(&m["eigenvalue"]),
                            participation: std::array::from_fn(|d| num(&m["participation"][d])),
                            static_mode: m["static_mode"].as_bool().unwrap_or(false),
                            shape: self.other_mode_shape(k, i)?,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok((osab_solver::Id(o.id.clone()), states))
            })
            .collect()
    }

    /// Per spectrum case with an eccentricity: the displacements under its torques.
    pub fn torques(&self) -> Result<Vec<(osab_solver::Id, Vec<f64>)>, String> {
        let path = self.dir.join("torques.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(Vec::new());
        };
        let ids: Vec<String> =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = |k: usize| {
            ids.get(k).map_or_else(
                || format!("the displacements under the torques of a spectrum case (number {k})"),
                |id| format!("the displacements under the torques of spectrum case {id}"),
            )
        };
        (0..ids.len())
            .map(|i| {
                let u = self.record("torques.bin", T_TAG, None, i, &name)?;
                Ok((osab_solver::Id(ids[i].clone()), u))
            })
            .collect()
    }

    /// Whether a kind of a case is stored.
    pub fn stored(&self, case: usize, kind: Kind) -> bool {
        self.blocks[&kind].contains_key(&case)
    }

    /// The bytes stored of a kind (every case).
    pub fn size(&self, kind: Kind) -> u64 {
        self.blocks[&kind].values().map(|(_, n)| n).sum()
    }

    /// A stored kind of a case, as JSON (None when not stored).
    pub fn block(&self, case: usize, kind: Kind) -> Result<Option<Value>, String> {
        let Some(&(at, n)) = self.blocks[&kind].get(&case) else {
            return Ok(None);
        };
        let path = self.dir.join(format!("{}.bin", kind_name(kind)));
        let mut f = std::fs::File::open(&path).map_err(|e| io("read", &path, e))?;
        f.seek(SeekFrom::Start(at))
            .map_err(|e| io("read", &path, e))?;
        let mut bytes = vec![0u8; n as usize];
        f.read_exact(&mut bytes).map_err(|e| io("read", &path, e))?;
        let name = |k: usize| {
            self.index
                .cases
                .get(k)
                .map_or_else(|| format!("number {k}"), CaseEntry::name)
        };
        let what = format!(
            "{}: the {} block of case {}",
            path.display(),
            kind_name(kind),
            name(case)
        );
        match unseal(&bytes, case, kind) {
            Unsealed::Payload(p) => decode(p).map(Some).map_err(|e| format!("{what}: {e}")),
            Unsealed::NotABlock => Err(format!("{what}: not a block (the file is damaged)")),
            Unsealed::Damaged => Err(format!(
                "{what}: its check sum does not match (the file is damaged)"
            )),
            Unsealed::OtherCase(k) => Err(format!(
                "{what}: the index points at the block of case {} (the index is damaged)",
                name(k)
            )),
            Unsealed::OtherKind => Err(format!(
                "{what}: the index points at a block of another kind (the index is damaged)"
            )),
        }
    }

    /// A stored kind of a case, as [`Stored::block`] reads it, except that a derived kind whose block cannot
    /// be read (damaged on disk) is forgotten, logged and given as not stored (None), to be made again. A
    /// primary block, and a cracked case's derived kinds (made by its run with its cracked stiffness; worked
    /// out again they would take the uncracked one), stay an error.
    pub fn readable_block(&mut self, case: usize, kind: Kind) -> Result<Option<Value>, String> {
        match self.block(case, kind) {
            Err(e) if kind != Kind::Primary && self.index.cases[case].made_by_run() => {
                Err(format!(
                    "{e}; case {}: {}: run the analysis again",
                    self.case_name(case),
                    self.index.cases[case].made_by_run_only()
                ))
            }
            Err(e) if kind != Kind::Primary => {
                self.still_there()?;
                self.log(&format!(
                    "the stored {} of case {} could not be read ({e}): worked out again (a disk that damages files?)",
                    kind_name(kind),
                    self.case_name(case)
                ));
                self.forget(case, kind);
                Ok(None)
            }
            read => read,
        }
    }

    /// Forgets a stored kind of a case (its block is made again when asked; the bytes stay in the file).
    fn forget(&mut self, case: usize, kind: Kind) {
        self.blocks
            .get_mut(&kind)
            .expect("every kind")
            .remove(&case);
    }

    /// Adds a line to the folder's own log, `log.txt` (made when first needed), and prints it on the error
    /// stream: what the folder did that the user should see (a block it could not read). A log that cannot be
    /// written does not stop the request.
    pub fn log(&self, line: &str) {
        eprintln!("results folder {}: {line}", self.dir.display());
        if self.still_there().is_err() {
            return;
        }
        let path = self.dir.join("log.txt");
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = written {
            eprintln!("{}", io("write", &path, e));
        }
    }

    /// Stores a kind of a case worked out later.
    pub fn put(&mut self, case: usize, kind: Kind, c: &CaseResults) -> Result<(), String> {
        self.still_there()?;
        let before = self.open.get(&kind).map(|o| o.2).unwrap_or_else(|| {
            std::fs::metadata(self.dir.join(format!("{}.bin", kind_name(kind))))
                .map_or(0, |m| m.len())
        });
        let v = fields(c, kind);
        put_block(&self.dir, &mut self.open, case, kind, v)?;
        let after = self.open[&kind].2;
        self.blocks
            .get_mut(&kind)
            .expect("every kind")
            .insert(case, (before, after - before));
        Ok(())
    }

    /// Deletes every stored kind but `primary` (the displacements and primary blocks stay), except the
    /// kinds of cracked cases (made by the run with their cracked stiffness: kept) and of the maximum and
    /// minimum of cases with steps (made over their steps: kept).
    pub fn delete_derived(&mut self) -> Result<(), String> {
        self.still_there()?;
        self.open.clear();
        for kind in Kind::ALL.into_iter().filter(|k| *k != Kind::Primary) {
            let mut kept = Vec::new();
            for (k, c) in self.index.cases.iter().enumerate() {
                if c.made_by_run() {
                    if let Some(v) = self.block(k, kind)? {
                        kept.push((k, v));
                    }
                }
            }
            // The index first: blocks without index lines are never read, while index lines left without
            // their blocks would point into the blocks written there next (another case's, of the same
            // length). If the blocks cannot be deleted, the kept ones are added after them.
            let name = kind_name(kind);
            let (bin, idx) = (
                self.dir.join(format!("{name}.bin")),
                self.dir.join(format!("{name}.idx")),
            );
            if idx.exists() {
                std::fs::remove_file(&idx).map_err(|e| io("delete", &idx, e))?;
            }
            self.blocks.insert(kind, HashMap::new());
            let deleted = if bin.exists() {
                std::fs::remove_file(&bin).map_err(|e| io("delete", &bin, e))
            } else {
                Ok(())
            };
            for (k, v) in kept {
                put_block(&self.dir, &mut self.open, k, kind, v)?;
            }
            self.open.clear();
            self.blocks.insert(kind, self.read_index(kind));
            deleted?;
        }
        let acc = self.dir.join("acceptance.json");
        if acc.exists() {
            std::fs::remove_file(&acc).map_err(|e| io("delete", &acc, e))?;
        }
        Ok(())
    }
}

/// What the saved steps of a case are made from ([`Stored::step_basis`]): a step with a snapshot is read from
/// it, another is its modal coordinates times the modes' shapes.
#[derive(Debug, Clone)]
pub struct StepBasis {
    id: String,
    rows: Vec<StepRow>,
    q: Vec<Vec<f64>>,
    shapes: Vec<Vec<f64>>,
    joints: usize,
    modal: bool,
}

impl StepBasis {
    /// How many saved steps the case has.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The displacements of saved step `n` (every joint DOF): its snapshot's (read from `folder`, case `case`),
    /// else the modes' shapes times its modal coordinates.
    pub fn displacements(
        &self,
        folder: &Stored,
        case: usize,
        n: usize,
    ) -> Result<Vec<f64>, String> {
        let id = &self.id;
        let row = self
            .rows
            .get(n)
            .ok_or_else(|| format!("case {id}: no saved step {n}"))?;
        if row.snapshot() {
            let k = self.rows[..n].iter().filter(|r| r.snapshot()).count();
            return folder.snapshot(case, k);
        }
        if !self.modal {
            return Err(format!("case {id}: its steps keep no modal coordinates"));
        }
        let mut u = vec![0.0f64; 6 * self.joints];
        for (shape, qi) in self.shapes.iter().zip(&self.q[n]) {
            for (x, s) in u.iter_mut().zip(shape) {
                *x += qi * s;
            }
        }
        Ok(u)
    }
}
