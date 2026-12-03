use osab_solver::later::{Kind, RunState};
use osab_solver::results::CaseResults;
use osab_solver::Model;

use super::{make, Stored};
use crate::Session;

type Job = (
    osab_solver::Id,
    Kind,
    Vec<f64>,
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
                    for (id, kind, u, reply) in rx.iter() {
                        let _ =
                            reply.send(session.derive(&id, kind, &u).map_err(|e| e.to_string()));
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
