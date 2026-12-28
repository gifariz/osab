//! The part store of the combinations with a maximum and a minimum.
//! Each solved part's values (one result's numbers at one station layout) are kept until
//! the last combination that takes them has been worked out: in memory up to an allowance, beyond it in
//! one temporary file as raw little-endian doubles, read back a piece at a time. The numbers read back
//! are the numbers put in, so where a part is kept never changes a result.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::PathBuf;

use crate::memory::MemoryOptions;
use crate::model::Id;
use crate::Error;

/// A station layout and a part.
pub(crate) type Key = (usize, Id);

/// Values converted to bytes at a time when written or read.
const CHUNK: usize = 1 << 17;

enum Place {
    Memory(Vec<f64>),
    /// Values `len` from byte `at` of the file.
    File {
        at: u64,
        len: usize,
    },
}

struct Entry {
    place: Place,
    /// Combinations still to take it.
    uses: usize,
}

/// The temporary file: written at its end or into the room of a part no longer needed that had as
/// many values; removed when the store is dropped.
struct Spill {
    file: Option<File>,
    path: PathBuf,
    end: u64,
    free: Vec<(u64, usize)>,
}

impl Drop for Spill {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) struct Store {
    pub(crate) options: MemoryOptions,
    entries: HashMap<Key, Entry>,
    /// Bytes of values that may be kept in memory, and those that are.
    allowance: u64,
    in_memory: u64,
    spill: Option<Spill>,
    bytes: Vec<u8>,
    piece: Vec<f64>,
}

fn file_error(path: &std::path::Path, e: std::io::Error) -> Error {
    Error::TempFile(format!("{}: {e}", path.display()))
}

impl Store {
    pub(crate) fn new(allowance: u64, options: MemoryOptions) -> Self {
        Store {
            options,
            entries: HashMap::new(),
            allowance,
            in_memory: 0,
            spill: None,
            bytes: Vec::new(),
            piece: Vec::new(),
        }
    }

    /// Keeps a part's values for `uses` combinations.
    pub(crate) fn put(&mut self, key: Key, v: Vec<f64>, uses: usize) -> Result<(), Error> {
        let size = 8 * v.len() as u64;
        let place = if self.in_memory + size <= self.allowance {
            self.in_memory += size;
            Place::Memory(v)
        } else {
            self.write(v)?
        };
        self.entries.insert(key, Entry { place, uses });
        Ok(())
    }

    fn write(&mut self, v: Vec<f64>) -> Result<Place, Error> {
        if self.spill.is_none() {
            let dir = self.options.spill_dir();
            // A name of this run's own: the process and a count of the runs in it.
            static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = dir.join(format!(
                "osab-combination-parts-{}-{run}.tmp",
                std::process::id()
            ));
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| file_error(&path, e))?;
            self.spill = Some(Spill {
                file: Some(file),
                path,
                end: 0,
                free: Vec::new(),
            });
        }
        let spill = self.spill.as_mut().expect("the file is open");
        let at = match spill.free.iter().position(|&(_, len)| len == v.len()) {
            Some(k) => spill.free.swap_remove(k).0,
            None => {
                let at = spill.end;
                spill.end += 8 * v.len() as u64;
                at
            }
        };
        let file = spill.file.as_mut().expect("the file is open");
        let path = &spill.path;
        file.seek(SeekFrom::Start(at))
            .map_err(|e| file_error(path, e))?;
        for chunk in v.chunks(CHUNK) {
            self.bytes.clear();
            for x in chunk {
                self.bytes.extend_from_slice(&x.to_le_bytes());
            }
            file.write_all(&self.bytes)
                .map_err(|e| file_error(path, e))?;
        }
        crate::memory::count_parts_written(8 * v.len() as u64);
        Ok(Place::File { at, len: v.len() })
    }

    pub(crate) fn has(&self, key: &Key) -> bool {
        self.entries.contains_key(key)
    }

    /// Hands `f` the values `range` of a part.
    pub(crate) fn with_piece<R>(
        &mut self,
        key: &Key,
        range: Range<usize>,
        f: impl FnOnce(&[f64]) -> R,
    ) -> Result<R, Error> {
        let entry = self.entries.get(key).expect("a part in the store");
        let at = match &entry.place {
            Place::Memory(v) => return Ok(f(&v[range])),
            Place::File { at, len } => {
                assert!(range.end <= *len, "a piece inside the part");
                at + 8 * range.start as u64
            }
        };
        let spill = self.spill.as_mut().expect("the file is open");
        let file = spill.file.as_mut().expect("the file is open");
        let path = &spill.path;
        file.seek(SeekFrom::Start(at))
            .map_err(|e| file_error(path, e))?;
        self.piece.clear();
        let mut left = range.len();
        while left > 0 {
            let n = left.min(CHUNK);
            self.bytes.resize(8 * n, 0);
            file.read_exact(&mut self.bytes)
                .map_err(|e| file_error(path, e))?;
            let (whole, rest) = self.bytes.as_chunks::<8>();
            debug_assert!(rest.is_empty());
            self.piece
                .extend(whole.iter().map(|b| f64::from_le_bytes(*b)));
            left -= n;
        }
        Ok(f(&self.piece))
    }

    /// A part's values if they are kept in memory.
    pub(crate) fn kept(&self, key: &Key) -> Option<&[f64]> {
        match &self.entries.get(key)?.place {
            Place::Memory(v) => Some(v),
            Place::File { .. } => None,
        }
    }

    /// One combination has taken the part: forgotten after the last.
    pub(crate) fn used(&mut self, key: &Key) {
        let entry = self.entries.get_mut(key).expect("a part in the store");
        entry.uses -= 1;
        if entry.uses > 0 {
            return;
        }
        match self.entries.remove(key).expect("a part in the store").place {
            Place::Memory(v) => self.in_memory -= 8 * v.len() as u64,
            Place::File { at, len } => {
                if let Some(spill) = &mut self.spill {
                    spill.free.push((at, len));
                }
            }
        }
    }
}

/// Where a combination reads its parts' values: the store (from memory or its file), or the parts it keeps
/// in memory only, read from several threads at once.
pub(crate) trait Pieces {
    /// Hands `f` the values `range` of a part.
    fn with_piece<R>(
        &mut self,
        key: &Key,
        range: Range<usize>,
        f: impl FnOnce(&[f64]) -> R,
    ) -> Result<R, Error>;
}

impl Pieces for Store {
    fn with_piece<R>(
        &mut self,
        key: &Key,
        range: Range<usize>,
        f: impl FnOnce(&[f64]) -> R,
    ) -> Result<R, Error> {
        Store::with_piece(self, key, range, f)
    }
}

/// The parts a store keeps in memory (every part read must be one of them).
pub(crate) struct Kept<'a>(pub(crate) &'a Store);

impl Pieces for Kept<'_> {
    fn with_piece<R>(
        &mut self,
        key: &Key,
        range: Range<usize>,
        f: impl FnOnce(&[f64]) -> R,
    ) -> Result<R, Error> {
        let v = self.0.kept(key).expect("a part kept in memory");
        Ok(f(&v[range]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: &str) -> Key {
        (0, Id(k.into()))
    }

    #[test]
    fn values_read_back_are_the_values_put_in_wherever_they_are_kept() {
        let a: Vec<f64> = (0..300_000).map(|k| (k as f64).sin() * 1e-7).collect();
        let b: Vec<f64> = vec![f64::NAN, -0.0, f64::INFINITY, 1e300, -5e-324, 3.0];
        // Room for `b` only: `a` goes to the file, then `c` (as long as `a`) into its room.
        let mut s = Store::new(48, Default::default());
        s.put(key("a"), a.clone(), 2).unwrap();
        s.put(key("b"), b.clone(), 1).unwrap();
        assert!(matches!(s.entries[&key("a")].place, Place::File { .. }));
        assert!(matches!(s.entries[&key("b")].place, Place::Memory(_)));
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        for r in [0..300_000, 7..19, 299_990..300_000, 131_000..140_000] {
            let got = s.with_piece(&key("a"), r.clone(), |v| v.to_vec()).unwrap();
            assert_eq!(bits(&got), bits(&a[r]));
        }
        let got = s.with_piece(&key("b"), 0..6, |v| v.to_vec()).unwrap();
        assert_eq!(bits(&got), bits(&b));
        s.used(&key("a"));
        assert!(s.has(&key("a")));
        s.used(&key("a"));
        assert!(!s.has(&key("a")));
        let c: Vec<f64> = a.iter().map(|x| -x).collect();
        s.put(key("c"), c.clone(), 1).unwrap();
        assert!(matches!(
            s.entries[&key("c")].place,
            Place::File { at: 0, .. }
        ));
        let got = s.with_piece(&key("c"), 0..300_000, |v| v.to_vec()).unwrap();
        assert_eq!(bits(&got), bits(&c));
        let path = s.spill.as_ref().unwrap().path.clone();
        assert!(path.exists());
        drop(s);
        assert!(!path.exists(), "the file is removed with the store");
    }
}
