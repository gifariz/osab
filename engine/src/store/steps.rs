//! Cases with steps in the results folder: a case that saves
//! several steps (load steps, stages, output times) shows itself to the rest of the program as its maximum and
//! minimum over its steps, two flat entries of the folder made by the run and kept (`stored`); its steps are in
//! a folder of its own:
//!
//! ```text
//! cases/<n>/     n: the case's place among the folder's cases with steps
//!   steps.bin    the step table: one record per saved step ("OWS9"), six floats: number, flags (bit 0: a
//!                snapshot), level, time, stage (0 none, else 1-based in steps.json), substep
//!   steps.json   { "stages": [names] } when the case has stages
//!   u.bin        the snapshots' displacements ("OWU6"), record k the k-th step with a snapshot
//!   <kind>.bin, <kind>.idx   the snapshots' stored kinds, blocks numbered by snapshot
//!   hist.json    the histories' columns: [{ "monitor": id, "definition": ... }]
//!   hist.bin     one record per saved step ("OWH9"), one float per column
//! ```
//!
//! Records have the flat folder's layout (number, CRC-32, values) and are written step by step, so a run
//! that stops keeps the steps it wrote.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use osab_solver::later::Kind;
use osab_solver::results::CaseResults;
use serde::{Deserialize, Serialize};

use super::format::{fields, has, io, record_head, U_TAG};
use super::swap::again;
use super::writer::put_block;

/// The tags of the step table's, the histories' and the modal coordinates' records.
pub(super) const S_TAG: &[u8; 4] = b"OWS9";
pub(super) const H_TAG: &[u8; 4] = b"OWH9";
pub(super) const Q_TAG: &[u8; 4] = b"OWQA";

/// Bit 0 of a step's flags: the step has a snapshot (its displacements and kinds are kept).
pub const SNAPSHOT: u32 = 1;

/// What a case's step numbers stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Coordinate {
    /// A load level (a pushover, a nonlinear static case in steps).
    Level,
    /// A time (a time history).
    Time,
    /// A stage (staged construction).
    Stage,
}

/// The steps of a case, as its index entries name them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepInfo {
    /// The case's folder, relative to the results folder (`cases/<n>`).
    pub folder: String,
    /// The saved steps.
    pub count: usize,
    pub coordinate: Coordinate,
}

/// A saved step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepRow {
    pub number: u32,
    /// Bit 0: [`SNAPSHOT`].
    pub flags: u32,
    pub level: f64,
    pub time: f64,
    /// 0: none; else 1-based in the case's stage names.
    pub stage: u32,
    pub substep: u32,
}

impl StepRow {
    pub(super) fn values(&self) -> [f64; 6] {
        [
            f64::from(self.number),
            f64::from(self.flags),
            self.level,
            self.time,
            f64::from(self.stage),
            f64::from(self.substep),
        ]
    }

    pub(super) fn from_values(v: &[f64]) -> Option<StepRow> {
        let whole =
            |x: f64| (x >= 0.0 && x <= f64::from(u32::MAX) && x.fract() == 0.0).then_some(x as u32);
        Some(StepRow {
            number: whole(v[0])?,
            flags: whole(v[1])?,
            level: v[2],
            time: v[3],
            stage: whole(v[4])?,
            substep: whole(v[5])?,
        })
    }

    pub fn snapshot(&self) -> bool {
        self.flags & SNAPSHOT != 0
    }
}

/// A column of a case's histories: the monitor it follows and its definition as the model gives it.
pub use osab_solver::results::HistoryColumn;

/// A file of records written one by one: the head (tag, 4 zero bytes, values per record), then each record
/// (its number, its check sum, its values), flushed after each.
pub(super) struct Records {
    path: PathBuf,
    file: std::io::BufWriter<std::fs::File>,
    tag: &'static [u8; 4],
    per: usize,
    count: usize,
}

impl Records {
    pub(super) fn create(
        path: PathBuf,
        tag: &'static [u8; 4],
        per: usize,
    ) -> Result<Records, String> {
        let file = std::fs::File::create(&path).map_err(|e| io("write", &path, e))?;
        let mut file = std::io::BufWriter::new(file);
        let mut head = tag.to_vec();
        head.extend([0u8; 4]);
        head.extend((per as u64).to_le_bytes());
        file.write_all(&head).map_err(|e| io("write", &path, e))?;
        Ok(Records {
            path,
            file,
            tag,
            per,
            count: 0,
        })
    }

    pub(super) fn append(&mut self, values: &[f64]) -> Result<(), String> {
        if values.len() != self.per {
            return Err(format!(
                "{}: a record of {} values where the file holds {}",
                self.path.display(),
                values.len(),
                self.per
            ));
        }
        let bytes: Vec<u8> = values.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.file
            .write_all(&record_head(self.tag, self.count, &bytes))
            .and_then(|()| self.file.write_all(&bytes))
            .and_then(|()| self.file.flush())
            .map_err(|e| io("write", &self.path, e))?;
        self.count += 1;
        Ok(())
    }
}

/// All append cursors at a converged substep. Fixed record lengths follow
/// from the row and snapshot counts. Block offsets are in bytes.
#[derive(Default, Debug, Serialize, Deserialize)]
pub(super) struct Position {
    pub(super) rows: usize,
    columns: usize,
    snapshots: usize,
    joints: Vec<String>,
    blocks: std::collections::BTreeMap<String, (u64, u64)>,
}

impl StepWriter {
    pub(super) fn position(&mut self) -> Result<Position, String> {
        let mut blocks = std::collections::BTreeMap::new();
        for (&kind, (bin, idx, len)) in &self.blocks {
            let name = super::kind_name(kind);
            let end = bin
                .sync_data()
                .and_then(|_| idx.sync_data())
                .and_then(|_| idx.metadata())
                .map_err(|e| io("sync", &self.dir, e))?
                .len();
            blocks.insert(name.to_owned(), (*len, end));
        }
        let sync = |r: &mut Records| {
            r.file
                .flush()
                .and_then(|_| r.file.get_ref().sync_data())
                .map_err(|e| io("sync", &r.path, e))
        };
        sync(&mut self.table)?;
        if let Some(h) = &mut self.history {
            sync(h)?;
        }
        if let Some((u, _)) = &mut self.snapshots {
            sync(u)?;
        }
        Ok(Position {
            rows: self.count,
            columns: self.history.as_ref().map_or(0, |h| h.per),
            snapshots: self.snapshots.as_ref().map_or(0, |(u, _)| u.count),
            joints: self
                .snapshots
                .as_ref()
                .map(|(_, j)| j.clone())
                .unwrap_or_default(),
            blocks,
        })
    }
}

impl Records {
    fn reopen(
        path: PathBuf,
        tag: &'static [u8; 4],
        per: usize,
        count: usize,
        expected_snapshots: usize,
    ) -> Result<Self, String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut how = std::fs::OpenOptions::new();
        how.read(true).write(true);
        let mut file = again(|| how.open(&path)).map_err(|e| io("open", &path, e))?;
        let mut header = [0; 16];
        file.read_exact(&mut header)
            .map_err(|e| io("read", &path, e))?;
        if &header[..4] != tag
            || header[4..8] != [0; 4]
            || header[8..] != (per as u64).to_le_bytes()
        {
            return Err(format!("{}: wrong record layout", path.display()));
        }
        let mut bytes = vec![0; 8 + 8 * per];
        let mut input = std::io::BufReader::new(&file);
        let mut snapshots = 0;
        for k in 0..count {
            input
                .read_exact(&mut bytes)
                .map_err(|e| io("read", &path, e))?;
            if bytes[..8] != record_head(tag, k, &bytes[8..]) {
                return Err(format!("{}: damaged record {k}", path.display()));
            }
            if tag == S_TAG
                && StepRow::from_values(&super::format::floats(&bytes[8..]))
                    .is_some_and(|r| r.snapshot())
            {
                snapshots += 1;
            }
        }
        if snapshots != expected_snapshots {
            return Err(format!("{}: incomplete snapshot table", path.display()));
        }
        let len = 16 + bytes.len() as u64 * count as u64;
        file.set_len(len)
            .and_then(|_| file.seek(SeekFrom::Start(len)))
            .map_err(|e| io("trim", &path, e))?;
        Ok(Self {
            path,
            file: std::io::BufWriter::new(file),
            tag,
            per,
            count,
        })
    }
}

impl StepWriter {
    pub(super) fn reopen(
        root: &Path,
        n: usize,
        columns: &[HistoryColumn],
        p: Position,
    ) -> Result<Self, String> {
        let folder = format!("cases/{n}");
        let dir = root.join(&folder);
        let bad = || format!("{}: inconsistent restart records", dir.display());
        if p.columns != columns.len() {
            return Err(bad());
        }
        let table = Records::reopen(dir.join("steps.bin"), S_TAG, 6, p.rows, p.snapshots)?;
        let history = if columns.is_empty() {
            None
        } else {
            let path = dir.join("hist.json");
            let data = again(|| std::fs::read(&path)).map_err(|e| io("read", &path, e))?;
            if data != serde_json::to_vec(columns).expect("columns") {
                return Err(bad());
            }
            Some(Records::reopen(
                dir.join("hist.bin"),
                H_TAG,
                columns.len(),
                p.rows,
                0,
            )?)
        };
        let u = dir.join("u.bin");
        let snapshots = if p.snapshots == 0 {
            if u.exists() {
                again(|| std::fs::remove_file(&u)).map_err(|e| io("remove", &u, e))?;
            }
            None
        } else {
            Some((
                Records::reopen(u, U_TAG, 6 * p.joints.len(), p.snapshots, 0)?,
                p.joints,
            ))
        };
        // put_block lazily opens the trimmed files in append mode. Keep handles
        // for earlier kinds even if no new snapshot uses them before the next point.
        let mut blocks = HashMap::new();
        for kind in Kind::ALL {
            let name = super::kind_name(kind);
            let bin = dir.join(format!("{name}.bin"));
            let idx = dir.join(format!("{name}.idx"));
            if let Some(&(b, i)) = p.blocks.get(name) {
                let trim = |path: &Path, len: u64| {
                    let f = again(|| std::fs::OpenOptions::new().write(true).open(path))
                        .map_err(|e| io("open", path, e))?;
                    if f.metadata().map_err(|e| io("read", path, e))?.len() < len {
                        return Err(bad());
                    }
                    f.set_len(len).map_err(|e| io("trim", path, e))?;
                    drop(f);
                    again(|| std::fs::OpenOptions::new().append(true).open(path))
                        .map_err(|e| io("open", path, e))
                };
                blocks.insert(kind, (trim(&bin, b)?, trim(&idx, i)?, b));
            } else {
                for path in [bin, idx] {
                    if path.exists() {
                        again(|| std::fs::remove_file(&path))
                            .map_err(|e| io("remove", &path, e))?;
                    }
                }
            }
        }
        Ok(Self {
            folder,
            dir,
            coordinate: Coordinate::Time,
            stages: 0,
            table,
            history,
            snapshots,
            blocks,
            count: p.rows,
        })
    }
}

/// Writes the steps of one case into its folder, step by step ([`super::RunWriter::steps`]); handed back to
/// [`super::RunWriter::case_with_steps`] with the case's maximum and minimum when it ends.
pub struct StepWriter {
    pub(super) folder: String,
    pub(super) dir: PathBuf,
    pub(super) coordinate: Coordinate,
    stages: usize,
    table: Records,
    history: Option<Records>,
    snapshots: Option<(Records, Vec<String>)>,
    blocks: HashMap<Kind, (std::fs::File, std::fs::File, u64)>,
    pub(super) count: usize,
}

impl StepWriter {
    pub(super) fn create(
        root: &Path,
        n: usize,
        coordinate: Coordinate,
        columns: &[HistoryColumn],
        stages: &[String],
    ) -> Result<StepWriter, String> {
        let folder = format!("cases/{n}");
        let dir = root.join(&folder);
        std::fs::create_dir_all(&dir).map_err(|e| io("make", &dir, e))?;
        if !stages.is_empty() {
            let path = dir.join("steps.json");
            let text =
                serde_json::to_string(&serde_json::json!({ "stages": stages })).expect("names");
            std::fs::write(&path, text).map_err(|e| io("write", &path, e))?;
        }
        let table = Records::create(dir.join("steps.bin"), S_TAG, 6)?;
        let history = if columns.is_empty() {
            None
        } else {
            let path = dir.join("hist.json");
            std::fs::write(&path, serde_json::to_string(columns).expect("columns"))
                .map_err(|e| io("write", &path, e))?;
            Some(Records::create(dir.join("hist.bin"), H_TAG, columns.len())?)
        };
        Ok(StepWriter {
            folder,
            dir,
            coordinate,
            stages: stages.len(),
            table,
            history,
            snapshots: None,
            blocks: HashMap::new(),
            count: 0,
        })
    }

    /// A saved step: its row, its histories' values (one per column) and, when it has one (its flags say so),
    /// its snapshot: the displacements and every kind the run made of it.
    pub fn step(
        &mut self,
        row: StepRow,
        history: &[f64],
        snapshot: Option<&CaseResults>,
    ) -> Result<(), String> {
        if row.snapshot() != snapshot.is_some() {
            return Err(format!(
                "step {}: its flags and its snapshot do not agree",
                row.number
            ));
        }
        if row.stage as usize > self.stages {
            return Err(format!(
                "step {}: stage {} of {}",
                row.number, row.stage, self.stages
            ));
        }
        match &mut self.history {
            Some(h) => h.append(history)?,
            None if !history.is_empty() => {
                return Err(format!("step {}: histories without columns", row.number))
            }
            None => {}
        }
        if let Some(c) = snapshot {
            let ids: Vec<String> = c.displacements.iter().map(|d| d.node.0.clone()).collect();
            if self.snapshots.is_none() {
                self.snapshots = Some((
                    Records::create(self.dir.join("u.bin"), U_TAG, 6 * ids.len())?,
                    ids.clone(),
                ));
            }
            let (u, joints) = self.snapshots.as_mut().expect("made");
            if *joints != ids {
                return Err(format!(
                    "step {}: its joints differ from the first snapshot's",
                    row.number
                ));
            }
            let k = u.count;
            let values: Vec<f64> = c
                .displacements
                .iter()
                .flat_map(|d| d.values.as_array())
                .collect();
            u.append(&values)?;
            for kind in Kind::ALL.into_iter().filter(|k| has(c, *k)) {
                put_block(&self.dir, &mut self.blocks, k, kind, fields(c, kind))?;
            }
        }
        self.table.append(&row.values())?;
        self.count += 1;
        Ok(())
    }

    /// A saved step whose snapshot, if its flags say so, comes later ([`StepWriter::snapshot`], in the order of
    /// the flagged steps): a history case's steps in one piece.
    pub fn row(&mut self, row: StepRow, history: &[f64]) -> Result<(), String> {
        if row.stage as usize > self.stages {
            return Err(format!(
                "step {}: stage {} of {}",
                row.number, row.stage, self.stages
            ));
        }
        match &mut self.history {
            Some(h) => h.append(history)?,
            None if !history.is_empty() => {
                return Err(format!("step {}: histories without columns", row.number))
            }
            None => {}
        }
        self.table.append(&row.values())?;
        self.count += 1;
        Ok(())
    }

    /// The snapshot of the next flagged step: the displacements and every kind the run made of it.
    pub fn snapshot(&mut self, c: &CaseResults) -> Result<(), String> {
        let ids: Vec<String> = c.displacements.iter().map(|d| d.node.0.clone()).collect();
        if self.snapshots.is_none() {
            self.snapshots = Some((
                Records::create(self.dir.join("u.bin"), U_TAG, 6 * ids.len())?,
                ids.clone(),
            ));
        }
        let (u, joints) = self.snapshots.as_mut().expect("made");
        if *joints != ids {
            return Err("a snapshot's joints differ from the first snapshot's".into());
        }
        let k = u.count;
        let values: Vec<f64> = c
            .displacements
            .iter()
            .flat_map(|d| d.values.as_array())
            .collect();
        u.append(&values)?;
        for kind in Kind::ALL.into_iter().filter(|k| has(c, *k)) {
            put_block(&self.dir, &mut self.blocks, k, kind, fields(c, kind))?;
        }
        Ok(())
    }

    /// Change only the snapshot bit and the row's checksum after a peak is decided.
    pub(super) fn mark_snapshot(&mut self, k: usize) -> Result<(), String> {
        use std::io::{Read, Seek, SeekFrom};
        let path = &self.table.path;
        let bad = || format!("{}: invalid peak step {k}", path.display());
        if k >= self.count {
            return Err(bad());
        }
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| io("open", path, e))?;
        let pos = 16 + 56 * k as u64;
        let mut record = [0u8; 56];
        file.seek(SeekFrom::Start(pos))
            .and_then(|_| file.read_exact(&mut record))
            .map_err(|e| io("read", path, e))?;
        if record[..8] != record_head(S_TAG, k, &record[8..]) {
            return Err(bad());
        }
        let mut row = StepRow::from_values(&super::format::floats(&record[8..])).ok_or_else(bad)?;
        if row.number as usize != k || row.snapshot() {
            return Err(bad());
        }
        row.flags |= SNAPSHOT;
        record[16..24].copy_from_slice(&f64::from(row.flags).to_le_bytes());
        let head = record_head(S_TAG, k, &record[8..]);
        record[..8].copy_from_slice(&head);
        file.seek(SeekFrom::Start(pos))
            .and_then(|_| file.write_all(&record))
            .map_err(|e| io("write", path, e))
    }

    /// A history case's modal coordinates: per step, q, its rate and its acceleration of each mode used
    /// (`modal.bin`, tag "OWQA"), the modes' numbers in `modal.json`.
    pub fn modal(
        &mut self,
        modes: &[usize],
        q: &[f64],
        rate: &[f64],
        acceleration: &[f64],
    ) -> Result<(), String> {
        let m = modes.len();
        let path = self.dir.join("modal.json");
        std::fs::write(&path, serde_json::json!({ "modes": modes }).to_string())
            .map_err(|e| io("write", &path, e))?;
        let mut rec = Records::create(self.dir.join("modal.bin"), Q_TAG, 3 * m)?;
        for k in 0..q.len() / m.max(1) {
            let mut v = Vec::with_capacity(3 * m);
            v.extend_from_slice(&q[k * m..k * m + m]);
            v.extend_from_slice(&rate[k * m..k * m + m]);
            v.extend_from_slice(&acceleration[k * m..k * m + m]);
            rec.append(&v)?;
        }
        Ok(())
    }

    pub(super) fn snapshot_joints(&self) -> Option<&[String]> {
        self.snapshots.as_ref().map(|(_, ids)| ids.as_slice())
    }

    pub(super) fn info(&self) -> StepInfo {
        StepInfo {
            folder: self.folder.clone(),
            count: self.count,
            coordinate: self.coordinate,
        }
    }
}
