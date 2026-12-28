use std::io::{Read, Write};
use std::path::Path;

use osab_solver::later::Kind;
use osab_solver::results::CaseResults;
use osab_solver::Model;
use serde::de::{self, DeserializeSeed, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The folder format. 5: each block carries its case number, its kind and a check sum; 6: so does each
/// record of the displacements, the mode shapes and the torques' displacements, and the P-Delta state has a
/// check sum; 7: the stories kind holds each diaphragm's motion at its centre of mass; 8: the primary kind and
/// the case heads hold the KDS wind patterns' response per story (folders of an older format are refused: run the
/// analysis again).
pub const VERSION: u32 = 8;

/// The folder format of a folder with a case with steps (`cases/<n>/`)
/// or with modal cases after the first (`modes/<k>.bin`). A folder without them is written as [`VERSION`], as
/// before; a reader takes both.
pub const VERSION_STEPS: u32 = 9;

/// The folder format of a folder with a history case's modal coordinates (`cases/<n>/modal.bin`).
/// Written only then; a reader takes 8, 9 and 10.
pub const VERSION_HISTORY: u32 = 10;

/// The folder format of a folder with the components of laws with memory (the primary kind's `components`; 11 is kept for merged folders).
/// Written only then; a reader takes 8 to 10
/// and 12.
pub const VERSION_COMPONENTS: u32 = 12;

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
pub(super) fn seal(case: usize, kind: Kind, payload: &[u8]) -> Vec<u8> {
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
pub(super) enum Unsealed<'a> {
    Payload(&'a [u8]),
    NotABlock,
    Damaged,
    OtherCase(usize),
    OtherKind,
}

/// The payload of a block, after checking its head against the case and kind it is read for.
pub(super) fn unseal(bytes: &[u8], case: usize, kind: Kind) -> Unsealed<'_> {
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
    /// Read from steps.json, never duplicated in the index.
    #[serde(skip)]
    pub stage_names: Vec<String>,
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
    /// A nonlinear static case: the load level its results are at (1: the whole load).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    /// A one-valued combination added from its parts' results: made again from its parts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_parts: bool,
    /// Made by the run and kept, never made again: the maximum and minimum of a case with steps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stored: bool,
    /// A case on a cracked case's stiffness (or a combination taking one): made by its run and kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_cracked: bool,
    /// Direct-history bounds only. An absent kind was deliberately left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelopes: Option<Vec<String>>,
    /// A case with steps: where they are, how many, what their numbers stand for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<super::steps::StepInfo>,
    /// A case with steps that stopped before its end: why (on its maximum and minimum).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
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

    pub(super) fn keeps(&self, name: &str) -> bool {
        self.envelopes
            .as_ref()
            .is_none_or(|kinds| kinds.iter().any(|k| k == name))
    }

    /// Whether its kinds were all made by its run and kept (a cracked case, a case on a cracked case's
    /// stiffness, or the maximum and minimum of a case with steps): one missing was lost, never worked out again.
    pub fn made_by_run(&self) -> bool {
        self.cracked || self.stored || self.on_cracked
    }

    /// Why its kinds are made by its run only, for messages.
    pub(super) fn made_by_run_only(&self) -> &'static str {
        if self.cracked {
            "a cracked case's results are made by its run only"
        } else if self.on_cracked {
            "a case on a cracked case's stiffness: its results are made by its run only"
        } else {
            "the results of a case with steps, and of the combinations that take one, are made by its run only"
        }
    }

    /// Whether its kinds can be worked out later from its displacements (a load case or a combination
    /// with one value solved as a case; the others are worked out from their parts).
    pub fn from_displacements(&self) -> bool {
        self.step.as_ref().is_none_or(Value::is_number) && !self.spectrum && !self.from_parts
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
pub(super) struct Index {
    pub(super) version: u32,
    pub(super) engine: String,
    pub(super) model_hash: String,
    pub(super) joints: usize,
    pub(super) cases: Vec<CaseEntry>,
    pub(super) modes: usize,
    /// The modal cases after the first, in the order of the results' `other_modal`: each one's shapes in
    /// `modes/<k>.bin`, k its place here from 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) other_modes: Vec<OtherModes>,
    /// The buckling cases, in the order of the results' `buckling`: each one's shapes in `buckling/<k>.bin`, k its
    /// place here from 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) buckling: Vec<OtherModes>,
    /// Written while the run goes on: the cases handed on so far (the run did not finish, or not yet).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) partial: bool,
}

/// A modal case after the first, as the index lists it: its id and its count of modes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct OtherModes {
    pub(super) id: String,
    pub(super) modes: usize,
}

/// Fingerprint of a model's analysis data (the app's `gui` part and `not_run` left out): FNV-1a of its JSON.
pub fn model_hash(model: &Model) -> String {
    let mut m = model.clone();
    m.gui = None;
    // Which cases are set to run changes no result.
    m.not_run.clear();
    // Acceptance settings and component limits: they change no analysis result.
    m.limit_states.clear();
    m.acceptance = None;
    for mat in &mut m.materials {
        if let Some(nl) = &mut mat.nonlinear {
            nl.from = None;
            nl.limits = None;
        }
    }
    for p in &mut m.link_properties {
        for l in p.nonlinear.values_mut() {
            l.limits.clear();
        }
    }
    for p in &mut m.hinge_properties {
        p.limits.clear();
    }
    m.strip_capacity_hinges();
    let text = osab_solver::api::model_to_json(&m);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// What went wrong with a file, for the user: a full disk by its name, anything else in the system's words.
pub(super) fn io(what: &str, path: &Path, e: std::io::Error) -> String {
    use std::io::ErrorKind::{QuotaExceeded, StorageFull};
    if matches!(e.kind(), StorageFull | QuotaExceeded) {
        return format!(
            "the disk is full: {} could not be written. Free some space on this disk and run again",
            path.display()
        );
    }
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
            if !c.link_deformations.is_empty() {
                v["link_deformations"] = json!(c.link_deformations);
            }
            if !c.soil_pressures.is_empty() {
                v["soil_pressures"] = json!(c.soil_pressures);
            }
            if !c.fiber_walls.is_empty() {
                v["fiber_walls"] = json!(c.fiber_walls);
            }
            if !c.components.is_empty() {
                v["components"] = json!(c.components);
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

/// Reads a block's skeleton back into a value, each float placeholder (`0.0`) replaced by the next of the
/// block's floats as the parser meets it in the text.
///
/// Why while parsing: the floats were written in the order their placeholders appear in the skeleton's text
/// (`split` and the text both follow the value's map order). Walking the parsed value afterwards refilled them
/// in the parsed map's key order, which differs between builds with and without serde_json's `preserve_order`
/// (sorted keys in one, the text's order in the other), so a float could land in another field. Reading them
/// in the order they appear in the text matches the order they were written, whatever the build.
///
/// Only floats were moved to the binary part: integers, booleans, strings and nulls stay in the text and are
/// read as they are.
struct RestoreFloats<'a, I> {
    /// The block's floats not used yet, in the order they were written.
    numbers: &'a mut I,
}

impl<'de, I: Iterator<Item = f64>> DeserializeSeed<'de> for RestoreFloats<'_, I> {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de, I: Iterator<Item = f64>> Visitor<'de> for RestoreFloats<'_, I> {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON with floating-point placeholders")
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Value, E> {
        self.numbers
            .next()
            .map(Value::from)
            .ok_or_else(|| E::custom("too few numbers"))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_owned()))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(RestoreFloats {
            numbers: &mut *self.numbers,
        })? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut values = serde_json::Map::new();
        while let Some(key) = map.next_key()? {
            let value = map.next_value_seed(RestoreFloats {
                numbers: &mut *self.numbers,
            })?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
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
    let length = u64::from_le_bytes(bytes.get(..8).ok_or_else(bad)?.try_into().unwrap());
    let length = usize::try_from(length).map_err(|_| bad())?;
    let (skeleton, rest) = bytes[8..].split_at_checked(length).ok_or_else(bad)?;
    let (chunks, remainder) = rest.as_chunks::<8>();
    if !remainder.is_empty() {
        return Err(bad());
    }
    let mut text = String::new();
    flate2::read::DeflateDecoder::new(skeleton)
        .read_to_string(&mut text)
        .map_err(|_| bad())?;
    let mut numbers = chunks.iter().copied().map(f64::from_le_bytes);
    let mut parser = serde_json::Deserializer::from_str(&text);
    let v = RestoreFloats {
        numbers: &mut numbers,
    }
    .deserialize(&mut parser)
    .map_err(|e| format!("a damaged block ({e})"))?;
    parser.end().map_err(|_| bad())?;
    if numbers.next().is_some() {
        return Err(bad());
    }
    Ok(v)
}

/// Little-endian 8-byte floats.
pub(super) fn floats(bytes: &[u8]) -> Vec<f64> {
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| f64::from_le_bytes(*c))
        .collect()
}

/// The tags of the files of records and of the P-Delta state.
pub(super) const U_TAG: &[u8; 4] = b"OWU6";
pub(super) const M_TAG: &[u8; 4] = b"OWM6";
pub(super) const T_TAG: &[u8; 4] = b"OWT6";
pub(super) const P_TAG: &[u8; 4] = b"OWP6";

/// A record's check sum: a CRC-32 of its file's tag, its number and its values.
pub(super) fn record_crc(tag: &[u8; 4], number: &[u8], values: &[u8]) -> [u8; 4] {
    let mut crc = flate2::Crc::new();
    crc.update(tag);
    crc.update(number);
    crc.update(values);
    crc.sum().to_le_bytes()
}

/// A record's head: its number (u32) and its check sum.
pub(super) fn record_head(tag: &[u8; 4], k: usize, values: &[u8]) -> [u8; 8] {
    let number = (k as u32).to_le_bytes();
    let mut head = [0u8; 8];
    head[..4].copy_from_slice(&number);
    head[4..].copy_from_slice(&record_crc(tag, &number, values));
    head
}
