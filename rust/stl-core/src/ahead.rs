//! Work done by a pool's threads ahead of when its results are needed.
//!
//! The threads take the jobs of a [`Queue`] in the order given, while the thread that queues
//! them goes on and waits for a result only where it uses it.
//!
//! Not `rayon`'s own scopes: a thread that waits there for the parts of a picture it decodes
//! (`jpeg-decoder` splits them up) takes any other work meanwhile, a whole archive too, and the
//! picture's archive would come late. Here `rayon` only ever sees such parts.

use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Condvar, Mutex, MutexGuard};

/// Given the queue, for the jobs it finds to do.
type Job<'env> = Box<dyn FnOnce(&Queue<'env>) + Send + 'env>;

/// Jobs waiting for a thread.
pub struct Queue<'env> {
    waiting: Mutex<Waiting<'env>>,
    changed: Condvar,
}

#[derive(Default)]
struct Waiting<'env> {
    jobs: VecDeque<Job<'env>>,
    /// No thread takes another job.
    closed: bool,
}

/// The result of a job, to come.
pub struct Pending<T>(Receiver<std::thread::Result<T>>);

impl<T> Pending<T> {
    /// Wait for it. If the job panicked, so does this.
    ///
    /// Not from another job: with every thread waiting, none is left to do the work.
    pub fn wait(self) -> T {
        match self.0.recv() {
            Ok(Ok(result)) => result,
            Ok(Err(panic)) => resume_unwind(panic),
            Err(_) => panic!("the queue closed before this job began"),
        }
    }
}

impl<'env> Queue<'env> {
    /// Do `job` after the jobs already waiting.
    pub fn last<T: Send + 'env>(&self, job: impl FnOnce(&Queue<'env>) -> T + Send + 'env) -> Pending<T> {
        self.add(job, |jobs, job| jobs.push_back(job))
    }

    /// Do `job` before the jobs already waiting.
    pub fn first<T: Send + 'env>(&self, job: impl FnOnce(&Queue<'env>) -> T + Send + 'env) -> Pending<T> {
        self.add(job, |jobs, job| jobs.push_front(job))
    }

    fn add<T: Send + 'env>(&self, job: impl FnOnce(&Queue<'env>) -> T + Send + 'env, put: impl FnOnce(&mut VecDeque<Job<'env>>, Job<'env>)) -> Pending<T> {
        let (done, result) = channel();
        // Nobody waiting for the result any more is no error.
        let job: Job<'env> = Box::new(move |queue| drop(done.send(catch_unwind(AssertUnwindSafe(|| job(queue))))));
        put(&mut self.lock().jobs, job);
        self.changed.notify_one();
        Pending(result)
    }

    fn lock(&self) -> MutexGuard<'_, Waiting<'env>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What each thread does until the queue closes.
    fn work(&self) {
        let mut waiting = self.lock();
        while !waiting.closed {
            match waiting.jobs.pop_front() {
                Some(job) => {
                    drop(waiting);
                    job(self);
                    waiting = self.lock();
                }
                None => waiting = self.changed.wait(waiting).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }
}

/// Closes the queue however its user ends: with an error and with a panic too.
struct Close<'q, 'env>(&'q Queue<'env>);

impl Drop for Close<'_, '_> {
    fn drop(&mut self) {
        let mut waiting = self.0.lock();
        waiting.closed = true;
        let unbegun = std::mem::take(&mut waiting.jobs);
        drop(waiting);
        self.0.changed.notify_all();
        drop(unbegun);
    }
}

/// `n` threads for work that nobody waits for: they leave the processors to anything else that
/// runs ([`stl_proc::in_background`]).
pub fn workers(n: usize) -> std::io::Result<rayon::ThreadPool> {
    rayon::ThreadPoolBuilder::new().num_threads(n.max(1)).start_handler(|_| stl_proc::in_background()).build().map_err(std::io::Error::other)
}

/// `run`, on this thread, with a queue whose jobs `pool`'s threads do meanwhile. Jobs not begun
/// when it ends are dropped; those begun are waited for.
///
/// `pool` does nothing else until then: `run` must not call its `install`.
pub fn with_queue<'env, R>(pool: &rayon::ThreadPool, run: impl FnOnce(&Queue<'env>) -> R) -> R {
    let queue = Queue { waiting: Mutex::new(Waiting { jobs: VecDeque::new(), closed: false }), changed: Condvar::new() };
    pool.in_place_scope(|threads| {
        let _close = Close(&queue);
        // One task for each thread, which no other can take. A thread that waits for the parts of
        // a job takes what tasks it finds: of ordinary ones it would take up another's, serve the
        // queue until it closes, and never come back to the job.
        threads.spawn_broadcast(|_, _| queue.work());
        run(&queue)
    })
}

/// `work` done to every one of `items` by `pool`'s threads, and the results given to `each` in
/// order, on this thread, until it says to stop or fails. Items are taken, on this thread too,
/// only as far ahead as the threads need.
pub fn in_order<T: Send, R: Send, E>(
    pool: &rayon::ThreadPool,
    items: impl IntoIterator<Item = T>,
    work: impl Fn(T) -> R + Sync,
    mut each: impl FnMut(R) -> Result<ControlFlow<()>, E>,
) -> Result<(), E> {
    let window = pool.current_num_threads() * 4;
    let mut items = items.into_iter();
    let work = &work;
    with_queue(pool, |queue| {
        let mut coming = VecDeque::new();
        loop {
            while coming.len() < window
                && let Some(item) = items.next()
            {
                coming.push_back(queue.last(move |_| work(item)));
            }
            let Some(next) = coming.pop_front() else { return Ok(()) };
            if each(next.wait())?.is_break() {
                return Ok(());
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn pool(threads: usize) -> rayon::ThreadPool {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap()
    }

    #[test]
    fn results_come_in_the_order_asked_for() {
        let numbers: Vec<usize> = (0..500).collect();
        let doubled: Vec<usize> = with_queue(&pool(4), |queue| {
            let pending: Vec<_> = numbers.iter().map(|n| queue.last(move |_| n * 2)).collect();
            pending.into_iter().map(Pending::wait).collect()
        });
        assert_eq!(doubled, (0..500).map(|n| n * 2).collect::<Vec<_>>());
    }

    #[test]
    fn first_goes_before_what_waits() {
        let order = Mutex::new(Vec::new());
        let (go, gate) = channel::<()>();
        with_queue(&pool(1), |queue| {
            let order = &order;
            let held = queue.last(move |_| gate.recv().unwrap());
            let later = queue.last(move |_| order.lock().unwrap().push("last"));
            let sooner = queue.first(move |_| order.lock().unwrap().push("first"));
            go.send(()).unwrap();
            held.wait();
            later.wait();
            sooner.wait();
        });
        assert_eq!(*order.lock().unwrap(), ["first", "last"]);
    }

    /// As a folder's listing does for its pictures.
    #[test]
    fn a_job_queues_more_jobs() {
        let sum = with_queue(&pool(1), |queue| {
            let parts = queue.last(|queue| (0..10).map(|k| queue.first(move |_| k)).collect::<Vec<Pending<usize>>>());
            parts.wait().into_iter().map(Pending::wait).sum::<usize>()
        });
        assert_eq!(sum, 45);
    }

    #[test]
    fn what_has_not_begun_when_the_user_ends_is_dropped() {
        let done = AtomicUsize::new(0);
        let (go, gate) = channel::<()>();
        let r: Result<(), &str> = with_queue(&pool(1), |queue| {
            let done = &done;
            let held = queue.last(move |_| gate.recv().unwrap());
            for _ in 0..50 {
                queue.last(move |_| done.fetch_add(1, Ordering::Relaxed));
            }
            go.send(()).unwrap();
            held.wait();
            Err("over")
        });
        assert_eq!(r, Err("over"));
        assert!(done.load(Ordering::Relaxed) <= 50);
    }

    #[test]
    fn items_are_worked_on_ahead_and_used_in_order() {
        let taken = AtomicUsize::new(0);
        let mut used = Vec::new();
        let items = (0..1000).inspect(|_| {
            taken.fetch_add(1, Ordering::Relaxed);
        });
        let r = in_order(&pool(3), items, |n: usize| n * n, |square| {
            used.push(square);
            if used.len() == 100 { Err("enough") } else { Ok(ControlFlow::Continue(())) }
        });
        assert_eq!((r, &used), (Err("enough"), &(0..100).map(|n| n * n).collect()));
        assert_eq!(taken.load(Ordering::Relaxed), 99 + 12, "no further ahead than four for each thread");
        let mut last = 0;
        let r = in_order(&pool(2), 0..1000, |n: usize| n, |n| {
            last = n;
            Ok::<_, ()>(if n == 7 { ControlFlow::Break(()) } else { ControlFlow::Continue(()) })
        });
        assert_eq!((r, last), (Ok(()), 7));
    }

    /// A job may have `rayon` share out its work, as the JPEG decoder does: the thread that
    /// waits for the parts comes back to the job, and does not begin to serve the queue again.
    #[test]
    fn a_job_may_share_out_its_work() {
        let (done, result) = channel();
        std::thread::spawn(move || {
            for _ in 0..200 {
                let parts_done = with_queue(&pool(4), |queue| {
                    let job = |_: &Queue| {
                        let parts = AtomicUsize::new(0);
                        rayon::in_place_scope(|scope| {
                            for _ in 0..8 {
                                scope.spawn(|_| {
                                    std::thread::sleep(Duration::from_micros(100));
                                    parts.fetch_add(1, Ordering::Relaxed);
                                });
                            }
                        });
                        parts.into_inner()
                    };
                    let pending = [queue.last(job), queue.last(job)];
                    pending.into_iter().map(Pending::wait).sum::<usize>()
                });
                assert_eq!(parts_done, 16);
            }
            done.send(()).unwrap();
        });
        assert!(result.recv_timeout(Duration::from_secs(20)).is_ok(), "a thread waits for itself");
    }

    #[test]
    fn a_panic_in_a_job_goes_on_where_its_result_is_used() {
        let r = catch_unwind(AssertUnwindSafe(|| {
            with_queue(&pool(2), |queue| {
                assert_eq!(queue.last(|_| 1).wait(), 1);
                queue.last(|_| -> usize { panic!("damaged") }).wait()
            })
        }));
        assert_eq!(r.unwrap_err().downcast_ref::<&str>(), Some(&"damaged"));
    }
}
