//! Critical-path, worker-handoff, synchronization, and allocation/drop DAG projector (`dag 1`).
//!
//! Decoder-agnostic: reads a chunk/task DAG (`dag 1` text format) describing per-chunk stage
//! durations, precedence (finder barrier vs pipelined, serial window chain, pass-2/replay, ordered
//! commit/CRC), bounded in-flight `cap` backpressure, worker topology (`t` workers with optional
//! extra coordinator thread), cross-core cache-line coherence transfers, and explicit output
//! memory modes (`streaming_reused` vs `fresh_contiguous` with separate `call_only` and
//! `drop_included` accounting).
//!
//! Runs a deterministic discrete-event list scheduler and computes:
//! - `wall_us`, `call_only_us`, `drop_included_us`, `gbs_call`, `gbs_drop`
//! - `mean_active_workers` (genuine time-averaged busy workers, strictly bounded by pool size)
//! - `peak_active_workers`, `idle_frac`, `eff_parallelism`
//! - Critical-path traceback decomposed by stage (`finder`, `pass1`, `window`, `pass2`, `crc`,
//!   `coherence`, `sync_lock`, `alloc_touch`, `drop_munmap`).

use std::collections::VecDeque;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinderMode {
    Barrier,
    Pipelined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputMode {
    StreamingReused,
    FreshCalloc4k,
    FreshMadvHugepage,
    FreshMapHugetlb,
}

impl OutputMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "stream" | "streaming" | "streaming_reused" => Ok(OutputMode::StreamingReused),
            "fresh" | "fresh_calloc_4k" | "calloc_4k" => Ok(OutputMode::FreshCalloc4k),
            "fresh_thp" | "madv_hugepage" => Ok(OutputMode::FreshMadvHugepage),
            "fresh_hugetlb" | "map_hugetlb" => Ok(OutputMode::FreshMapHugetlb),
            _ => Err(format!("unknown output mode: {s}")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            OutputMode::StreamingReused => "streaming_reused",
            OutputMode::FreshCalloc4k => "fresh_calloc_4k",
            OutputMode::FreshMadvHugepage => "fresh_madv_hugepage",
            OutputMode::FreshMapHugetlb => "fresh_map_hugetlb",
        }
    }

    pub fn is_fresh(self) -> bool {
        !matches!(self, OutputMode::StreamingReused)
    }
}

/// Worker coordination / wakeup model (v3 upgrade; default preserves CP9 behavior).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordModel {
    /// W3/W5 streaming condvar `notify_all()` broadcast wakeups.
    BroadcastCoord,
    /// W6-M2 targeted `notify_one()` wakeups with worker cap.
    TargetedW6,
    /// Fresh-mode lock-free chunk dispatch without broadcast wakeups.
    LockFreeFresh,
}

impl CoordModel {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "broadcast" | "broadcast_coord" => Ok(CoordModel::BroadcastCoord),
            "targeted_w6" | "targeted" => Ok(CoordModel::TargetedW6),
            "lockfree_fresh" | "lockfree" => Ok(CoordModel::LockFreeFresh),
            _ => Err(format!("unknown coord model: {s}")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CoordModel::BroadcastCoord => "broadcast_coord",
            CoordModel::TargetedW6 => "targeted_w6",
            CoordModel::LockFreeFresh => "lockfree_fresh",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChunkSpec {
    pub id: usize,
    pub gz_bytes: u64,
    pub raw_bytes: u64,
    pub finder_us: f64,
    pub pass1_us: f64,
    pub win_us: f64,
    pub pass2_us: f64,
    pub crc_us: f64,
    /// Cache lines transferred when handing the 32 KiB window to the next chunk.
    pub win_coh_lines: u64,
    /// Cache lines transferred when handing pass-1 symbols/tokens to another worker for pass-2.
    pub tok_coh_lines: u64,
    /// True if chunk is processed directly to bytes in pass 1 (no pass 2).
    pub direct: bool,
    /// Gzip member index (0-based). Real binaries decode members sequentially with fresh history.
    pub member_id: usize,
}

#[derive(Clone, Debug)]
pub struct DagSpec {
    pub name: String,
    pub workers: usize,
    pub extra_coordinator: bool,
    pub cap: usize,
    pub finder_mode: FinderMode,
    pub total_raw_bytes: u64,
    pub total_gz_bytes: u64,
    pub spawn_us: f64,
    pub chunks: Vec<ChunkSpec>,
}

impl DagSpec {
    /// Parse a `dag 1` text file.
    pub fn read(path: &Path) -> Result<Self, String> {
        let txt = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&txt)
    }

    pub fn parse(txt: &str) -> Result<Self, String> {
        let mut lines = txt.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        let first = lines.next().ok_or("empty dag file")?;
        if first != "dag 1" {
            return Err(format!("expected 'dag 1', got '{first}'"));
        }
        let mut name = String::from("unnamed");
        let mut workers = 1usize;
        let mut extra_coordinator = false;
        let mut cap = 0usize;
        let mut finder_mode = FinderMode::Barrier;
        let mut total_raw_bytes = 0u64;
        let mut total_gz_bytes = 0u64;
        let mut spawn_us = 0.0f64;
        let mut chunks = Vec::new();
        let mut in_chunks = false;

        for line in lines {
            if line == "end" {
                break;
            }
            if line == "chunks" {
                in_chunks = true;
                continue;
            }
            if !in_chunks {
                let mut p = line.split_whitespace();
                let k = p.next().unwrap_or("");
                let v = p.next().ok_or_else(|| format!("missing value for {k}"))?;
                match k {
                    "name" => name = v.to_string(),
                    "workers" => workers = v.parse().map_err(|e| format!("workers: {e}"))?,
                    "extra_coordinator" => {
                        extra_coordinator = match v {
                            "1" | "true" => true,
                            "0" | "false" => false,
                            _ => return Err(format!("extra_coordinator: {v}")),
                        };
                    }
                    "cap" => cap = v.parse().map_err(|e| format!("cap: {e}"))?,
                    "finder_mode" => {
                        finder_mode = match v {
                            "barrier" => FinderMode::Barrier,
                            "pipelined" => FinderMode::Pipelined,
                            _ => return Err(format!("finder_mode: {v}")),
                        };
                    }
                    "total_raw_bytes" => {
                        total_raw_bytes = v.parse().map_err(|e| format!("total_raw_bytes: {e}"))?
                    }
                    "total_gz_bytes" => {
                        total_gz_bytes = v.parse().map_err(|e| format!("total_gz_bytes: {e}"))?
                    }
                    "spawn_us" => spawn_us = v.parse().map_err(|e| format!("spawn_us: {e}"))?,
                    _ => {}
                }
            } else {
                // chunk: id gz_bytes raw_bytes finder_us pass1_us win_us pass2_us crc_us win_coh_lines tok_coh_lines direct [member_id]
                let p: Vec<&str> = line.split_whitespace().collect();
                if p.len() < 11 {
                    return Err(format!("chunk line needs 11 fields, got {}: {line}", p.len()));
                }
                let member_id = if p.len() >= 12 {
                    p[11].parse().map_err(|e| format!("member_id: {e}"))?
                } else {
                    0
                };
                chunks.push(ChunkSpec {
                    id: p[0].parse().map_err(|e| format!("id: {e}"))?,
                    gz_bytes: p[1].parse().map_err(|e| format!("gz_bytes: {e}"))?,
                    raw_bytes: p[2].parse().map_err(|e| format!("raw_bytes: {e}"))?,
                    finder_us: p[3].parse().map_err(|e| format!("finder_us: {e}"))?,
                    pass1_us: p[4].parse().map_err(|e| format!("pass1_us: {e}"))?,
                    win_us: p[5].parse().map_err(|e| format!("win_us: {e}"))?,
                    pass2_us: p[6].parse().map_err(|e| format!("pass2_us: {e}"))?,
                    crc_us: p[7].parse().map_err(|e| format!("crc_us: {e}"))?,
                    win_coh_lines: p[8].parse().map_err(|e| format!("win_coh_lines: {e}"))?,
                    tok_coh_lines: p[9].parse().map_err(|e| format!("tok_coh_lines: {e}"))?,
                    direct: matches!(p[10], "1" | "true"),
                    member_id,
                });
            }
        }
        if total_raw_bytes == 0 {
            total_raw_bytes = chunks.iter().map(|c| c.raw_bytes).sum();
        }
        if total_gz_bytes == 0 {
            total_gz_bytes = chunks.iter().map(|c| c.gz_bytes).sum();
        }
        let workers = workers.max(1);
        let cap = if cap == 0 { workers + 2 } else { cap };
        Ok(DagSpec {
            name,
            workers,
            extra_coordinator,
            cap,
            finder_mode,
            total_raw_bytes,
            total_gz_bytes,
            spawn_us,
            chunks,
        })
    }
}

#[derive(Clone, Debug)]
pub struct CritParams {
    pub mode: OutputMode,
    /// Cross-core ring-bus coherence handoff latency per 64B cache line (ns).
    pub coh_ns_per_line: f64,
    /// Mutex/condvar transition cost per chunk handoff (us).
    pub lock_us: f64,
    /// Serialized 4 KiB page-fault lock ceiling (ns per 4 KiB fault) for fresh calloc_4k.
    pub pf_4k_lock_ns: f64,
    /// Parallel user-space page zeroing / touch cost (ns per byte) for calloc_4k.
    pub pf_4k_touch_ns_per_b: f64,
    /// Steady-state THP fault cost (ns per byte) for madv_hugepage (note: bimodal compaction risk!).
    pub thp_ns_per_b: f64,
    /// Pre-reserved hugetlb fault cost (ns per byte) for map_hugetlb.
    pub hugetlb_ns_per_b: f64,
    /// Drop / munmap + TLB shootdown cost (ns per byte).
    pub munmap_ns_per_b: f64,
    /// Optional streaming output sink copy cost (ns per byte).
    pub sink_copy_ns_per_b: f64,
    /// Per-thread warm-pool first-touch amortization (for streaming mode, 0 if pre-warmed).
    pub pool_warmup_pages_4k: u64,
    /// Apply active-core-count clock throttling: ghz(active) = max(ghz_all, ghz_1 - slope*(active-1)).
    pub ghz_1core: f64,
    pub ghz_all_core: f64,
    pub physical_cores: usize,
    pub smt_gain: f64,
    /// v3 coordination model (default BroadcastCoord preserves CP9 behavior).
    pub coord_model: CoordModel,
    /// v3 auxiliary buffer bytes faulted inside fresh processes (0 = legacy CP9 behavior).
    pub aux_bytes: u64,
    /// v3 separate THP munmap cost (ns/B); 0.0 falls back to `munmap_ns_per_b` for compatibility.
    pub munmap_thp_ns_per_b: f64,
    /// v3 multi-thread THP fault contention multiplier slope per worker above 1.
    pub thp_contention_slope: f64,
    /// v3: allow 4 KiB page faults to parallelize across workers instead of hard serialized lock floor.
    pub pf_4k_parallelizable: bool,
    /// v3 per-chunk broadcast wakeup contention cost scaled by waiting workers (us, BroadcastCoord).
    pub broadcast_wakeup_us: f64,
    /// v3 per-chunk targeted wakeup cost (us, TargetedW6).
    pub targeted_wakeup_us: f64,
}

impl Default for CritParams {
    fn default() -> Self {
        // Provisional i9-10900K defaults (must be labelled provisional until i9 calibration!)
        CritParams {
            mode: OutputMode::StreamingReused,
            coh_ns_per_line: 40.0,
            lock_us: 1.5,
            pf_4k_lock_ns: 300.0,
            pf_4k_touch_ns_per_b: 0.12,
            thp_ns_per_b: 0.015,
            hugetlb_ns_per_b: 0.008,
            munmap_ns_per_b: 0.045,
            sink_copy_ns_per_b: 0.0,
            pool_warmup_pages_4k: 0,
            ghz_1core: 5.2,
            ghz_all_core: 4.9,
            physical_cores: 10,
            smt_gain: 1.22,
            coord_model: CoordModel::BroadcastCoord,
            aux_bytes: 0,
            munmap_thp_ns_per_b: 0.0,
            thp_contention_slope: 0.0,
            pf_4k_parallelizable: false,
            broadcast_wakeup_us: 0.0,
            targeted_wakeup_us: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Finder,
    Pass1,
    Window,
    Pass2,
    CrcCommit,
}

#[derive(Clone, Debug)]
struct Task {
    chunk: usize,
    stage: Stage,
    dur_us: f64,
    /// Worker index assigned at completion (None until scheduled).
    worker: Option<usize>,
    start_us: f64,
    end_us: f64,
    done: bool,
    preds: Vec<(usize, f64)>, // (task_idx, edge_overhead_us)
    crit_pred: Option<(usize, f64)>,
    on_coord: bool,
}

#[derive(Clone, Debug)]
pub struct CritReport {
    pub name: String,
    pub mode: String,
    pub workers_requested: usize,
    pub total_threads: usize,
    pub cap: usize,
    pub n_chunks: usize,
    pub total_raw_bytes: u64,
    pub spawn_us: f64,
    pub decode_wall_us: f64,
    pub alloc_touch_us: f64,
    pub sink_copy_us: f64,
    pub drop_munmap_us: f64,
    pub call_only_us: f64,
    pub drop_included_us: f64,
    pub gbs_call: f64,
    pub gbs_drop: f64,
    pub total_work_us: f64,
    pub mean_active_workers: f64,
    pub peak_active_workers: usize,
    pub idle_frac: f64,
    pub eff_parallelism: f64,
    pub total_coherence_us: f64,
    pub total_sync_lock_us: f64,
    pub cp_finder_us: f64,
    pub cp_pass1_us: f64,
    pub cp_window_us: f64,
    pub cp_pass2_us: f64,
    pub cp_crc_us: f64,
    pub cp_coherence_us: f64,
    pub cp_wait_us: f64,
    pub thp_caveat: Option<String>,
}

/// Simulate the chunk DAG with discrete-event list scheduling.
pub fn project(dag: &DagSpec, p: &CritParams) -> CritReport {
    let n = dag.chunks.len();
    let total_threads = dag.workers + usize::from(dag.extra_coordinator);
    let raw = dag.total_raw_bytes.max(1) as f64;
    if n == 0 {
        return CritReport {
            name: dag.name.clone(),
            mode: p.mode.name().into(),
            workers_requested: dag.workers,
            total_threads,
            cap: dag.cap,
            n_chunks: 0,
            total_raw_bytes: dag.total_raw_bytes,
            spawn_us: 0.0,
            decode_wall_us: 0.0,
            alloc_touch_us: 0.0,
            sink_copy_us: 0.0,
            drop_munmap_us: 0.0,
            call_only_us: 0.0,
            drop_included_us: 0.0,
            gbs_call: 0.0,
            gbs_drop: 0.0,
            total_work_us: 0.0,
            mean_active_workers: 0.0,
            peak_active_workers: 0,
            idle_frac: 1.0,
            eff_parallelism: 0.0,
            total_coherence_us: 0.0,
            total_sync_lock_us: 0.0,
            cp_finder_us: 0.0,
            cp_pass1_us: 0.0,
            cp_window_us: 0.0,
            cp_pass2_us: 0.0,
            cp_crc_us: 0.0,
            cp_coherence_us: 0.0,
            cp_wait_us: 0.0,
            thp_caveat: None,
        };
    }

    // Effective worker throughput scaling when logical workers exceed physical cores (SMT).
    // Tasks keep their nominal single-core durations up to `physical_cores`; above that we
    // cap concurrent worker execution slots at `eff_slots` and report both requested and active.
    let eff_workers = if dag.workers <= p.physical_cores {
        dag.workers as f64
    } else {
        let extra = (dag.workers - p.physical_cores) as f64;
        let max_extra = p.physical_cores as f64;
        p.physical_cores as f64 * (1.0 + (p.smt_gain - 1.0) * (extra / max_extra).min(1.0))
    };
    let time_scale_for_active = |active_workers: usize| -> f64 {
        // When SMT cores share pipelines, each active logical worker runs slower.
        if active_workers <= p.physical_cores || p.physical_cores == 0 {
            1.0
        } else {
            let extra = (active_workers - p.physical_cores) as f64;
            let max_extra = p.physical_cores as f64;
            let eff_active = p.physical_cores as f64 * (1.0 + (p.smt_gain - 1.0) * (extra / max_extra).min(1.0));
            ((active_workers as f64) / eff_active.max(1.0)).max(1.0)
        }
    };
    let _ = eff_workers;

    // Build task graph: 5 slots per chunk (Finder, Pass1, Window, Pass2, CrcCommit)
    let mut tasks: Vec<Task> = Vec::with_capacity(n * 5);
    let idx = |c: usize, st: Stage| -> usize {
        c * 5
            + match st {
                Stage::Finder => 0,
                Stage::Pass1 => 1,
                Stage::Window => 2,
                Stage::Pass2 => 3,
                Stage::CrcCommit => 4,
            }
    };
    let coh_us = |lines: u64| lines as f64 * p.coh_ns_per_line / 1000.0;

    for c in &dag.chunks {
        let k = c.id;
        // 0: Finder
        tasks.push(Task {
            chunk: k,
            stage: Stage::Finder,
            dur_us: c.finder_us,
            worker: None,
            start_us: 0.0,
            end_us: 0.0,
            done: false,
            preds: vec![],
            crit_pred: None,
            on_coord: false,
        });
        // 1: Pass1
        tasks.push(Task {
            chunk: k,
            stage: Stage::Pass1,
            dur_us: c.pass1_us,
            worker: None,
            start_us: 0.0,
            end_us: 0.0,
            done: false,
            preds: vec![],
            crit_pred: None,
            on_coord: false,
        });
        // 2: Window composition (serial chain)
        tasks.push(Task {
            chunk: k,
            stage: Stage::Window,
            dur_us: c.win_us,
            worker: None,
            start_us: 0.0,
            end_us: 0.0,
            done: false,
            preds: vec![],
            crit_pred: None,
            on_coord: dag.extra_coordinator,
        });
        // 3: Pass2 / replay
        tasks.push(Task {
            chunk: k,
            stage: Stage::Pass2,
            dur_us: if c.direct { 0.0 } else { c.pass2_us },
            worker: None,
            start_us: 0.0,
            end_us: 0.0,
            done: false,
            preds: vec![],
            crit_pred: None,
            on_coord: false,
        });
        // 4: CRC / ordered write commit
        tasks.push(Task {
            chunk: k,
            stage: Stage::CrcCommit,
            dur_us: c.crc_us,
            worker: None,
            start_us: 0.0,
            end_us: 0.0,
            done: false,
            preds: vec![],
            crit_pred: None,
            on_coord: dag.extra_coordinator,
        });
    }

    let mut total_sync_lock_us = 0.0;
    let mut total_coherence_us = 0.0;
    // Track member boundaries: real binaries decode gzip members sequentially with empty history.
    let mut member_finder_ids: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    let mut member_chunk_count: std::collections::HashMap<usize, usize> =
        std::collections::HashMap::new();
    for k in 0..n {
        let mid = dag.chunks[k].member_id;
        member_finder_ids
            .entry(mid)
            .or_default()
            .push(idx(k, Stage::Finder));
        *member_chunk_count.entry(mid).or_insert(0) += 1;
    }

    for k in 0..n {
        let c = &dag.chunks[k];
        let same_member_prev = k > 0 && dag.chunks[k - 1].member_id == c.member_id;
        let m_chunks = *member_chunk_count.get(&c.member_id).unwrap_or(&1);

        // Real binaries wait for the previous member's trailer CRC/ISIZE commit before starting
        // chunk discovery / decode of the next member.
        if k > 0 && !same_member_prev {
            tasks[idx(k, Stage::Finder)]
                .preds
                .push((idx(k - 1, Stage::CrcCommit), 0.0));
        }

        // Pass1 depends on finder (all finders in the SAME member in barrier mode, own finder in pipelined mode)
        if dag.finder_mode == FinderMode::Barrier {
            if let Some(fids) = member_finder_ids.get(&c.member_id) {
                for &fid in fids {
                    if dag.chunks[fid / 5].finder_us > 0.0 {
                        tasks[idx(k, Stage::Pass1)].preds.push((fid, 0.0));
                    }
                }
            }
            if k > 0 && !same_member_prev {
                tasks[idx(k, Stage::Pass1)]
                    .preds
                    .push((idx(k - 1, Stage::CrcCommit), 0.0));
            }
        } else {
            tasks[idx(k, Stage::Pass1)]
                .preds
                .push((idx(k, Stage::Finder), 0.0));
        }

        // Window k depends on Pass1 k and (if same member) Window k-1
        let lock_win = if dag.workers > 1 && m_chunks > 1 && c.win_us > 0.0 {
            p.lock_us
        } else {
            0.0
        };
        let coh_win = if dag.workers > 1 && same_member_prev {
            coh_us(c.win_coh_lines)
        } else {
            0.0
        };
        tasks[idx(k, Stage::Window)]
            .preds
            .push((idx(k, Stage::Pass1), lock_win));
        total_sync_lock_us += lock_win;
        if same_member_prev {
            tasks[idx(k, Stage::Window)]
                .preds
                .push((idx(k - 1, Stage::Window), coh_win));
            total_coherence_us += coh_win;
        }

        // Pass2 k depends on Pass1 k and (if same member and not direct) Window k-1
        let lock_p2 = if dag.workers > 1 && m_chunks > 1 && !c.direct && c.pass2_us > 0.0 {
            p.lock_us
        } else {
            0.0
        };
        let coh_tok = if dag.workers > 1 && same_member_prev && !c.direct {
            coh_us(c.tok_coh_lines)
        } else {
            0.0
        };
        tasks[idx(k, Stage::Pass2)]
            .preds
            .push((idx(k, Stage::Pass1), lock_p2));
        total_sync_lock_us += lock_p2;
        if same_member_prev && !c.direct {
            tasks[idx(k, Stage::Pass2)]
                .preds
                .push((idx(k - 1, Stage::Window), coh_tok));
            total_coherence_us += coh_tok;
        }

        // Ordered CRC/commit k depends on Pass2 k (or Pass1 k) and previous commit k-1.
        // On a 1-chunk member there is no pipeline overlap between window extraction and commit.
        let lock_c = if dag.workers > 1 && m_chunks > 1 && c.crc_us > 0.0 {
            p.lock_us
        } else {
            0.0
        };
        tasks[idx(k, Stage::CrcCommit)]
            .preds
            .push((idx(k, Stage::Pass2), lock_c));
        if m_chunks == 1 {
            tasks[idx(k, Stage::CrcCommit)]
                .preds
                .push((idx(k, Stage::Window), 0.0));
        }
        total_sync_lock_us += lock_c;
        if k > 0 {
            tasks[idx(k, Stage::CrcCommit)]
                .preds
                .push((idx(k - 1, Stage::CrcCommit), 0.0));
        }
    }

    // Discrete-event list scheduler with bounded `cap` backpressure on Pass1 chunks.
    let spawn = if dag.workers > 1 && n > 1 { dag.spawn_us } else { 0.0 };
    let pool_workers = dag.workers.min(n).max(1);
    let mut worker_free = vec![spawn; pool_workers];
    let mut coord_free = spawn;
    let mut remaining = tasks.len();
    let mut consumed = 0usize; // chunks committed through CrcCommit
    let mut active_intervals: Vec<(f64, f64)> = Vec::with_capacity(tasks.len());
    let mut scheduled = vec![false; tasks.len()];
    let mut ready_order: VecDeque<usize> = VecDeque::new();

    // Helper: earliest time all predecessors of t are done (plus edge overhead)
    let preds_ready = |t: &Task, tasks: &[Task]| -> Option<(f64, usize, f64)> {
        let mut best_t = spawn;
        let mut best_p = usize::MAX;
        let mut best_e = 0.0;
        for &(pi, e) in &t.preds {
            if !tasks[pi].done {
                return None;
            }
            let arr = tasks[pi].end_us + e;
            if arr >= best_t {
                best_t = arr;
                best_p = pi;
                best_e = e;
            }
        }
        Some((best_t, best_p, best_e))
    };

    // Priority: Finder -> CrcCommit -> Window -> Pass2 -> Pass1 (mirrors upigz's Resolve-first rule)
    let prio = |s: Stage| -> u8 {
        match s {
            Stage::Finder => 0,
            Stage::CrcCommit => 1,
            Stage::Window => 2,
            Stage::Pass2 => 3,
            Stage::Pass1 => 4,
        }
    };

    // Track in-flight completion times to advance deterministically
    while remaining > 0 {
        // Gather all unscheduled tasks whose predecessors are done and satisfy `cap`
        ready_order.clear();
        let mut cands: Vec<(u8, usize, usize, f64, usize, f64)> = Vec::new();
        for (ti, t) in tasks.iter().enumerate() {
            if scheduled[ti] {
                continue;
            }
            if t.stage == Stage::Pass1 && t.chunk >= consumed + dag.cap {
                continue;
            }
            if let Some((arr, bp, be)) = preds_ready(t, &tasks) {
                cands.push((prio(t.stage), t.chunk, ti, arr, bp, be));
            }
        }
        if cands.is_empty() {
            // Shouldn't happen for acyclic DAG; break defensively
            break;
        }
        // Choose candidate with earliest feasible start time (ties broken by priority, then chunk id)
        let mut best_pick: Option<(f64, u8, usize, usize, usize, usize, f64, bool)> = None;
        for (pr, ch, ti, arr, bp, be) in cands {
            let on_c = tasks[ti].on_coord && dag.extra_coordinator;
            let (st, w_idx) = if on_c {
                (coord_free.max(arr), dag.workers)
            } else {
                // Find earliest free worker (preferring predecessor's worker on ties for cache locality)
                let pref = if bp != usize::MAX { tasks[bp].worker } else { None };
                let mut bw = 0usize;
                let mut bs = worker_free[0].max(arr);
                for (wi, &wf) in worker_free.iter().enumerate().skip(1) {
                    let s = wf.max(arr);
                    if s + 1e-12 < bs || ((s - bs).abs() <= 1e-12 && Some(wi) == pref) {
                        bs = s;
                        bw = wi;
                    }
                }
                (bs, bw)
            };
            let key = (st, pr, ch, ti, w_idx, bp, be, on_c);
            let better = match best_pick {
                None => true,
                Some(ref cur) => {
                    key.0 + 1e-12 < cur.0
                        || ((key.0 - cur.0).abs() <= 1e-12 && (key.1, key.2) < (cur.1, cur.2))
                }
            };
            if better {
                best_pick = Some(key);
            }
        }

        let (start, _pr, _ch, ti, w_idx, bp, be, on_c) = best_pick.unwrap();
        let active_now = if on_c {
            1
        } else {
            worker_free.iter().filter(|&&wf| wf > start + 1e-9).count() + 1
        };
        let dur_eff = if tasks[ti].dur_us <= 0.0 {
            0.0
        } else if on_c {
            tasks[ti].dur_us
        } else {
            tasks[ti].dur_us * time_scale_for_active(active_now.min(dag.workers))
        };
        let end = start + dur_eff;
        let t = &mut tasks[ti];
        t.start_us = start;
        t.end_us = end;
        t.worker = Some(w_idx);
        t.done = true;
        t.crit_pred = if bp == usize::MAX { None } else { Some((bp, be)) };
        scheduled[ti] = true;
        remaining -= 1;

        if dur_eff > 0.0 {
            active_intervals.push((start, end));
        }
        if on_c {
            coord_free = end;
        } else {
            worker_free[w_idx] = end;
        }
        if tasks[ti].stage == Stage::CrcCommit {
            // Advance contiguous consumed cursor
            while consumed < n && tasks[idx(consumed, Stage::CrcCommit)].done {
                consumed += 1;
            }
        }
    }

    let decode_wall_us = tasks.iter().map(|t| t.end_us).fold(spawn, f64::max);
    let total_work_us: f64 = tasks.iter().map(|t| t.end_us - t.start_us).sum();

    // Sweep intervals to compute exact peak active workers
    let mut events: Vec<(f64, i32)> = Vec::with_capacity(active_intervals.len() * 2);
    for &(s, e) in &active_intervals {
        events.push((s, 1));
        events.push((e, -1));
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut cur_act: i32 = 0;
    let mut peak_active: usize = 0;
    for (_, d) in events {
        cur_act += d;
        if cur_act > 0 {
            peak_active = peak_active.max(cur_act as usize);
        }
    }

    let active_wall = (decode_wall_us - spawn).max(1e-9);
    let mean_active_workers = (total_work_us / decode_wall_us.max(1e-9)).min(total_threads as f64);
    let idle_frac = (1.0 - (total_work_us / (total_threads as f64 * active_wall))).clamp(0.0, 1.0);
    let eff_parallelism = if n > 0 {
        let nominal_work: f64 = tasks.iter().map(|t| t.dur_us).sum();
        nominal_work / decode_wall_us.max(1e-9)
    } else {
        0.0
    };

    // Critical path traceback from the finishing task
    let mut cp_finder_us = 0.0;
    let mut cp_pass1_us = 0.0;
    let mut cp_window_us = 0.0;
    let mut cp_pass2_us = 0.0;
    let mut cp_crc_us = 0.0;
    let mut cp_coherence_us = 0.0;
    let mut cp_wait_us = 0.0;
    if let Some((last_ti, _)) = tasks
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.end_us.total_cmp(&b.1.end_us))
    {
        let mut cur = Some(last_ti);
        while let Some(ti) = cur {
            let t = &tasks[ti];
            let d = t.end_us - t.start_us;
            match t.stage {
                Stage::Finder => cp_finder_us += d,
                Stage::Pass1 => cp_pass1_us += d,
                Stage::Window => cp_window_us += d,
                Stage::Pass2 => cp_pass2_us += d,
                Stage::CrcCommit => cp_crc_us += d,
            }
            if let Some((pi, edge)) = t.crit_pred {
                cp_coherence_us += edge;
                let gap = (t.start_us - (tasks[pi].end_us + edge)).max(0.0);
                cp_wait_us += gap;
                cur = Some(pi);
            } else {
                cp_wait_us += (t.start_us - spawn).max(0.0);
                cur = None;
            }
        }
    }

    // Separate output memory mode accounting: streaming_reused vs fresh_contiguous
    let fault_bytes = raw + p.aux_bytes as f64;
    let pages_4k = (dag.total_raw_bytes.saturating_add(p.aux_bytes) + 4095) / 4096;
    let eff_thp_munmap = if p.munmap_thp_ns_per_b > 0.0 {
        p.munmap_thp_ns_per_b
    } else {
        p.munmap_ns_per_b
    };
    let thp_contention = 1.0 + p.thp_contention_slope.max(0.0) * (dag.workers.saturating_sub(1) as f64);
    let mut thp_caveat = None;
    let (alloc_touch_us, sink_copy_us, drop_munmap_us) = match p.mode {
        OutputMode::StreamingReused => {
            let warm = if p.pool_warmup_pages_4k > 0 {
                p.pool_warmup_pages_4k as f64 * p.pf_4k_lock_ns / 1000.0
            } else {
                0.0
            };
            let sink = raw * p.sink_copy_ns_per_b / 1000.0;
            (warm, sink, 0.0)
        }
        OutputMode::FreshCalloc4k => {
            let par_w = eff_workers.max(1.0);
            let lock_floor_us = if p.pf_4k_parallelizable {
                (pages_4k as f64 * p.pf_4k_lock_ns / 1000.0) / par_w
            } else {
                pages_4k as f64 * p.pf_4k_lock_ns / 1000.0
            };
            let par_touch_us = (fault_bytes * p.pf_4k_touch_ns_per_b / 1000.0) / par_w;
            let alloc = lock_floor_us.max(par_touch_us);
            let drop_us = raw * p.munmap_ns_per_b / 1000.0;
            (alloc, 0.0, drop_us)
        }
        OutputMode::FreshMadvHugepage => {
            thp_caveat = Some(
                "madv_hugepage uses steady-state 2 MiB fault latency; real hosts show bimodal compaction/defrag spikes".into(),
            );
            let alloc = (fault_bytes * p.thp_ns_per_b / 1000.0) * thp_contention;
            let drop_us = raw * eff_thp_munmap / 1000.0;
            (alloc, 0.0, drop_us)
        }
        OutputMode::FreshMapHugetlb => {
            let alloc = fault_bytes * p.hugetlb_ns_per_b / 1000.0;
            let drop_us = raw * eff_thp_munmap / 1000.0;
            (alloc, 0.0, drop_us)
        }
    };

    // v3 coordination wakeup penalty (0.0 by default so CP9 predictions remain identical).
    let coord_penalty_us = if dag.workers > 1 && n > 1 {
        match p.coord_model {
            CoordModel::BroadcastCoord => {
                p.broadcast_wakeup_us * (n as f64) * ((dag.workers.saturating_sub(1)) as f64)
            }
            CoordModel::TargetedW6 => p.targeted_wakeup_us * (n as f64),
            CoordModel::LockFreeFresh => 0.0,
        }
    } else {
        0.0
    };
    let total_sync_lock_us = total_sync_lock_us + coord_penalty_us;

    // In fresh mode, page faults overlap partially with decode when both run on workers,
    // except serialized mmap_lock/page-fault ceiling bounds the total rate.
    let call_only_us = if p.mode.is_fresh() {
        (decode_wall_us + coord_penalty_us + alloc_touch_us * 0.65).max(alloc_touch_us)
    } else {
        decode_wall_us + coord_penalty_us + alloc_touch_us + sink_copy_us
    };
    let drop_included_us = call_only_us + drop_munmap_us;
    let gbs_call = if call_only_us > 0.0 {
        raw / (call_only_us * 1000.0)
    } else {
        0.0
    };
    let gbs_drop = if drop_included_us > 0.0 {
        raw / (drop_included_us * 1000.0)
    } else {
        0.0
    };

    CritReport {
        name: dag.name.clone(),
        mode: p.mode.name().into(),
        workers_requested: dag.workers,
        total_threads,
        cap: dag.cap,
        n_chunks: n,
        total_raw_bytes: dag.total_raw_bytes,
        spawn_us: spawn,
        decode_wall_us,
        alloc_touch_us,
        sink_copy_us,
        drop_munmap_us,
        call_only_us,
        drop_included_us,
        gbs_call,
        gbs_drop,
        total_work_us,
        mean_active_workers,
        peak_active_workers: peak_active.min(total_threads),
        idle_frac,
        eff_parallelism,
        total_coherence_us,
        total_sync_lock_us,
        cp_finder_us,
        cp_pass1_us,
        cp_window_us,
        cp_pass2_us,
        cp_crc_us,
        cp_coherence_us,
        cp_wait_us,
        thp_caveat,
    }
}

pub fn format_text(r: &CritReport) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let _ = writeln!(s, "# critpath: {} (mode={})", r.name, r.mode);
    let _ = writeln!(
        s,
        "threads\tworkers_req={}\ttotal_threads={}\tcap={}\tchunks={}\traw_bytes={}",
        r.workers_requested, r.total_threads, r.cap, r.n_chunks, r.total_raw_bytes
    );
    let _ = writeln!(
        s,
        "timing_us\tspawn={:.2}\tdecode_wall={:.2}\talloc_touch={:.2}\tsink_copy={:.2}\tdrop_munmap={:.2}\tcall_only={:.2}\tdrop_included={:.2}",
        r.spawn_us, r.decode_wall_us, r.alloc_touch_us, r.sink_copy_us, r.drop_munmap_us, r.call_only_us, r.drop_included_us
    );
    let _ = writeln!(
        s,
        "throughput\tgbs_call={:.4}\tgbs_drop={:.4}",
        r.gbs_call, r.gbs_drop
    );
    let _ = writeln!(
        s,
        "activity\ttotal_work_us={:.2}\tmean_active_workers={:.3}\tpeak_active_workers={}\tidle_frac={:.4}\teff_parallelism={:.3}",
        r.total_work_us, r.mean_active_workers, r.peak_active_workers, r.idle_frac, r.eff_parallelism
    );
    let _ = writeln!(
        s,
        "crit_path_us\tfinder={:.2}\tpass1={:.2}\twindow={:.2}\tpass2={:.2}\tcrc={:.2}\tcoh_edge={:.2}\twait={:.2}",
        r.cp_finder_us, r.cp_pass1_us, r.cp_window_us, r.cp_pass2_us, r.cp_crc_us, r.cp_coherence_us, r.cp_wait_us
    );
    let _ = writeln!(
        s,
        "overheads_us\ttotal_coherence={:.2}\ttotal_sync_lock={:.2}",
        r.total_coherence_us, r.total_sync_lock_us
    );
    if let Some(c) = &r.thp_caveat {
        let _ = writeln!(s, "caveat\t{c}");
    }
    s
}

pub fn format_json(r: &CritReport) -> String {
    let cav = match &r.thp_caveat {
        Some(c) => format!("\"{}\"", c.replace('"', "\\\"")),
        None => "null".into(),
    };
    format!(
        "{{\"name\":\"{}\",\"mode\":\"{}\",\"workers_requested\":{},\"total_threads\":{},\"cap\":{},\"n_chunks\":{},\"total_raw_bytes\":{},\"spawn_us\":{:.3},\"decode_wall_us\":{:.3},\"alloc_touch_us\":{:.3},\"sink_copy_us\":{:.3},\"drop_munmap_us\":{:.3},\"call_only_us\":{:.3},\"drop_included_us\":{:.3},\"gbs_call\":{:.5},\"gbs_drop\":{:.5},\"total_work_us\":{:.3},\"mean_active_workers\":{:.4},\"peak_active_workers\":{},\"idle_frac\":{:.5},\"eff_parallelism\":{:.4},\"total_coherence_us\":{:.3},\"total_sync_lock_us\":{:.3},\"cp_finder_us\":{:.3},\"cp_pass1_us\":{:.3},\"cp_window_us\":{:.3},\"cp_pass2_us\":{:.3},\"cp_crc_us\":{:.3},\"cp_coherence_us\":{:.3},\"cp_wait_us\":{:.3},\"thp_caveat\":{}}}\n",
        r.name, r.mode, r.workers_requested, r.total_threads, r.cap, r.n_chunks, r.total_raw_bytes,
        r.spawn_us, r.decode_wall_us, r.alloc_touch_us, r.sink_copy_us, r.drop_munmap_us,
        r.call_only_us, r.drop_included_us, r.gbs_call, r.gbs_drop, r.total_work_us,
        r.mean_active_workers, r.peak_active_workers, r.idle_frac, r.eff_parallelism,
        r.total_coherence_us, r.total_sync_lock_us, r.cp_finder_us, r.cp_pass1_us,
        r.cp_window_us, r.cp_pass2_us, r.cp_crc_us, r.cp_coherence_us, r.cp_wait_us, cav
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multimember_serializes_across_members() {
        let mut s = String::from(
            "dag 1\nname mm10\nworkers 4\nextra_coordinator 0\ncap 6\nfinder_mode barrier\nspawn_us 0.0\nchunks\n",
        );
        for m in 0..10 {
            s.push_str(&format!("{m} 10000 30000 5.0 50.0 0.0 20.0 5.0 0 0 0 {m}\n"));
        }
        s.push_str("end\n");
        let dag = DagSpec::parse(&s).expect("parse mm10 dag");
        let rep = project(&dag, &CritParams::default());
        assert_eq!(rep.peak_active_workers, 1);
        assert!((rep.mean_active_workers - 1.0).abs() < 1e-6, "got {}", rep.mean_active_workers);
        assert!((rep.decode_wall_us - 800.0).abs() < 1e-6, "got {}", rep.decode_wall_us);
    }

    #[test]
    fn v3_coord_models_aux_and_thp_munmap() {
        let mut s = String::from(
            "dag 1\nname v3test\nworkers 10\nextra_coordinator 0\ncap 12\nfinder_mode pipelined\nspawn_us 0.0\nchunks\n",
        );
        for k in 0..8 {
            s.push_str(&format!("{k} 100000 1048576 2.0 40.0 1.0 20.0 2.0 0 0 0 0\n"));
        }
        s.push_str("end\n");
        let dag = DagSpec::parse(&s).expect("parse v3test dag");

        let mut pb = CritParams::default();
        pb.coord_model = CoordModel::BroadcastCoord;
        pb.broadcast_wakeup_us = 2.0;
        let rb = project(&dag, &pb);

        let mut pt = CritParams::default();
        pt.coord_model = CoordModel::TargetedW6;
        pt.targeted_wakeup_us = 2.0;
        let rt = project(&dag, &pt);

        let mut pl = CritParams::default();
        pl.coord_model = CoordModel::LockFreeFresh;
        let rl = project(&dag, &pl);

        assert!(rb.call_only_us > rt.call_only_us, "broadcast > targeted");
        assert!(rt.call_only_us > rl.call_only_us, "targeted > lockfree");

        // Fresh 4K aux_bytes + parallelizable faults vs THP separate munmap
        let mut p4_ser = CritParams::default();
        p4_ser.mode = OutputMode::FreshCalloc4k;
        let r4_ser = project(&dag, &p4_ser);

        let mut p4_par = p4_ser.clone();
        p4_par.pf_4k_parallelizable = true;
        let r4_par = project(&dag, &p4_par);
        assert!(r4_par.alloc_touch_us < r4_ser.alloc_touch_us, "parallel faults faster");

        let mut p4_aux = p4_par.clone();
        p4_aux.aux_bytes = 4 * 1024 * 1024;
        let r4_aux = project(&dag, &p4_aux);
        assert!(r4_aux.alloc_touch_us > r4_par.alloc_touch_us, "aux_bytes adds faults");

        let mut p_thp = CritParams::default();
        p_thp.mode = OutputMode::FreshMadvHugepage;
        p_thp.munmap_thp_ns_per_b = 0.002;
        p_thp.thp_contention_slope = 0.05;
        let r_thp = project(&dag, &p_thp);
        assert!(r_thp.drop_munmap_us < r4_ser.drop_munmap_us * 0.1, "separate THP munmap");
    }
}
