mod fast;
mod finder;
mod sys;

use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use fast::{Decoder, SLACK};
use sys::{anon_huge_pages_kb, rusage_self, wait4_child, MmapRegion, FOUR_KIB, TWO_MIB};

const WINDOW: usize = 32768;
const IN_PAD: usize = 64;
const CHUNK_COMP_BYTES: usize = 1024 * 1024;
const T95_DF10: f64 = 2.228138851986277;

#[derive(Clone)]
struct ChunkMeta {
    start_bit: u64,
    end_bit: u64,
    out_off: usize,
    out_len: usize,
    prev_win: [u8; WINDOW],
    has_win: bool,
}

struct PreparedCorpus {
    inp: Vec<u8>,
    raw: Vec<u8>,
    want_crc: u32,
    want_len: u32,
    chunks: Vec<ChunkMeta>,
}

fn gz_body(f: &[u8], at: usize) -> usize {
    assert!(
        f[at] == 0x1f && f[at + 1] == 0x8b && f[at + 2] == 8,
        "not gzip at {at}"
    );
    let flg = f[at + 3];
    let mut p = at + 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2 + xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            while f[p] != 0 {
                p += 1;
            }
            p += 1;
        }
    }
    if flg & 2 != 0 {
        p += 2;
    }
    p
}

/// Prepare `wd-256.json.gz` once outside all timed regions: verify full sequential decode,
/// find true dynamic block boundaries, and record each chunk's exact `(start_bit, end_bit,
/// out_off, out_len, prev_win)` so every parallel arm executes identical work with zero races.
fn prepare_corpus(gz_path: &str) -> PreparedCorpus {
    let mut inp = fs::read(gz_path).expect("read gz");
    let flen = inp.len();
    let want_crc = u32::from_le_bytes(inp[flen - 8..flen - 4].try_into().unwrap());
    let want_len = u32::from_le_bytes(inp[flen - 4..flen].try_into().unwrap());
    inp.resize(flen + IN_PAD, 0);
    let body = gz_body(&inp, 0);
    let body_end = flen - 8;

    let mut dec = Decoder::default();
    let mut raw = vec![0u8; want_len as usize + (1 << 20) + SLACK];
    let o = dec
        .run::<u8>(&inp, body as u64 * 8, &mut raw, 0, u64::MAX)
        .expect("seq decode");
    assert!(o.finished, "incomplete stream");
    raw.truncate(o.o);
    let mut h = crc32fast::Hasher::new();
    h.update(&raw);
    assert_eq!(h.finalize(), want_crc, "prepared CRC mismatch");
    assert_eq!(raw.len() as u32, want_len, "prepared ISIZE mismatch");

    // Partition into ~1 MiB compressed chunks using finder, verified by sequential decode
    // stop points (merging any finder false positive immediately).
    let n_est = ((body_end - body) + CHUNK_COMP_BYTES - 1) / CHUNK_COMP_BYTES;
    let mut candidates = vec![body as u64 * 8];
    for k in 1..n_est {
        let from = (body + k * CHUNK_COMP_BYTES) as u64 * 8;
        let to = ((body + (k + 1) * CHUNK_COMP_BYTES).min(body_end)) as u64 * 8;
        if from < to {
            if let Some(bp) = finder::find_block(&mut dec, &inp, from, to) {
                if bp > *candidates.last().unwrap() {
                    candidates.push(bp);
                }
            }
        }
    }

    let mut chunks = Vec::new();
    let mut cur_bit = body as u64 * 8;
    let mut cur_out = 0usize;
    let mut scratch = vec![0u8; 64 * 1024 * 1024 + WINDOW + SLACK];
    let mut ci = 1usize;
    loop {
        let stop_bit = candidates.get(ci).copied().unwrap_or(u64::MAX);
        let mut prev_win = [0u8; WINDOW];
        let (o0, has_win) = if cur_out == 0 {
            (0, false)
        } else {
            let take = cur_out.min(WINDOW);
            prev_win[WINDOW - take..].copy_from_slice(&raw[cur_out - take..cur_out]);
            scratch[..WINDOW].copy_from_slice(&prev_win);
            (WINDOW, true)
        };
        let lim = scratch.len() - SLACK;
        let res = dec
            .decode_chunk_with_window(&inp, cur_bit, stop_bit, &mut scratch, o0, lim)
            .expect("chunk verify decode");
        let chunk_len = res.o - o0;
        if !res.finished && stop_bit != u64::MAX && res.end_bitpos != stop_bit {
            // Finder false positive or skipped boundary: merge past next candidate.
            ci += 1;
            continue;
        }
        assert_eq!(
            &scratch[o0..res.o],
            &raw[cur_out..cur_out + chunk_len],
            "chunk byte mismatch"
        );
        chunks.push(ChunkMeta {
            start_bit: cur_bit,
            end_bit: res.end_bitpos,
            out_off: cur_out,
            out_len: chunk_len,
            prev_win,
            has_win,
        });
        cur_out += chunk_len;
        cur_bit = res.end_bitpos;
        ci += 1;
        if res.finished {
            break;
        }
    }
    assert_eq!(cur_out, raw.len(), "chunk sum != raw len");
    PreparedCorpus {
        inp,
        raw,
        want_crc,
        want_len,
        chunks,
    }
}

/// Replicate chunk metadata `scale` times (e.g. `scale = 4` -> ~1.07 GB total output).
fn scale_chunks(base: &[ChunkMeta], base_len: usize, scale: usize) -> (Vec<ChunkMeta>, usize) {
    let mut out = Vec::with_capacity(base.len() * scale);
    for s in 0..scale {
        let off_shift = s * base_len;
        for c in base {
            let mut cm = c.clone();
            cm.out_off += off_shift;
            out.push(cm);
        }
    }
    (out, base_len * scale)
}

/// Split a mutable slice into disjoint mutable slices matching `lens`.
fn split_disjoint_mut<'a, T>(mut buf: &'a mut [T], lens: &[usize]) -> Vec<&'a mut [T]> {
    let mut parts = Vec::with_capacity(lens.len());
    for &len in lens {
        let (head, tail) = buf.split_at_mut(len);
        parts.push(head);
        buf = tail;
    }
    parts
}

/// Initialize every byte of `dst` from `src`.
///
/// Safety (B5-style argument):
/// - `dst` and `src` are disjoint references (`&mut` vs `&`), so no overlap is possible.
/// - `assert_eq!(dst.len(), src.len())` guarantees `src` is readable and `dst` is writable
///   for exactly `src.len()` bytes with alignment 1 (`u8`).
/// - On return, every byte in `dst` is initialized.
#[inline]
fn write_all_uninit(dst: &mut [MaybeUninit<u8>], src: &[u8]) {
    assert_eq!(dst.len(), src.len(), "uninit slice length mismatch");
    unsafe {
        ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr().cast::<u8>(), src.len());
    }
}

fn fnv1a_sample(buf: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let step = (buf.len() / 64).max(1);
    let mut i = 0;
    while i < buf.len() {
        h ^= buf[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += step;
    }
    h ^= buf.len() as u64;
    h
}

/// Exact deterministic Fisher-Yates shuffle (xorshift64).
fn shuffle<T>(slice: &mut [T], seed: &mut u64) {
    let mut i = slice.len();
    while i > 1 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        let j = (*seed as usize) % i;
        i -= 1;
        slice.swap(i, j);
    }
}

fn gm_and_ci95(vals: &[f64]) -> (f64, f64, f64) {
    let n = vals.len();
    assert!(n >= 2);
    let logs: Vec<f64> = vals.iter().map(|&v| v.max(1e-9).ln()).collect();
    let mean = logs.iter().sum::<f64>() / (n as f64);
    let var = logs
        .iter()
        .map(|&x| {
            let d = x - mean;
            d * d
        })
        .sum::<f64>()
        / ((n - 1) as f64);
    let t = if n == 11 { T95_DF10 } else { 2.22813885 };
    let half = t * (var / (n as f64)).sqrt();
    (mean.exp(), (mean - half).exp(), (mean + half).exp())
}

fn median(vals: &[f64]) -> f64 {
    let mut s = vals.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        0.5 * (s[n / 2 - 1] + s[n / 2])
    }
}

fn mean_i64(vals: &[i64]) -> f64 {
    vals.iter().sum::<i64>() as f64 / vals.len() as f64
}

fn median_i64(vals: &[i64]) -> i64 {
    let mut s = vals.to_vec();
    s.sort();
    s[s.len() / 2]
}

#[derive(Clone, Debug, Default)]
struct Sample {
    call_wall_ms: f64,
    call_user_ms: f64,
    call_sys_ms: f64,
    call_minflt: i64,
    drop_wall_ms: f64,
    drop_user_ms: f64,
    drop_sys_ms: f64,
    drop_minflt: i64,
    anon_huge_delta_kb: i64,
    maxrss_kb: i64,
    madvise_rc: i32,
    thp_aligned: bool,
    touch_wall_ms: f64,
    touch_user_ms: f64,
    touch_sys_ms: f64,
    touch_minflt: i64,
    write_wall_ms: f64,
    checksum: u64,
}

impl Sample {
    fn total_wall_ms(&self) -> f64 {
        self.call_wall_ms + self.drop_wall_ms
    }
}

fn parallel_write_chunks(parts: Vec<&mut [u8]>, srcs: &[&[u8]], threads: usize) {
    if threads <= 1 {
        for (dst, src) in parts.into_iter().zip(srcs.iter()) {
            dst.copy_from_slice(src);
        }
        return;
    }
    let jobs: Vec<_> = parts.into_iter().zip(srcs.iter().copied()).collect();
    let mut buckets: Vec<Vec<(&mut [u8], &[u8])>> = (0..threads).map(|_| Vec::new()).collect();
    for (idx, job) in jobs.into_iter().enumerate() {
        buckets[idx % threads].push(job);
    }
    thread::scope(|sc| {
        for bucket in buckets {
            sc.spawn(move || {
                for (dst, src) in bucket {
                    dst.copy_from_slice(src);
                }
            });
        }
    });
}

fn parallel_write_uninit_chunks(
    parts: Vec<&mut [MaybeUninit<u8>]>,
    srcs: &[&[u8]],
    threads: usize,
) -> usize {
    if threads <= 1 {
        let mut total = 0;
        for (dst, src) in parts.into_iter().zip(srcs.iter()) {
            write_all_uninit(dst, src);
            total += src.len();
        }
        return total;
    }
    let mut buckets: Vec<Vec<(&mut [MaybeUninit<u8>], &[u8])>> =
        (0..threads).map(|_| Vec::new()).collect();
    for (idx, job) in parts.into_iter().zip(srcs.iter().copied()).enumerate() {
        buckets[idx % threads].push(job);
    }
    thread::scope(|sc| {
        let handles: Vec<_> = buckets
            .into_iter()
            .map(|bucket| {
                sc.spawn(move || {
                    let mut written = 0usize;
                    for (dst, src) in bucket {
                        write_all_uninit(dst, src);
                        written += src.len();
                    }
                    written
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    })
}

fn parallel_touch_pages(buf: &mut [u8], stride: usize, threads: usize) {
    if threads <= 1 {
        let mut i = 0;
        while i < buf.len() {
            unsafe {
                ptr::write_volatile(buf.as_mut_ptr().add(i), 0u8);
            }
            i += stride;
        }
        return;
    }
    // Align chunk boundaries to `stride` (multiple of 4 KiB or 2 MiB) so threads never fault
    // on the same page.
    let pages = (buf.len() + stride - 1) / stride;
    let per = (pages + threads - 1) / threads;
    let mut rest = buf;
    let mut slices = Vec::with_capacity(threads);
    while !rest.is_empty() {
        let take = (per * stride).min(rest.len());
        let (head, tail) = rest.split_at_mut(take);
        slices.push(head);
        rest = tail;
    }
    thread::scope(|sc| {
        for s in slices {
            sc.spawn(move || {
                let mut i = 0;
                while i < s.len() {
                    unsafe {
                        ptr::write_volatile(s.as_mut_ptr().add(i), 0u8);
                    }
                    i += stride;
                }
            });
        }
    });
}

fn run_memcpy_arm(
    arm: &str,
    corpus: &PreparedCorpus,
    chunks: &[ChunkMeta],
    exact_len: usize,
    threads: usize,
    recycled_pool: &mut Vec<Vec<u8>>,
    verify: bool,
) -> Sample {
    let base_len = corpus.raw.len();
    let lens: Vec<usize> = chunks.iter().map(|c| c.out_len).collect();
    let srcs: Vec<&[u8]> = chunks
        .iter()
        .map(|c| {
            let local_off = c.out_off % base_len;
            &corpus.raw[local_off..local_off + c.out_len]
        })
        .collect();

    let mut s = Sample::default();
    match arm {
        "control_vec_zero_bug" => {
            // Reproduces `src/main.rs:531` (`want_len + (1 << 17)`) + `src/fast.rs:601`
            // (`if out.len() < o + (1 << 20) + SLACK { out.resize(out.len() * 2, 0); }`).
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf: Vec<u8> = vec![0u8; exact_len + (1 << 17)];
            let trig_at = exact_len.saturating_sub((1 << 20) + SLACK);
            let mut split_idx = 0usize;
            let mut acc = 0usize;
            while split_idx < lens.len() && acc + lens[split_idx] <= trig_at {
                acc += lens[split_idx];
                split_idx += 1;
            }
            if split_idx > 0 {
                let parts = split_disjoint_mut(&mut buf[..acc], &lens[..split_idx]);
                parallel_write_chunks(parts, &srcs[..split_idx], threads);
            }
            // Exact trigger condition from src/fast.rs:601-602.
            let mut o = acc;
            if buf.len() < o + (1 << 20) + SLACK {
                buf.resize((buf.len() * 2).max(o + (1 << 20) + SLACK), 0u8);
            }
            let rem_len: usize = lens[split_idx..].iter().sum();
            let rem_parts = split_disjoint_mut(&mut buf[o..o + rem_len], &lens[split_idx..]);
            parallel_write_chunks(rem_parts, &srcs[split_idx..], threads);
            o += rem_len;
            assert_eq!(o, exact_len);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf[..exact_len]);
            if verify {
                verify_full_bytes(&buf[..exact_len], &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_calloc_direct" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf: Vec<u8> = vec![0u8; exact_len];
            let parts = split_disjoint_mut(&mut buf[..exact_len], &lens);
            parallel_write_chunks(parts, &srcs, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_full_bytes(&buf, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_uninit_direct" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf: Vec<u8> = Vec::with_capacity(exact_len);
            let spare = &mut buf.spare_capacity_mut()[..exact_len];
            let parts = split_disjoint_mut(spare, &lens);
            let written = parallel_write_uninit_chunks(parts, &srcs, threads);
            assert_eq!(written, exact_len, "not all bytes initialized");
            // SAFETY: every byte in `[0..exact_len]` was written across disjoint slices
            // before `thread::scope` returned and `written == exact_len` was asserted.
            unsafe {
                buf.set_len(exact_len);
            }
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_full_bytes(&buf, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_thp_madvise" => {
            let hp0 = anon_huge_pages_kb();
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut reg = MmapRegion::alloc(exact_len, true, false).expect("mmap thp");
            let parts = split_disjoint_mut(reg.as_mut_slice(), &lens);
            parallel_write_chunks(parts, &srcs, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let hp1 = anon_huge_pages_kb();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.anon_huge_delta_kb = if hp0 >= 0 && hp1 >= 0 { hp1 - hp0 } else { -1 };
            s.madvise_rc = reg.madvise_rc;
            s.thp_aligned = reg.thp_aligned;
            s.checksum = fnv1a_sample(reg.as_slice());
            if verify {
                verify_full_bytes(reg.as_slice(), &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(reg);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_prefault_seq" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf: Vec<u8> = vec![0u8; exact_len];
            parallel_touch_pages(&mut buf, FOUR_KIB, 1);
            let t_touch = Instant::now();
            let ru_t = rusage_self();
            let parts = split_disjoint_mut(&mut buf[..exact_len], &lens);
            parallel_write_chunks(parts, &srcs, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            let dt = ru_t.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.touch_wall_ms = (t_touch - t0).as_secs_f64() * 1e3;
            s.touch_user_ms = dt.user_ms;
            s.touch_sys_ms = dt.sys_ms;
            s.touch_minflt = dt.minflt;
            s.write_wall_ms = (t1 - t_touch).as_secs_f64() * 1e3;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_full_bytes(&buf, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_parallel_touch" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf: Vec<u8> = vec![0u8; exact_len];
            parallel_touch_pages(&mut buf, FOUR_KIB, threads);
            let t_touch = Instant::now();
            let ru_t = rusage_self();
            let parts = split_disjoint_mut(&mut buf[..exact_len], &lens);
            parallel_write_chunks(parts, &srcs, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            let dt = ru_t.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.touch_wall_ms = (t_touch - t0).as_secs_f64() * 1e3;
            s.touch_user_ms = dt.user_ms;
            s.touch_sys_ms = dt.sys_ms;
            s.touch_minflt = dt.minflt;
            s.write_wall_ms = (t1 - t_touch).as_secs_f64() * 1e3;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_full_bytes(&buf, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "streaming_recycled" => {
            // Bounded recycled chunk pool (zero per-call page faults, zero drop/munmap).
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut h_acc = 0u64;
            if threads <= 1 {
                let buf = &mut recycled_pool[0];
                for &src in &srcs {
                    buf[..src.len()].copy_from_slice(src);
                    std::hint::black_box(&buf[..src.len()]);
                    h_acc ^= fnv1a_sample(&buf[..src.len()]);
                }
            } else {
                let pool_slice = &mut recycled_pool[..threads];
                let mut buckets: Vec<Vec<&[u8]>> = (0..threads).map(|_| Vec::new()).collect();
                for (i, &src) in srcs.iter().enumerate() {
                    buckets[i % threads].push(src);
                }
                h_acc = thread::scope(|sc| {
                    let handles: Vec<_> = pool_slice
                        .iter_mut()
                        .zip(buckets.into_iter())
                        .map(|(buf, bucket)| {
                            sc.spawn(move || {
                                let mut lh = 0u64;
                                for src in bucket {
                                    buf[..src.len()].copy_from_slice(src);
                                    std::hint::black_box(&buf[..src.len()]);
                                    lh ^= fnv1a_sample(&buf[..src.len()]);
                                }
                                lh
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap())
                        .fold(0u64, |a, b| a ^ b)
                });
            }
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = h_acc;
        }
        other => panic!("unknown memcpy arm: {other}"),
    }
    s
}

fn verify_full_bytes(got: &[u8], base_raw: &[u8], base_len: usize) {
    assert_eq!(got.len() % base_len, 0);
    for (i, chunk) in got.chunks_exact(base_len).enumerate() {
        assert_eq!(chunk, base_raw, "byte mismatch at replica {i}");
    }
}

fn make_recycled_pool(chunks: &[ChunkMeta], threads: usize) -> Vec<Vec<u8>> {
    let max_chunk = chunks.iter().map(|c| c.out_len).max().unwrap_or(0);
    let cap = max_chunk + WINDOW + SLACK;
    (0..threads.max(1) + 2)
        .map(|_| {
            let mut v = vec![0u8; cap];
            // Pre-fault every page once outside the timed region.
            let mut i = 0;
            while i < v.len() {
                v[i] = 1;
                i += FOUR_KIB;
            }
            std::hint::black_box(&v);
            v
        })
        .collect()
}

fn run_touch_arm(arm: &str, exact_len: usize, threads: usize) -> Sample {
    let mut s = Sample::default();
    let (huge, no_huge, touch_threads, stride) = match arm {
        "touch_4k_seq" => (false, true, 1, FOUR_KIB),
        "touch_4k_par" => (false, true, threads, FOUR_KIB),
        "touch_thp_seq" => (true, false, 1, FOUR_KIB),
        "touch_thp_par" => (true, false, threads, FOUR_KIB),
        "touch_thp_2m_seq" => (true, false, 1, TWO_MIB),
        "touch_thp_2m_par" => (true, false, threads, TWO_MIB),
        other => panic!("unknown touch arm: {other}"),
    };
    let hp0 = anon_huge_pages_kb();
    let ru0 = rusage_self();
    let t0 = Instant::now();
    let mut reg = MmapRegion::alloc(exact_len, huge, no_huge).expect("mmap");
    parallel_touch_pages(reg.as_mut_slice(), stride, touch_threads);
    let t_touch = Instant::now();
    let ru_t = rusage_self();
    // Second pass: full sequential write on already-faulted pages (measures post-fault write BW).
    let w_buf = reg.as_mut_slice();
    let mut i = 0;
    while i < w_buf.len() {
        w_buf[i] = 0x5A;
        i += 64;
    }
    let t1 = Instant::now();
    let hp1 = anon_huge_pages_kb();
    let dt = ru_t.delta_since(ru0);
    s.touch_wall_ms = (t_touch - t0).as_secs_f64() * 1e3;
    s.touch_user_ms = dt.user_ms;
    s.touch_sys_ms = dt.sys_ms;
    s.touch_minflt = dt.minflt;
    s.write_wall_ms = (t1 - t_touch).as_secs_f64() * 1e3;
    s.call_wall_ms = s.touch_wall_ms;
    s.call_user_ms = dt.user_ms;
    s.call_sys_ms = dt.sys_ms;
    s.call_minflt = dt.minflt;
    s.maxrss_kb = dt.maxrss_kb;
    s.anon_huge_delta_kb = if hp0 >= 0 && hp1 >= 0 { hp1 - hp0 } else { -1 };
    s.madvise_rc = reg.madvise_rc;
    s.thp_aligned = reg.thp_aligned;
    s.checksum = reg.as_slice()[0] as u64;

    let d0 = rusage_self();
    let dt0 = Instant::now();
    drop(reg);
    let dt1 = Instant::now();
    let d1 = rusage_self();
    let dd = d1.delta_since(d0);
    s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
    s.drop_user_ms = dd.user_ms;
    s.drop_sys_ms = dd.sys_ms;
    s.drop_minflt = dd.minflt;
    s
}

/// Carve a contiguous slab into per-chunk `[WIN + out_len + SLACK]` slices and run real
/// `fast::Decoder::decode_chunk_with_window` in parallel across `threads`.
fn parallel_deflate_slab(
    slab: &mut [u8],
    inp: &[u8],
    chunks: &[ChunkMeta],
    threads: usize,
) -> Vec<usize> {
    let slot_lens: Vec<usize> = chunks.iter().map(|c| WINDOW + c.out_len + SLACK).collect();
    let parts = split_disjoint_mut(slab, &slot_lens);
    let mut buckets: Vec<Vec<(&mut [u8], &ChunkMeta)>> =
        (0..threads.max(1)).map(|_| Vec::new()).collect();
    for (idx, (dst, cm)) in parts.into_iter().zip(chunks.iter()).enumerate() {
        buckets[idx % threads.max(1)].push((dst, cm));
    }
    let offsets = thread::scope(|sc| {
        let handles: Vec<_> = buckets
            .into_iter()
            .map(|bucket| {
                sc.spawn(move || {
                    let mut dec = Decoder::default();
                    let mut ok = 0usize;
                    for (dst, cm) in bucket {
                        let o0 = if cm.has_win {
                            dst[..WINDOW].copy_from_slice(&cm.prev_win);
                            WINDOW
                        } else {
                            0
                        };
                        let lim = dst.len() - SLACK;
                        let out = dec
                            .decode_chunk_with_window(
                                inp,
                                cm.start_bit,
                                cm.end_bit,
                                dst,
                                o0,
                                lim,
                            )
                            .expect("chunk deflate decode");
                        assert_eq!(out.o - o0, cm.out_len, "chunk decoded length mismatch");
                        ok += cm.out_len;
                    }
                    ok
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>()
    });
    offsets
}

fn verify_deflate_slab(slab: &[u8], chunks: &[ChunkMeta], base_raw: &[u8], base_len: usize) {
    let mut off = 0usize;
    for cm in chunks {
        let slot_len = WINDOW + cm.out_len + SLACK;
        let o0 = if cm.has_win { WINDOW } else { 0 };
        let got = &slab[off + o0..off + o0 + cm.out_len];
        let local = cm.out_off % base_len;
        assert_eq!(got, &base_raw[local..local + cm.out_len], "deflate slab mismatch");
        off += slot_len;
    }
}

fn run_deflate_arm(
    arm: &str,
    corpus: &PreparedCorpus,
    chunks: &[ChunkMeta],
    threads: usize,
    recycled_pool: &mut Vec<Vec<u8>>,
    verify: bool,
) -> Sample {
    let slab_len: usize = chunks.iter().map(|c| WINDOW + c.out_len + SLACK).sum();
    let base_len = corpus.raw.len();
    let mut s = Sample::default();
    match arm {
        "control_1t_doubling_bug" => {
            assert_eq!(threads, 1, "control_1t_doubling_bug is 1T");
            let body = gz_body(&corpus.inp, 0);
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut dec = Decoder::default();
            // Exact bug from src/main.rs:531 + src/fast.rs:601.
            let mut buf: Vec<u8> = vec![0u8; corpus.want_len as usize + (1 << 17)];
            let o = dec
                .run::<u8>(&corpus.inp, body as u64 * 8, &mut buf, 0, u64::MAX)
                .expect("run");
            assert!(o.finished && o.o == corpus.raw.len());
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf[..o.o]);
            if verify {
                assert_eq!(&buf[..o.o], corpus.raw.as_slice());
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "repaired_1t_exact_calloc" => {
            assert_eq!(threads, 1);
            let body = gz_body(&corpus.inp, 0);
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut dec = Decoder::default();
            let mut buf: Vec<u8> = vec![0u8; corpus.want_len as usize + (1 << 20) + SLACK];
            let o = dec
                .run::<u8>(&corpus.inp, body as u64 * 8, &mut buf, 0, u64::MAX)
                .expect("run");
            assert!(o.finished && o.o == corpus.raw.len());
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf[..o.o]);
            if verify {
                assert_eq!(&buf[..o.o], corpus.raw.as_slice());
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_calloc_slab" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf = vec![0u8; slab_len];
            parallel_deflate_slab(&mut buf, &corpus.inp, chunks, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_deflate_slab(&buf, chunks, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_mmap_4k_slab" => {
            let hp0 = anon_huge_pages_kb();
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut reg = MmapRegion::alloc(slab_len, false, true).expect("mmap 4k");
            parallel_deflate_slab(reg.as_mut_slice(), &corpus.inp, chunks, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let hp1 = anon_huge_pages_kb();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.anon_huge_delta_kb = if hp0 >= 0 && hp1 >= 0 { hp1 - hp0 } else { -1 };
            s.checksum = fnv1a_sample(reg.as_slice());
            if verify {
                verify_deflate_slab(reg.as_slice(), chunks, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(reg);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_thp_madvise_slab" => {
            let hp0 = anon_huge_pages_kb();
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut reg = MmapRegion::alloc(slab_len, true, false).expect("mmap thp");
            parallel_deflate_slab(reg.as_mut_slice(), &corpus.inp, chunks, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let hp1 = anon_huge_pages_kb();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.anon_huge_delta_kb = if hp0 >= 0 && hp1 >= 0 { hp1 - hp0 } else { -1 };
            s.madvise_rc = reg.madvise_rc;
            s.thp_aligned = reg.thp_aligned;
            s.checksum = fnv1a_sample(reg.as_slice());
            if verify {
                verify_deflate_slab(reg.as_slice(), chunks, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(reg);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_prefault_seq_slab" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf = vec![0u8; slab_len];
            parallel_touch_pages(&mut buf, FOUR_KIB, 1);
            let t_touch = Instant::now();
            parallel_deflate_slab(&mut buf, &corpus.inp, chunks, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.touch_wall_ms = (t_touch - t0).as_secs_f64() * 1e3;
            s.write_wall_ms = (t1 - t_touch).as_secs_f64() * 1e3;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_deflate_slab(&buf, chunks, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "fresh_parallel_touch_slab" => {
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buf = vec![0u8; slab_len];
            parallel_touch_pages(&mut buf, FOUR_KIB, threads);
            let t_touch = Instant::now();
            parallel_deflate_slab(&mut buf, &corpus.inp, chunks, threads);
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.touch_wall_ms = (t_touch - t0).as_secs_f64() * 1e3;
            s.write_wall_ms = (t1 - t_touch).as_secs_f64() * 1e3;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = fnv1a_sample(&buf);
            if verify {
                verify_deflate_slab(&buf, chunks, &corpus.raw, base_len);
            }
            let d0 = rusage_self();
            let dt0 = Instant::now();
            drop(buf);
            let dt1 = Instant::now();
            let d1 = rusage_self();
            let dd = d1.delta_since(d0);
            s.drop_wall_ms = (dt1 - dt0).as_secs_f64() * 1e3;
            s.drop_user_ms = dd.user_ms;
            s.drop_sys_ms = dd.sys_ms;
            s.drop_minflt = dd.minflt;
        }
        "streaming_recycled" => {
            let inp = &corpus.inp;
            let ru0 = rusage_self();
            let t0 = Instant::now();
            let mut buckets: Vec<Vec<&ChunkMeta>> =
                (0..threads.max(1)).map(|_| Vec::new()).collect();
            for (idx, cm) in chunks.iter().enumerate() {
                buckets[idx % threads.max(1)].push(cm);
            }
            let pool_slice = &mut recycled_pool[..threads.max(1)];
            let total_ok: usize = thread::scope(|sc| {
                let handles: Vec<_> = pool_slice
                    .iter_mut()
                    .zip(buckets.into_iter())
                    .map(|(buf, bucket)| {
                        sc.spawn(move || {
                            let mut dec = Decoder::default();
                            let mut ok = 0usize;
                            for cm in bucket {
                                let o0 = if cm.has_win {
                                    buf[..WINDOW].copy_from_slice(&cm.prev_win);
                                    WINDOW
                                } else {
                                    0
                                };
                                let lim = buf.len() - SLACK;
                                let out = dec
                                    .decode_chunk_with_window(
                                        inp,
                                        cm.start_bit,
                                        cm.end_bit,
                                        buf,
                                        o0,
                                        lim,
                                    )
                                    .expect("stream chunk decode");
                                assert_eq!(out.o - o0, cm.out_len);
                                std::hint::black_box(&buf[o0..out.o]);
                                ok += cm.out_len;
                            }
                            ok
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).sum()
            });
            let t1 = Instant::now();
            let ru1 = rusage_self();
            let d = ru1.delta_since(ru0);
            s.call_wall_ms = (t1 - t0).as_secs_f64() * 1e3;
            s.call_user_ms = d.user_ms;
            s.call_sys_ms = d.sys_ms;
            s.call_minflt = d.minflt;
            s.maxrss_kb = d.maxrss_kb;
            s.checksum = total_ok as u64;
        }
        other => panic!("unknown deflate arm: {other}"),
    }
    s
}

/// Self-executed repaired 1T `zcat` modes.
fn zcat_mode(variant: &str, gz_path: &str) {
    let mut inp = fs::read(gz_path).expect("read gz");
    let flen = inp.len();
    let want_crc = u32::from_le_bytes(inp[flen - 8..flen - 4].try_into().unwrap());
    let want_len = u32::from_le_bytes(inp[flen - 4..flen].try_into().unwrap());
    inp.resize(flen + IN_PAD, 0);
    let body = gz_body(&inp, 0);
    let mut dec = Decoder::default();
    let mut stdout = io::stdout().lock();

    match variant {
        "alloc" => {
            // Repaired `src/main.rs:531`: reserve `1 << 20 + SLACK` so `fast.rs:601` never doubles.
            let mut buf: Vec<u8> = vec![0u8; want_len as usize + (1 << 20) + SLACK];
            let o = dec
                .run::<u8>(&inp, body as u64 * 8, &mut buf, 0, u64::MAX)
                .expect("decode");
            assert!(o.finished, "incomplete stream");
            let mut h = crc32fast::Hasher::new();
            h.update(&buf[..o.o]);
            assert_eq!(h.finalize(), want_crc, "CRC-32 mismatch");
            assert_eq!(o.o as u32, want_len, "ISIZE mismatch");
            stdout.write_all(&buf[..o.o]).expect("write");
        }
        "stream" => {
            // Bounded 1 MiB + 32 KiB sliding-window sink (zero whole-member allocation).
            let mut buf = vec![0u8; WINDOW + (1 << 20) + SLACK];
            let mut h = crc32fast::Hasher::new();
            let mut write_err = None;
            let (total, _end, _blocks) = dec
                .decode_stream_sink(&inp, body as u64 * 8, &mut buf, |slice| {
                    h.update(slice);
                    if write_err.is_none() {
                        if let Err(e) = stdout.write_all(slice) {
                            write_err = Some(e);
                        }
                    }
                })
                .expect("decode_stream_sink");
            if let Some(e) = write_err {
                panic!("write failed: {e}");
            }
            assert_eq!(h.finalize(), want_crc, "CRC-32 mismatch");
            assert_eq!(total as u32, want_len, "ISIZE mismatch");
        }
        other => panic!("unknown zcat variant: {other}"),
    }
}

fn spawn_timed(prog: &str, args: &[&str]) -> (f64, f64, f64, i64, i64) {
    let t0 = Instant::now();
    let mut cmd = Command::new(prog);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    let child = unsafe {
        cmd.pre_exec(|| Ok(()))
            .spawn()
            .unwrap_or_else(|e| panic!("spawn {prog} {args:?}: {e}"))
    };
    let pid = child.id();
    let (status, ru) = wait4_child(pid).expect("wait4");
    let wall_ms = t0.elapsed().as_secs_f64() * 1e3;
    assert_eq!(status, 0, "child {prog} {args:?} exited status={status}");
    let user_ms = ru.ru_utime.tv_sec as f64 * 1e3 + ru.ru_utime.tv_usec as f64 * 1e-3;
    let sys_ms = ru.ru_stime.tv_sec as f64 * 1e3 + ru.ru_stime.tv_usec as f64 * 1e-3;
    (wall_ms, user_ms, sys_ms, ru.ru_minflt, ru.ru_maxrss)
}

fn verify_zcat_cmd(prog: &str, args: &[&str], want_crc: u32, want_len: u32) {
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
        .unwrap_or_else(|e| panic!("verify spawn {prog}: {e}"));
    assert!(out.status.success(), "{prog} failed");
    let mut h = crc32fast::Hasher::new();
    h.update(&out.stdout);
    assert_eq!(out.stdout.len() as u32, want_len, "{prog} len mismatch");
    assert_eq!(h.finalize(), want_crc, "{prog} crc mismatch");
}

fn write_csv_header(w: &mut File) {
    writeln!(
        w,
        "workload,scale,threads,arm,round,exact_bytes,call_wall_ms,call_user_ms,call_sys_ms,call_minflt,drop_wall_ms,drop_user_ms,drop_sys_ms,drop_minflt,total_wall_ms,touch_wall_ms,touch_user_ms,touch_sys_ms,touch_minflt,write_wall_ms,anon_huge_delta_kb,maxrss_kb,madvise_rc,thp_aligned"
    )
    .unwrap();
}

fn write_csv_row(
    w: &mut File,
    workload: &str,
    scale: usize,
    threads: usize,
    arm: &str,
    round: usize,
    exact_bytes: usize,
    s: &Sample,
) {
    writeln!(
        w,
        "{workload},{scale},{threads},{arm},{round},{exact_bytes},{:.4},{:.4},{:.4},{},{:.4},{:.4},{:.4},{},{:.4},{:.4},{:.4},{:.4},{},{:.4},{},{},{},{}",
        s.call_wall_ms,
        s.call_user_ms,
        s.call_sys_ms,
        s.call_minflt,
        s.drop_wall_ms,
        s.drop_user_ms,
        s.drop_sys_ms,
        s.drop_minflt,
        s.total_wall_ms(),
        s.touch_wall_ms,
        s.touch_user_ms,
        s.touch_sys_ms,
        s.touch_minflt,
        s.write_wall_ms,
        s.anon_huge_delta_kb,
        s.maxrss_kb,
        s.madvise_rc,
        s.thp_aligned as u8
    )
    .unwrap();
}

fn summarize_samples(label: &str, exact_bytes: usize, samples: &[Sample]) {
    let call_ms: Vec<f64> = samples.iter().map(|s| s.call_wall_ms).collect();
    let drop_ms: Vec<f64> = samples.iter().map(|s| s.drop_wall_ms).collect();
    let tot_ms: Vec<f64> = samples.iter().map(|s| s.total_wall_ms()).collect();
    let user_ms: Vec<f64> = samples.iter().map(|s| s.call_user_ms).collect();
    let sys_ms: Vec<f64> = samples.iter().map(|s| s.call_sys_ms).collect();
    let flt: Vec<i64> = samples.iter().map(|s| s.call_minflt).collect();
    let hp: Vec<i64> = samples.iter().map(|s| s.anon_huge_delta_kb).collect();
    let (gm, lo, hi) = gm_and_ci95(&call_ms);
    let (tgm, _, _) = gm_and_ci95(&tot_ms);
    let gbs = (exact_bytes as f64) / (gm * 1e6);
    let tgbs = (exact_bytes as f64) / (tgm * 1e6);
    println!(
        "{:<26} call={:7.2} ms [{:6.2},{:6.2}] ({:5.2} GB/s)  drop={:5.2} ms  tot={:7.2} ms ({:5.2} GB/s)  usr={:6.1}  sys={:6.1}  minflt={:7.0}  thp={:7.0} KiB",
        label,
        gm,
        lo,
        hi,
        gbs,
        median(&drop_ms),
        tgm,
        tgbs,
        median(&user_ms),
        median(&sys_ms),
        mean_i64(&flt),
        median_i64(&hp)
    );
}

fn cmd_suite(gz_path: &str, out_dir: &str, rounds: usize) {
    fs::create_dir_all(out_dir).unwrap();
    let corpus = prepare_corpus(gz_path);
    println!(
        "Prepared {} -> {} bytes, {} chunks, CRC=0x{:08x}",
        gz_path,
        corpus.raw.len(),
        corpus.chunks.len(),
        corpus.want_crc
    );

    let self_exe = env::current_exe().expect("current_exe");
    let self_exe_str = self_exe.to_str().unwrap();

    // 1. Byte-exact verification pass across all arms before timing.
    println!("=== VERIFYING BYTE-EXACT OUTPUT ===");
    let (c1, len1) = scale_chunks(&corpus.chunks, corpus.raw.len(), 1);
    let mut pool1 = make_recycled_pool(&c1, 4);
    for arm in [
        "control_vec_zero_bug",
        "fresh_calloc_direct",
        "fresh_uninit_direct",
        "fresh_thp_madvise",
        "fresh_prefault_seq",
        "fresh_parallel_touch",
        "streaming_recycled",
    ] {
        let s = run_memcpy_arm(arm, &corpus, &c1, len1, 4, &mut pool1, true);
        println!("  memcpy verify {arm}: OK (checksum=0x{:016x})", s.checksum);
    }
    for arm in [
        "control_1t_doubling_bug",
        "repaired_1t_exact_calloc",
        "fresh_calloc_slab",
        "fresh_mmap_4k_slab",
        "fresh_thp_madvise_slab",
        "fresh_prefault_seq_slab",
        "fresh_parallel_touch_slab",
        "streaming_recycled",
    ] {
        let t = if arm.contains("_1t_") { 1 } else { 4 };
        let s = run_deflate_arm(arm, &corpus, &c1, t, &mut pool1, true);
        println!("  deflate verify {arm}: OK (checksum=0x{:016x})", s.checksum);
    }
    verify_zcat_cmd(self_exe_str, &["zcat-mode", "alloc", gz_path], corpus.want_crc, corpus.want_len);
    verify_zcat_cmd(self_exe_str, &["zcat-mode", "stream", gz_path], corpus.want_crc, corpus.want_len);
    println!("  zcat-mode alloc & stream verify: OK");

    let csv_path = format!("{out_dir}/raw_rounds.csv");
    let mut csv = File::create(&csv_path).unwrap();
    write_csv_header(&mut csv);

    let mut seed = 0x517CC1B727220A95u64;

    // 2. Pure memcpy delivery ceiling (wd-256 and 4x wd-256 across 1, 2, 4 threads).
    let memcpy_arms = [
        "control_vec_zero_bug",
        "fresh_calloc_direct",
        "fresh_uninit_direct",
        "fresh_thp_madvise",
        "streaming_recycled",
        "fresh_prefault_seq",
        "fresh_parallel_touch",
    ];
    for scale in [1usize, 4usize] {
        let (chunks, exact_len) = scale_chunks(&corpus.chunks, corpus.raw.len(), scale);
        for threads in [1usize, 2, 4] {
            println!("\n=== MEMCPY scale={scale}x ({:.2} MiB) threads={threads} (round 0 dropped, {rounds} kept) ===", exact_len as f64 / (1024.0 * 1024.0));
            let mut pool = make_recycled_pool(&chunks, threads);
            let mut buckets: Vec<Vec<Sample>> = (0..memcpy_arms.len()).map(|_| Vec::new()).collect();
            for r in 0..=rounds {
                let mut order: Vec<usize> = (0..memcpy_arms.len()).collect();
                shuffle(&mut order, &mut seed);
                for idx in order {
                    let arm = memcpy_arms[idx];
                    let s = run_memcpy_arm(arm, &corpus, &chunks, exact_len, threads, &mut pool, false);
                    write_csv_row(&mut csv, "memcpy", scale, threads, arm, r, exact_len, &s);
                    if r > 0 {
                        buckets[idx].push(s);
                    }
                }
            }
            for (idx, arm) in memcpy_arms.iter().enumerate() {
                summarize_samples(arm, exact_len, &buckets[idx]);
            }
        }
    }

    // 3. Pure touch / mmap_lock scaling diagnostic (1, 2, 4 threads, wd-256 and 4x wd-256).
    let touch_arms = [
        "touch_4k_seq",
        "touch_4k_par",
        "touch_thp_seq",
        "touch_thp_par",
        "touch_thp_2m_seq",
        "touch_thp_2m_par",
    ];
    for scale in [1usize, 4usize] {
        let (_, exact_len) = scale_chunks(&corpus.chunks, corpus.raw.len(), scale);
        for threads in [1usize, 2, 4] {
            println!("\n=== TOUCH SCALING scale={scale}x ({:.2} MiB) threads={threads} ===", exact_len as f64 / (1024.0 * 1024.0));
            let mut buckets: Vec<Vec<Sample>> = (0..touch_arms.len()).map(|_| Vec::new()).collect();
            for r in 0..=rounds {
                let mut order: Vec<usize> = (0..touch_arms.len()).collect();
                shuffle(&mut order, &mut seed);
                for idx in order {
                    let arm = touch_arms[idx];
                    let s = run_touch_arm(arm, exact_len, threads);
                    write_csv_row(&mut csv, "touch", scale, threads, arm, r, exact_len, &s);
                    if r > 0 {
                        buckets[idx].push(s);
                    }
                }
            }
            let pages_4k = (exact_len + FOUR_KIB - 1) / FOUR_KIB;
            for (idx, arm) in touch_arms.iter().enumerate() {
                let ts: Vec<f64> = buckets[idx].iter().map(|s| s.touch_wall_ms).collect();
                let (gm, lo, hi) = gm_and_ci95(&ts);
                let ns_4k = (gm * 1e6) / (pages_4k as f64);
                let gbs = (exact_len as f64) / (gm * 1e6);
                let wr: Vec<f64> = buckets[idx].iter().map(|s| s.write_wall_ms).collect();
                let dr: Vec<f64> = buckets[idx].iter().map(|s| s.drop_wall_ms).collect();
                let usr: Vec<f64> = buckets[idx].iter().map(|s| s.touch_user_ms).collect();
                let sys: Vec<f64> = buckets[idx].iter().map(|s| s.touch_sys_ms).collect();
                let flt: Vec<i64> = buckets[idx].iter().map(|s| s.touch_minflt).collect();
                let hp: Vec<i64> = buckets[idx].iter().map(|s| s.anon_huge_delta_kb).collect();
                println!(
                    "{:<20} touch={:6.2} ms [{:5.2},{:5.2}] ({:5.1} ns/4K, {:5.2} GB/s)  wr={:5.2} ms  drop={:5.2} ms  usr={:5.1}  sys={:5.1}  minflt={:7.0}  thp={:7.0} KiB",
                    arm, gm, lo, hi, ns_4k, gbs, median(&wr), median(&dr), median(&usr), median(&sys), mean_i64(&flt), median_i64(&hp)
                );
            }
        }
    }

    // 4. Real DEFLATE decode workload (wd-256 and 4x wd-256 across 1, 2, 4 threads).
    for scale in [1usize, 4usize] {
        let (chunks, exact_len) = scale_chunks(&corpus.chunks, corpus.raw.len(), scale);
        for threads in [1usize, 2, 4] {
            let arms: Vec<&str> = if threads == 1 && scale == 1 {
                vec![
                    "control_1t_doubling_bug",
                    "repaired_1t_exact_calloc",
                    "fresh_calloc_slab",
                    "fresh_mmap_4k_slab",
                    "fresh_thp_madvise_slab",
                    "fresh_prefault_seq_slab",
                    "fresh_parallel_touch_slab",
                    "streaming_recycled",
                ]
            } else {
                vec![
                    "fresh_calloc_slab",
                    "fresh_mmap_4k_slab",
                    "fresh_thp_madvise_slab",
                    "fresh_prefault_seq_slab",
                    "fresh_parallel_touch_slab",
                    "streaming_recycled",
                ]
            };
            println!("\n=== REAL DEFLATE scale={scale}x ({:.2} MiB) threads={threads} ===", exact_len as f64 / (1024.0 * 1024.0));
            let mut pool = make_recycled_pool(&chunks, threads);
            let mut buckets: Vec<Vec<Sample>> = (0..arms.len()).map(|_| Vec::new()).collect();
            for r in 0..=rounds {
                let mut order: Vec<usize> = (0..arms.len()).collect();
                shuffle(&mut order, &mut seed);
                for idx in order {
                    let arm = arms[idx];
                    let s = run_deflate_arm(arm, &corpus, &chunks, threads, &mut pool, false);
                    write_csv_row(&mut csv, "deflate", scale, threads, arm, r, exact_len, &s);
                    if r > 0 {
                        buckets[idx].push(s);
                    }
                }
            }
            for (idx, arm) in arms.iter().enumerate() {
                summarize_samples(arm, exact_len, &buckets[idx]);
            }
        }
    }

    // 5. Isolated single-arm RSS subprocess measurements (no cross-arm maxrss contamination).
    let rss_csv_path = format!("{out_dir}/isolated_rss.csv");
    let mut rss_csv = File::create(&rss_csv_path).unwrap();
    writeln!(
        rss_csv,
        "workload,scale,threads,arm,maxrss_kb,minflt,anon_huge_delta_kb,call_wall_ms,call_user_ms,call_sys_ms,drop_wall_ms,drop_sys_ms"
    )
    .unwrap();
    println!("\n=== ISOLATED SUBPROCESS RSS (4x wd-256 = 1.07 GB, 4T + 1x wd-256 1T) ===");
    for (wl, scale, threads, arm) in [
        ("memcpy", 4, 4, "control_vec_zero_bug"),
        ("memcpy", 4, 4, "fresh_calloc_direct"),
        ("memcpy", 4, 4, "fresh_uninit_direct"),
        ("memcpy", 4, 4, "fresh_thp_madvise"),
        ("memcpy", 4, 4, "streaming_recycled"),
        ("memcpy", 4, 4, "fresh_prefault_seq"),
        ("memcpy", 4, 4, "fresh_parallel_touch"),
        ("deflate", 1, 1, "control_1t_doubling_bug"),
        ("deflate", 1, 1, "repaired_1t_exact_calloc"),
        ("deflate", 4, 4, "fresh_calloc_slab"),
        ("deflate", 4, 4, "fresh_mmap_4k_slab"),
        ("deflate", 4, 4, "fresh_thp_madvise_slab"),
        ("deflate", 4, 4, "streaming_recycled"),
    ] {
        let out = Command::new(self_exe_str)
            .args([
                "rss-probe",
                gz_path,
                wl,
                &scale.to_string(),
                &threads.to_string(),
                arm,
            ])
            .output()
            .expect("rss-probe");
        assert!(out.status.success(), "rss-probe failed for {wl}/{arm}");
        let line = String::from_utf8(out.stdout).unwrap();
        let line = line.trim();
        writeln!(rss_csv, "{line}").unwrap();
        println!("  {line}");
    }

    // 6. Repaired 1T zcat benchmark vs unmodified control + igzip + libdeflate + rapidgzip.
    let zcat_csv_path = format!("{out_dir}/zcat_rounds.csv");
    let mut zcat_csv = File::create(&zcat_csv_path).unwrap();
    writeln!(zcat_csv, "arm,round,wall_ms,user_ms,sys_ms,minflt,maxrss_kb").unwrap();
    let upigz_unmod = "/home/antigravity/lmmx/upigz/target/release/upigz";
    let rapidgzip = "/home/antigravity/upigz-corpora/venv/bin/rapidgzip";
    let zcat_arms: Vec<(&str, &str, Vec<&str>)> = vec![
        ("upigz-unmod-P1", upigz_unmod, vec!["zcat", gz_path, "1", "1024"]),
        ("upigz-repaired-alloc-P1", self_exe_str, vec!["zcat-mode", "alloc", gz_path]),
        ("upigz-repaired-stream-P1", self_exe_str, vec!["zcat-mode", "stream", gz_path]),
        ("igzip", "igzip", vec!["-dc", gz_path]),
        ("libdeflate-gunzip", "libdeflate-gunzip", vec!["-dc", gz_path]),
        ("rapidgzip-P1", rapidgzip, vec!["-dc", "-P1", gz_path]),
        ("rapidgzip-P4", rapidgzip, vec!["-dc", "-P4", gz_path]),
    ];
    println!("\n=== ZCAT 1T REPAIRED VS CONTROLS on wd-256.json.gz (round 0 dropped, {rounds} kept, stdout -> /dev/null) ===");
    let mut zbuckets: Vec<Vec<(f64, f64, f64, i64, i64)>> =
        (0..zcat_arms.len()).map(|_| Vec::new()).collect();
    for r in 0..=rounds {
        let mut order: Vec<usize> = (0..zcat_arms.len()).collect();
        shuffle(&mut order, &mut seed);
        for idx in order {
            let (name, prog, ref args) = zcat_arms[idx];
            let res = spawn_timed(prog, args);
            writeln!(
                zcat_csv,
                "{name},{r},{:.4},{:.4},{:.4},{},{}",
                res.0, res.1, res.2, res.3, res.4
            )
            .unwrap();
            if r > 0 {
                zbuckets[idx].push(res);
            }
        }
    }
    for (idx, (name, _, _)) in zcat_arms.iter().enumerate() {
        let w: Vec<f64> = zbuckets[idx].iter().map(|x| x.0).collect();
        let u: Vec<f64> = zbuckets[idx].iter().map(|x| x.1).collect();
        let sy: Vec<f64> = zbuckets[idx].iter().map(|x| x.2).collect();
        let fl: Vec<i64> = zbuckets[idx].iter().map(|x| x.3).collect();
        let rs: Vec<i64> = zbuckets[idx].iter().map(|x| x.4).collect();
        let (gm, lo, hi) = gm_and_ci95(&w);
        let mbs = (corpus.raw.len() as f64) / (gm * 1e6) * 1000.0;
        println!(
            "{:<26} wall={:6.2} ms [{:6.2},{:6.2}] ({:7.1} MB/s)  usr={:6.1}  sys={:6.1}  minflt={:7.0}  maxrss={:6.1} MiB",
            name,
            gm,
            lo,
            hi,
            mbs,
            median(&u),
            median(&sy),
            mean_i64(&fl),
            median_i64(&rs) as f64 / 1024.0
        );
    }

    println!("\nSaved raw data to {csv_path}, {rss_csv_path}, {zcat_csv_path}");
}

fn cmd_rss_probe(gz_path: &str, wl: &str, scale: usize, threads: usize, arm: &str) {
    let corpus = prepare_corpus(gz_path);
    let (chunks, exact_len) = scale_chunks(&corpus.chunks, corpus.raw.len(), scale);
    let mut pool = make_recycled_pool(&chunks, threads);
    let s = match wl {
        "memcpy" => run_memcpy_arm(arm, &corpus, &chunks, exact_len, threads, &mut pool, false),
        "deflate" => run_deflate_arm(arm, &corpus, &chunks, threads, &mut pool, false),
        other => panic!("unknown workload {other}"),
    };
    println!(
        "{wl},{scale},{threads},{arm},{},{},{},{:.4},{:.4},{:.4},{:.4},{:.4}",
        s.maxrss_kb,
        s.call_minflt,
        s.anon_huge_delta_kb,
        s.call_wall_ms,
        s.call_user_ms,
        s.call_sys_ms,
        s.drop_wall_ms,
        s.drop_sys_ms
    );
}

fn cmd_deflate_s4(gz_path: &str, out_csv: &str, rounds: usize, threads_list: &[usize]) {
    let corpus = prepare_corpus(gz_path);
    let (chunks, exact_len) = scale_chunks(&corpus.chunks, corpus.raw.len(), 4);
    let mut csv = File::create(out_csv).unwrap();
    write_csv_header(&mut csv);
    let mut seed = 0xD1B54A32D192ED03u64;
    let arms = [
        "fresh_calloc_slab",
        "fresh_mmap_4k_slab",
        "fresh_thp_madvise_slab",
        "fresh_prefault_seq_slab",
        "fresh_parallel_touch_slab",
        "streaming_recycled",
    ];
    for &threads in threads_list {
        println!(
            "\n=== REAL DEFLATE scale=4x ({:.2} MiB) threads={threads} (round 0 dropped, {rounds} kept) ===",
            exact_len as f64 / (1024.0 * 1024.0)
        );
        let mut pool = make_recycled_pool(&chunks, threads);
        let mut buckets: Vec<Vec<Sample>> = (0..arms.len()).map(|_| Vec::new()).collect();
        for r in 0..=rounds {
            let mut order: Vec<usize> = (0..arms.len()).collect();
            shuffle(&mut order, &mut seed);
            for idx in order {
                let arm = arms[idx];
                let s = run_deflate_arm(arm, &corpus, &chunks, threads, &mut pool, false);
                write_csv_row(&mut csv, "deflate", 4, threads, arm, r, exact_len, &s);
                if r > 0 {
                    buckets[idx].push(s);
                }
            }
        }
        for (idx, arm) in arms.iter().enumerate() {
            summarize_samples(arm, exact_len, &buckets[idx]);
        }
    }
}

fn cmd_rss_and_zcat(gz_path: &str, out_dir: &str, rounds: usize) {
    fs::create_dir_all(out_dir).unwrap();
    let corpus = prepare_corpus(gz_path);
    let self_exe = env::current_exe().expect("current_exe");
    let self_exe_str = self_exe.to_str().unwrap();

    // Isolated RSS subprocess measurements.
    let rss_csv_path = format!("{out_dir}/isolated_rss.csv");
    let mut rss_csv = File::create(&rss_csv_path).unwrap();
    writeln!(
        rss_csv,
        "workload,scale,threads,arm,maxrss_kb,minflt,anon_huge_delta_kb,call_wall_ms,call_user_ms,call_sys_ms,drop_wall_ms,drop_sys_ms"
    )
    .unwrap();
    println!("\n=== ISOLATED SUBPROCESS RSS ===");
    for (wl, scale, threads, arm) in [
        ("memcpy", 4, 4, "control_vec_zero_bug"),
        ("memcpy", 4, 4, "fresh_calloc_direct"),
        ("memcpy", 4, 4, "fresh_uninit_direct"),
        ("memcpy", 4, 4, "fresh_thp_madvise"),
        ("memcpy", 4, 4, "streaming_recycled"),
        ("memcpy", 4, 4, "fresh_prefault_seq"),
        ("memcpy", 4, 4, "fresh_parallel_touch"),
        ("deflate", 1, 1, "control_1t_doubling_bug"),
        ("deflate", 1, 1, "repaired_1t_exact_calloc"),
        ("deflate", 4, 4, "fresh_calloc_slab"),
        ("deflate", 4, 4, "fresh_mmap_4k_slab"),
        ("deflate", 4, 4, "fresh_thp_madvise_slab"),
        ("deflate", 4, 4, "streaming_recycled"),
    ] {
        let out = Command::new(self_exe_str)
            .args([
                "rss-probe",
                gz_path,
                wl,
                &scale.to_string(),
                &threads.to_string(),
                arm,
            ])
            .output()
            .expect("rss-probe");
        assert!(out.status.success(), "rss-probe failed for {wl}/{arm}");
        let line = String::from_utf8(out.stdout).unwrap();
        let line = line.trim();
        writeln!(rss_csv, "{line}").unwrap();
        println!("  {line}");
    }

    // Zcat benchmark (round 0 dropped, `rounds` kept).
    let zcat_csv_path = format!("{out_dir}/zcat_rounds.csv");
    let mut zcat_csv = File::create(&zcat_csv_path).unwrap();
    writeln!(zcat_csv, "arm,round,wall_ms,user_ms,sys_ms,minflt,maxrss_kb").unwrap();
    let upigz_unmod = "/home/antigravity/lmmx/upigz/target/release/upigz";
    let rapidgzip = "/home/antigravity/upigz-corpora/venv/bin/rapidgzip";
    let zcat_arms: Vec<(&str, &str, Vec<&str>)> = vec![
        ("upigz-unmod-P1", upigz_unmod, vec!["zcat", gz_path, "1", "1024"]),
        ("upigz-repaired-alloc-P1", self_exe_str, vec!["zcat-mode", "alloc", gz_path]),
        ("upigz-repaired-stream-P1", self_exe_str, vec!["zcat-mode", "stream", gz_path]),
        ("igzip", "igzip", vec!["-dc", gz_path]),
        ("libdeflate-gunzip", "libdeflate-gunzip", vec!["-dc", gz_path]),
        ("rapidgzip-P1", rapidgzip, vec!["-dc", "-P1", gz_path]),
        ("rapidgzip-P4", rapidgzip, vec!["-dc", "-P4", gz_path]),
    ];
    let mut seed = 0x94D049BB133111EBu64;
    println!("\n=== ZCAT 1T REPAIRED VS CONTROLS on wd-256.json.gz (round 0 dropped, {rounds} kept, stdout -> /dev/null) ===");
    let mut zbuckets: Vec<Vec<(f64, f64, f64, i64, i64)>> =
        (0..zcat_arms.len()).map(|_| Vec::new()).collect();
    for r in 0..=rounds {
        let mut order: Vec<usize> = (0..zcat_arms.len()).collect();
        shuffle(&mut order, &mut seed);
        for idx in order {
            let (name, prog, ref args) = zcat_arms[idx];
            let res = spawn_timed(prog, args);
            writeln!(
                zcat_csv,
                "{name},{r},{:.4},{:.4},{:.4},{},{}",
                res.0, res.1, res.2, res.3, res.4
            )
            .unwrap();
            if r > 0 {
                zbuckets[idx].push(res);
            }
        }
    }
    for (idx, (name, _, _)) in zcat_arms.iter().enumerate() {
        let w: Vec<f64> = zbuckets[idx].iter().map(|x| x.0).collect();
        let u: Vec<f64> = zbuckets[idx].iter().map(|x| x.1).collect();
        let sy: Vec<f64> = zbuckets[idx].iter().map(|x| x.2).collect();
        let fl: Vec<i64> = zbuckets[idx].iter().map(|x| x.3).collect();
        let rs: Vec<i64> = zbuckets[idx].iter().map(|x| x.4).collect();
        let (gm, lo, hi) = gm_and_ci95(&w);
        let mbs = (corpus.raw.len() as f64) / (gm * 1e6) * 1000.0;
        println!(
            "{:<26} wall={:6.2} ms [{:6.2},{:6.2}] ({:7.1} MB/s)  usr={:6.1}  sys={:6.1}  minflt={:7.0}  maxrss={:6.1} MiB",
            name,
            gm,
            lo,
            hi,
            mbs,
            median(&u),
            median(&sy),
            mean_i64(&fl),
            median_i64(&rs) as f64 / 1024.0
        );
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: w2_fresh_memory <suite|deflate-s4|rss-zcat|zcat-mode|rss-probe> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "suite" => {
            let gz = args.get(2).map(String::as_str).unwrap_or("/home/antigravity/upigz-corpora/wd-256.json.gz");
            let out_dir = args.get(3).map(String::as_str).unwrap_or("data");
            let rounds: usize = args.get(4).map(|s| s.parse().unwrap()).unwrap_or(11);
            cmd_suite(gz, out_dir, rounds);
        }
        "deflate-s4" => {
            let gz = &args[2];
            let out_csv = &args[3];
            let rounds: usize = args[4].parse().unwrap();
            let threads: Vec<usize> = args[5].split(',').map(|s| s.parse().unwrap()).collect();
            cmd_deflate_s4(gz, out_csv, rounds, &threads);
        }
        "rss-zcat" => {
            let gz = &args[2];
            let out_dir = &args[3];
            let rounds: usize = args[4].parse().unwrap();
            cmd_rss_and_zcat(gz, out_dir, rounds);
        }
        "zcat-mode" => {
            zcat_mode(&args[2], &args[3]);
        }
        "rss-probe" => {
            cmd_rss_probe(
                &args[2],
                &args[3],
                args[4].parse().unwrap(),
                args[5].parse().unwrap(),
                &args[6],
            );
        }
        other => panic!("unknown subcommand: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninit_direct_initializes_exact_bytes() {
        let lens = [0usize, 1, 7, 63, 4096, 65537, 13];
        let total: usize = lens.iter().sum();
        let src_data: Vec<u8> = (0..total).map(|i| (i.wrapping_mul(37) ^ 0xA5) as u8).collect();
        let mut off = 0;
        let srcs: Vec<&[u8]> = lens
            .iter()
            .map(|&l| {
                let s = &src_data[off..off + l];
                off += l;
                s
            })
            .collect();

        for threads in [1, 2, 4] {
            let mut buf: Vec<u8> = Vec::with_capacity(total);
            let spare = &mut buf.spare_capacity_mut()[..total];
            let parts = split_disjoint_mut(spare, &lens);
            let written = parallel_write_uninit_chunks(parts, &srcs, threads);
            assert_eq!(written, total);
            unsafe {
                buf.set_len(total);
            }
            assert_eq!(buf, src_data);
        }
    }

    #[test]
    fn empty_uninit_direct() {
        let mut buf: Vec<u8> = Vec::with_capacity(0);
        let spare = &mut buf.spare_capacity_mut()[..0];
        let written = parallel_write_uninit_chunks(vec![spare], &[&[]], 1);
        assert_eq!(written, 0);
        unsafe {
            buf.set_len(0);
        }
        assert!(buf.is_empty());
    }

    #[test]
    fn gm_ci_basic() {
        let vals = [10.0; 11];
        let (gm, lo, hi) = gm_and_ci95(&vals);
        assert!((gm - 10.0).abs() < 1e-6);
        assert!((lo - 10.0).abs() < 1e-6);
        assert!((hi - 10.0).abs() < 1e-6);
    }
}
