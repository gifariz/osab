//! Whether a results folder is still the one that was opened: another run or saving may put another in its place, and
//! every value is read anew from the place the opened folder's index gives.
//!
//! What replaces a folder removes or renames its `index.json` before any other file of it changes. So when the index
//! is the same after a read, everything read before was the opened folder's. The index of a run that goes on is written
//! again and again: such a folder is known by its `model.json`, written once at its beginning.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use super::Stored;

/// A file as the disk knows it: its length and when it was written and made.
#[derive(Debug, Clone, PartialEq)]
struct Mark(u64, SystemTime, Option<SystemTime>);

fn mark(path: &Path) -> Option<Mark> {
    let m = super::again(|| std::fs::metadata(path)).ok()?;
    Some(Mark(m.len(), m.modified().ok()?, m.created().ok()))
}

#[derive(Debug, Default)]
pub(super) struct Stamp {
    path: PathBuf,
    mark: Option<Mark>,
    /// Found changed once: what was read since may be of either folder, and is not shown even when the old one is back.
    gone: AtomicBool,
}

impl Stamp {
    pub(super) fn of(path: PathBuf) -> Stamp {
        let mark = mark(&path);
        Stamp {
            path,
            mark,
            gone: AtomicBool::new(false),
        }
    }

    /// Whether the file is still the one it was.
    pub(super) fn same(&self) -> bool {
        mark(&self.path) == self.mark
    }
}

/// A file a run wrote, to be known again under the name it has in the folder: its length and when it was written (when it
/// was made is no help: the disk may give a file the one of another that had its name a moment before).
pub(super) struct Written {
    path: PathBuf,
    mark: (u64, SystemTime),
}

impl Written {
    fn mark(path: &Path) -> std::io::Result<(u64, SystemTime)> {
        let m = super::again(|| std::fs::metadata(path))?;
        Ok((m.len(), m.modified()?))
    }

    pub(super) fn of(path: PathBuf) -> std::io::Result<Written> {
        let mark = Self::mark(&path)?;
        Ok(Written { path, mark })
    }

    /// Writes `data` as the file `path` through a name of this program's own, so that the file known is its own also when
    /// another program writes one of that name at the same moment.
    pub(super) fn write(path: PathBuf, data: &str) -> std::io::Result<Written> {
        let mut own = path.clone().into_os_string();
        own.push(format!(".{}", std::process::id()));
        std::fs::write(&own, data)?;
        let mark = Self::mark(Path::new(&own))?;
        super::again(|| std::fs::rename(&own, &path))?;
        Ok(Written { path, mark })
    }

    /// Whether the file is still the one written.
    pub(super) fn same(&self) -> bool {
        Self::mark(&self.path).is_ok_and(|m| m == self.mark)
    }
}

/// An opened folder, to be known again under another name (the files in a folder keep their times when it is renamed).
pub(super) struct Opened(Option<Mark>);

impl Opened {
    /// Whether the folder `dir` is the opened one.
    pub(super) fn is_in(&self, dir: &Path) -> bool {
        self.0.is_some() && mark(&dir.join("index.json")) == self.0
    }
}

impl Stored {
    /// This folder, whose run finished, to be known again later.
    pub(super) fn opened(&self) -> Opened {
        Opened(self.stamp.mark.clone())
    }

    /// Opens a folder with `open`, and makes sure that it was not replaced meanwhile.
    pub(super) fn stamped(
        dir: &Path,
        open: impl FnOnce(&Path) -> Result<Stored, String>,
    ) -> Result<Stored, String> {
        let [index, model] = ["index.json", "model.json"].map(|f| Stamp::of(dir.join(f)));
        let mut s = open(dir)?;
        s.stamp = if s.partial() { model } else { index };
        s.still_there()?;
        Ok(s)
    }

    /// An error when the folder is not the one that was opened any more. What was read before it says so is the opened
    /// folder's.
    pub fn still_there(&self) -> Result<(), String> {
        let s = &self.stamp;
        if s.gone.load(Ordering::Acquire) || s.mark.is_none() || !s.same() {
            s.gone.store(true, Ordering::Release);
            return Err(format!(
                "{}: these results were replaced or removed after they were opened: open the file again",
                self.dir().display()
            ));
        }
        Ok(())
    }
}
