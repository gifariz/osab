//! One unindexed history per worker. Only the releasing thread touches the flat files.
use super::{HistoryColumn, RunWriter, StepRow, StepWriter};
use osab_solver::results::{CaseResults, Step, StepRecord};

impl From<StepRecord> for StepRow {
    fn from(r: StepRecord) -> Self {
        Self {
            number: r.number,
            flags: r.flags,
            level: r.level,
            time: r.time,
            stage: r.stage,
            substep: r.substep,
        }
    }
}

pub struct HistoryStream {
    pub(super) writer: Option<StepWriter>,
    pub(super) id: String,
    pub(super) components: bool,
    pub(super) schedule: Option<super::restart::Schedule>,
}

impl HistoryStream {
    /// One output sample. A snapshot known now goes straight into the record files.
    pub fn sample(
        &mut self,
        row: StepRecord,
        values: &[f64],
        snapshot: Option<&CaseResults>,
    ) -> Result<(), String> {
        if let Some(s) = snapshot {
            if s.id.0 != self.id || s.step != Some(Step::Number(row.number as usize)) {
                return Err(format!(
                    "history {}: wrong snapshot at step {}",
                    self.id, row.number
                ));
            }
            self.components |= !s.components.is_empty();
        }
        self.writer
            .as_mut()
            .expect("open")
            .step(row.into(), values, snapshot)
    }

    /// When peaks are requested, stream all rows with clear flags and keep just
    /// the requested snapshots. Mark the winners and append in sample order.
    pub fn snapshots(
        &mut self,
        snapshots: &std::collections::BTreeMap<usize, CaseResults>,
    ) -> Result<(), String> {
        let w = self.writer.as_mut().expect("open");
        for (&k, s) in snapshots {
            if s.id.0 != self.id || s.step != Some(Step::Number(k)) {
                return Err(format!("history {}: wrong snapshot at step {k}", self.id));
            }
            w.mark_snapshot(k)?;
            w.snapshot(s)?;
            self.components |= !s.components.is_empty();
        }
        Ok(())
    }
}

impl Drop for HistoryStream {
    fn drop(&mut self) {
        // A solver error before the head used to leave no case folder or index entry.
        if super::restart::has_point(self) {
            return;
        }
        if let Some(w) = self.writer.take() {
            let dir = w.dir.clone();
            drop(w);
            let _ = std::fs::remove_dir_all(&dir);
            if let Some(parent) = dir.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
}

impl RunWriter {
    /// Reserve in release order before dispatch. Each returned writer is independent.
    pub fn history_stream(
        &mut self,
        id: &str,
        columns: &[HistoryColumn],
    ) -> Result<HistoryStream, String> {
        let writer = self.steps(super::Coordinate::Time, columns, &[])?;
        Ok(HistoryStream {
            writer: Some(writer),
            id: id.to_owned(),
            components: false,
            schedule: None,
        })
    }
}

type RestartNotice = Box<dyn Fn(&str) + Send + Sync>;
type BoundsCallback = Box<dyn Fn(&CaseResults) + Send + Sync>;

/// Shared adapter around [`RunWriter`] implementing [`osab_solver::HistorySink`]: direct histories
/// stream rows and snapshots into their reserved `cases/<n>/` folders while running, write restart
/// points on schedule or Stop, and publish their bounds through `finish_history` in release order;
/// all other cases go through [`FolderSink::case`].
pub struct FolderSink {
    writer: std::sync::Mutex<Writer>,
    options: osab_solver::RunOptions,
    on_bounds: Option<BoundsCallback>,
    restart_notice: Option<RestartNotice>,
}

/// The results folder of a [`FolderSink`].
enum Writer {
    /// Nothing written yet: the folder is as the run found it.
    Waiting(Box<Waiting>),
    Open(Box<RunWriter>),
    Finished,
}

struct Waiting {
    dir: std::path::PathBuf,
    model: osab_solver::Model,
    resume: bool,
}

impl Writer {
    /// The writer, its folder begun now when nothing was written yet.
    fn begun(&mut self) -> Result<&mut RunWriter, String> {
        if let Writer::Waiting(w) = self {
            let writer = if w.resume {
                RunWriter::resume(&w.dir, &w.model)
            } else {
                RunWriter::create(&w.dir, &w.model)
            };
            *self = Writer::Open(Box::new(writer?));
        }
        match self {
            Writer::Open(w) => Ok(w),
            _ => Err("results writer already finished".into()),
        }
    }
}

struct StreamCaseSink {
    stream: HistoryStream,
    options: osab_solver::RunOptions,
}

impl FolderSink {
    pub fn new(writer: RunWriter) -> Self {
        Self::with(Writer::Open(Box::new(writer)))
    }

    /// For a run of `model` into the folder `dir`: what is there now stays until the run writes its first result, so a
    /// run that is refused before that leaves it as it was. With `resume` the run goes on from the restart points
    /// there. An error at once when the folder is not one a run may replace, or a file in it cannot be removed now.
    pub fn waiting(
        dir: &std::path::Path,
        model: &osab_solver::Model,
        resume: bool,
    ) -> Result<Self, String> {
        super::settle(dir);
        RunWriter::may_begin(dir)?;
        Ok(Self::with(Writer::Waiting(Box::new(Waiting {
            dir: dir.to_path_buf(),
            model: model.clone(),
            resume,
        }))))
    }

    fn with(writer: Writer) -> Self {
        Self {
            writer: std::sync::Mutex::new(writer),
            options: osab_solver::RunOptions::default(),
            on_bounds: None,
            restart_notice: None,
        }
    }

    /// Configures restart interval and Stop flag for streamed direct histories.
    pub fn with_options(mut self, options: &osab_solver::RunOptions) -> Self {
        let mut copy = options.clone();
        copy.history_sink = None;
        self.options = copy;
        self
    }

    /// Also show a restart refusal to the caller when it is logged.
    pub fn with_restart_notice(mut self, f: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.restart_notice = Some(Box::new(f));
        self
    }

    /// Optional callback invoked on the releasing thread after a streamed direct history's bounds
    /// are published (receives its `Max` results).
    pub fn with_on_bounds(mut self, f: impl Fn(&CaseResults) + Send + Sync + 'static) -> Self {
        self.on_bounds = Some(Box::new(f));
        self
    }

    /// Writes a non-streamed case (load case, modal history, combination) to the underlying writer.
    pub fn case(&self, c: &CaseResults) -> Result<(), String> {
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        guard.begun()?.case(c)
    }

    /// Finalizes the results folder after the solver run completes.
    pub fn finish(
        &self,
        model: &osab_solver::Model,
        rest: osab_solver::Results,
    ) -> Result<(), String> {
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        guard.begun()?;
        match std::mem::replace(&mut *guard, Writer::Finished) {
            Writer::Open(w) => w.finish(model, rest),
            _ => unreachable!("begun"),
        }
    }
}

impl osab_solver::EndPointStore for FolderSink {
    fn load(&self, id: &str) -> Option<osab_solver::HistoryRestart> {
        // A folder not begun has none: the end points kept in it are of this run.
        let guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        match &*guard {
            Writer::Open(w) => w.load_end(id),
            _ => None,
        }
    }

    fn save(&self, id: &str, point: osab_solver::HistoryRestart) -> Result<(), osab_solver::Error> {
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let w = guard.begun().map_err(osab_solver::Error::Write)?;
        w.save_end(id, point).map_err(osab_solver::Error::Write)
    }
}

impl osab_solver::HistorySink for FolderSink {
    fn end_points(&self) -> Option<osab_solver::EndPoints<'_>> {
        Some(osab_solver::EndPoints {
            store: self,
            hinges: None,
        })
    }

    fn begin(
        &self,
        id: &str,
        columns: &[HistoryColumn],
    ) -> Result<
        (
            Box<dyn osab_solver::HistoryCaseSink>,
            Option<osab_solver::HistoryRestart>,
        ),
        osab_solver::Error,
    > {
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let w = guard.begun().map_err(osab_solver::Error::Write)?;
        let (stream, restart) = w
            .restartable_history(id, columns)
            .map_err(osab_solver::Error::Write)?;
        drop(guard);
        if stream.schedule.as_ref().is_some_and(|s| s.refused_build) {
            let line = format!("History case {id}: its restart point was written by another program file or version of OSAB. It starts again from zero.");
            self.options.log.line(|| line.clone());
            if let Some(show) = &self.restart_notice {
                show(&line);
            }
        }
        Ok((
            Box::new(StreamCaseSink {
                stream,
                options: self.options.clone(),
            }),
            restart.map(Into::into),
        ))
    }

    fn finish(
        &self,
        stream: Box<dyn osab_solver::HistoryCaseSink>,
        max: CaseResults,
        min: CaseResults,
    ) -> Result<(), osab_solver::Error> {
        let _write_time = osab_solver::timing::Span::new("writing: results folder");
        let sink = stream
            .into_any()
            .downcast::<StreamCaseSink>()
            .map_err(|_| osab_solver::Error::Invalid("unexpected history stream handle".into()))?;
        let mut guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let w = guard.begun().map_err(osab_solver::Error::Write)?;
        w.finish_history(sink.stream, &max, &min)
            .map_err(osab_solver::Error::Write)?;
        if let Some(cb) = &self.on_bounds {
            cb(&max);
        }
        Ok(())
    }
}

impl osab_solver::HistoryCaseSink for StreamCaseSink {
    fn sample(
        &mut self,
        row: StepRecord,
        values: &[f64],
        snapshot: Option<CaseResults>,
    ) -> Result<(), osab_solver::Error> {
        self.stream
            .sample(row, values, snapshot.as_ref())
            .map_err(osab_solver::Error::Write)
    }

    fn snapshots(
        &mut self,
        snapshots: std::collections::BTreeMap<usize, CaseResults>,
    ) -> Result<(), osab_solver::Error> {
        self.stream
            .snapshots(&snapshots)
            .map_err(osab_solver::Error::Write)
    }

    fn checkpoint(
        &mut self,
        build: &mut dyn FnMut() -> osab_solver::HistoryRestart,
    ) -> Result<bool, osab_solver::Error> {
        self.stream
            .checkpoint(&self.options, || build().into())
            .map_err(osab_solver::Error::Write)
    }

    fn saved_rows(&self) -> usize {
        self.stream.saved_rows()
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
pub(super) mod tests;
