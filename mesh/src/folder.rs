//! The results folder (format 8, docs/phases/RESULTS_DESIGN.md): what a run made, and the kinds worked out
//! later, stored so they are never worked out twice.
//!
//! ```text
//! <name>.results/
//!   index.json     format, program version, the model's fingerprint, the cases (id, combination, step,
//!                  spectrum), the analysis joints' count
//!   model.json     the model the results belong to (results worked out later use it)
//!   summary.json   the run's results without the cases' values: notes, modal results (no shapes), centres,
//!                  pier and spandrel sections, and each case's head (equilibrium, base reaction)
//!   joints.json    the analysis joints' ids, in the order of the displacement records
//!   u.bin          "OWU6", 4 zero bytes, the values per record (u64), then each case's displacements
//!                  (UX..RZ of every analysis joint), one fixed-size record per case in index order
//!   modes.bin      "OWM6", the same for the mode shapes, one record per mode
//!   pdelta.bin     with P-Delta from loads: "OWP6", a CRC-32 of the rest, the count of the frames' axial
//!                  forces (u64), the axial forces and the P-Delta load's displacements
//!   plated.json    the analysis joints (indices) whose floors were given their plate stiffness after the
//!                  factorization, when there are any
//!   torques.json, torques.bin   per spectrum case with an eccentricity: the displacements under its torques
//!                  ("OWT6", records as in u.bin, in torques.json's order)
//!   <kind>.bin     blocks of a kind, appended as they are made (primary: reactions, links, equilibrium, base
//!                  reaction, a cracked case's bending factors; frames; shells; stories (drifts, story
//!                  forces, the diaphragms' motion at their centres of mass); piers); a cracked
//!                  case's kinds are made by its run (with its cracked stiffness) and always kept
//!   <kind>.idx     one line per stored block: case number, offset, length
//! ```
//!
//! A block is a head of 16 bytes ("OWB5", the case number as u32, the kind's number as one byte and 3 zero
//! bytes, a CRC-32 of the rest of the block), then the kind's fields as JSON with every floating-point number
//! replaced by 0.0, deflated, then the numbers themselves as 8-byte little-endian floats, so every number reads
//! back exactly. Reading a block checks its check sum, its case and its kind: a damaged block or an index line
//! pointing at another case's block is an error naming the case and the file, never another case's numbers. A
//! block is written before its index line: a block without one (a crash between the two) is not read and is
//! made again.
//!
//! A record of `u.bin`, `modes.bin` and `torques.bin` is a head of 8 bytes (its number as u32: the case, the
//! mode or the place in torques.json; a CRC-32 of the file's tag, the number and the values), then the
//! values as 8-byte little-endian floats. Reading a record checks the file's tag, its length against its
//! records, the check sum and the number: a damaged record or one of another case is an error naming the
//! file and the case, never another case's numbers.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use osab_solver::later::{Kind, ModeState, Replay, RunState};
use osab_solver::results::CaseResults;
use osab_solver::{Model, Results};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The folder format. 5: each block carries its case number, its kind and a check sum; 6: so does each
/// record of the displacements, the mode shapes and the torques' displacements, and the P-Delta state has a
/// check sum; 7: the stories kind holds each diaphragm's motion at its centre of mass; 8: the primary kind and
/// the case heads hold the KDS wind patterns' response per story (folders of an older format are refused: run the
/// analysis again).
pub const VERSION: u32 = 8;

/// The program version the results were made with: results of another version are not used.
pub fn engine() -> String {
    format!("osab {}", env!("CARGO_PKG_VERSION"))
}

/// A kind's name in the folder and on the command line.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Primary => "primary",
        Kind::Frames => "frames",
        Kind::Shells => "shells",
        Kind::Stories => "stories",
        Kind::Piers => "piers",
    }
}

pub fn kind_named(name: &str) -> Option<Kind> {
    Kind::ALL.into_iter().find(|k| kind_name(*k) == name)
}

/// A kind's number in a block's head (1 primary ... 5 piers).
fn kind_number(kind: Kind) -> u8 {
    match kind {
        Kind::Primary => 1,
        Kind::Frames => 2,
        Kind::Shells => 3,
        Kind::Stories => 4,
        Kind::Piers => 5,
    }
}

/// A block's head and payload: "OWB5", the case number, the kind, a CRC-32 of the case number, the kind and
/// the payload.
fn seal(case: usize, kind: Kind, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + payload.len());
    out.extend(b"OWB5");
    out.extend((case as u32).to_le_bytes());
    out.extend([kind_number(kind), 0, 0, 0]);
    let mut crc = flate2::Crc::new();
    crc.update(&out[4..12]);
    crc.update(payload);
    out.extend(crc.sum().to_le_bytes());
    out.extend(payload);
    out
}

/// What is wrong with a stored block.
enum Unsealed<'a> {
    Payload(&'a [u8]),
    NotABlock,
    Damaged,
    OtherCase(usize),
    OtherKind,
}

/// The payload of a block, after checking its head against the case and kind it is read for.
fn unseal(bytes: &[u8], case: usize, kind: Kind) -> Unsealed<'_> {
    if bytes.len() < 16 || &bytes[..4] != b"OWB5" {
        return Unsealed::NotABlock;
    }
    let mut crc = flate2::Crc::new();
    crc.update(&bytes[4..12]);
    crc.update(&bytes[16..]);
    if crc.sum().to_le_bytes() != bytes[12..16] {
        return Unsealed::Damaged;
    }
    let stored = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if stored != case {
        return Unsealed::OtherCase(stored);
    }
    if bytes[8] != kind_number(kind) {
        return Unsealed::OtherKind;
    }
    Unsealed::Payload(&bytes[16..])
}

/// A case as the index lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combination: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spectrum: bool,
    /// A cracked case: its kinds are made by the run with its cracked floor stiffness and kept (they
    /// cannot be worked out again from its displacements with the model's stiffness).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cracked: bool,
}

impl CaseEntry {
    /// The case as messages name it: its id, and its step when it has one ("C (max)", "S (step 2)").
    pub fn name(&self) -> String {
        match &self.step {
            Some(Value::String(s)) => format!("{} ({s})", self.id),
            Some(Value::Number(n)) => format!("{} (step {n})", self.id),
            _ => self.id.clone(),
        }
    }

    /// Whether its kinds can be worked out later from its displacements (a load case or a combination
    /// with one value; the others are worked out from their parts).
    pub fn from_displacements(&self) -> bool {
        self.step.as_ref().is_none_or(Value::is_number) && !self.spectrum
    }

    /// The id it runs under in the solver (a step of a multi-step case or combination has its own).
    pub fn run_id(&self) -> osab_solver::Id {
        let id = osab_solver::Id(self.id.clone());
        match self.step.as_ref().and_then(Value::as_u64) {
            Some(n) => osab_solver::model::step_id(&id, n as usize),
            None => id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Index {
    version: u32,
    engine: String,
    model_hash: String,
    joints: usize,
    cases: Vec<CaseEntry>,
    modes: usize,
}

/// Fingerprint of a model's analysis data (the app's `gui` part and `not_run` left out): FNV-1a of its JSON.
pub fn model_hash(model: &Model) -> String {
    let mut m = model.clone();
    m.gui = None;
    // Which cases are set to run changes no result.
    m.not_run.clear();
    let text = osab_solver::api::model_to_json(&m);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn io(what: &str, path: &Path, e: std::io::Error) -> String {
    format!("{what} {}: {e}", path.display())
}

/// The fields of a kind of a case, as JSON (displacements are kept apart, in `u.bin`).
pub fn fields(c: &CaseResults, kind: Kind) -> Value {
    match kind {
        Kind::Primary => {
            let mut v = json!({
                "reactions": c.reactions, "links": c.links,
                "equilibrium": c.equilibrium, "base_reaction": c.base_reaction,
            });
            if !c.cracked.is_empty() {
                v["cracked"] = json!(c.cracked);
            }
            if !c.cracked_beams.is_empty() {
                v["cracked_beams"] = json!(c.cracked_beams);
            }
            if !c.wind_response.is_empty() {
                v["wind_response"] = json!(c.wind_response);
            }
            v
        }
        Kind::Frames => json!({ "frames": c.frames }),
        Kind::Shells => json!({ "shells": c.shells }),
        Kind::Stories => json!({
            "joint_drifts": c.joint_drifts, "story_drifts": c.story_drifts,
            "story_forces": c.story_forces, "diaphragm_cm": c.diaphragm_cm,
            "diaphragm_accelerations": c.diaphragm_accelerations,
        }),
        Kind::Piers => json!({"pier_forces": c.pier_forces, "spandrel_forces": c.spandrel_forces}),
    }
}

/// Whether a case holds any value of a kind (a run that did not make it leaves it empty).
pub fn has(c: &CaseResults, kind: Kind) -> bool {
    match kind {
        Kind::Primary => true,
        Kind::Frames => !c.frames.is_empty(),
        Kind::Shells => !c.shells.is_empty(),
        Kind::Stories => {
            !(c.joint_drifts.is_empty()
                && c.story_drifts.is_empty()
                && c.story_forces.is_empty()
                && c.diaphragm_cm.is_empty())
        }
        Kind::Piers => !(c.pier_forces.is_empty() && c.spandrel_forces.is_empty()),
    }
}

/// Splits a value into its skeleton (every floating-point number 0.0) and its numbers, in order.
fn split(v: &mut Value, numbers: &mut Vec<f64>) {
    match v {
        Value::Number(n) if n.is_f64() => {
            numbers.push(n.as_f64().expect("f64"));
            *v = json!(0.0);
        }
        Value::Array(a) => a.iter_mut().for_each(|x| split(x, numbers)),
        Value::Object(o) => o.values_mut().for_each(|x| split(x, numbers)),
        _ => {}
    }
}

/// Puts the numbers back into a skeleton, in order.
fn join(v: &mut Value, numbers: &mut impl Iterator<Item = f64>) -> Result<(), String> {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = numbers.next().ok_or("a block with too few numbers")?;
            *v = serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number);
        }
        Value::Array(a) => {
            for x in a {
                join(x, numbers)?;
            }
        }
        Value::Object(o) => {
            for x in o.values_mut() {
                join(x, numbers)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A block's bytes: the deflated skeleton's length (u64), the skeleton, then the numbers.
pub fn encode(mut v: Value) -> Vec<u8> {
    let mut numbers = Vec::new();
    split(&mut v, &mut numbers);
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(v.to_string().as_bytes()).expect("in memory");
    let skeleton = z.finish().expect("in memory");
    let mut out = Vec::with_capacity(8 + skeleton.len() + 8 * numbers.len());
    out.extend((skeleton.len() as u64).to_le_bytes());
    out.extend(skeleton);
    for x in numbers {
        out.extend(x.to_le_bytes());
    }
    out
}

pub fn decode(bytes: &[u8]) -> Result<Value, String> {
    let bad = || "a damaged block".to_string();
    let n = u64::from_le_bytes(bytes.get(..8).ok_or_else(bad)?.try_into().unwrap()) as usize;
    let skeleton = bytes.get(8..8 + n).ok_or_else(bad)?;
    let mut text = String::new();
    flate2::read::DeflateDecoder::new(skeleton)
        .read_to_string(&mut text)
        .map_err(|_| bad())?;
    let mut v: Value = serde_json::from_str(&text).map_err(|_| bad())?;
    let rest = &bytes[8 + n..];
    if !rest.len().is_multiple_of(8) {
        return Err(bad());
    }
    let mut numbers = floats(rest).into_iter();
    join(&mut v, &mut numbers)?;
    if numbers.next().is_some() {
        return Err(bad());
    }
    Ok(v)
}

/// Little-endian 8-byte floats.
fn floats(bytes: &[u8]) -> Vec<f64> {
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| f64::from_le_bytes(*c))
        .collect()
}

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

/// The tags of the files of records and of the P-Delta state.
const U_TAG: &[u8; 4] = b"OWU6";
const M_TAG: &[u8; 4] = b"OWM6";
const T_TAG: &[u8; 4] = b"OWT6";
const P_TAG: &[u8; 4] = b"OWP6";

/// A record's check sum: a CRC-32 of its file's tag, its number and its values.
fn record_crc(tag: &[u8; 4], number: &[u8], values: &[u8]) -> [u8; 4] {
    let mut crc = flate2::Crc::new();
    crc.update(tag);
    crc.update(number);
    crc.update(values);
    crc.sum().to_le_bytes()
}

/// A record's head: its number (u32) and its check sum.
fn record_head(tag: &[u8; 4], k: usize, values: &[u8]) -> [u8; 8] {
    let number = (k as u32).to_le_bytes();
    let mut head = [0u8; 8];
    head[..4].copy_from_slice(&number);
    head[4..].copy_from_slice(&record_crc(tag, &number, values));
    head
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
}

impl RunWriter {
    /// A new folder (an old one at `dir` is replaced) for the results of `model`.
    pub fn create(dir: &Path, model: &Model) -> Result<RunWriter, String> {
        if dir.exists() {
            // Only a results folder (or an empty one) is replaced: any other folder of that name is the
            // user's.
            let ours = ["index.json", "model.json", "u.bin"]
                .iter()
                .any(|f| dir.join(f).is_file());
            let empty = std::fs::read_dir(dir)
                .map_err(|e| io("read", dir, e))?
                .next()
                .is_none();
            if !(ours || empty) {
                return Err(format!(
                    "{}: this folder is not a results folder; it is not replaced (give another name)",
                    dir.display()
                ));
            }
            std::fs::remove_dir_all(dir).map_err(|e| io("replace", dir, e))?;
        }
        std::fs::create_dir_all(dir).map_err(|e| io("make", dir, e))?;
        let model_path = dir.join("model.json");
        std::fs::write(&model_path, osab_solver::api::model_to_json(model))
            .map_err(|e| io("write", &model_path, e))?;
        let u_path = dir.join("u.bin");
        let u = std::io::BufWriter::new(
            std::fs::File::create(&u_path).map_err(|e| io("write", &u_path, e))?,
        );
        Ok(RunWriter {
            dir: dir.to_path_buf(),
            cases: Vec::new(),
            heads: Vec::new(),
            joints: None,
            u,
            per: 0,
            blocks: HashMap::new(),
        })
    }

    /// One case of the run, in the run's order.
    pub fn case(&mut self, c: &CaseResults) -> Result<(), String> {
        let u_path = self.dir.join("u.bin");
        let ids: Vec<String> = c.displacements.iter().map(|d| d.node.0.clone()).collect();
        match &self.joints {
            None => {
                self.per = ids.len() * 6;
                let mut head = U_TAG.to_vec();
                head.extend([0u8; 4]);
                head.extend((self.per as u64).to_le_bytes());
                self.u
                    .write_all(&head)
                    .map_err(|e| io("write", &u_path, e))?;
                self.joints = Some(ids);
            }
            Some(j) if *j != ids => {
                return Err(format!(
                    "case {}: its joints differ from the first case's",
                    c.id
                ));
            }
            Some(_) => {}
        }
        let n = self.cases.len();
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
        // A cracked case's kinds are all kept, empty ones too: one missing later was lost (it cannot be worked
        // out again with the model's stiffness).
        let cracked = !c.cracked.is_empty() || !c.cracked_beams.is_empty();
        for kind in Kind::ALL.into_iter().filter(|k| cracked || has(c, *k)) {
            put_block(&self.dir, &mut self.blocks, n, kind, fields(c, kind))?;
        }
        self.cases.push(CaseEntry {
            id: c.id.0.clone(),
            combination: c.combination.map(|k| json!(k)),
            step: c.step.map(|s| json!(s)),
            spectrum: c.spectrum,
            cracked: !c.cracked.is_empty() || !c.cracked_beams.is_empty(),
        });
        let mut head = c.clone();
        head.displacements.clear();
        head.reactions.clear();
        head.frames.clear();
        head.links.clear();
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
        Ok(())
    }

    /// The rest of the run (`cases` empty): the summary, the mode shapes, the P-Delta state and the index.
    pub fn finish(mut self, model: &Model, mut rest: Results) -> Result<(), String> {
        let u_path = self.dir.join("u.bin");
        self.u.flush().map_err(|e| io("write", &u_path, e))?;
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
            version: VERSION,
            engine: engine(),
            model_hash: model_hash(model),
            joints: joints.len(),
            cases: std::mem::take(&mut self.cases),
            modes: modes.len(),
        };
        let index_path = self.dir.join("index.json");
        std::fs::write(
            &index_path,
            serde_json::to_string_pretty(&index).expect("index"),
        )
        .map_err(|e| io("write", &index_path, e))
    }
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
fn put_block(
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
        // Wind loads that need the modes (KDS 41 12 00 flexible, high-rise, response): the run's, from `modes.bin`.
        if osab_solver::wind::needs_modes(&self.model()?) {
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

/// A kind of every case of the folder (`osab results make --cases all`): what [`make`] makes for the cases
/// that do not have it yet, load cases, combinations with a maximum and a minimum and spectrum cases alike
/// (a cracked case's are its run's, all stored).
pub fn make_all(stored: &mut Stored, kind: Kind) -> Result<usize, String> {
    let cases: Vec<usize> = (0..stored.cases().len()).collect();
    make(stored, &cases, kind)
}

/// Works out a kind of the given cases that is not stored yet and stores it: from their displacements, or,
/// when one is worked out from its parts (a combination with a maximum and a minimum, a spectrum case), by a
/// replay of the run that stores every case without it. Returns how many were made.
pub fn make(stored: &mut Stored, cases: &[usize], kind: Kind) -> Result<usize, String> {
    let todo: Vec<usize> = cases
        .iter()
        .copied()
        .filter(|&k| !stored.stored(k, kind))
        .collect();
    if todo.is_empty() {
        return Ok(0);
    }
    // A cracked case's kinds are made by its run (with its cracked stiffness) and all stored: one missing was
    // lost (its block cut short or its index line gone), and its displacements with the model's stiffness would
    // give other numbers.
    if let Some(&k) = todo.iter().find(|&&k| stored.cases()[k].cracked) {
        return Err(format!(
            "case {}: its stored {} are missing (the folder is damaged); a cracked case's results are made by its run only: run the analysis again",
            stored.cases()[k].name(),
            kind_name(kind)
        ));
    }
    if todo
        .iter()
        .any(|&k| !stored.cases()[k].from_displacements())
    {
        return replay_kind(stored, kind);
    }
    let model = stored.run_model()?;
    let pdelta = stored.run_state()?;
    let mut made = 0;
    let mut failed: Option<String> = None;
    crate::with_results_context(&model, pdelta.as_ref(), &mut |derive| {
        for &k in &todo {
            let u = match stored.displacements(k) {
                Ok(u) => u,
                Err(e) => {
                    failed = Some(e);
                    return Ok(());
                }
            };
            let id = stored.cases()[k].run_id();
            let c = derive(&id, kind, &u)?;
            if let Err(e) = stored.put(k, kind, &c) {
                failed = Some(e);
                return Ok(());
            }
            made += 1;
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    match failed {
        Some(e) => Err(e),
        None => Ok(made),
    }
}

/// Makes a kind of every case again in the run's order (`osab_mesh::replay`): combinations with a maximum
/// and a minimum and spectrum cases need their parts' or modes' values. Stores it for every case that has
/// none yet; returns how many.
fn replay_kind(stored: &mut Stored, kind: Kind) -> Result<usize, String> {
    let model = stored.run_model()?;
    let pdelta = stored.run_state()?;
    let modes = stored.mode_states()?;
    let torques = stored.torques()?;
    // A second reader for the displacements while the first stores.
    let reader = Stored::open(stored.dir())?;
    let numbers: HashMap<String, usize> = reader
        .cases()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.from_displacements())
        .map(|(i, c)| (c.run_id().0, i))
        .collect();
    let displacements = |id: &osab_solver::Id| -> Result<Vec<f64>, osab_solver::Error> {
        let k = numbers
            .get(&id.0)
            .ok_or_else(|| osab_solver::Error::Invalid(format!("{id}: no stored displacements")))?;
        reader
            .displacements(*k)
            .map_err(osab_solver::Error::Invalid)
    };
    let replay = Replay {
        kind,
        state: pdelta.as_ref(),
        modes: &modes,
        torques: &torques,
        displacements: &displacements,
    };
    let mut next = 0;
    let mut made = 0;
    crate::replay(&model, replay, &mut |c| {
        let k = next;
        next += 1;
        let entry = stored.cases().get(k).ok_or_else(|| {
            osab_solver::Error::Invalid("the replay made more cases than the run".into())
        })?;
        if entry.id != c.id.0 || entry.step != c.step.map(|s| json!(s)) {
            return Err(osab_solver::Error::Invalid(format!(
                "the replay made {} where the run made {}",
                c.id, entry.id
            )));
        }
        // A cracked case's kinds are its run's (with its cracked stiffness), never the replay's.
        if !entry.cracked && !stored.stored(k, kind) {
            stored
                .put(k, kind, &c)
                .map_err(osab_solver::Error::Invalid)?;
            made += 1;
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    Ok(made)
}

/// A kind of a case: stored, or worked out, stored and returned. With `primary`, the displacements are
/// added (as the case's `displacements`, by joint). A derived kind whose stored block cannot be read
/// (damaged on disk) is made again, once ([`Stored::readable_block`]); `primary` and a cracked case's
/// kinds cannot be (their run made them).
pub fn get(stored: &mut Stored, case: usize, kind: Kind) -> Result<Value, String> {
    let mut v = match stored.readable_block(case, kind)? {
        Some(v) => v,
        None => {
            make(stored, &[case], kind)?;
            stored
                .block(case, kind)?
                .ok_or_else(|| format!("{}: not stored", kind_name(kind)))?
        }
    };
    if kind == Kind::Primary {
        let u = stored.displacements(case)?;
        let ids = stored.joint_ids()?;
        let d: Vec<Value> = ids
            .iter()
            .zip(u.as_chunks::<6>().0)
            .map(|(id, x)| {
                json!({"node": id, "ux": x[0], "uy": x[1], "uz": x[2], "rx": x[3], "ry": x[4], "rz": x[5]})
            })
            .collect();
        v["displacements"] = Value::Array(d);
    }
    Ok(v)
}

type Job = (
    osab_solver::Id,
    Kind,
    Vec<f64>,
    std::sync::mpsc::Sender<Result<CaseResults, String>>,
);

/// A results context kept for many requests (`with_results_context` on a thread of its own): the mesh step
/// and the set-up are made once, then each request works a kind of a load case or one-valued combination out
/// from its displacements. Ends when dropped.
pub struct Worker {
    jobs: Option<std::sync::mpsc::Sender<Job>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    pub fn start(model: Model, pdelta: Option<RunState>) -> Worker {
        let (jobs, rx) = std::sync::mpsc::channel::<Job>();
        let thread = std::thread::Builder::new()
            .name("osab-results".into())
            .stack_size(64 << 20)
            .spawn(move || {
                let made = crate::with_results_context(&model, pdelta.as_ref(), &mut |derive| {
                    for (id, kind, u, reply) in rx.iter() {
                        let _ = reply.send(derive(&id, kind, &u).map_err(|e| e.to_string()));
                    }
                    Ok(())
                });
                // The set-up failed: every request gets its message.
                if let Err(e) = made {
                    for (_, _, _, reply) in rx.iter() {
                        let _ = reply.send(Err(e.to_string()));
                    }
                }
            })
            .expect("a thread for results");
        Worker {
            jobs: Some(jobs),
            thread: Some(thread),
        }
    }

    /// A kind of a case from its displacements.
    pub fn derive(&self, id: &str, kind: Kind, u: Vec<f64>) -> Result<CaseResults, String> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.jobs
            .as_ref()
            .expect("running")
            .send((osab_solver::Id(id.to_string()), kind, u, reply))
            .map_err(|_| "the results context stopped".to_string())?;
        answer
            .recv()
            .map_err(|_| "the results context stopped".to_string())?
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// [`make`] through a kept [`Worker`] when the cases come from their displacements.
pub fn make_with(
    stored: &mut Stored,
    cases: &[usize],
    kind: Kind,
    worker: Option<&Worker>,
) -> Result<usize, String> {
    let todo: Vec<usize> = cases
        .iter()
        .copied()
        .filter(|&k| !stored.stored(k, kind))
        .collect();
    let Some(w) = worker.filter(|_| {
        todo.iter()
            .all(|&k| stored.cases()[k].from_displacements() && !stored.cases()[k].cracked)
    }) else {
        return make(stored, cases, kind);
    };
    for &k in &todo {
        let id = stored.cases()[k].run_id().0;
        let c = w.derive(&id, kind, stored.displacements(k)?)?;
        stored.put(k, kind, &c)?;
    }
    Ok(todo.len())
}
