//! Threads for the heavy parts of the analysis, as an option (`osab solve --threads N`): one thread
//! unless set, and always one in the browser build. The results do not depend on the number of threads:
//! the work is split so that every sum still runs in the same order.

use std::sync::atomic::{AtomicUsize, Ordering};

static THREADS: AtomicUsize = AtomicUsize::new(1);

/// Sets the number of threads for the analyses that follow (0: one per core).
pub fn set_threads(n: usize) {
    let n = if n == 0 {
        std::thread::available_parallelism().map_or(1, |n| n.get())
    } else {
        n
    };
    THREADS.store(n, Ordering::Relaxed);
}

/// The number of threads to use (1 in the browser build), within this thread's share when several
/// analyses run side by side.
pub fn threads() -> usize {
    if cfg!(target_arch = "wasm32") {
        1
    } else {
        let all = THREADS.load(Ordering::Relaxed).max(1);
        match SHARE.with(|s| s.get()) {
            0 => all,
            share => all.min(share),
        }
    }
}

thread_local! {
    /// The most threads the analyses on this thread may use (0: all): its share when several analyses run
    /// side by side.
    static SHARE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Analyses on this thread use at most `n` threads until the guard is dropped.
pub(crate) fn share_threads(n: usize) -> ThreadShare {
    ThreadShare(SHARE.with(|s| s.replace(n)))
}

/// Puts the earlier share back when dropped.
pub(crate) struct ThreadShare(usize);

impl Drop for ThreadShare {
    fn drop(&mut self) {
        SHARE.with(|s| s.set(self.0));
    }
}

thread_local! {
    /// The most threads the factorizations of the analysis on this thread may use (0: no limit), set
    /// by the memory plan (`crate::memory::plan`).
    static FACTOR_CAP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Limits the factorizations on this thread to `n` threads until the guard is dropped.
pub(crate) fn cap_factor_threads(n: usize) -> FactorCap {
    FactorCap(FACTOR_CAP.with(|c| c.replace(n)))
}

/// Puts the earlier limit back when dropped.
pub(crate) struct FactorCap(usize);

impl Drop for FactorCap {
    fn drop(&mut self) {
        FACTOR_CAP.with(|c| c.set(self.0));
    }
}

/// The number of threads a factorization uses: [`threads`], within the memory plan's limit.
pub(crate) fn factor_threads() -> usize {
    match FACTOR_CAP.with(|c| c.get()) {
        0 => threads(),
        cap => threads().min(cap),
    }
}

/// Rows a thread should have at least: starting one costs about as much as working on a few thousand
/// rows of a block of vectors.
pub const MIN_ROWS: usize = 2048;

/// Runs `work(first, piece)` on `data` cut into pieces of whole rows of `width` values, on up to
/// [`threads`] threads (`first`: the piece's first row). Nothing to do when `width` is 0.
pub fn rows<T: Send>(data: &mut [T], width: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    if width == 0 || data.is_empty() {
        return;
    }
    let n = data.len() / width;
    let t = threads().min(n / MIN_ROWS).max(1);
    if t == 1 {
        return work(0, data);
    }
    let per = n.div_ceil(t);
    std::thread::scope(|s| {
        for (k, piece) in data.chunks_mut(per * width).enumerate() {
            let work = &work;
            s.spawn(move || work(k * per, piece));
        }
    });
}

/// Items a thread should have at least for [`map`]: below that, starting it costs more than it saves.
pub const MIN_ITEMS: usize = 256;

/// `f` of every item, on up to [`threads`] threads, in the items' order. Each result is worked out on its
/// own, so it is the same whatever the number of threads.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let t = threads().min(items.len() / MIN_ITEMS).max(1);
    if t == 1 {
        return items.iter().map(f).collect();
    }
    let per = items.len().div_ceil(t);
    std::thread::scope(|s| {
        let parts: Vec<_> = items
            .chunks(per)
            .map(|piece| {
                let f = &f;
                s.spawn(move || piece.iter().map(f).collect::<Vec<R>>())
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().expect("a worker thread"))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_keeps_the_order() {
        set_threads(4);
        let items: Vec<usize> = (0..10_000).collect();
        assert_eq!(
            map(&items, |x| x * 3),
            items.iter().map(|x| x * 3).collect::<Vec<_>>()
        );
        set_threads(1);
    }

    #[test]
    fn rows_cover_every_row_once() {
        // On one thread here (the setting is global); the pieces are checked through `first`.
        let (n, w) = (3 * MIN_ROWS + 5, 3);
        let mut data = vec![0usize; n * w];
        rows(&mut data, w, |first, piece| {
            for (i, row) in piece.chunks_exact_mut(w).enumerate() {
                row.iter_mut().for_each(|v| *v += first + i + 1);
            }
        });
        assert!(data
            .chunks_exact(w)
            .enumerate()
            .all(|(i, r)| r.iter().all(|&v| v == i + 1)));
    }
}
