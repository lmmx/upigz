//! Exact discrete-event simulator of published `upigz 0.1.0`'s `pipeline()`
//! scheduler (`src/decode/stream.rs:258-442`).
//!
//! Explicitly models:
//! - Finder barrier phase (`find_chunks` over `min(threads, intervals - 1)` workers)
//! - Worker pool (`threads` workers, `cap = threads + 2` slots and `cap` output buffers)
//! - Priority order: `GoOn > Replay > Start`
//! - Serial `drain()` + `Carry::pass` (blocks `Replay(k)` until chunks `0..=k` pass 1 finish)
//! - Serial calling-thread writer (`sink.write_all` in `stream` vs `Output::write` memcpy+faults in `fresh`)
//!
//! Separates:
//!   - **Mathematical work/span metrics** (dimensionless primitive counts / byte-work, zero hardware params)
//!   - **Calibrated hardware makespan** (separately parameterized service times in ns)

#[derive(Clone, Debug)]
pub struct ChunkWork {
    pub seq: usize,
    pub out_len: usize,
    pub comp_bytes: usize,
    pub pass1_work: f64,
    pub handoff_work: f64,
    pub zero_work: f64,
    pub replay_work: f64,
    pub write_work: f64,
}

#[derive(Clone, Debug)]
pub struct ScheduleResult {
    pub threads: usize,
    pub cap: usize,
    pub finder_barrier: f64,
    pub pipeline_makespan: f64,
    pub total_makespan: f64,
    pub total_worker_work: f64,
    pub total_writer_work: f64,
    pub total_work: f64,
    pub effective_parallelism: f64,
    pub worker_busy_frac: f64,
    pub writer_busy_frac: f64,
    pub stall_waiting_out_buf: f64,
    pub stall_waiting_slot: f64,
    pub stall_waiting_handoff: f64,
    pub max_chunk_share: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskKind {
    Start(usize),
    Replay(usize),
}

/// Simulate published `upigz 0.1.0`'s exact `pipeline()` for `chunks` on `threads` workers
/// plus 1 calling writer thread (`cap = threads + 2`), after an initial `finder_barrier`.
pub fn simulate_pipeline(
    chunks: &[ChunkWork],
    threads: usize,
    finder_work_total: f64,
    finder_intervals: usize,
    parallel_finder: bool,
) -> ScheduleResult {
    let n = chunks.len();
    let threads = threads.max(1);
    let cap = threads + 2;

    let finder_workers = if parallel_finder && finder_intervals > 1 {
        threads.min(finder_intervals - 1).max(1)
    } else {
        1
    };
    let finder_barrier = finder_work_total / finder_workers as f64;

    if n == 0 {
        return ScheduleResult {
            threads,
            cap,
            finder_barrier,
            pipeline_makespan: 0.0,
            total_makespan: finder_barrier,
            total_worker_work: 0.0,
            total_writer_work: 0.0,
            total_work: finder_work_total,
            effective_parallelism: 1.0,
            worker_busy_frac: 0.0,
            writer_busy_frac: 0.0,
            stall_waiting_out_buf: 0.0,
            stall_waiting_slot: 0.0,
            stall_waiting_handoff: 0.0,
            max_chunk_share: 0.0,
        };
    }

    // Single chunk enters `alone()` (no worker thread, sequential on caller)
    if n == 1 {
        let c = &chunks[0];
        let w = c.pass1_work + c.handoff_work + c.zero_work + c.replay_work + c.write_work;
        return ScheduleResult {
            threads,
            cap,
            finder_barrier,
            pipeline_makespan: w,
            total_makespan: finder_barrier + w,
            total_worker_work: c.pass1_work + c.handoff_work + c.zero_work + c.replay_work,
            total_writer_work: c.write_work,
            total_work: finder_work_total + w,
            effective_parallelism: 1.0,
            worker_busy_frac: 1.0,
            writer_busy_frac: if w > 0.0 { c.write_work / w } else { 0.0 },
            stall_waiting_out_buf: 0.0,
            stall_waiting_slot: 0.0,
            stall_waiting_handoff: 0.0,
            max_chunk_share: 1.0,
        };
    }

    let mut now = 0.0f64;
    let mut free_slots = cap;
    let mut free_outs = cap;
    let mut next_start = 0usize;
    let mut committed = 0usize;
    let mut written = 0usize;

    let mut start_done = vec![false; n];
    let mut replay_queued = vec![false; n];
    let mut replay_done = vec![false; n];

    // Active worker jobs: (finish_time, TaskKind)
    let mut workers_busy: Vec<(f64, TaskKind)> = Vec::new();
    // Active writer job: Option<(finish_time, seq)>
    let mut writer_busy: Option<(f64, usize)> = None;

    let mut worker_busy_time = 0.0f64;
    let mut writer_busy_time = 0.0f64;
    let mut stall_out = 0.0f64;
    let mut stall_slot = 0.0f64;
    let mut stall_handoff = 0.0f64;

    loop {
        // 1. Drain contiguous completed starts in order (Carry::pass serially)
        while committed < n && start_done[committed] {
            now += chunks[committed].handoff_work;
            replay_queued[committed] = true;
            committed += 1;
        }

        // 2. Dispatch calling writer thread if idle and `written` is ready
        if writer_busy.is_none() && written < n && replay_done[written] {
            let dur = chunks[written].write_work;
            writer_busy = Some((now + dur, written));
            writer_busy_time += dur;
        }

        // 3. Dispatch idle workers with exact `stream.rs` priority: Replay > Start
        while workers_busy.len() < threads {
            // Find earliest queued replay within `seq < written + cap`
            let mut picked_replay = None;
            if free_outs > 0 {
                for seq in written..n.min(written + cap) {
                    if replay_queued[seq] {
                        picked_replay = Some(seq);
                        break;
                    }
                }
            }
            if let Some(seq) = picked_replay {
                replay_queued[seq] = false;
                free_outs -= 1;
                let dur = chunks[seq].zero_work + chunks[seq].replay_work;
                workers_busy.push((now + dur, TaskKind::Replay(seq)));
                worker_busy_time += dur;
                continue;
            }
            if next_start < n && free_slots > 0 {
                let seq = next_start;
                next_start += 1;
                free_slots -= 1;
                let dur = chunks[seq].pass1_work;
                workers_busy.push((now + dur, TaskKind::Start(seq)));
                worker_busy_time += dur;
                continue;
            }
            break;
        }

        // Termination check
        if written == n && workers_busy.is_empty() && writer_busy.is_none() {
            break;
        }

        // Advance clock to earliest completion event
        let mut next_t = f64::INFINITY;
        for &(t, _) in &workers_busy {
            if t < next_t {
                next_t = t;
            }
        }
        if let Some((t, _)) = writer_busy {
            if t < next_t {
                next_t = t;
            }
        }
        assert!(next_t.is_finite(), "scheduler deadlock!");
        let dt = (next_t - now).max(0.0);
        let idle_workers = threads - workers_busy.len();
        if idle_workers > 0 && dt > 0.0 {
            let idle_area = idle_workers as f64 * dt;
            let has_queued_replay = (written..n.min(written + cap)).any(|s| replay_queued[s]);
            if has_queued_replay && free_outs == 0 {
                stall_out += idle_area;
            } else if next_start < n && free_slots == 0 {
                stall_slot += idle_area;
            } else {
                stall_handoff += idle_area;
            }
        }
        now = next_t;

        // Complete all events finishing at `now`
        let mut i = 0;
        while i < workers_busy.len() {
            if workers_busy[i].0 <= now + 1e-12 {
                let (_, kind) = workers_busy.swap_remove(i);
                match kind {
                    TaskKind::Start(seq) => {
                        start_done[seq] = true;
                    }
                    TaskKind::Replay(seq) => {
                        free_slots += 1;
                        replay_done[seq] = true;
                    }
                }
            } else {
                i += 1;
            }
        }
        if let Some((t, seq)) = writer_busy {
            if t <= now + 1e-12 {
                writer_busy = None;
                debug_assert_eq!(seq, written);
                written += 1;
                free_outs += 1;
            }
        }
    }

    let total_handoff: f64 = chunks.iter().map(|c| c.handoff_work).sum();
    let total_worker_work = worker_busy_time + total_handoff;
    let total_work = finder_work_total + total_worker_work + writer_busy_time;
    let total_makespan = finder_barrier + now;
    let max_chunk_work = chunks
        .iter()
        .map(|c| c.pass1_work + c.zero_work + c.replay_work)
        .fold(0.0f64, f64::max);
    let sum_chunk_work: f64 = chunks
        .iter()
        .map(|c| c.pass1_work + c.zero_work + c.replay_work)
        .sum();

    ScheduleResult {
        threads,
        cap,
        finder_barrier,
        pipeline_makespan: now,
        total_makespan,
        total_worker_work,
        total_writer_work: writer_busy_time,
        total_work,
        effective_parallelism: if total_makespan > 0.0 {
            total_work / total_makespan
        } else {
            1.0
        },
        worker_busy_frac: if now > 0.0 {
            worker_busy_time / (threads as f64 * now)
        } else {
            0.0
        },
        writer_busy_frac: if now > 0.0 {
            writer_busy_time / now
        } else {
            0.0
        },
        stall_waiting_out_buf: stall_out,
        stall_waiting_slot: stall_slot,
        stall_waiting_handoff: stall_handoff,
        max_chunk_share: if sum_chunk_work > 0.0 {
            max_chunk_work / sum_chunk_work
        } else {
            0.0
        },
    }
}
