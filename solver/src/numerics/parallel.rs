//! Threads for the heavy parts of the analysis, as an option (`osab solve --threads N`): one thread
//! unless set, and always one in the browser build. The results do not depend on the number of threads:
//! the work is split so that every sum still runs in the same order.

use crate::numerics::resources::Resources;
use std::sync::atomic::{AtomicUsize, Ordering};

static THREADS: AtomicUsize = AtomicUsize::new(1);

/// Sets the number of threads for the analyses that follow (0: one per core).
pub fn set_threads(n: usize) {
    THREADS.store(thread_count(n), Ordering::Relaxed);
}

pub fn thread_count(n: usize) -> usize {
    if n == 0 {
        std::thread::available_parallelism().map_or(1, |n| n.get())
    } else {
        n
    }
}

/// The number of threads to use (1 in the browser build), within this thread's share when several
/// analyses run side by side.
pub fn threads() -> usize {
    Resources::default().threads()
}

impl Resources {
    pub fn threads(&self) -> usize {
        if cfg!(target_arch = "wasm32") {
            1
        } else {
            let all = thread_count(self.threads.or_else(|| THREADS.load(Ordering::Relaxed))).max(1);
            match self.share() {
                Some(share) if share.threads != 0 => all.min(share.threads),
                _ => all,
            }
        }
    }
}

impl Resources {
    pub(crate) fn factor_threads(&self) -> usize {
        match self.factor_cap() {
            0 => self.threads(),
            cap => self.threads().min(cap),
        }
    }
}

/// Rows a thread should have at least: starting one costs about as much as working on a few thousand
/// rows of a block of vectors.
pub const MIN_ROWS: usize = 2048;

/// Runs `work(first, piece)` on `data` cut into pieces of whole rows of `width` values, on up to
/// [`threads`] threads (`first`: the piece's first row). Nothing to do when `width` is 0.
pub fn rows<T: Send>(data: &mut [T], width: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    Resources::default().rows(data, width, work)
}

impl Resources {
    pub(crate) fn rows<T: Send>(
        &self,
        data: &mut [T],
        width: usize,
        work: impl Fn(usize, &mut [T]) + Sync,
    ) {
        if width == 0 || data.is_empty() {
            return;
        }
        let n = data.len() / width;
        let t = self.threads().min(n / MIN_ROWS).max(1);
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
}

/// Items a thread should have at least for [`map`]: below that, starting it costs more than it saves.
pub const MIN_ITEMS: usize = 256;

static MIN_ITEMS_GIVEN: AtomicUsize = AtomicUsize::new(0);

/// For tests: the items a thread has at least in [`map`] and [`Resources::map_pieces`] (0: their own
/// minimum), so that a small model is split over several threads too. It changes only how the work is cut,
/// never a result.
#[doc(hidden)]
pub fn set_min_items(n: usize) {
    MIN_ITEMS_GIVEN.store(n, Ordering::Relaxed);
}

impl Resources {
    /// The threads `n` items are split over when a thread should have at least `min` of them.
    fn threads_for(&self, n: usize, min: usize) -> usize {
        let min = match MIN_ITEMS_GIVEN.load(Ordering::Relaxed) {
            0 => min,
            given => given,
        };
        self.threads().min(n / min.max(1)).max(1)
    }

    /// `f(first, a, b)` of `a` and `b` (as long as each other) cut into the same consecutive pieces of at least
    /// `min` items, each pair of pieces on its own thread (`first`: the pieces' first item); the results in the
    /// pieces' order. All of them on this thread when they are too short for two pieces.
    pub(crate) fn map_pieces<A: Send, B: Send, R: Send>(
        &self,
        a: &mut [A],
        b: &mut [B],
        min: usize,
        f: impl Fn(usize, &mut [A], &mut [B]) -> R + Sync,
    ) -> Vec<R> {
        assert_eq!(a.len(), b.len(), "pieces of the same items");
        let t = self.threads_for(a.len(), min);
        if t == 1 {
            return vec![f(0, a, b)];
        }
        let per = a.len().div_ceil(t);
        std::thread::scope(|s| {
            let parts: Vec<_> = a
                .chunks_mut(per)
                .zip(b.chunks_mut(per))
                .enumerate()
                .map(|(k, (a, b))| {
                    let f = &f;
                    s.spawn(move || f(k * per, a, b))
                })
                .collect();
            parts
                .into_iter()
                .map(|p| p.join().expect("a worker thread"))
                .collect()
        })
    }
}

/// Elements a case's recovery works on at a time ([`Resources::map_blocks`]): what is made of a block on the
/// threads is summed and dropped before the next, so its memory does not grow with the model.
pub const BLOCK: usize = 16_384;

/// `f` of every item, on up to [`threads`] threads, in the items' order. Each result is worked out on its
/// own, so it is the same whatever the number of threads.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    Resources::default().map(items, f)
}

impl Resources {
    /// The threads [`Resources::map`] splits `n` items over.
    fn map_threads(&self, n: usize) -> usize {
        self.threads_for(n, MIN_ITEMS)
    }

    pub(crate) fn map<T: Sync, R: Send>(&self, items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
        self.map_indexed(items, |_, item| f(item))
    }

    /// Like `map`, with the original index for reading companion slices.
    pub(crate) fn map_indexed<T: Sync, R: Send>(
        &self,
        items: &[T],
        f: impl Fn(usize, &T) -> R + Sync,
    ) -> Vec<R> {
        let piece_results = |first: usize, piece: &[T]| {
            piece
                .iter()
                .enumerate()
                .map(|(i, item)| f(first + i, item))
                .collect::<Vec<_>>()
        };
        let t = self.map_threads(items.len());
        if t == 1 {
            return piece_results(0, items);
        }
        let per = items.len().div_ceil(t);
        std::thread::scope(|s| {
            let parts: Vec<_> = items
                .chunks(per)
                .enumerate()
                .map(|(k, piece)| {
                    let work = &piece_results;
                    s.spawn(move || work(k * per, piece))
                })
                .collect();
            parts
                .into_iter()
                .flat_map(|p| p.join().expect("a worker thread"))
                .collect()
        })
    }

    /// `f` of every item, taken by value, on up to [`Resources::threads`] threads, in the items' order. Each
    /// result is worked out on its own, so it is the same whatever the number of threads.
    pub fn map_owned<T: Send, R: Send>(&self, items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
        let t = self.map_threads(items.len());
        if t == 1 {
            return items.into_iter().map(f).collect();
        }
        let per = items.len().div_ceil(t);
        let mut rest = items.into_iter();
        let pieces: Vec<Vec<T>> = (0..t).map(|_| rest.by_ref().take(per).collect()).collect();
        std::thread::scope(|s| {
            let parts: Vec<_> = pieces
                .into_iter()
                .map(|piece| {
                    let f = &f;
                    s.spawn(move || piece.into_iter().map(f).collect::<Vec<R>>())
                })
                .collect();
            parts
                .into_iter()
                .flat_map(|p| p.join().expect("a worker thread"))
                .collect()
        })
    }

    /// `f` of every item, on the threads a block of `block` items at a time ([`Resources::map_blocks`]), in the
    /// items' order: what is in flight besides the list made is one block's results.
    pub(crate) fn map_in_blocks<T: Sync, R: Send>(
        &self,
        items: &[T],
        block: usize,
        f: impl Fn(&T) -> R + Sync,
    ) -> Vec<R> {
        let mut out = Vec::with_capacity(items.len());
        self.map_blocks(items, block, f, |r| out.push(r));
        out
    }

    /// `f` of every item on the threads, a block of `block` items at a time ([`Resources::map`]), each result
    /// handed to `take` on this thread in the items' order. What `take` sums is summed in the items' order
    /// whatever the threads; a block's results are dropped before the next block is made. A block worked on
    /// one thread hands each result on as soon as it is made (nothing is collected).
    pub(crate) fn map_blocks<T: Sync, R: Send>(
        &self,
        items: &[T],
        block: usize,
        f: impl Fn(&T) -> R + Sync,
        mut take: impl FnMut(R),
    ) {
        for piece in items.chunks(block.max(1)) {
            if self.map_threads(piece.len()) == 1 {
                piece.iter().for_each(|x| take(f(x)));
            } else {
                self.map(piece, &f).into_iter().for_each(&mut take);
            }
        }
    }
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
    fn indexed_map_keeps_global_indices_on_four_threads() {
        let resources = Resources {
            threads: crate::Setting::Value(4),
            ..Resources::default()
        };
        let items: Vec<_> = (0..4 * MIN_ITEMS + 1).collect();
        let ids = resources.map_indexed(&items, |i, &item| {
            assert_eq!(i, item);
            std::thread::current().id()
        });
        let distinct: std::collections::HashSet<_> = ids.into_iter().collect();
        assert_eq!(distinct.len(), resources.threads());
    }

    #[test]
    fn blocks_hand_on_every_item_once_in_order() {
        let items: Vec<usize> = (0..1_000).collect();
        for threads in [1, 2, 3, 8, 16] {
            let resources = Resources {
                threads: crate::Setting::Value(threads),
                ..Resources::default()
            };
            for block in [1, 7, 64, 1_000, 5_000] {
                let mut seen = Vec::new();
                resources.map_blocks(&items, block, |x| x * 3, |y| seen.push(y));
                assert_eq!(seen, items.iter().map(|x| x * 3).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn owned_items_keep_their_order() {
        let items: Vec<usize> = (0..1_000).collect();
        set_min_items(1);
        for threads in [1, 2, 3, 8, 16] {
            let resources = Resources {
                threads: crate::Setting::Value(threads),
                ..Resources::default()
            };
            let got = resources.map_owned(items.iter().map(|&x| vec![x]).collect(), |v| v[0] * 3);
            assert_eq!(got, items.iter().map(|x| x * 3).collect::<Vec<_>>());
        }
        set_min_items(0);
    }

    #[test]
    fn pieces_cover_every_item_once_in_order() {
        for threads in [1, 2, 3, 8, 16] {
            let resources = Resources {
                threads: crate::Setting::Value(threads),
                ..Resources::default()
            };
            for (n, min) in [(0, 1), (1, 1), (997, 1), (997, 100), (17, 4)] {
                let (mut a, mut b) = (vec![0usize; n], vec![0usize; n]);
                let firsts = resources.map_pieces(&mut a, &mut b, min, |first, a, b| {
                    for (k, (x, y)) in a.iter_mut().zip(b.iter_mut()).enumerate() {
                        *x += first + k + 1;
                        *y += 2 * (first + k + 1);
                    }
                    first
                });
                assert!(firsts.len() <= threads && firsts.windows(2).all(|w| w[0] < w[1]));
                assert!((0..n).all(|k| a[k] == k + 1 && b[k] == 2 * (k + 1)));
            }
        }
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
