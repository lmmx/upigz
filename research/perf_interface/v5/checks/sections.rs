// Appended only to a temporary copy of pipeline.rs. The mutex and condvars stay the originals.
use std::sync::atomic::AtomicBool;
use std::sync::MutexGuard;

static CFAR_TIMED: AtomicBool = AtomicBool::new(false);

pub fn cfar_observe(on: bool) {
    CFAR_TIMED.store(on, Ordering::Relaxed);
}

struct Section {
    request: Option<Instant>,
    acquired: Instant,
    released: Instant,
    drain: Option<(Instant, Instant, u64)>,
}

struct Visit<'a> {
    guard: Option<MutexGuard<'a, StreamState>>,
    request: Option<Instant>,
    acquired: Option<Instant>,
    drain: Option<(Instant, Instant, u64)>,
}

impl<'a> Visit<'a> {
    fn take(lock: &'a Mutex<StreamState>) -> Self {
        let on = CFAR_TIMED.load(Ordering::Relaxed);
        let request = on.then(Instant::now);
        let guard = Some(lock.lock().unwrap());
        let acquired = on.then(Instant::now);
        Self {
            guard,
            request,
            acquired,
            drain: None,
        }
    }

    fn finish(&mut self) -> MutexGuard<'a, StreamState> {
        let mut guard = self.guard.take().unwrap();
        if let Some(acquired) = self.acquired {
            let released = Instant::now();
            guard.visits.push(Section {
                request: self.request,
                acquired,
                released,
                drain: self.drain,
            });
        }
        guard
    }

    // The interval in Condvar::wait cannot be counted as either ownership or a lock request.
    fn park(mut self, cv: &Condvar) -> Self {
        let guard = cv.wait(self.finish()).unwrap();
        let acquired = self.acquired.map(|_| Instant::now());
        Self {
            guard: Some(guard),
            request: None,
            acquired,
            drain: None,
        }
    }

    fn drain_queue(&mut self) -> DrainAction {
        if self.acquired.is_none() {
            return drain_commits(self);
        }
        let before = self.chunks_kept;
        let start = Instant::now();
        let result = drain_commits(self);
        let end = Instant::now();
        assert!(self.drain.is_none());
        self.drain = Some((start, end, (self.chunks_kept - before) as u64));
        result
    }
}

impl std::ops::Deref for Visit<'_> {
    type Target = StreamState;
    fn deref(&self) -> &Self::Target {
        self.guard.as_deref().unwrap()
    }
}
impl std::ops::DerefMut for Visit<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_deref_mut().unwrap()
    }
}
impl Drop for Visit<'_> {
    fn drop(&mut self) {
        if self.guard.is_some() {
            drop(self.finish());
        }
    }
}

fn measure_sections(events: &[Section], cut: Instant, joined: Instant, stats: &mut RunStats) {
    let clip = |a: Instant, b: Instant| {
        assert!(a <= b && b <= joined);
        b.saturating_duration_since(a.max(cut)).as_nanos() as u64
    };
    stats.span_ns = clip(cut, joined);
    let mut previous = None;
    for e in events {
        assert!(previous.is_none_or(|t| t <= e.acquired));
        previous = Some(e.released);
        stats.visits += 1;
        stats.held_ns += clip(e.acquired, e.released);
        stats.late_visits += u64::from(e.released > cut);
        if let Some(request) = e.request {
            // Multiple workers can wait concurrently. This is never added to elapsed time.
            stats.wait_sum_ns += clip(request, e.acquired);
        }
        if let Some((start, end, count)) = e.drain {
            assert!(start >= e.acquired && end <= e.released);
            let used = clip(start, end);
            stats.drain_ns += used;
            if count > 0 {
                stats.progress_ns += used;
                stats.commits += count;
                if end > cut {
                    stats.late_commits += count;
                }
            }
        }
    }
    assert!(stats.progress_ns <= stats.drain_ns);
    assert!(stats.drain_ns <= stats.held_ns && stats.held_ns <= stats.span_ns);
}
