//! The run log: what a run did, written line by line as it goes to a
//! sink its caller gives (`RunOptions::log`). The header (the analysis model's counts, the equations, the
//! cases by type, the threads and the memory plan; `run::case_log`), then each phase and each case as it ends,
//! with the time since the log began; at the end the notes and warnings and the conditioning section (the
//! equations that lost the most digits in each factorization, by joint and direction, the negative pivots and
//! the mended equations; `cases::conditioning`). Without a sink nothing is made or written; with one, no result
//! and no number changes (the log only reads what the run keeps anyway).
//!
//! A log made with progress on ([`RunLog::with_progress`]) also takes the progress lines of the cases that
//! go step by step while they run ([`RunLog::progress`]: a line per substep of a nonlinear direct history, per
//! step of a nonlinear static case), so a run stopped part way still says how far it got and why it was slow.

use std::sync::{Arc, Mutex};

/// Takes each line of the log, in order, from any thread of the run.
pub type Sink = Box<dyn FnMut(&str) + Send>;

/// A run's log. Clones write to the same sink; the default has none and writes nothing.
#[derive(Clone, Default)]
pub struct RunLog(Option<Arc<Mutex<Inner>>>);

struct Inner {
    sink: Sink,
    #[cfg(not(target_arch = "wasm32"))]
    start: std::time::Instant,
    /// The conditioning section's lines, written by [`RunLog::finish`].
    conditioning: Vec<String>,
    /// Whether the progress lines are written.
    progress: bool,
}

/// A run-log entry buffered by a direct history case until the case is released in case order.
///
/// Progress lines written while a nonlinear case advances substeps go directly to the shared
/// [`crate::log::RunLog`] as they happen and may interleave across concurrent cases; each progress
/// line already names its case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BufferedLog {
    /// Emitted via [`crate::log::RunLog::phase`].
    Phase(String),
    /// Emitted via [`crate::log::RunLog::phase`] only if an identical note is not yet in the run's notes.
    PhaseIfNoteNew(String),
    /// Emitted via [`crate::log::RunLog::line`].
    Line(String),
    /// Emitted via [`crate::log::RunLog::conditioning`].
    Conditioning(String),
}

// Only the thread solving a buffered case defers its end lines. Progress still goes to the sink.
thread_local! {
    static CAPTURE: std::cell::RefCell<Option<Vec<BufferedLog>>> = const { std::cell::RefCell::new(None) };
}

impl RunLog {
    pub(crate) fn capture<T>(&self, run: impl FnOnce() -> T) -> (T, Vec<BufferedLog>) {
        if !self.is_on() {
            return (run(), Vec::new());
        }
        struct Restore(Option<Vec<BufferedLog>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CAPTURE.replace(self.0.take());
            }
        }
        let _restore = Restore(CAPTURE.replace(Some(Vec::new())));
        let result = run();
        (result, CAPTURE.take().unwrap())
    }

    fn write_or_capture(
        &self,
        text: impl FnOnce() -> String,
        kind: fn(String) -> BufferedLog,
        write: impl FnOnce(&mut Inner, String),
    ) {
        if !self.is_on() {
            return;
        }
        if CAPTURE.with_borrow(Option::is_some) {
            let entry = kind(text());
            CAPTURE.with_borrow_mut(|lines| lines.as_mut().unwrap().push(entry));
        } else {
            self.with(|inner| write(inner, text()));
        }
    }

    /// A log that writes to `sink`; its clock starts now.
    pub fn new(sink: Sink) -> RunLog {
        RunLog(Some(Arc::new(Mutex::new(Inner {
            sink,
            #[cfg(not(target_arch = "wasm32"))]
            start: std::time::Instant::now(),
            conditioning: Vec::new(),
            progress: false,
        }))))
    }

    /// The same log with its progress lines on ([`RunLog::progress`]); the clones made before share it.
    pub fn with_progress(self) -> RunLog {
        self.with(|inner| inner.progress = true);
        self
    }

    /// Whether lines go anywhere.
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }

    /// Whether progress lines go anywhere: what is worked out only for them is skipped otherwise.
    pub fn progress_on(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|inner| inner.lock().unwrap_or_else(|e| e.into_inner()).progress)
    }

    fn with(&self, f: impl FnOnce(&mut Inner)) {
        if let Some(inner) = &self.0 {
            // A sink that panicked on another thread leaves the lock poisoned: the log goes on.
            let mut inner = inner.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut inner);
        }
    }

    /// Writes a line as it is (made only when the log is on).
    pub fn line(&self, text: impl FnOnce() -> String) {
        self.write_or_capture(text, BufferedLog::Line, |inner, text| {
            (inner.sink)(&text);
        });
    }

    /// Writes a progress line as it is, only when the log was made with progress on (the line is made only
    /// then): one per step or substep of a case while it runs.
    pub fn progress(&self, text: impl FnOnce() -> String) {
        self.with(|inner| {
            if inner.progress {
                let text = text();
                (inner.sink)(&text);
            }
        });
    }

    /// Writes the line of something that has just ended: the time since the log began, then `text`.
    pub fn phase(&self, text: impl FnOnce() -> String) {
        self.write_or_capture(text, BufferedLog::Phase, |inner, text| {
            #[cfg(not(target_arch = "wasm32"))]
            let text = format!("[{:>9.2} s] {text}", inner.start.elapsed().as_secs_f64());
            (inner.sink)(&text);
        });
    }

    /// Keeps a line for the conditioning section, written at the end.
    pub(crate) fn conditioning(&self, text: impl FnOnce() -> String) {
        self.write_or_capture(text, BufferedLog::Conditioning, |inner, text| {
            inner.conditioning.push(text);
        });
    }

    /// Ends the log: the run's notes and warnings, the conditioning section, and how the run ended
    /// (`error`: why it gave no results).
    pub fn finish(&self, notes: &[String], error: Option<&str>) {
        self.with(|inner| {
            let mut write = |s: &str| (inner.sink)(s);
            let mut lines: Vec<String> = Vec::new();
            if !notes.is_empty() {
                lines.push(String::new());
                lines.push("Notes and warnings".into());
                lines.extend(notes.iter().map(|n| format!("  {n}")));
            }
            lines.push(String::new());
            lines.push("Conditioning".into());
            if inner.conditioning.is_empty() {
                lines.push("  nothing to report".into());
            } else {
                lines.extend(inner.conditioning.drain(..).map(|c| format!("  {c}")));
            }
            lines.push(String::new());
            #[cfg(not(target_arch = "wasm32"))]
            let took = format!(" after {:.2} s", inner.start.elapsed().as_secs_f64());
            #[cfg(target_arch = "wasm32")]
            let took = String::new();
            lines.push(match error {
                None => format!("Run finished{took}"),
                Some(e) => format!("Run stopped{took}: {e}"),
            });
            for l in &lines {
                write(l);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_streams_while_case_lines_wait_for_release() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let log = RunLog::new(Box::new(move |line| {
            sink.lock().unwrap().push(line.to_owned())
        }))
        .with_progress();
        let (_, lines) = log.capture(|| {
            log.phase(|| "summary".into());
            log.progress(|| "substep".into());
            log.conditioning(|| "pivots".into());
            log.line(|| "memory".into());
            assert_eq!(*seen.lock().unwrap(), ["substep"]);
        });
        assert_eq!(
            lines,
            [
                BufferedLog::Phase("summary".into()),
                BufferedLog::Conditioning("pivots".into()),
                BufferedLog::Line("memory".into()),
            ]
        );
        log.line(|| "released".into());
        assert_eq!(*seen.lock().unwrap(), ["substep", "released"]);
    }
}
