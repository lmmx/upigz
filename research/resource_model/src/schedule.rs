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
                let end = n.min(written + cap);
                if let Some(off) = replay_queued[written..end].iter().position(|&q| q) {
                    picked_replay = Some(written + off);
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

// =========================================================================
// Fresh-Output Multi-Strategy Dependency & Critical-Path Simulator (F0..F5)
// =========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreshStrategy {
    /// Exact released v0.1.2: t=1 direct with stripe `resize(0)` + faults;
    /// t>=2 `pipeline` with `cap` intermediate `job.out` Vecs + serial `Output::write` copy/faults.
    F0V012Baseline,
    /// Pipelined safe `split_at_mut` direct placement into `calloc` `Vec<u8>`:
    /// zero `job.out`, zero serial writer copy, calling thread joins worker pool,
    /// parallel 4 KiB page faults inside `replay()`, bounded `cap` slots;
    /// t=1 direct uses `calloc` (zero userspace `memset(0)`).
    F1DirectCarve,
    /// Two-phase exact-size barrier: Pass 1 across all N chunks (holding all N TokenStreams) ->
    /// exact `calloc(U)` -> parallel Pass 2 direct placement.
    F2TwoPhaseExact,
    /// F1 + Chunk-0 Direct 1-pass (calling thread decodes Chunk 0 directly into `&mut out[0..]`
    /// while T-1 workers decode Pass 1 on chunks 1..T-1, then calling thread hands back
    /// `&mut out[L_0..]` + Carry window and joins pool) + 1-chunk stretches run 1-pass direct.
    F3DirectCarveCh0,
    /// F3 with 256 KiB chunking enabled from `t >= 4 && C >= 2 MiB` (testing wave balance / L3).
    F4DirectCarveCh0Chunk256k,
    /// Negative control: same as F1, except `out` is allocated via `try_reserve_exact + resize(0)`
    /// (serial userspace `memset(0)` + serial 4 KiB faults before workers start).
    F5NegResizeCarve,
}

impl FreshStrategy {
    pub fn all() -> &'static [FreshStrategy] {
        &[
            FreshStrategy::F0V012Baseline,
            FreshStrategy::F1DirectCarve,
            FreshStrategy::F2TwoPhaseExact,
            FreshStrategy::F3DirectCarveCh0,
            FreshStrategy::F4DirectCarveCh0Chunk256k,
            FreshStrategy::F5NegResizeCarve,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            FreshStrategy::F0V012Baseline => "F0_v012_baseline",
            FreshStrategy::F1DirectCarve => "F1_direct_carve",
            FreshStrategy::F2TwoPhaseExact => "F2_twophase_exact",
            FreshStrategy::F3DirectCarveCh0 => "F3_direct_carve_ch0",
            FreshStrategy::F4DirectCarveCh0Chunk256k => "F4_direct_carve_ch0_c256k",
            FreshStrategy::F5NegResizeCarve => "F5_neg_resize_carve",
        }
    }
}

/// Per-chunk primitive time/work inputs for fresh-output dependency simulation.
/// Units can be either dimensionless bytes (for pure work/span bounds) or milliseconds
/// (when populated from calibrated hardware primitive rates).
#[derive(Clone, Debug)]
pub struct FreshChunkWork {
    pub seq: usize,
    pub out_len: usize,
    pub token_bytes: usize,
    /// Pass-1 time (Huffman + RingLinear + TokenStream emit)
    pub pass1: f64,
    /// Serial `Carry::pass` / `resolve_phi_valid` handoff time
    pub handoff: f64,
    /// Chunk-0 1-pass direct decode + CRC time (without page faults or userspace zero-fill)
    pub direct1p: f64,
    /// Pass-2 replay + CRC time (without page faults or zero-fill)
    pub replay: f64,
    /// Intermediate `job.out` first-touch zero-fill + faults (F0 only, on first growth of slot)
    pub chunk_out_zero_fault: f64,
    /// Final `out` 4 KiB first-touch page-fault time for this chunk's `out_len` bytes
    pub final_fault: f64,
    /// Final `out` userspace `memset(0)` time for this chunk's `out_len` bytes (F0 t=1, F5)
    pub userspace_zero: f64,
    /// Serial `Output::write` `memcpy` (read `job.out` + write `out`) time (F0 t>=2)
    pub writer_memcpy: f64,
    /// Extra L3 eviction penalty on reading `TokenStream` back from DRAM (F2 only)
    pub l3_spill_penalty: f64,
    /// Spill copy time if `ISIZE` under-estimated `U` and this chunk spilled (F1/F3/F4/F5)
    pub spill_copy: f64,
    /// Whether this chunk spills due to `ISIZE < offset + out_len`
    pub is_spilled: bool,
}

#[derive(Clone, Debug)]
pub struct FreshScheduleResult {
    pub strategy: &'static str,
    pub threads: usize,
    pub threads_spawned: usize,
    pub finder_barrier: f64,
    pub pre_alloc_serial: f64,
    pub pipeline_makespan: f64,
    pub post_spill_serial: f64,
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
    pub stall_barrier: f64,
}

/// Simulate any of the 6 fresh-output strategies (`F0`..`F5`) with exact data/storage
/// dependencies:
/// - Finder barrier (`finder_total / min(threads, max(1, intervals - 1))`)
/// - Serial pre-allocation zero-fill/faults (`F5`)
/// - Chunk-0 1-pass direct overlap with Pass 1 of Chunks `1..T-1` (`F3`, `F4`)
/// - Bounded `cap = threads + 2` slots (`F0`, `F1`, `F3`, `F4`, `F5`) vs unbounded Phase-1 barrier (`F2`)
/// - Serial `Carry::pass` mutex hold in `drain()`
/// - Parallel direct `Replay` into disjoint `&mut [u8]` slices with parallel page faults (`F1`..`F5`)
///   vs `cap`-throttled `job.out` + serial `Output::write` copy/faults (`F0`)
/// - Post-scope serial spill stitching when `ISIZE` under-estimates `U`
pub fn simulate_fresh_strategy(
    strategy: FreshStrategy,
    chunks: &[FreshChunkWork],
    threads: usize,
    finder_total: f64,
    finder_intervals: usize,
    pre_serial_alloc: f64,
    thread_spawn_overhead: f64,
) -> FreshScheduleResult {
    let n = chunks.len();
    let threads = threads.max(1);
    let cap = threads + 2;

    if n == 0 {
        return FreshScheduleResult {
            strategy: strategy.name(),
            threads,
            threads_spawned: 0,
            finder_barrier: 0.0,
            pre_alloc_serial: pre_serial_alloc,
            pipeline_makespan: 0.0,
            post_spill_serial: 0.0,
            total_makespan: pre_serial_alloc,
            total_worker_work: 0.0,
            total_writer_work: 0.0,
            total_work: pre_serial_alloc,
            effective_parallelism: 1.0,
            worker_busy_frac: 0.0,
            writer_busy_frac: 0.0,
            stall_waiting_out_buf: 0.0,
            stall_waiting_slot: 0.0,
            stall_waiting_handoff: 0.0,
            stall_barrier: 0.0,
        };
    }

    // t == 1: all strategies use single-thread `decode_direct_vec` (zero threads spawned, zero finder)
    if threads == 1 {
        let direct_sum: f64 = chunks.iter().map(|c| c.direct1p).sum();
        let fault_sum: f64 = chunks.iter().map(|c| c.final_fault).sum();
        let zero_sum: f64 = match strategy {
            FreshStrategy::F0V012Baseline | FreshStrategy::F5NegResizeCarve => {
                chunks.iter().map(|c| c.userspace_zero).sum()
            }
            _ => 0.0, // `calloc` demand-zero eliminates userspace `memset(0)`!
        };
        let total = direct_sum + fault_sum + zero_sum;
        return FreshScheduleResult {
            strategy: strategy.name(),
            threads: 1,
            threads_spawned: 0,
            finder_barrier: 0.0,
            pre_alloc_serial: 0.0,
            pipeline_makespan: total,
            post_spill_serial: 0.0,
            total_makespan: total,
            total_worker_work: total,
            total_writer_work: 0.0,
            total_work: total,
            effective_parallelism: 1.0,
            worker_busy_frac: 1.0,
            writer_busy_frac: 0.0,
            stall_waiting_out_buf: 0.0,
            stall_waiting_slot: 0.0,
            stall_waiting_handoff: 0.0,
            stall_barrier: 0.0,
        };
    }

    let finder_workers = if finder_intervals > 1 {
        threads.min(finder_intervals - 1).max(1)
    } else {
        1
    };
    let finder_barrier = finder_total / finder_workers as f64;

    // Single-chunk stretch (n == 1) at t >= 2:
    // F0 enters `alone()` (2-pass M3a + Output::write); F3/F4 enter 1-pass direct; F1/F2/F5 direct carve
    if n == 1 {
        let c = &chunks[0];
        return match strategy {
            FreshStrategy::F0V012Baseline => {
                let w_worker = c.pass1 + c.handoff + c.chunk_out_zero_fault + c.replay;
                let w_writer = c.writer_memcpy + c.final_fault;
                let pipe = w_worker + w_writer;
                FreshScheduleResult {
                    strategy: strategy.name(),
                    threads,
                    threads_spawned: 0,
                    finder_barrier,
                    pre_alloc_serial: 0.0,
                    pipeline_makespan: pipe,
                    post_spill_serial: 0.0,
                    total_makespan: finder_barrier + pipe,
                    total_worker_work: w_worker,
                    total_writer_work: w_writer,
                    total_work: finder_total + pipe,
                    effective_parallelism: 1.0,
                    worker_busy_frac: 1.0 / threads as f64,
                    writer_busy_frac: if pipe > 0.0 { w_writer / pipe } else { 0.0 },
                    stall_waiting_out_buf: 0.0,
                    stall_waiting_slot: 0.0,
                    stall_waiting_handoff: 0.0,
                    stall_barrier: 0.0,
                }
            }
            FreshStrategy::F3DirectCarveCh0 | FreshStrategy::F4DirectCarveCh0Chunk256k => {
                // 1-chunk stretch runs 1-pass direct with zero thread spawn and calloc demand-zero!
                let pipe = c.direct1p + c.final_fault;
                FreshScheduleResult {
                    strategy: strategy.name(),
                    threads,
                    threads_spawned: 0,
                    finder_barrier,
                    pre_alloc_serial: 0.0,
                    pipeline_makespan: pipe,
                    post_spill_serial: 0.0,
                    total_makespan: finder_barrier + pipe,
                    total_worker_work: pipe,
                    total_writer_work: 0.0,
                    total_work: finder_total + pipe,
                    effective_parallelism: 1.0,
                    worker_busy_frac: 1.0 / threads as f64,
                    writer_busy_frac: 0.0,
                    stall_waiting_out_buf: 0.0,
                    stall_waiting_slot: 0.0,
                    stall_waiting_handoff: 0.0,
                    stall_barrier: 0.0,
                }
            }
            FreshStrategy::F1DirectCarve
            | FreshStrategy::F2TwoPhaseExact
            | FreshStrategy::F5NegResizeCarve => {
                let pre = if strategy == FreshStrategy::F5NegResizeCarve {
                    c.final_fault + c.userspace_zero
                } else {
                    0.0
                };
                let fault_in_replay = if strategy == FreshStrategy::F5NegResizeCarve {
                    0.0
                } else {
                    c.final_fault
                };
                let pipe = c.pass1 + c.handoff + c.replay + fault_in_replay;
                FreshScheduleResult {
                    strategy: strategy.name(),
                    threads,
                    threads_spawned: 0,
                    finder_barrier,
                    pre_alloc_serial: pre,
                    pipeline_makespan: pipe,
                    post_spill_serial: 0.0,
                    total_makespan: finder_barrier + pre + pipe,
                    total_worker_work: pipe,
                    total_writer_work: 0.0,
                    total_work: finder_total + pre + pipe,
                    effective_parallelism: 1.0,
                    worker_busy_frac: 1.0 / threads as f64,
                    writer_busy_frac: 0.0,
                    stall_waiting_out_buf: 0.0,
                    stall_waiting_slot: 0.0,
                    stall_waiting_handoff: 0.0,
                    stall_barrier: 0.0,
                }
            }
        };
    }

    // Multi-chunk (n >= 2) at t >= 2
    match strategy {
        FreshStrategy::F0V012Baseline => {
            // Exact v0.1.2 pipeline: `threads` spawned workers + 1 calling serial writer thread
            let cw: Vec<ChunkWork> = chunks
                .iter()
                .map(|c| ChunkWork {
                    seq: c.seq,
                    out_len: c.out_len,
                    comp_bytes: 0,
                    pass1_work: c.pass1,
                    handoff_work: c.handoff,
                    zero_work: c.chunk_out_zero_fault,
                    replay_work: c.replay,
                    write_work: c.writer_memcpy + c.final_fault,
                })
                .collect();
            let s = simulate_pipeline(&cw, threads, finder_total, finder_intervals, true);
            let spawn = threads as f64 * thread_spawn_overhead;
            FreshScheduleResult {
                strategy: strategy.name(),
                threads,
                threads_spawned: threads,
                finder_barrier: s.finder_barrier,
                pre_alloc_serial: spawn,
                pipeline_makespan: s.pipeline_makespan,
                post_spill_serial: 0.0,
                total_makespan: s.total_makespan + spawn,
                total_worker_work: s.total_worker_work,
                total_writer_work: s.total_writer_work,
                total_work: s.total_work + spawn,
                effective_parallelism: if s.total_makespan + spawn > 0.0 {
                    (s.total_work + spawn) / (s.total_makespan + spawn)
                } else {
                    1.0
                },
                worker_busy_frac: s.worker_busy_frac,
                writer_busy_frac: s.writer_busy_frac,
                stall_waiting_out_buf: s.stall_waiting_out_buf,
                stall_waiting_slot: s.stall_waiting_slot,
                stall_waiting_handoff: s.stall_waiting_handoff,
                stall_barrier: 0.0,
            }
        }
        FreshStrategy::F2TwoPhaseExact => {
            // Phase 1: all N chunks Pass 1 in parallel (no slot bound), then barrier + serial Carry,
            // then exact calloc(U), then Phase 2: all N chunks Replay + parallel faults in parallel.
            let threads_spawned = threads - 1;
            let spawn = threads_spawned as f64 * thread_spawn_overhead;

            // Phase 1 greedy LPT/FIFO over `threads` workers
            let mut w_end = vec![0.0f64; threads];
            let mut p1_work_sum = 0.0f64;
            for c in chunks {
                let (idx, &t_min) = w_end
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap();
                w_end[idx] = t_min + c.pass1;
                p1_work_sum += c.pass1;
            }
            let p1_makespan = w_end.iter().copied().fold(0.0f64, f64::max);
            let p1_barrier_idle = p1_makespan * threads as f64 - p1_work_sum;

            let serial_handoff: f64 = chunks.iter().map(|c| c.handoff).sum();

            // Phase 2 greedy FIFO over `threads` workers (with L3 spill penalty!)
            let mut w_end2 = vec![0.0f64; threads];
            let mut p2_work_sum = 0.0f64;
            for c in chunks {
                let (idx, &t_min) = w_end2
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap();
                let dur = c.replay + c.final_fault + c.l3_spill_penalty;
                w_end2[idx] = t_min + dur;
                p2_work_sum += dur;
            }
            let p2_makespan = w_end2.iter().copied().fold(0.0f64, f64::max);
            let p2_barrier_idle = p2_makespan * threads as f64 - p2_work_sum;

            let pipe = p1_makespan + serial_handoff + p2_makespan;
            let total_worker = p1_work_sum + serial_handoff + p2_work_sum;
            let total_work = finder_total + spawn + total_worker;
            let total_makespan = finder_barrier + spawn + pipe;
            FreshScheduleResult {
                strategy: strategy.name(),
                threads,
                threads_spawned,
                finder_barrier,
                pre_alloc_serial: spawn,
                pipeline_makespan: pipe,
                post_spill_serial: 0.0,
                total_makespan,
                total_worker_work: total_worker,
                total_writer_work: 0.0,
                total_work,
                effective_parallelism: if total_makespan > 0.0 {
                    total_work / total_makespan
                } else {
                    1.0
                },
                worker_busy_frac: if pipe > 0.0 {
                    total_worker / (threads as f64 * pipe)
                } else {
                    0.0
                },
                writer_busy_frac: 0.0,
                stall_waiting_out_buf: 0.0,
                stall_waiting_slot: 0.0,
                stall_waiting_handoff: serial_handoff * (threads.saturating_sub(1)) as f64,
                stall_barrier: p1_barrier_idle + p2_barrier_idle,
            }
        }
        FreshStrategy::F1DirectCarve
        | FreshStrategy::F3DirectCarveCh0
        | FreshStrategy::F4DirectCarveCh0Chunk256k
        | FreshStrategy::F5NegResizeCarve => {
            // Pipelined direct placement into `out` via safe `split_at_mut`:
            // - Calling thread participates as a worker (`threads - 1` spawned).
            // - ZERO `st.outs` intermediate buffers, ZERO serial writer loop!
            // - Replay priority > Start, immediately freeing Slot on Replay finish.
            // - For F3/F4: Worker 0 starts Chunk 0 direct 1-pass immediately at t=0 while
            //   Workers 1..T-1 run Pass 1 on chunks 1..T-1! Chunks 1..N-1 cannot commit/replay
            //   until Chunk 0 finishes and publishes Carry window + `rem = &mut out[L_0..]`.
            let use_ch0_direct = matches!(
                strategy,
                FreshStrategy::F3DirectCarveCh0 | FreshStrategy::F4DirectCarveCh0Chunk256k
            );
            let serial_resize = strategy == FreshStrategy::F5NegResizeCarve;
            let threads_spawned = threads - 1;
            let spawn = threads_spawned as f64 * thread_spawn_overhead;
            let pre_serial = if serial_resize {
                pre_serial_alloc
                    + chunks
                        .iter()
                        .filter(|c| !c.is_spilled)
                        .map(|c| c.final_fault + c.userspace_zero)
                        .sum::<f64>()
            } else {
                pre_serial_alloc
            };

            let mut now = 0.0f64;
            let mut free_slots = cap;
            let mut next_start = if use_ch0_direct { 1usize } else { 0usize };
            let mut committed = 0usize;
            let mut replayed_count = 0usize;

            let mut start_done = vec![false; n];
            let mut replay_queued = vec![false; n];
            let mut workers_busy: Vec<(f64, TaskKind)> = Vec::new();
            let mut worker_busy_time = 0.0f64;
            let mut stall_slot = 0.0f64;
            let mut stall_handoff = 0.0f64;
            let mut total_handoff = 0.0f64;

            // If F3/F4: dispatch Chunk 0 direct 1-pass on calling thread immediately!
            if use_ch0_direct {
                let c0 = &chunks[0];
                let f0 = if serial_resize { 0.0 } else { c0.final_fault };
                let dur0 = c0.direct1p + f0;
                workers_busy.push((dur0, TaskKind::Start(0)));
                worker_busy_time += dur0;
            }

            loop {
                // 1. Drain contiguous completed starts in order:
                //    - Chunk 0 in F3/F4 already finished direct decode+CRC (no replay needed, zero Carry::pass!)
                //    - All other chunks run Carry::pass serially and immediately carve `&mut [u8]` for Replay!
                while committed < n && start_done[committed] {
                    if use_ch0_direct && committed == 0 {
                        replayed_count += 1;
                    } else {
                        now += chunks[committed].handoff;
                        total_handoff += chunks[committed].handoff;
                        replay_queued[committed] = true;
                    }
                    committed += 1;
                }

                // 2. Dispatch idle workers: Replay > Start (NO `free_outs` or `written + cap` throttle!)
                while workers_busy.len() < threads {
                    if let Some(seq) = replay_queued.iter().position(|&q| q) {
                        replay_queued[seq] = false;
                        let c = &chunks[seq];
                        let fault_t = if serial_resize {
                            0.0
                        } else if c.is_spilled {
                            c.chunk_out_zero_fault // spilled chunk replays into fallback Vec
                        } else {
                            c.final_fault
                        };
                        let dur = c.replay + fault_t;
                        workers_busy.push((now + dur, TaskKind::Replay(seq)));
                        worker_busy_time += dur;
                        continue;
                    }
                    if next_start < n && free_slots > 0 {
                        let seq = next_start;
                        next_start += 1;
                        free_slots -= 1;
                        let dur = chunks[seq].pass1;
                        workers_busy.push((now + dur, TaskKind::Start(seq)));
                        worker_busy_time += dur;
                        continue;
                    }
                    break;
                }

                if replayed_count == n && workers_busy.is_empty() {
                    break;
                }

                let next_t = workers_busy
                    .iter()
                    .map(|&(t, _)| t)
                    .fold(f64::INFINITY, f64::min);
                assert!(next_t.is_finite(), "direct-carve scheduler deadlock!");
                let dt = (next_t - now).max(0.0);
                let idle = threads - workers_busy.len();
                if idle > 0 && dt > 0.0 {
                    let area = idle as f64 * dt;
                    if next_start < n && free_slots == 0 {
                        stall_slot += area;
                    } else {
                        stall_handoff += area;
                    }
                }
                now = next_t;

                let mut i = 0;
                while i < workers_busy.len() {
                    if workers_busy[i].0 <= now + 1e-12 {
                        let (_, kind) = workers_busy.swap_remove(i);
                        match kind {
                            TaskKind::Start(seq) => {
                                start_done[seq] = true;
                            }
                            TaskKind::Replay(_seq) => {
                                free_slots += 1;
                                replayed_count += 1;
                            }
                        }
                    } else {
                        i += 1;
                    }
                }
            }

            let post_spill: f64 = chunks
                .iter()
                .filter(|c| c.is_spilled)
                .map(|c| c.spill_copy + c.final_fault)
                .sum();
            let total_worker = worker_busy_time + total_handoff;
            let total_work = finder_total + spawn + pre_serial + total_worker + post_spill;
            let total_makespan = finder_barrier + spawn + pre_serial + now + post_spill;
            FreshScheduleResult {
                strategy: strategy.name(),
                threads,
                threads_spawned,
                finder_barrier,
                pre_alloc_serial: spawn + pre_serial,
                pipeline_makespan: now,
                post_spill_serial: post_spill,
                total_makespan,
                total_worker_work: total_worker,
                total_writer_work: post_spill,
                total_work,
                effective_parallelism: if total_makespan > 0.0 {
                    total_work / total_makespan
                } else {
                    1.0
                },
                worker_busy_frac: if now > 0.0 {
                    total_worker / (threads as f64 * now)
                } else {
                    0.0
                },
                writer_busy_frac: if total_makespan > 0.0 {
                    post_spill / total_makespan
                } else {
                    0.0
                },
                stall_waiting_out_buf: 0.0,
                stall_waiting_slot: stall_slot,
                stall_waiting_handoff: stall_handoff,
                stall_barrier: 0.0,
            }
        }
    }
}
