use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use osab_solver::later::{Kind, ModeState, RunState};
use osab_solver::results::CaseResults;
use osab_solver::Model;
use serde_json::Value;

use super::format::{
    decode, engine, fields, floats, io, kind_name, model_hash, record_crc, unseal, CaseEntry,
    Index, Unsealed, M_TAG, P_TAG, T_TAG, U_TAG, VERSION,
};
use super::writer::put_block;

/// A results folder opened for reading, and for storing kinds worked out later.
pub struct Stored {
    dir: PathBuf,
    index: Index,
    /// Per kind: each case's stored block (offset, length).
    blocks: HashMap<Kind, HashMap<usize, (u64, u64)>>,
    open: HashMap<Kind, (std::fs::File, std::fs::File, u64)>,
}

impl Stored {
    /// Opens a folder made by this program version for the model it holds.
    pub fn open(dir: &Path) -> Result<Stored, String> {
        let index_path = dir.join("index.json");
        let text = std::fs::read_to_string(&index_path).map_err(|e| io("read", &index_path, e))?;
        let index: Index = serde_json::from_str(&text)
            .map_err(|_| format!("{}: not a results folder of this format", dir.display()))?;
        if index.version != VERSION {
            return Err(format!(
                "{}: results folder format {} (made by another version of OSAB), this version reads format {VERSION} only: run the analysis again",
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
            index,
            blocks: HashMap::new(),
            open: HashMap::new(),
        };
        if model_hash(&s.model()?) != s.index.model_hash {
            return Err(format!(
                "{}: the model was changed: run the analysis again",
                dir.display()
            ));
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
    /// and the response spectrum cases (`osab_solver::analyze_each`), and the cases listed here are that
    /// run's. Results worked out later replay this model, so they meet the same cases in the same order.
    pub fn run_model(&self) -> Result<Model, String> {
        let mut model = self.model()?;
        let summary = self.summary()?;
        for f in summary["failed"].as_array().into_iter().flatten() {
            if let Some(case) = f["case"].as_str() {
                model = osab_solver::without_modal(&model, &osab_solver::Id(case.to_string()));
            }
        }
        Ok(model)
    }

    /// The run's summary (cases with their heads only).
    pub fn summary(&self) -> Result<Value, String> {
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
        if !(len - 16).is_multiple_of(stride) {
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
        let name = |k: usize| format!("the displacements of case {}", self.case_name(k));
        self.record("u.bin", U_TAG, Some(6 * self.index.joints), case, &name)
    }

    /// A mode's shape, as the displacements.
    pub fn mode_shape(&self, mode: usize) -> Result<Vec<f64>, String> {
        let name = |k: usize| format!("the shape of mode {}", k + 1);
        self.record("modes.bin", M_TAG, Some(6 * self.index.joints), mode, &name)
    }

    /// The run's state for results worked out later (P-Delta from loads, floors plated after the
    /// factorization, the modes when its wind loads need them), when it has one.
    pub fn run_state(&self) -> Result<Option<RunState>, String> {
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
        Ok((pdelta.is_some() || plated.is_some() || !state.modes.is_empty()).then_some(state))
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
            Err(e) if kind != Kind::Primary && self.index.cases[case].cracked => Err(format!(
                "{e}; case {}: a cracked case's results are made by its run only: run the analysis again",
                self.case_name(case)
            )),
            Err(e) if kind != Kind::Primary => {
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
    /// kinds of cracked cases (made by the run with their cracked stiffness: kept).
    pub fn delete_derived(&mut self) -> Result<(), String> {
        self.open.clear();
        for kind in Kind::ALL.into_iter().filter(|k| *k != Kind::Primary) {
            let mut kept = Vec::new();
            for (k, c) in self.index.cases.iter().enumerate() {
                if c.cracked {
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
        Ok(())
    }
}
