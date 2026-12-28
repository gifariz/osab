//! Replacing a results folder or a file that is there already: nothing is lost when the disk refuses a step or the
//! program is ended in between.
//!
//! Another program (a virus scanner, a sync program, the search index) may have a file open for a moment; the disk
//! then refuses to rename or remove it, and to rename the folder it lies in. Such a step is done again for a while
//! ([`again`]).
//!
//! A folder `<name>.results` is replaced by a whole one written beside it (`<name>.results-new-<process number>`): the
//! old folder is renamed (`<name>.results-replaced-<process number>`), the new one takes its place, then the old one is
//! removed. Each program has names of its own, and leaves those of others that still run alone. The program may end
//! after any of these steps:
//! - the new folder is being written: the old one is in its place;
//! - no folder is in the place: the new one is whole then, and [`settle`] puts it there (or the old one back);
//! - the old folder is being removed: the new one is in its place.
//!
//! `index.json` says that a folder is whole: it is written last into a new folder and removed first from an old one, so
//! a folder written or removed in part does not open.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How long a refused step is done again, and the wait before each time.
pub(super) const PATIENCE: Duration = Duration::from_secs(2);
pub(super) const WAIT: Duration = Duration::from_millis(50);

const FIRST: &str = "index.json";
const LAST: &str = "model.json";

/// Whether the disk refused a step because another program has the file, or one in the folder, open.
pub fn held(e: &io::Error) -> bool {
    // Access denied, sharing violation, lock violation, the folder still has a file that is going, delete pending,
    // the file is mapped into memory.
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33 | 145 | 303 | 1224))
}

/// Does `step`, and again for a while as long as another program holds its file.
pub fn again<T>(mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let began = Instant::now();
    loop {
        match step() {
            Err(e) if held(&e) && began.elapsed() < PATIENCE => std::thread::sleep(WAIT),
            done => return done,
        }
    }
}

/// `path` with `suffix` added to its name.
pub(super) fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Where this program writes the folder that is to replace `dir`: a name of its own, so that two programs that replace
/// one folder at the same time do not write into each other's.
pub fn fresh(dir: &Path) -> PathBuf {
    beside(dir, &format!("-new-{}", std::process::id()))
}

/// Where this program puts the old folder while the new one takes its place.
fn replaced(dir: &Path) -> PathBuf {
    beside(dir, &format!("-replaced-{}", std::process::id()))
}

/// A folder beside the one that is replaced: a new one, or the old one put aside.
struct Side {
    path: PathBuf,
    new: bool,
    /// The program that made it; none in a name of an earlier version.
    by: Option<u32>,
}

impl Side {
    /// Whether another program that still runs is at work on it.
    fn busy(&self) -> bool {
        self.by
            .is_some_and(|id| id != std::process::id() && alive(id))
    }

    /// When its index came there (a copied file keeps the time it was first written at, but not when it was made).
    fn since(&self) -> Option<SystemTime> {
        let m = std::fs::metadata(self.path.join(FIRST)).ok()?;
        m.modified().ok().max(m.created().ok())
    }
}

/// Every folder beside `dir` that a replacing of it made.
fn sides(dir: &Path) -> Vec<Side> {
    let parent = match dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let entries = std::fs::read_dir(parent).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let side = entry.file_name();
            let suffix = side.to_str()?.strip_prefix(&*name)?;
            let (new, by) = match suffix.strip_prefix("-new") {
                Some(by) => (true, by),
                None => (false, suffix.strip_prefix("-replaced")?),
            };
            let by = match by {
                "" => None,
                by => Some(by.strip_prefix('-')?.parse().ok()?),
            };
            let path = dir.with_file_name(&side);
            Some(Side { path, new, by })
        })
        .collect()
}

/// Whether the program with this process number runs.
#[cfg(windows)]
fn alive(id: u32) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, id: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ACCESS_DENIED: i32 = 5;
    // The handle is closed again, and the system writes nothing but the code.
    unsafe {
        let process = OpenProcess(QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return io::Error::last_os_error().raw_os_error() == Some(ACCESS_DENIED);
        }
        let mut code = 0;
        let known = GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        !known || code == STILL_ACTIVE
    }
}

#[cfg(unix)]
fn alive(id: u32) -> bool {
    extern "C" {
        fn kill(id: i32, signal: i32) -> i32;
    }
    // Signal 0 is never sent: the call only says whether a signal could be.
    i32::try_from(id).is_ok_and(|id| {
        id > 0
            && (unsafe { kill(id, 0) } == 0
                || io::Error::last_os_error().kind() == io::ErrorKind::PermissionDenied)
    })
}

#[cfg(not(any(windows, unix)))]
fn alive(_: u32) -> bool {
    false
}

/// Whether the folder `dir` is a results folder or what is left of one (or empty): any other folder of that name is
/// the user's.
pub fn is_results(dir: &Path) -> io::Result<bool> {
    let ours = [FIRST, LAST, "u.bin", "window.json"];
    if ours.iter().any(|f| dir.join(f).is_file()) {
        return Ok(true);
    }
    // A run that ended before its first file had its name left it with its process number behind.
    let first = |name: std::ffi::OsString| {
        let number = name.to_str().and_then(|n| n.strip_prefix(LAST));
        number.is_some_and(|n| {
            n.strip_prefix('.')
                .is_some_and(|n| n.parse::<u32>().is_ok())
        })
    };
    let mut all = std::fs::read_dir(dir)?.flatten();
    Ok(all.all(|e| first(e.file_name())))
}

/// Whether every file in the folder `dir` can be removed now, without removing any: refused while another program has
/// one open that it does not let others remove.
#[cfg(windows)]
pub(super) fn removable(dir: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    if dir.is_dir() && !dir.is_symlink() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                removable(&entry.path())?;
            } else {
                let mut how = std::fs::OpenOptions::new();
                again(|| how.access_mode(DELETE).open(entry.path()))?;
            }
        }
    }
    Ok(())
}

/// Elsewhere an open file does not keep others from removing it.
#[cfg(not(windows))]
pub(super) fn removable(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Removes a file, or a folder with all in it; one that is not there is no error.
pub(super) fn remove(path: &Path) -> io::Result<()> {
    let gone = again(|| {
        if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        }
    });
    match gone {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Removes the results folder `dir`. However far that comes, what is left does not open, and is still known as a
/// results folder.
pub fn discard(dir: &Path) -> io::Result<()> {
    if dir.is_symlink() || !dir.is_dir() {
        return remove(dir);
    }
    remove(&dir.join(FIRST))?;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path != dir.join(LAST) {
            remove(&path)?;
        }
    }
    remove(&dir.join(LAST))?;
    remove(dir)
}

/// A new folder that is removed with this, unless it was put in its place.
pub(super) struct Unfinished(pub(super) PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        let _ = discard(&self.0);
    }
}

/// Removes what a replacing of `dir` that did not come to its end left beside it, as far as the disk lets it. What
/// another running program has there stays.
pub fn clear_leftovers(dir: &Path) {
    if dir.exists() {
        for side in sides(dir).iter().filter(|s| !s.busy()) {
            let _ = discard(&side.path);
        }
    }
}

/// While no folder is in the place `dir` because another running program is replacing it: waits until one is, longer
/// than all its steps are done again.
fn wait_for_others(dir: &Path) {
    let began = Instant::now();
    while !dir.exists()
        && began.elapsed() < 3 * PATIENCE
        && sides(dir).iter().any(|s| !s.new && s.busy())
    {
        std::thread::sleep(WAIT);
    }
}

/// Puts a whole folder in the place `dir` when a replacing ended while none was there: the newest new one, else the
/// old one.
pub fn settle(dir: &Path) {
    if dir.exists() {
        return;
    }
    wait_for_others(dir);
    let mut left = sides(dir);
    // A program that is still between the two steps after that long stands still, or its number is another's now. A new
    // folder of a running program without an old one put aside is not finished yet.
    let between: Vec<_> = left.iter().filter(|s| !s.new).map(|s| s.by).collect();
    left.retain(|s| !s.busy() || between.contains(&s.by));
    left.sort_by_key(|s| std::cmp::Reverse((s.new, s.since())));
    for side in left {
        if dir.exists() {
            return;
        }
        let whole = if side.new {
            super::Stored::open(&side.path).is_ok()
        } else {
            side.path.join(FIRST).is_file()
        };
        if whole && again(|| std::fs::rename(&side.path, dir)).is_ok() {
            return;
        }
    }
}

/// The whole folder written at [`fresh`] takes the place of `dir`. When it is not whole or the disk does not let it, the
/// old folder is in its place as it was, and the new one is removed.
pub fn replace_folder(dir: &Path) -> io::Result<()> {
    replace(dir, None)
}

/// [`replace_folder`], only when the folder at `dir` is still the one `opened`: another that was put there meanwhile
/// stays, and that is an error.
pub(super) fn replace_opened(dir: &Path, opened: &super::stamp::Opened) -> io::Result<()> {
    replace(dir, Some(opened))
}

fn replace(dir: &Path, opened: Option<&super::stamp::Opened>) -> io::Result<()> {
    let (new, old) = (fresh(dir), replaced(dir));
    let whole = removable(&new).and_then(|()| match super::Stored::open(&new) {
        Ok(_) => Ok(()),
        Err(e) => {
            let _ = discard(&new);
            Err(io::Error::other(format!(
                "the new results are not whole, the earlier ones stay ({e})"
            )))
        }
    });
    let done = whole.and_then(|()| exchange(dir, &new, &old, opened));
    if done.is_err() && !dir.exists() && old.exists() {
        // Where this is refused too, both lie whole beside the place, and `settle` puts one there.
        let _ = again(|| std::fs::rename(&old, dir));
    }
    clear_leftovers(dir);
    done
}

/// Why a run that adds does not put its folder in the place.
pub(super) const OTHERS: &str =
    "another run or saving put other results there while this run went on; they stay, and \
                                 nothing was added to them (run again)";

/// Puts `dir` aside as `old` and `new` in its place. Another program may do the same with its own new folder at any
/// moment, so what was put aside is looked at when nobody else can take it any more.
fn exchange(
    dir: &Path,
    new: &Path,
    old: &Path,
    opened: Option<&super::stamp::Opened>,
) -> io::Result<()> {
    let began = Instant::now();
    loop {
        wait_for_others(dir);
        let mut aside = Ok(());
        if dir.exists() {
            discard(old)?;
            aside = again(|| std::fs::rename(dir, old));
            if aside.is_ok() && opened.is_some_and(|o| !o.is_in(old)) {
                return Err(io::Error::other(OTHERS));
            }
        }
        let done = aside.and_then(|()| {
            again(|| {
                if dir.exists() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                std::fs::rename(new, dir)
            })
        });
        match done {
            // Another program was quicker with one of the two steps.
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::AlreadyExists
                ) && new.exists()
                    && began.elapsed() < 3 * PATIENCE =>
            {
                std::thread::sleep(WAIT);
            }
            done => return done,
        }
    }
}

/// Writes `data` as the file `path`: beside it first, then in its place, so the old file is there until the new one is
/// whole.
pub fn replace_file(path: &Path, data: &[u8]) -> io::Result<()> {
    // A link stays one: the file it names is replaced.
    let named = if path.is_symlink() {
        std::fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    let new = beside(&named, ".saving");
    let read_only = std::fs::metadata(&named).is_ok_and(|m| m.permissions().readonly());
    let file = if read_only {
        None
    } else {
        std::fs::File::create(&new).ok()
    };
    let Some(file) = file else {
        // Nothing may be written there but the file itself, or not even that.
        return again(|| std::fs::write(&named, data));
    };
    let gone = |e| {
        let _ = std::fs::remove_file(&new);
        e
    };
    write_all(file, data).map_err(gone)?;
    let Err(refused) = again(|| std::fs::rename(&new, &named)) else {
        return Ok(());
    };
    // Some programs let others write a file they have open, but not replace it. The new file stays beside it until
    // that is done.
    let how = std::fs::OpenOptions::new().write(true).open(&named);
    let file = how.map_err(|_| gone(refused))?;
    file.set_len(0)?;
    write_all(file, data)?;
    let _ = std::fs::remove_file(&new);
    Ok(())
}

fn write_all(mut file: std::fs::File, data: &[u8]) -> io::Result<()> {
    io::Write::write_all(&mut file, data)?;
    file.sync_all()
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
