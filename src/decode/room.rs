//! How many threads there is address space to start.
//!
//! Starting a thread can fail in two ways. The system can refuse to make it, which `Builder::spawn`
//! reports. Or it can be made, and then find no memory for what the runtime needs before it calls us:
//! a signal stack, and the record of a thread-local's destructor. Neither of those can be caught: the
//! standard library panics outside any `catch_unwind`, and glibc aborts.
//!
//! So ask first. Before starting threads, reserve what they will need and give it straight back; if it
//! is refused, start as many as there is room for. Nothing is written to the reservation, so it costs
//! address space for a moment and, unless the program locks its memory, no memory.
//!
//! Most of what a thread needs is its allocator's. 64-bit glibc gives each thread an arena at its first
//! allocation: it maps 128 MiB, and keeps an aligned 64 MiB of it. The arenas outlive their threads, and
//! the next threads take them over.
//!
//! Two decodes that start together must not both count the same room. So one asks at a time, and adds what
//! the other's threads will need until each of them has started, and has taken it.
//!
//! This is a check and not a promise. Another part of the program can take the room in between. And while
//! the room is being counted, this holds most of it, so another part can be refused.
//!
//! It asks for more than is charged by a limit on writable memory alone (`ulimit -d`, or Linux's strict
//! overcommit), which doesn't count an arena until it is used. Near such a limit fewer threads start than
//! could have.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

const MIB: usize = 1 << 20;

/// The address space that a new thread's allocator takes at its first allocation.
///
/// On glibc this is what the arena maps, not the half that it keeps. Several threads can be between the
/// two at once, and with 64 MiB here 20 threads still ran out at 700 and 900 MiB.
const ARENA: usize = if cfg!(all(
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
)) {
    128 * MIB
} else {
    2 * MIB
};

/// A thread's stack, its signal stack, and its first buffers
const THREAD: usize = super::WORKER_STACK + 4 * MIB;

/// Left over for the calling thread, whatever the number of threads
const SPARE: usize = 64 * MIB;

/// The size that room is counted in, when there isn't enough for every thread. An allocation this large
/// is always a mapping of its own, and so always a question to the system (glibc's largest threshold is
/// 32 MiB).
const PIECE: usize = 64 * MIB;

/// Our threads running now, over the whole process
static RUNNING: AtomicUsize = AtomicUsize::new(0);
/// The most that there have been, and so about as many arenas as are there already
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Those of our threads that have room, and haven't started yet
static STARTING: AtomicUsize = AtomicUsize::new(0);
/// Held to ask for room, and to record it
static ASKING: Mutex<()> = Mutex::new(());

/// Room for some threads, until it is dropped. Drop it after they have ended.
pub struct Room {
    pub threads: usize,
    /// Those that haven't started
    starting: AtomicUsize,
}

impl Room {
    /// Called by each of the threads once, as it starts: it has taken its stacks and its arena by now.
    pub fn arrived(&self) {
        self.starting.fetch_sub(1, Relaxed);
        STARTING.fetch_sub(1, Relaxed);
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        STARTING.fetch_sub(*self.starting.get_mut(), Relaxed);
        RUNNING.fetch_sub(self.threads, Relaxed);
    }
}

/// Room for `want` threads, or for as many as can be had, which may be none.
pub fn room_for(want: usize) -> Room {
    let threads = if want == 0 {
        0
    } else {
        // (it guards no data, so a panic elsewhere can't have spoilt any)
        let _asking = ASKING.lock().unwrap_or_else(PoisonError::into_inner);
        let others = needed(STARTING.load(Relaxed), 0) - SPARE;
        let idle = PEAK.load(Relaxed).saturating_sub(RUNNING.load(Relaxed));
        let most = needed(want, idle).saturating_add(others);
        let threads = if reserve(most).is_some() {
            want
        } else {
            fitting(want, idle, free_up_to(most).saturating_sub(others))
        };
        STARTING.fetch_add(threads, Relaxed);
        let running = RUNNING.fetch_add(threads, Relaxed) + threads;
        PEAK.fetch_max(running, Relaxed);
        threads
    };
    Room {
        threads,
        starting: AtomicUsize::new(threads),
    }
}

/// The address space for `threads`, of which `idle` can take over an arena
fn needed(threads: usize, idle: usize) -> usize {
    threads
        .saturating_sub(idle)
        .saturating_mul(ARENA)
        .saturating_add(threads.saturating_mul(THREAD))
        .saturating_add(SPARE)
}

/// The most threads, up to `want`, that `free` bytes are enough for
fn fitting(want: usize, idle: usize, free: usize) -> usize {
    (1..=want)
        .take_while(|&n| needed(n, idle) <= free)
        .last()
        .unwrap_or(0)
}

fn reserve(bytes: usize) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    v.try_reserve_exact(bytes).ok()?;
    // (or the compiler may drop an allocation that nobody uses, and its refusal with it)
    Some(std::hint::black_box(v))
}

/// Count the pieces that can be had at once, up to `most` bytes. One large request can be refused where
/// its parts aren't, by a system that compares each with its whole memory.
fn free_up_to(most: usize) -> usize {
    let count = most.div_ceil(PIECE);
    let mut held = Vec::new();
    if held.try_reserve_exact(count).is_err() {
        return 0;
    }
    held.extend((0..count).map_while(|_| reserve(PIECE)));
    held.len() * PIECE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_threads_as_fit() {
        for idle in [0, 3, 20] {
            for want in [1, 4, 20] {
                assert_eq!(fitting(want, idle, needed(want, idle)), want);
                assert_eq!(fitting(want, idle, needed(want, idle) - 1), want - 1);
                assert_eq!(fitting(want, idle, SPARE), 0);
                assert_eq!(fitting(want, idle, usize::MAX), want);
            }
        }
        // An arena that is there already isn't asked for again
        assert_eq!(needed(5, 5), needed(5, 9));
        assert_eq!(needed(5, 4) - needed(5, 5), ARENA);
        // More than can be addressed is refused, and isn't an overflow
        assert!(reserve(needed(usize::MAX, 0)).is_none());
    }

    #[test]
    fn no_threads_need_no_room() {
        assert_eq!(room_for(0).threads, 0);
    }

    #[test]
    fn a_thread_is_starting_until_it_arrives_or_its_room_is_dropped() {
        // (other tests in this process start threads too, so this reads only its own count)
        let room = room_for(3);
        assert_eq!(room.starting.load(Relaxed), room.threads);
        for left in (0..room.threads).rev() {
            room.arrived();
            assert_eq!(room.starting.load(Relaxed), left);
        }
    }

    /// Run in a process of its own, where no other test's threads are counted
    #[test]
    fn nothing_is_left_counted_after_a_decode() {
        const CHILD: &str = "UPIGZ_TEST_ROOM_ALONE";
        if std::env::var_os(CHILD).is_none() {
            let o = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "decode::room::tests::nothing_is_left_counted_after_a_decode",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&o.stdout);
            assert!(
                o.status.success() && said.contains("1 passed"),
                "{said}{}",
                String::from_utf8_lossy(&o.stderr)
            );
            return;
        }
        for threads in [4, 7, 2] {
            let room = room_for(threads);
            assert_eq!(STARTING.load(Relaxed), room.threads);
            assert_eq!(RUNNING.load(Relaxed), room.threads);
            for _ in 1..room.threads {
                room.arrived();
            }
            // (one of them never started)
            assert_eq!(STARTING.load(Relaxed), room.threads.min(1));
            drop(room);
            assert_eq!((STARTING.load(Relaxed), RUNNING.load(Relaxed)), (0, 0));
            super::super::on_threads(threads, || {});
            assert_eq!((STARTING.load(Relaxed), RUNNING.load(Relaxed)), (0, 0));
        }
        assert!(PEAK.load(Relaxed) <= 7);
    }

    #[test]
    fn room_is_counted_in_pieces() {
        assert_eq!(free_up_to(0), 0);
        assert_eq!(free_up_to(1), PIECE);
    }
}
