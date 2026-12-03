use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use osab_solver::later::Kind;
use osab_solver::results::CaseResults;
use osab_solver::{Model, Results};
use serde_json::{json, Value};

use super::format::{
    encode, engine, fields, has, io, kind_name, model_hash, record_head, seal, CaseEntry, Index,
    M_TAG, P_TAG, T_TAG, U_TAG, VERSION,
};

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
