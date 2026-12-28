//! A direct history's private restart state. Floats travel as their u64 bit
//! patterns, including signed zero and non-finite sentinels.
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::format::{io, record_crc};
use super::steps::Position;
use super::{again, HistoryStream, RunWriter};

#[cfg(test)]
#[path = "restart_tests.rs"]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestartState {
    pub time: u64,
    pub h: u64,
    pub next_h: u64,
    pub grid_interval: usize,
    pub substep_in_span: usize,
    pub interval_substeps: u32,
    pub counters: Counters,
    pub u: Vec<u64>,
    pub v: Vec<u64>,
    pub a: Vec<u64>,
    pub previous_damping: Vec<u64>,
    /// Input, damping, inertia and restoring work.
    pub energy: [u64; 4],
    /// In component order, including empty slots for memoryless laws.
    pub components: Vec<Committed>,
    pub envelope: Envelope,
    /// Monitor index, best magnitude, sample and the full snapshot.
    pub peaks: Vec<(usize, u64, usize, Vec<u8>)>,
    pub timed_snapshots: Vec<(usize, Vec<u8>)>,
    pub factor: Option<FactorInput>,
    /// Solver-private binary state (factor record, factor reasons, stall/line-search/carry/K0/C4b state).
    #[serde(default)]
    pub extras: Vec<u8>,
    #[serde(default)]
    pub names: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counters {
    pub substeps: usize,
    pub carried: usize,
    pub iterations: usize,
    pub halvings: usize,
    pub factorizations: usize,
    pub solves: usize,
    pub evaluations: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committed {
    pub deformation: u64,
    pub force: u64,
    pub work: u64,
    pub kept_d: u64,
    #[serde(default)]
    pub free: u64,
    /// Law-specific committed memory, including the path or live slider values.
    pub memory: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub template: Vec<u8>,
    pub high: Vec<u64>,
    pub low: Vec<u64>,
    pub high_steps: Vec<usize>,
    pub low_steps: Vec<usize>,
    /// Wall and component bounds, including their governing samples.
    pub walls: Vec<u8>,
    pub components: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactorInput {
    pub h: u64,
    pub branches: Vec<u32>,
    pub slopes: Vec<u64>,
    pub kept_state: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Build {
    version: String,
    length: u64,
    checksum: u32,
}

impl Build {
    fn read() -> std::io::Result<Self> {
        let mut file = File::open(std::env::current_exe()?)?;
        let mut crc = flate2::Crc::new();
        let mut length = 0;
        let mut buf = vec![0; 64 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            length += n as u64;
        }
        Ok(Self {
            version: super::engine(),
            length,
            checksum: crc.sum(),
        })
    }

    // Only the first checkpoint written or checked needs the program file.
    fn current() -> Option<&'static Self> {
        static BUILD: std::sync::OnceLock<Option<Build>> = std::sync::OnceLock::new();
        BUILD.get_or_init(|| Self::read().ok()).as_ref()
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Point {
    build: Option<Build>,
    model_hash: String,
    fingerprint: String,
    id: String,
    position: Position,
    components: bool,
    state: RestartState,
}

// Alternate even and odd pages. A growing payload never moves the surviving slot.
// Each slot's first page starts with the version tag, generation, length and CRC.
const PAGE: u64 = 65536;
const HEAD: usize = 24;
const TAG: &[u8; 4] = b"OWR5";
const PREVIOUS: &[u8; 4] = b"OWR2";
const FILE: &str = "restart.bin";

impl From<osab_solver::HistoryRestart> for RestartState {
    fn from(s: osab_solver::HistoryRestart) -> Self {
        Self {
            time: s.time,
            h: s.h,
            next_h: s.next_h,
            grid_interval: s.grid_interval,
            substep_in_span: s.substep_in_span,
            interval_substeps: s.interval_substeps,
            counters: Counters {
                substeps: s.counters.substeps,
                carried: s.counters.carried,
                iterations: s.counters.iterations,
                halvings: s.counters.halvings,
                factorizations: s.counters.factorizations,
                solves: s.counters.solves,
                evaluations: s.counters.evaluations,
            },
            u: s.u,
            v: s.v,
            a: s.a,
            previous_damping: s.previous_damping,
            energy: s.energy,
            components: s
                .components
                .into_iter()
                .map(|c| Committed {
                    deformation: c.deformation,
                    force: c.force,
                    work: c.work,
                    kept_d: c.kept_d,
                    free: c.free,
                    memory: c.memory,
                })
                .collect(),
            envelope: Envelope {
                template: s.envelope.template,
                high: s.envelope.high,
                low: s.envelope.low,
                high_steps: s.envelope.high_steps,
                low_steps: s.envelope.low_steps,
                walls: s.envelope.walls,
                components: s.envelope.components,
            },
            peaks: s.peaks,
            timed_snapshots: s.timed_snapshots,
            factor: s.factor.map(|f| FactorInput {
                h: f.h,
                branches: f.branches,
                slopes: f.slopes,
                kept_state: f.kept_state,
            }),
            extras: s.extras,
            names: s.names,
        }
    }
}

impl From<RestartState> for osab_solver::HistoryRestart {
    fn from(s: RestartState) -> Self {
        Self {
            time: s.time,
            h: s.h,
            next_h: s.next_h,
            grid_interval: s.grid_interval,
            substep_in_span: s.substep_in_span,
            interval_substeps: s.interval_substeps,
            counters: osab_solver::HistoryRestartCounters {
                substeps: s.counters.substeps,
                carried: s.counters.carried,
                iterations: s.counters.iterations,
                halvings: s.counters.halvings,
                factorizations: s.counters.factorizations,
                solves: s.counters.solves,
                evaluations: s.counters.evaluations,
            },
            u: s.u,
            v: s.v,
            a: s.a,
            previous_damping: s.previous_damping,
            energy: s.energy,
            components: s
                .components
                .into_iter()
                .map(|c| osab_solver::HistoryRestartComponent {
                    deformation: c.deformation,
                    force: c.force,
                    work: c.work,
                    kept_d: c.kept_d,
                    free: c.free,
                    memory: c.memory,
                })
                .collect(),
            envelope: osab_solver::HistoryRestartEnvelope {
                template: s.envelope.template,
                high: s.envelope.high,
                low: s.envelope.low,
                high_steps: s.envelope.high_steps,
                low_steps: s.envelope.low_steps,
                walls: s.envelope.walls,
                components: s.envelope.components,
            },
            peaks: s.peaks,
            timed_snapshots: s.timed_snapshots,
            factor: s.factor.map(|f| osab_solver::HistoryRestartFactor {
                h: f.h,
                branches: f.branches,
                slopes: f.slopes,
                kept_state: f.kept_state,
            }),
            extras: s.extras,
            names: s.names,
        }
    }
}

fn read_slot(file: &mut File, slot: u64) -> Option<(u64, Point)> {
    let mut header = [0; HEAD];
    file.seek(SeekFrom::Start(slot * PAGE)).ok()?;
    file.read_exact(&mut header).ok()?;
    let tag: &[u8; 4] = header[..4].try_into().ok()?;
    if tag != TAG && tag != b"OWR4" && tag != b"OWR3" && tag != PREVIOUS {
        return None;
    }
    let generation = u64::from_le_bytes(header[4..12].try_into().ok()?);
    let len = u64::from_le_bytes(header[12..20].try_into().ok()?);
    if generation % 2 != slot || len > file.metadata().ok()?.len() {
        return None;
    }
    let mut payload = Vec::new();
    let mut left = len;
    let mut room = PAGE - HEAD as u64;
    while left != 0 {
        let n = left.min(room);
        if (&mut *file).take(n).read_to_end(&mut payload).ok()? as u64 != n {
            return None;
        }
        left -= n;
        if left > 0 {
            file.seek(SeekFrom::Current(PAGE as i64)).ok()?;
        }
        room = PAGE;
    }
    if header[20..] != record_crc(tag, &header[4..20], &payload) {
        return None;
    }
    // Read the previous format only to identify the case and explain the refusal.
    let mut point: Point = serde_json::from_slice(&payload).ok()?;
    if tag != TAG {
        point.build = None;
    }
    Some((generation, point))
}

fn newest(dir: &Path) -> Option<(u64, Point)> {
    let mut file = again(|| File::open(dir.join(FILE))).ok()?;
    (0..2)
        .filter_map(|i| read_slot(&mut file, i))
        .max_by_key(|(g, _)| *g)
}

fn write_slot(dir: &Path, generation: u64, point: &Point) -> Result<(), String> {
    write_page(&dir.join(FILE), generation, point)
}

impl RunWriter {
    /// Missing or incompatible end points leave the regular continuation path available.
    pub(super) fn load_end(&self, id: &str) -> Option<osab_solver::HistoryRestart> {
        let (path, _, fingerprint) = self.end_key(id)?;
        let (_, point) = read_slot(&mut File::open(path).ok()?, 0)?;
        if point.id != id
            || point.fingerprint != fingerprint
            || point.build.as_ref()? != Build::current()?
        {
            return None;
        }
        Some(point.state.into())
    }

    pub(super) fn save_end(
        &self,
        id: &str,
        state: osab_solver::HistoryRestart,
    ) -> Result<(), String> {
        let (path, model_hash, fingerprint) = self
            .end_key(id)
            .ok_or_else(|| format!("unknown case {id}"))?;
        let dir = path.parent().expect("end point folder");
        fs::create_dir_all(dir).map_err(|e| io("make", dir, e))?;
        let point = Point {
            build: Build::current().cloned(),
            model_hash: model_hash.to_owned(),
            fingerprint: fingerprint.to_owned(),
            id: id.to_owned(),
            position: Position::default(),
            components: !state.components.is_empty(),
            state: state.into(),
        };
        write_page(&path, 0, &point)
    }
}

fn write_page(path: &Path, generation: u64, point: &Point) -> Result<(), String> {
    let payload = serde_json::to_vec(point).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        let mut header = [0; HEAD];
        header[..4].copy_from_slice(TAG);
        header[4..12].copy_from_slice(&generation.to_le_bytes());
        header[12..20].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        let crc = record_crc(TAG, &header[4..20], &payload);
        header[20..].copy_from_slice(&crc);
        let start = generation % 2 * PAGE;
        file.seek(SeekFrom::Start(start + HEAD as u64))?;
        let mut data = payload.as_slice();
        let mut room = PAGE as usize - HEAD;
        while !data.is_empty() {
            let (chunk, rest) = data.split_at(data.len().min(room));
            file.write_all(chunk)?;
            data = rest;
            if !data.is_empty() {
                file.seek(SeekFrom::Current(PAGE as i64))?;
            }
            room = PAGE as usize;
        }
        file.sync_data()?;
        file.seek(SeekFrom::Start(start))?;
        file.write_all(&header)?;
        file.sync_all()
    };
    again(write).map_err(|e| io("write", path, e))
}

pub(super) struct Schedule {
    pub(super) refused_build: bool,
    model_hash: String,
    fingerprint: String,
    generation: u64,
    last: std::time::Instant,
}

impl HistoryStream {
    /// At a converged substep. Build the state only when due. True means a
    /// point is on disk and the caller should end the run with "stopped".
    pub fn checkpoint(
        &mut self,
        options: &osab_solver::RunOptions,
        state: impl FnOnce() -> RestartState,
    ) -> Result<bool, String> {
        let schedule = self
            .schedule
            .as_mut()
            .ok_or("history has no restart schedule")?;
        let stop = options.stop_requested();
        if !stop
            && options
                .restart_every
                .is_none_or(|d| schedule.last.elapsed() < d)
        {
            return Ok(false);
        }
        let w = self.writer.as_mut().expect("open");
        let point = Point {
            build: Build::current().cloned(),
            model_hash: schedule.model_hash.clone(),
            fingerprint: schedule.fingerprint.clone(),
            id: self.id.clone(),
            position: w.position()?,
            components: self.components,
            state: state(),
        };
        write_slot(&w.dir, schedule.generation, &point)?;
        schedule.generation = schedule
            .generation
            .checked_add(1)
            .ok_or("restart generation overflow")?;
        schedule.last = std::time::Instant::now();
        Ok(stop)
    }

    pub fn saved_rows(&self) -> usize {
        self.writer.as_ref().expect("open").count
    }
}

pub(super) fn has_point(stream: &HistoryStream) -> bool {
    stream.schedule.as_ref().is_some_and(|s| s.generation != 0)
}

pub(super) fn completed(dir: &Path) -> Result<(), String> {
    let path = dir.join(FILE);
    if path.exists() {
        again(|| fs::remove_file(&path)).map_err(|e| io("remove", &path, e))?;
    }
    Ok(())
}

// Park unfinished cases before the flat results are rebuilt in normal release
// order. A second interruption can leave points here as well as in cases/.
const PARKED: &str = ".resume";

pub(super) fn prepare(root: &Path) -> Result<(), String> {
    if root.is_symlink() {
        return Err(format!(
            "{}: cannot resume through a directory link",
            root.display()
        ));
    }
    let parked = root.join(PARKED);
    let cases = root.join("cases");
    if cases.is_dir() && !cases.is_symlink() {
        for entry in fs::read_dir(&cases).map_err(|e| io("read", &cases, e))? {
            let dir = entry.map_err(|e| io("read", &cases, e))?.path();
            if dir.is_symlink() || !dir.is_dir() || !dir.join(FILE).is_file() {
                continue;
            }
            if parked.is_symlink() {
                return Err(format!("{}: expected a directory", parked.display()));
            }
            fs::create_dir_all(&parked).map_err(|e| io("make", &parked, e))?;
            let mut n = 0;
            while parked.join(n.to_string()).exists() {
                n += 1;
            }
            again(|| fs::rename(&dir, parked.join(n.to_string())))
                .map_err(|e| io("keep", &dir, e))?;
        }
    }
    // The index first: a folder emptied in part does not open.
    let index = root.join("index.json");
    super::swap::remove(&index).map_err(|e| io("replace", &index, e))?;
    for entry in fs::read_dir(root).map_err(|e| io("read", root, e))? {
        let path = entry.map_err(|e| io("read", root, e))?.path();
        if path == parked || path == root.join("model.json") {
            continue;
        }
        super::swap::remove(&path).map_err(|e| io("replace", &path, e))?;
    }
    Ok(())
}

pub(super) fn cleanup(root: &Path) -> Result<(), String> {
    let parked = root.join(PARKED);
    if parked.exists() {
        again(|| fs::remove_dir_all(&parked)).map_err(|e| io("remove", &parked, e))?;
    }
    Ok(())
}

fn matching(
    root: &Path,
    id: &str,
    hash: &str,
    fingerprint: &str,
    refused_build: &mut bool,
) -> Result<Option<(std::path::PathBuf, u64, Point)>, String> {
    let parked = root.join(PARKED);
    if !parked.is_dir() || parked.is_symlink() {
        return Ok(None);
    }
    for entry in fs::read_dir(&parked).map_err(|e| io("read", &parked, e))? {
        let dir = entry.map_err(|e| io("read", &parked, e))?.path();
        if dir.is_symlink() {
            continue;
        }
        if let Some((generation, point)) = newest(&dir) {
            if point.id == id && point.model_hash == hash && point.fingerprint == fingerprint {
                // A valid newest slot from another build must not roll back to
                // the older slot. Another parked directory may still match.
                if point
                    .build
                    .as_ref()
                    .is_none_or(|b| Some(b) != Build::current())
                {
                    *refused_build = true;
                    continue;
                }
                *refused_build = false;
                return Ok(Some((dir, generation, point)));
            }
        }
    }
    Ok(None)
}

impl RunWriter {
    /// Reserve before dispatch. A missing, damaged or stale point starts the case at zero.
    pub fn restartable_history(
        &mut self,
        id: &str,
        columns: &[super::HistoryColumn],
    ) -> Result<(HistoryStream, Option<RestartState>), String> {
        let (root, n, hash, fingerprint) = self.restart_key(id)?;
        let mut schedule = Schedule {
            refused_build: false,
            model_hash: hash,
            fingerprint,
            generation: 0,
            last: std::time::Instant::now(),
        };
        if let Some((source, generation, point)) = matching(
            &root,
            id,
            &schedule.model_hash,
            &schedule.fingerprint,
            &mut schedule.refused_build,
        )? {
            let cases = root.join("cases");
            fs::create_dir_all(&cases).map_err(|e| io("make", &cases, e))?;
            let dir = cases.join(n.to_string());
            again(|| fs::rename(&source, &dir)).map_err(|e| io("restore", &dir, e))?;
            if let Ok(writer) = super::StepWriter::reopen(&root, n, columns, point.position) {
                self.step_cases += 1;
                schedule.generation = generation
                    .checked_add(1)
                    .ok_or("restart generation overflow")?;
                let stream = HistoryStream {
                    writer: Some(writer),
                    id: id.into(),
                    components: point.components,
                    schedule: Some(schedule),
                };
                return Ok((stream, Some(point.state)));
            }
            again(|| fs::remove_dir_all(&dir)).map_err(|e| io("discard", &dir, e))?;
        }
        let mut stream = self.history_stream(id, columns)?;
        stream.schedule = Some(schedule);
        Ok((stream, None))
    }
}
