//! The stream's scheduling switches, and the probe that counts its wakeups.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

/// Each switch changes who runs and who is woken, never what is decoded or the order written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sched {
    /// Start no more workers than the member has chunks.
    pub cap_workers: bool,
    /// Wake one worker for each job that is ready, and the writer only for its next chunk.
    pub targeted: bool,
    /// Keep a recycled output buffer's length, so that it isn't zeroed again for each chunk.
    pub keep_len: bool,
}

impl Sched {
    /// M3a as it was qualified: every worker asked for, and a broadcast at every transition.
    pub const AS_SHIPPED: Sched = Sched {
        cap_workers: false,
        targeted: false,
        keep_len: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pass1,
    /// Pass 1 taken past a start that proved false
    GoOn,
    Replay,
}

/// One job. `chunk` is a start bit for the stream's pass 1 and a number in order otherwise. In fresh output's
/// replay `worker` counts the jobs, not the threads: `cpu` tells those apart.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub kind: Kind,
    pub chunk: u64,
    pub worker: usize,
    pub start: u64,
    pub end: u64,
    /// The CPU its thread was on when it ended.
    pub cpu: usize,
}

/// Counts for one call. A useless wake is a return from the wait that finds no job and waits
/// again; its time runs from holding the lock again to the next wait.
pub struct Probe {
    t0: Instant,
    pub broadcasts: AtomicU64,
    pub broadcast_sleepers: AtomicU64,
    pub ones: AtomicU64,
    pub sleeps: AtomicU64,
    pub useless: AtomicU64,
    pub useless_ns: AtomicU64,
    pub writer_useless: AtomicU64,
    pub lock_ns: AtomicU64,
    pub locks: AtomicU64,
    pub jobs: Mutex<Vec<Event>>,
    /// Each phase of the calling thread, and when it ended.
    pub phases: Mutex<Vec<(&'static str, u64)>>,
}

impl Default for Probe {
    fn default() -> Self {
        let z = || AtomicU64::new(0);
        Probe {
            t0: Instant::now(),
            broadcasts: z(),
            broadcast_sleepers: z(),
            ones: z(),
            sleeps: z(),
            useless: z(),
            useless_ns: z(),
            writer_useless: z(),
            lock_ns: z(),
            locks: z(),
            jobs: Mutex::default(),
            phases: Mutex::default(),
        }
    }
}

impl Probe {
    pub fn now(&self) -> u64 {
        self.t0.elapsed().as_nanos() as u64
    }

    pub(crate) fn broadcast(&self, sleepers: usize) {
        self.broadcasts.fetch_add(1, Relaxed);
        self.broadcast_sleepers.fetch_add(sleepers as u64, Relaxed);
    }

    pub(crate) fn one(&self) {
        self.ones.fetch_add(1, Relaxed);
    }

    pub(crate) fn sleep(&self, woken: Option<u64>) {
        self.sleeps.fetch_add(1, Relaxed);
        if let Some(t) = woken {
            self.useless.fetch_add(1, Relaxed);
            self.useless_ns.fetch_add(self.now() - t, Relaxed);
        }
    }

    pub(crate) fn writer_sleep(&self, woken: Option<u64>) {
        self.writer_useless
            .fetch_add(u64::from(woken.is_some()), Relaxed);
    }

    /// Records a job that began at `t0`.
    pub(crate) fn end(
        probe: Option<&Probe>,
        kind: Kind,
        chunk: u64,
        worker: usize,
        t0: Option<u64>,
    ) {
        let (Some(p), Some(start)) = (probe, t0) else {
            return;
        };
        let end = p.now();
        // Field 39 of the thread's own stat; the name, field 2, may hold spaces.
        let stat = std::fs::read_to_string("/proc/thread-self/stat").unwrap_or_default();
        let cpu = stat
            .rsplit(')')
            .next()
            .and_then(|s| s.split_whitespace().nth(36));
        let cpu = cpu.and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
        p.jobs.lock().unwrap().push(Event {
            kind,
            chunk,
            worker,
            start,
            end,
            cpu,
        });
    }

    pub(crate) fn phase(probe: Option<&Probe>, name: &'static str) {
        if let Some(p) = probe {
            p.phases.lock().unwrap().push((name, p.now()));
        }
    }

    pub(crate) fn lock<'a, T>(probe: Option<&Probe>, m: &'a Mutex<T>) -> MutexGuard<'a, T> {
        let Some(p) = probe else {
            return m.lock().unwrap();
        };
        let t = p.now();
        let g = m.lock().unwrap();
        p.lock_ns.fetch_add(p.now() - t, Relaxed);
        p.locks.fetch_add(1, Relaxed);
        g
    }
}
