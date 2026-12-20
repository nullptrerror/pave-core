// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Work on a document's items (pages, say) spread over worker threads, the results handed on
//! in order on the calling thread.

/// `work` done for each item `0..count`, each result handed to `each` in item order on this
/// thread. With `threads` (natively, and for more than one item), the items are worked on by
/// that many worker threads, each with state of its own made by `init`, ahead of `each`: at
/// most two items per worker started and not yet handed on, and an item started only while
/// fewer than `alone` items are being worked on, or the items being worked on weigh at most
/// `budget` with it (`weights`, one per item; unused without threads: what an item holds
/// while it is worked on, its result being small). `work` may free its item's weight sooner,
/// calling the release it is given. Without threads, one state does every item here.
///
/// Worker threads inherit the calling thread's `lopdf::real_parser()` override. A `work` that
/// panics panics here, at its item; when `each` panics, the workers stop at their next item.
type WorkerFn<'a, S, T> = dyn Fn(&mut S, usize, &dyn Fn()) -> T + Sync + 'a;

#[allow(clippy::too_many_arguments)]
pub fn in_order<S, T: Send>(
    count: usize,
    threads: usize,
    weights: &[usize],
    budget: usize,
    alone: usize,
    init: &(dyn Fn() -> S + Sync),
    work: &WorkerFn<'_, S, T>,
    each: &mut dyn FnMut(usize, T),
) {
    if threads == 0 || count < 2 || cfg!(target_arch = "wasm32") {
        let mut state = init();
        for index in 0..count {
            each(index, work(&mut state, index, &|| {}));
        }
        return;
    }
    use std::collections::HashMap;
    use std::sync::{Condvar, Mutex};
    struct Ahead<T> {
        next: usize,
        taken: usize,
        done: HashMap<usize, std::thread::Result<T>>,
        closed: bool,
        working: usize,
        weight: usize,
    }
    let lead = 2 * threads;
    let shared = (
        Mutex::new(Ahead {
            next: 0,
            taken: 0,
            done: HashMap::new(),
            closed: false,
            working: 0,
            weight: 0,
        }),
        Condvar::new(),
    );
    // Closes the pool when the items are all handed on, or `each` unwinds (the workers would
    // otherwise wait for room forever and the scope never end).
    struct Closing<'a, T>(&'a (Mutex<Ahead<T>>, Condvar));
    impl<T> Drop for Closing<'_, T> {
        fn drop(&mut self) {
            let (lock, wake) = self.0;
            lock.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
            wake.notify_all();
        }
    }
    let real_parser = lopdf::real_parser();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                lopdf::set_real_parser(real_parser);
                let (lock, wake) = &shared;
                let mut state = None;
                loop {
                    let index = {
                        let mut ahead = lock.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if ahead.closed || ahead.next >= count {
                                return;
                            }
                            let fits = ahead.working < alone.max(1)
                                || ahead.weight + weights[ahead.next] <= budget;
                            if ahead.next < ahead.taken + lead && fits {
                                break;
                            }
                            ahead = wake.wait(ahead).unwrap_or_else(|e| e.into_inner());
                        }
                        ahead.weight += weights[ahead.next];
                        ahead.working += 1;
                        ahead.next += 1;
                        ahead.next - 1
                    };
                    let released = std::cell::Cell::new(false);
                    let release = || {
                        if released.replace(true) {
                            return;
                        }
                        let mut ahead = lock.lock().unwrap_or_else(|e| e.into_inner());
                        ahead.working -= 1;
                        ahead.weight -= weights[index];
                        drop(ahead);
                        wake.notify_all();
                    };
                    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        work(state.get_or_insert_with(init), index, &release)
                    }));
                    release();
                    lock.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .done
                        .insert(index, done);
                    wake.notify_all();
                }
            });
        }
        let _closing = Closing(&shared);
        let (lock, wake) = &shared;
        for index in 0..count {
            let done = {
                let mut ahead = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(done) = ahead.done.remove(&index) {
                        ahead.taken = index + 1;
                        break done;
                    }
                    ahead = wake.wait(ahead).unwrap_or_else(|e| e.into_inner());
                }
            };
            wake.notify_all();
            each(
                index,
                done.unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            );
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn squares(count: usize, threads: usize, budget: usize) -> Vec<(usize, usize)> {
        let weights: Vec<usize> = (0..count).map(|i| i % 4).collect();
        let mut out = Vec::new();
        in_order(
            count,
            threads,
            &weights,
            budget,
            1,
            &|| 0usize,
            &|done, i, _| {
                *done += 1;
                i * i
            },
            &mut |i, square| out.push((i, square)),
        );
        out
    }

    #[test]
    fn results_come_in_order_whatever_the_threads_and_budget() {
        let alone = squares(40, 0, 0);
        assert_eq!(alone, (0..40).map(|i| (i, i * i)).collect::<Vec<_>>());
        for threads in [1, 3, 8] {
            for budget in [0, 2, usize::MAX] {
                assert_eq!(
                    squares(40, threads, budget),
                    alone,
                    "{threads} threads, budget {budget}"
                );
            }
        }
    }

    #[test]
    fn each_worker_keeps_its_own_state() {
        let counts = |threads: usize| {
            let mut out = Vec::new();
            in_order(
                20,
                threads,
                &[1; 20],
                usize::MAX,
                1,
                &|| 0usize,
                &|done, _, _| {
                    *done += 1;
                    *done
                },
                &mut |_, n| out.push(n),
            );
            out
        };
        assert_eq!(counts(0), (1..=20).collect::<Vec<_>>());
        assert_eq!(counts(1), (1..=20).collect::<Vec<_>>());
        assert!(counts(3).iter().all(|&n| (1..=20).contains(&n)));
    }

    #[test]
    fn a_panicking_item_panics_the_caller_at_that_item() {
        for threads in [0, 3] {
            let mut seen = Vec::new();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                in_order(
                    10,
                    threads,
                    &[1; 10],
                    usize::MAX,
                    1,
                    &|| (),
                    &|_, i, _| if i == 4 { panic!("item 4") } else { i },
                    &mut |i, _| seen.push(i),
                )
            }));
            assert!(outcome.is_err(), "{threads} threads");
            assert_eq!(seen, vec![0, 1, 2, 3], "{threads} threads");
        }
    }

    #[test]
    fn a_panicking_consumer_stops_the_workers() {
        let outcome = std::panic::catch_unwind(|| {
            in_order(
                1000,
                3,
                &[1; 1000],
                usize::MAX,
                1,
                &|| (),
                &|_, i, _| i,
                &mut |i, _| {
                    if i == 2 {
                        panic!("consumer")
                    }
                },
            )
        });
        assert!(outcome.is_err());
    }
}
