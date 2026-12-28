use osab_solver::later::{Kind, RunState};
use osab_solver::results::CaseResults;
use osab_solver::Model;

use super::{make, Stored};
use crate::Session;

type Job = (
    osab_solver::Id,
    Kind,
    Vec<f64>,
    Option<f64>,
    std::sync::mpsc::Sender<Result<CaseResults, String>>,
);

/// A results context kept for many requests (a `Session` on a thread of its own): the mesh step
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
                let made = Session::with(&model, pdelta.as_ref(), &mut |session| {
                    for (id, kind, u, level, reply) in rx.iter() {
                        let made = match level {
                            None => session.derive(&id, kind, &u),
                            Some(level) => session.derive_at(&id, kind, &u, level),
                        };
                        let _ = reply.send(made.map_err(|e| e.to_string()));
                    }
                    Ok(())
                });
                // The set-up failed: every request gets its message.
                if let Err(e) = made {
                    for (_, _, _, _, reply) in rx.iter() {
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
        self.request(id, kind, u, None)
    }

    /// A kind of a saved step of a case with steps from its displacements at its `level`
    ///.
    pub fn derive_at(
        &self,
        id: &str,
        kind: Kind,
        u: Vec<f64>,
        level: f64,
    ) -> Result<CaseResults, String> {
        self.request(id, kind, u, Some(level))
    }

    fn request(
        &self,
        id: &str,
        kind: Kind,
        u: Vec<f64>,
        level: Option<f64>,
    ) -> Result<CaseResults, String> {
        let (reply, answer) = std::sync::mpsc::channel();
        self.jobs
            .as_ref()
            .expect("running")
            .send((osab_solver::Id(id.to_string()), kind, u, level, reply))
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

/// A kind of snapshot `k` of the case with steps whose maximum or minimum is entry `case` of `stored`: the
/// stored block when the run made that kind, else worked out by `worker` from the snapshot's displacements at
/// its step's level (not written into the folder). As the folder's blocks give it.
pub fn snapshot_kind(
    stored: &Stored,
    worker: &Worker,
    case: usize,
    k: usize,
    kind: Kind,
) -> Result<serde_json::Value, String> {
    if let Some(v) = stored.snapshot_block(case, k, kind)? {
        return Ok(v);
    }
    let row = stored
        .steps(case)?
        .into_iter()
        .filter(|r| r.snapshot())
        .nth(k)
        .ok_or_else(|| format!("case {}: no snapshot {}", stored.cases()[case].id, k + 1))?;
    let id = stored.cases()[case].run_id().0;
    // A load level (a pushover's step) or a time (a history case's sample).
    let at = match stored.cases()[case].steps.as_ref().map(|s| s.coordinate) {
        Some(super::Coordinate::Time) => row.time,
        _ => row.level,
    };
    let c = worker.derive_at(&id, kind, stored.snapshot(case, k)?, at)?;
    Ok(super::format::fields(&c, kind))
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
            .all(|&k| stored.cases()[k].from_displacements() && !stored.cases()[k].made_by_run())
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
