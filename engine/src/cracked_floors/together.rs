use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Condvar, Mutex};

use osab_solver::model::cracking::{CrackedCase, Cracking};
use osab_solver::model::LoadCase;
use osab_solver::results::{CaseResults, CrackedBeam, CrackedFactors};
use osab_solver::{Error, Id, Model, Results, RunOptions};

use super::case::{one_case, solve_case, Solved};
use super::elements::Element;

static SIDE_BY_SIDE: AtomicUsize = AtomicUsize::new(0);

/// A solved cracked case's final stiffness state, kept for its dependents.
pub(super) struct CrackedEnd {
    pub factors: Vec<[f64; 2]>,
    pub below_one: usize,
    pub total: usize,
    pub converged: bool,
}

/// Gives how many cracked cases are solved side by side (`None`: as many as the memory allows). Results do
/// not depend on it.
pub fn set_side_by_side(cases: Option<usize>) {
    SIDE_BY_SIDE.store(cases.unwrap_or(0), Ordering::Relaxed);
}

/// How many cracked cases to solve side by side, and the free memory each plans with (`None`: the whole,
/// one at a time). Each case is its own analyses (its own stiffness and factorization; one case's one-thread
/// phases leave cores to the others): as many as fit in what may be used of the free memory with all threads
/// each (the estimate errs on the large side: each gets its share of the threads), at most one per thread and
/// one per case. Unknown free memory, one thread, or one case that would not fit with all threads: one at a
/// time, as planned by the analysis itself.
fn side_by_side(
    options: &RunOptions,
    model: &Model,
    cases: &[&LoadCase],
    elems: &[Element],
) -> (usize, Option<u64>) {
    let threads = options.resources.threads();
    let given = match options.cracked_side_by_side {
        osab_solver::Setting::Live => SIDE_BY_SIDE.load(Ordering::Relaxed),
        osab_solver::Setting::Value(n) => n,
    };
    if cases.len() < 2 || threads < 2 || given == 1 {
        return (1, None);
    }
    let Some(free) = options.resources.available() else {
        return (if given > 0 { given.min(cases.len()) } else { 1 }, None);
    };
    let ones = vec![[1.0, 1.0]; elems.len()];
    let Ok(e) = osab_solver::estimate_with(&one_case(model, cases[0], elems, &ones), options)
    else {
        return (1, None);
    };
    if e.plan != e.fastest && given == 0 {
        return (1, None);
    }
    let each = e.need.total_with(&options.memory, options.resources).max(1);
    let n = if given > 0 {
        given
    } else {
        (osab_solver::memory::usable(free) / each) as usize
    }
    .min(cases.len())
    .min(threads)
    .max(1);
    if n == 1 {
        return (1, None);
    }
    let share = osab_solver::memory::usable(free) / n as u64;
    (n, Some(osab_solver::memory::free_for_usable(share)))
}

/// A cracked case's options: its own, with convergence by story or strict and once cracked stays cracked
/// from the cracking settings. Strict wins over by story.
fn options_of(case: &LoadCase, settings: &Cracking) -> CrackedCase {
    let mut opts = case.cracked.unwrap_or_default();
    opts.by_story |= settings.by_story;
    opts.strict |= settings.strict;
    opts.stay_cracked |= settings.stay_cracked;
    if opts.strict {
        opts.by_story = false;
    }
    opts
}

/// Solves the cases on `n` threads, each case planning with `share` of free memory and using its share of
/// the solver's threads, and hands each one's
/// result to `done` in the cases' order (a case is started only while it is fewer than `n` places ahead of
/// the next to hand on, so that few finished results wait). Stops starting cases at the first error handed on.
#[allow(clippy::too_many_arguments)]
fn solve_together(
    options: &RunOptions,
    model: &Model,
    cases: &[&LoadCase],
    opts: &[CrackedCase],
    elems: &[Element],
    n: usize,
    share: Option<u64>,
    done: &mut dyn FnMut(usize, Solved) -> Result<(), Error>,
) -> Result<(), Error> {
    struct Window {
        next: usize,
        handed: usize,
        stop: bool,
    }
    let window = Mutex::new(Window {
        next: 0,
        handed: 0,
        stop: false,
    });
    let wake = Condvar::new();
    let lock = || window.lock().unwrap_or_else(|e| e.into_inner());
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel::<(usize, Result<Solved, Error>)>();
        // Each case gets its share of the threads: all of them each oversubscribes the cores (a little
        // slower, with more CPU time).
        let each = options.resources.threads().div_ceil(n);
        for _ in 0..n {
            let tx = tx.clone();
            let (window, wake) = (&window, &wake);
            s.spawn(move || {
                let worker = options.inner(
                    Some(osab_solver::Share {
                        threads: each,
                        free: share,
                    }),
                    None,
                );
                worker.with_limits(|| loop {
                    let i = {
                        let mut w = window.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if w.stop || w.next >= cases.len() {
                                return;
                            }
                            if w.next < w.handed + n {
                                break;
                            }
                            w = wake.wait(w).unwrap_or_else(|e| e.into_inner());
                        }
                        w.next += 1;
                        w.next - 1
                    };
                    let r = solve_case(&worker, model, cases[i], &opts[i], elems);
                    if tx.send((i, r)).is_err() {
                        return;
                    }
                });
            });
        }
        drop(tx);
        let mut waiting: BTreeMap<usize, Result<Solved, Error>> = BTreeMap::new();
        let mut next = 0;
        let mut outcome = Ok(());
        'all: for (i, r) in rx.iter() {
            waiting.insert(i, r);
            while let Some(r) = waiting.remove(&next) {
                let handed = r.and_then(|solved| done(next, solved));
                next += 1;
                lock().handed = next;
                wake.notify_all();
                if let Err(e) = handed {
                    outcome = Err(e);
                    break 'all;
                }
            }
        }
        lock().stop = true;
        wake.notify_all();
        outcome
    })
}

/// Solves each cracked case and hands its results on (in the cases' order, also when several are solved
/// side by side).
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_all(
    options: &RunOptions,
    model: &Model,
    cases: &[&LoadCase],
    elems: &[Element],
    settings: &Cracking,
    needed: &HashSet<Id>,
    kept: &mut HashMap<Id, CaseResults>,
    ends: &mut HashMap<Id, CrackedEnd>,
    results: &mut Results,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    let opts: Vec<CrackedCase> = cases.iter().map(|c| options_of(c, settings)).collect();
    let (n, share) = side_by_side(options, model, cases, elems);
    if n > 1 {
        results.notes.push(format!(
            "Cracked cases: {n} solved side by side{}",
            share.map_or(String::new(), |s| format!(
                " (memory: each planned with {:.1} GB free)",
                s as f64 / (1u64 << 30) as f64
            ))
        ));
        return solve_together(
            options,
            model,
            cases,
            &opts,
            elems,
            n,
            share,
            &mut |i, solved| {
                hand_on(
                    &options.log,
                    model,
                    cases[i],
                    &opts[i],
                    elems,
                    solved,
                    needed,
                    kept,
                    ends,
                    results,
                    out,
                )
            },
        );
    }
    for (case, opts) in cases.iter().zip(&opts) {
        let solved = solve_case(options, model, case, opts, elems)?;
        hand_on(
            &options.log,
            model,
            case,
            opts,
            elems,
            solved,
            needed,
            kept,
            ends,
            results,
            out,
        )?;
    }
    Ok(())
}

/// A solved cracked case: its factors and its note, kept for the combinations that use it, handed on.
#[allow(clippy::too_many_arguments)]
fn hand_on(
    log: &osab_solver::log::RunLog,
    model: &Model,
    case: &LoadCase,
    opts: &CrackedCase,
    elems: &[Element],
    solved: Solved,
    needed: &HashSet<Id>,
    kept: &mut HashMap<Id, CaseResults>,
    ends: &mut HashMap<Id, CrackedEnd>,
    results: &mut Results,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    {
        let (mut r, factors, n, converged, stories, moving) = solved;
        let below_one = factors.iter().filter(|f| f[0] < 1.0 || f[1] < 1.0).count();
        for (e, f) in elems.iter().zip(&factors) {
            match e {
                Element::Floor { .. } => r.cracked.push(CrackedFactors {
                    element: e.id(model).clone(),
                    m11: f[0],
                    m22: f[1],
                }),
                Element::Beam { .. } => r.cracked_beams.push(CrackedBeam {
                    element: e.id(model).clone(),
                    i33: f[0],
                }),
            }
        }
        let by_story = if opts.strict {
            " (strict: no floor or beam element's factor changing by the tolerance or more, and no joint's \
             vertical displacement changing by more than the tolerance of the largest)"
                .to_string()
        } else if stories.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = stories
                .iter()
                .map(|(name, k)| match k {
                    Some(k) => format!("{name} {k}"),
                    None => format!("{name} not settled"),
                })
                .collect();
            format!(
                " (by story, analyses until each settled: {})",
                list.join(", ")
            )
        };
        let by_story = if opts.stay_cracked {
            format!("{by_story}; once cracked, stays cracked")
        } else {
            by_story
        };
        // A case that did not converge: the floor and beam elements still changing.
        let moving = moving.map_or(String::new(), |(count, largest, element)| {
            format!("; {count} elements still changing by the tolerance or more (the largest change {largest:.3}, element {element})")
        });
        log.phase(|| format!("case {} (cracked static): {n} analyses", case.id));
        results.notes.push(if converged {
            format!(
                "Cracked case {}: converged after {n} analyses{by_story}",
                case.id
            )
        } else {
            format!(
                "Warning: cracked case {} did not converge in {n} analyses (tolerance {}): its results are \
                 those of the last analysis{by_story}{moving}",
                case.id, opts.tolerance
            )
        });
        ends.insert(
            case.id.clone(),
            CrackedEnd {
                factors,
                below_one,
                total: elems.len(),
                converged,
            },
        );
        if needed.contains(&case.id) {
            kept.insert(case.id.clone(), r.clone());
        }
        out(r)?;
    }
    Ok(())
}
