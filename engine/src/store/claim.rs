//! Only one run at a time writes into a results folder: two would write into the same files, whatever each of them looks
//! at in between. The run that writes holds a file beside the folder (`<name>.results-in-use`); another one is refused
//! as long as it does.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::swap::{PATIENCE, WAIT};

/// Held while a run writes into a folder. Nothing is held where no file can be made beside it: the run goes on then, as
/// the folder alone may be open to writing.
pub(super) struct Claim(#[allow(dead_code)] Option<Held>);

/// The file that says a run is writing into `dir`.
fn file(dir: &Path) -> PathBuf {
    super::swap::beside(dir, "-in-use")
}

/// The folder `dir` for this run alone, until the claim is dropped. A run that is just ending is waited for a moment.
pub(super) fn claim(dir: &Path) -> Result<Claim, String> {
    let began = Instant::now();
    loop {
        let e = match Held::new(file(dir)) {
            Ok(held) => return Ok(Claim(Some(held))),
            Err(e) => e,
        };
        if (taken(&e) || super::held(&e)) && began.elapsed() < PATIENCE {
            std::thread::sleep(WAIT);
        } else if taken(&e) {
            return Err(format!(
                "{}: another run is writing its results there: this run is not saved, and nothing in the folder was \
                 changed by it (run again when the other one has ended)",
                dir.display()
            ));
        } else {
            return Ok(Claim(None));
        }
    }
}

/// The system closes and removes the file also when the program is ended.
#[cfg(windows)]
struct Held(#[allow(dead_code)] std::fs::File);

#[cfg(windows)]
impl Held {
    fn new(path: PathBuf) -> io::Result<Held> {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        let mut how = std::fs::OpenOptions::new();
        how.write(true).create(true).truncate(true);
        how.share_mode(0).custom_flags(DELETE_ON_CLOSE);
        how.open(path).map(Held)
    }
}

#[cfg(windows)]
fn taken(e: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    e.raw_os_error() == Some(SHARING_VIOLATION)
}

/// The file is locked: the system ends the lock with the program, however that ends, and a file left behind holds nobody
/// back.
#[cfg(not(windows))]
struct Held {
    path: PathBuf,
    /// Closed, and so unlocked, after the file is removed.
    _locked: std::fs::File,
}

#[cfg(not(windows))]
impl Held {
    fn new(path: PathBuf) -> io::Result<Held> {
        loop {
            let mut how = std::fs::OpenOptions::new();
            let file = how.write(true).create(true).truncate(false).open(&path)?;
            file.try_lock()?;
            // The one before may have removed the file after it was opened here: another run then makes a new one.
            if is_at(&file, &path) {
                return Ok(Held {
                    path,
                    _locked: file,
                });
            }
        }
    }
}

/// Whether the open `file` is the one with the name `path`.
#[cfg(unix)]
fn is_at(file: &std::fs::File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let number = |m: io::Result<std::fs::Metadata>| m.map(|m| (m.dev(), m.ino())).ok();
    let open = number(file.metadata());
    open.is_some() && open == number(std::fs::metadata(path))
}

#[cfg(not(any(windows, unix)))]
fn is_at(_: &std::fs::File, _: &Path) -> bool {
    true
}

#[cfg(not(windows))]
impl Drop for Held {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(not(windows))]
fn taken(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::WouldBlock
}
