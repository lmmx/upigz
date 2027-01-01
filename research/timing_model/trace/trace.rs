//! A timeline of one decode, kept in each thread's own buffer and read after the decode ends.
//!
//! Research only: `instrument.py` adds this file to a copy of the published crate. Times are
//! nanoseconds from the first call. Nothing here is shared between threads while they decode.
#![allow(missing_docs)]

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

// Stages that occupy a thread, one event each.
pub const FIND: u8 = 0; // one interval searched for a block start
pub const MEMBER: u8 = 1; // the same interval searched for a second gzip member
pub const PASS1: u8 = 2; // a chunk to tokens; aux: tables ns, literals, commands, out bytes
pub const COMMIT: u8 = 3; // the ordered hand-over, under the lock
pub const REPLAY: u8 = 4; // tokens to a chunk's own buffer or to the vector; aux: crc ns, prepare ns, -, out
pub const HEAD: u8 = 5; // the same on the calling thread, to the sink; aux: crc ns, write ns, rewind ns, out
pub const WRITE: u8 = 6; // a finished chunk to the sink
pub const DIRECT: u8 = 7; // the one-pass decode; aux: crc ns, write ns, rewind ns, tables ns
pub const ALLOC: u8 = 8; // the whole-output vector, or the pipeline's queues
pub const SPAWN: u8 = 9; // starting the pipeline's threads
// Time in which a thread does no work.
pub const LOCK: u8 = 10;
pub const WAIT: u8 = 11; // aux: why (WHY_*), replays queued, outputs held, tokens held
pub const JOIN: u8 = 12; // the calling thread, until the others have ended
// Spans that contain the stages above.
pub const LIFE: u8 = 13; // a thread's work; aux: on a processor ns, queueing for one ns
pub const FINDALL: u8 = 14; // the whole search, its threads' start and end included
pub const CALL: u8 = 15; // the public call; aux as LIFE, for the calling thread
pub const TRIM: u8 = 16; // after the pipeline: buffers trimmed and freed

pub const WHY_OUTPUTS: u64 = 1; // a chunk is ready to replay, and no output buffer may be used
pub const WHY_TOKENS: u64 = 2; // chunks are left, and no token buffer may be used
pub const WHY_DRAINED: u64 = 3; // every chunk has been started
pub const WHY_IN_ORDER: u64 = 4; // the calling thread: the next chunk in order isn't replayed yet
pub const WHY_OTHER: u64 = 5;
pub const WHY_FRONT: u64 = 6; // the helper: no chunk that it could have ready before the front reaches it

// Shares of an event that are timed inside it, and added up.
pub const A_TABLES: usize = 0;
pub const A_CRC: usize = 1;
pub const A_WRITE: usize = 2;
pub const A_REWIND: usize = 3;

pub const COUNTERS: usize = 8;

#[derive(Clone, Copy)]
pub struct Event {
    pub stage: u8,
    pub thread: u32,
    pub id: u64,
    pub t0: u64,
    pub t1: u64,
    pub aux: [u64; 4],
    pub pmc: [u64; COUNTERS],
}

#[derive(Clone, Copy)]
pub struct Begun {
    t0: u64,
    pmc: [u64; COUNTERS],
}

struct Local {
    thread: u32,
    events: Vec<Event>,
    acc: [u64; 4],
    born: [u64; 2],
}

static EPOCH: OnceLock<Instant> = OnceLock::new();
static THREADS: AtomicU32 = AtomicU32::new(0);
static DONE: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static DOSE: OnceLock<(u8, u64)> = OnceLock::new();

/// `UPIGZ_DOSE=stage,ns`: work added to every event of one stage, to see how much of it a caller waits for.
fn dose() -> (u8, u64) {
    *DOSE.get_or_init(|| {
        let s = std::env::var("UPIGZ_DOSE").unwrap_or_default();
        s.split_once(',').map_or((u8::MAX, 0), |(a, b)| (a.parse().expect("stage"), b.parse().expect("ns")))
    })
}

thread_local! {
    static STORED: std::cell::Cell<[u64; 2]> = const { std::cell::Cell::new([0; 2]) };
}

/// Bytes that pass 1 copied from blocks stored without compression. They go on the literal tape too.
#[inline]
pub fn add_stored(n: usize) {
    let [bytes, blocks] = STORED.get();
    STORED.set([bytes + n as u64, blocks + 1]);
}

/// All of them so far on this thread, and how many blocks they came in.
pub fn stored() -> [u64; 2] {
    STORED.get()
}

/// This thread so far, by the scheduler: nanoseconds on a processor, and nanoseconds ready but queueing for one.
/// What is left of its time, it slept. Zeros where the kernel doesn't say.
pub fn sched() -> [u64; 2] {
    // (the kernel brings the first count up to date when a thread gives way, and otherwise only at a tick)
    std::thread::yield_now();
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
    let mut n = s.split_whitespace().map(|x| x.parse().unwrap_or(0));
    [n.next().unwrap_or(0), n.next().unwrap_or(0)]
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local {
        thread: THREADS.fetch_add(1, Ordering::Relaxed),
        events: Vec::with_capacity(1024),
        acc: [0; 4],
        born: [0; 2],
    });
}

#[inline]
pub fn now() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[inline]
pub fn begin() -> Begun {
    // (the counters first: their own cost falls between events, and not in one)
    let pmc = super::pmc::read();
    Begun { t0: now(), pmc }
}

/// Begin a thread's span.
pub fn begin_life() -> Begun {
    let born = sched();
    LOCAL.with_borrow_mut(|l| l.born = born);
    begin()
}

/// End an event. A share of zero nanoseconds and no share look the same.
#[inline]
pub fn end(stage: u8, id: u64, begun: Begun, mut aux: [u64; 4]) {
    let (dosed, ns) = dose();
    if stage == dosed {
        let from = now();
        while now() - from < ns {
            std::hint::spin_loop();
        }
    }
    if stage == LIFE {
        let (s, born) = (sched(), LOCAL.with_borrow(|l| l.born));
        [aux[0], aux[1]] = [s[0] - born[0], s[1] - born[1]];
    }
    let t1 = now();
    let after = super::pmc::read();
    let mut pmc = [0; COUNTERS];
    for (d, (a, b)) in pmc.iter_mut().zip(after.iter().zip(begun.pmc)) {
        *d = a.saturating_sub(b);
    }
    LOCAL.with_borrow_mut(|l| {
        let thread = l.thread;
        l.events.push(Event {
            stage,
            thread,
            id,
            t0: begun.t0,
            t1,
            aux,
            pmc,
        });
    });
}

/// Add the time since `t0` to a share of the event that this thread is in.
#[inline]
pub fn add(share: usize, t0: u64) {
    let d = now() - t0;
    LOCAL.with_borrow_mut(|l| l.acc[share] += d);
}

/// The shares added since the last call.
#[inline]
pub fn shares() -> [u64; 4] {
    LOCAL.with_borrow_mut(|l| std::mem::take(&mut l.acc))
}

/// Hand this thread's events over. A scoped thread calls it before it ends.
pub fn flush() {
    let events = LOCAL.with_borrow_mut(|l| std::mem::take(&mut l.events));
    DONE.lock().unwrap_or_else(|e| e.into_inner()).extend(events);
}

/// Every event so far, as lines of text.
pub fn dump() -> String {
    use std::fmt::Write;
    flush();
    let mut events = std::mem::take(&mut *DONE.lock().unwrap_or_else(|e| e.into_inner()));
    events.sort_by_key(|e| (e.t0, e.thread));
    let mut s = String::new();
    for e in events {
        let _ = write!(s, "{} {} {} {} {}", e.stage, e.thread, e.id, e.t0, e.t1);
        for a in e.aux {
            let _ = write!(s, " {a}");
        }
        if super::pmc::ON {
            for p in e.pmc {
                let _ = write!(s, " {p}");
            }
        }
        s.push('\n');
    }
    s
}
