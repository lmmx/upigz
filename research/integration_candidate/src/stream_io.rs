//! Bounded compressed-input streaming reader for `M3a-lin` composed (100% safe Rust).
//!
//! Reads gzip input incrementally from any `R: Read` in a bounded sliding window
//! (`default_window_bytes(cap, chunk_bytes)` = `max(4 MiB, (cap + 2) * chunk_bytes)`),
//! never calling `std::fs::read` on the full file. Handles:
//! - RFC 1952 headers (`FEXTRA`, `FNAME`, `FCOMMENT`, `FHCRC`) and trailers (`CRC-32`, `ISIZE`),
//! - Multi-member concatenated streams (including empty and 2-byte `"[\n"` members),
//! - Arbitrary member sizes much larger than the input window,
//! - Overlapping LZ77 copies across window and chunk boundaries (rolling 32 KiB window),
//! - False-positive chunk start chaining and continuation across batches,
//! - Stored-block fallback via `find_chunks_parallel_nibble`,
//! - Clean `Err` on truncated EOF, corrupt headers/trailers, or trailing garbage.

use crate::lut_finder::find_chunks_parallel_nibble;
use crate::m3a::fast::Err;
use crate::m3a::finder::IN_PAD;
use crate::m3a::gzip::verify_trailer;
use crate::m3a::pipeline::StreamStats;
use crate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear,
    TokenDecoder, TokenStream, WINDOW,
};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const MIN_WINDOW_BYTES: usize = 4 * 1024 * 1024;
const MAX_WINDOW_BYTES: usize = 64 * 1024 * 1024;
const MIN_EFFECTIVE_CHUNK: usize = 32 * 1024;
const NON_EOF_SCAN_GUARD: usize = 64;

/// Default bounded compressed-input sliding window size.
pub fn default_window_bytes(cap: usize, chunk_bytes: usize) -> usize {
    let cap_term = cap.saturating_add(2).saturating_mul(chunk_bytes.max(1));
    cap_term.max(MIN_WINDOW_BYTES).min(MAX_WINDOW_BYTES)
}

enum HeaderParse {
    Ok(usize),
    NeedMore,
    Err(Err),
}

fn parse_header_stream(f: &[u8]) -> HeaderParse {
    if f.len() < 10 {
        return HeaderParse::NeedMore;
    }
    if f[0] != 0x1f || f[1] != 0x8b {
        return HeaderParse::Err("bad gzip magic");
    }
    if f[2] != 8 {
        return HeaderParse::Err("unsupported compression method");
    }
    let flg = f[3];
    if flg & 0xe0 != 0 {
        return HeaderParse::Err("reserved gzip header flags set");
    }
    let mut p = 10usize;
    if flg & 4 != 0 {
        if p + 2 > f.len() {
            return HeaderParse::NeedMore;
        }
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2;
        if p + xlen > f.len() {
            return HeaderParse::NeedMore;
        }
        p += xlen;
    }
    if flg & 8 != 0 {
        while p < f.len() && f[p] != 0 {
            p += 1;
        }
        if p >= f.len() {
            return HeaderParse::NeedMore;
        }
        p += 1;
    }
    if flg & 16 != 0 {
        while p < f.len() && f[p] != 0 {
            p += 1;
        }
        if p >= f.len() {
            return HeaderParse::NeedMore;
        }
        p += 1;
    }
    if flg & 2 != 0 {
        if p + 2 > f.len() {
            return HeaderParse::NeedMore;
        }
        let want = u16::from_le_bytes([f[p], f[p + 1]]);
        let mut h = crc32fast::Hasher::new();
        h.update(&f[..p]);
        let got = (h.finalize() & 0xffff) as u16;
        if want != got {
            return HeaderParse::Err("FHCRC mismatch");
        }
        p += 2;
    }
    HeaderParse::Ok(p)
}

fn fill_window(
    reader: &mut impl Read,
    buf: &mut Vec<u8>,
    valid_len: &mut usize,
    target_len: usize,
    eof: &mut bool,
) -> Result<(), Err> {
    let needed = target_len.saturating_add(IN_PAD);
    if buf.len() < needed {
        buf.resize(needed, 0);
    }
    while !*eof && *valid_len < target_len {
        match reader.read(&mut buf[*valid_len..target_len]) {
            Ok(0) => {
                *eof = true;
            }
            Ok(n) => {
                *valid_len += n;
            }
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("input read error"),
        }
    }
    for b in &mut buf[*valid_len..*valid_len + IN_PAD] {
        *b = 0;
    }
    Ok(())
}

fn shift_consumed(buf: &mut [u8], valid_len: &mut usize, consume: usize) {
    debug_assert!(consume <= *valid_len);
    if consume > 0 {
        buf.copy_within(consume..*valid_len, 0);
        *valid_len -= consume;
    }
    for b in &mut buf[*valid_len..*valid_len + IN_PAD] {
        *b = 0;
    }
}

struct ChunkWork {
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
    fp_ring: Option<RingLinear>,
}

struct ConfirmedChunk {
    tok: TokenStream,
    window: Box<[u8; WINDOW]>,
    hist_len: usize,
}

#[derive(Default)]
struct ReaderPools {
    dec_pool: Vec<TokenDecoder>,
    ring_pool: Vec<RingLinear>,
    out_pool: Vec<Vec<u8>>,
    rewind: Option<RewindSize>,
}

impl ReaderPools {
    fn prepare(&mut self, n: usize, rewind: RewindSize) {
        if self.rewind != Some(rewind) {
            self.ring_pool.clear();
            self.rewind = Some(rewind);
        }
        while self.dec_pool.len() < n {
            self.dec_pool.push(TokenDecoder::default());
        }
        while self.ring_pool.len() < n {
            self.ring_pool.push(RingLinear::new(rewind));
        }
        while self.out_pool.len() < n {
            self.out_pool.push(Vec::new());
        }
    }
}

/// Bounded compressed-input streaming decode using `m3a_lin_composed` and default window sizing.
pub fn decode_stream_reader<R: Read, W: Write>(
    reader: R,
    sink: W,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
) -> Result<StreamStats, Err> {
    let win = default_window_bytes(cap.max(1), chunk_bytes.max(1));
    decode_stream_reader_with_window(reader, sink, threads, chunk_bytes, cap, rewind, win)
}

/// Bounded compressed-input streaming decode with an explicit compressed-input sliding window size.
pub fn decode_stream_reader_with_window<R: Read, W: Write>(
    mut reader: R,
    mut sink: W,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    initial_window_bytes: usize,
) -> Result<StreamStats, Err> {
    let threads = threads.max(1);
    let cap = cap.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let mut window_bytes = initial_window_bytes.max(1024).min(MAX_WINDOW_BYTES);
    let max_window_bytes = MAX_WINDOW_BYTES.max(window_bytes);

    let mut stats = StreamStats {
        rewind_bytes: rewind.buf_bytes(),
        cap,
        ..StreamStats::default()
    };

    let mut buf = vec![0u8; window_bytes + IN_PAD];
    let mut valid_len = 0usize;
    let mut eof = false;
    let mut pools = ReaderPools::default();
    let pool_n = cap.max(threads);
    pools.prepare(pool_n, rewind);

    let mut cur_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();

    loop {
        // 1. Parse next RFC 1952 member header (or exit cleanly at EOF after >= 1 member).
        fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
        if valid_len == 0 && eof {
            if stats.members == 0 {
                return Err("empty gzip input");
            }
            break;
        }
        let body = loop {
            match parse_header_stream(&buf[..valid_len]) {
                HeaderParse::Ok(off) => break off,
                HeaderParse::Err(e) => return Err(e),
                HeaderParse::NeedMore => {
                    if eof {
                        return Err("truncated gzip header");
                    }
                    if valid_len < window_bytes {
                        fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
                    } else if window_bytes < max_window_bytes {
                        window_bytes = (window_bytes * 2).min(max_window_bytes);
                        fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
                    } else {
                        return Err("gzip header exceeds max streaming window");
                    }
                }
            }
        };
        shift_consumed(&mut buf, &mut valid_len, body);

        // 2. Decode member body incrementally across sliding compressed-input windows.
        cur_win.fill(0);
        let mut cur_hist = 0usize;
        let mut cur_bp = 0u64;
        let mut member_crc = crc32fast::Hasher::new();
        let mut member_out_bytes = 0u64;
        let mut member_end_bitpos: Option<u64> = None;

        while member_end_bitpos.is_none() {
            fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
            let cur_byte = (cur_bp / 8) as usize;
            if valid_len == 0 && eof {
                return Err("truncated gzip body");
            }

            let eff_chunk = chunk_bytes
                .min((window_bytes / 4).max(MIN_EFFECTIVE_CHUNK))
                .max(1);
            let scan_end = if eof {
                valid_len.saturating_sub(8)
            } else {
                valid_len.saturating_sub(NON_EOF_SCAN_GUARD)
            };

            let mut s = if scan_end > cur_byte.saturating_add(eff_chunk) {
                let mut found = find_chunks_parallel_nibble(
                    &buf[..valid_len + IN_PAD],
                    cur_byte,
                    scan_end,
                    eff_chunk,
                    threads,
                );
                found[0] = cur_bp;
                found.retain(|&bp| bp == cur_bp || bp > cur_bp);
                if found.last().copied() != Some(u64::MAX) {
                    found.push(u64::MAX);
                }
                found
            } else {
                vec![cur_bp, u64::MAX]
            };

            // If we are not at EOF and found zero interior chunk starts, refill/shift/grow before
            // attempting to decode past the window tail.
            if !eof && s.len() <= 2 {
                if valid_len < window_bytes {
                    fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
                    continue;
                }
                if cur_byte > 0 {
                    shift_consumed(&mut buf, &mut valid_len, cur_byte);
                    cur_bp -= cur_byte as u64 * 8;
                    continue;
                }
                if window_bytes < max_window_bytes {
                    window_bytes = (window_bytes * 2).min(max_window_bytes);
                    fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
                    continue;
                }
                return Err("single deflate block exceeds max streaming window");
            }

            // Ensure sentinel is present and bound the batch size to keep in-flight memory capped.
            if s.len() < 2 {
                s = vec![cur_bp, u64::MAX];
            }
            let total_cands = s.len() - 1;
            let batch_n = if eof {
                total_cands.min(pool_n)
            } else {
                // Exclude the final open-ended [s_m, u64::MAX] span when not at EOF.
                total_cands.saturating_sub(1).min(pool_n).max(1)
            };
            stats.chunks_found += batch_n;

            let padded = &buf[..valid_len + IN_PAD];
            let mut p1_results: Vec<Option<Result<ChunkWork, Err>>> =
                (0..batch_n).map(|_| None).collect();

            // 2a. Parallel Pass 1 across batch_n candidate chunks using bounded pool.
            let worker_count = threads.min(batch_n);
            pools.prepare(batch_n.max(worker_count), rewind);
            if worker_count == 1 || batch_n == 1 {
                let dec = &mut pools.dec_pool[0];
                let ring = &mut pools.ring_pool[0];
                for k in 0..batch_n {
                    let mut tok = TokenStream::default();
                    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                    let r = dec.run_tokens_fused_lin_start_bce(
                        padded,
                        s[k],
                        s[k + 1],
                        &mut tok,
                        ring,
                        &mut phi,
                    );
                    p1_results[k] = Some(r.map(|()| {
                        let fp_ring = if !tok.finished && tok.end_bitpos != s[k + 1] {
                            Some(std::mem::replace(ring, RingLinear::new(rewind)))
                        } else {
                            None
                        };
                        ChunkWork { tok, phi, fp_ring }
                    }));
                }
            } else {
                let next = AtomicUsize::new(0);
                let slots: Vec<Mutex<&mut Option<Result<ChunkWork, Err>>>> =
                    p1_results.iter_mut().map(Mutex::new).collect();
                let mut active_decs: Vec<TokenDecoder> =
                    pools.dec_pool.drain(..worker_count).collect();
                let mut active_rings: Vec<RingLinear> =
                    pools.ring_pool.drain(..worker_count).collect();
                let dec_slots: Vec<Mutex<&mut TokenDecoder>> =
                    active_decs.iter_mut().map(Mutex::new).collect();
                let ring_slots: Vec<Mutex<&mut RingLinear>> =
                    active_rings.iter_mut().map(Mutex::new).collect();
                let next_ref = &next;
                let s_ref = &s;
                let slots_ref = &slots;
                std::thread::scope(|sc| {
                    for w in 0..worker_count {
                        let dec_m = &dec_slots[w];
                        let ring_m = &ring_slots[w];
                        sc.spawn(move || {
                            let mut dec = dec_m.lock().unwrap();
                            let mut ring = ring_m.lock().unwrap();
                            loop {
                                let k = next_ref.fetch_add(1, Ordering::Relaxed);
                                if k >= batch_n {
                                    break;
                                }
                                let mut tok = TokenStream::default();
                                let mut phi: Box<[u16; WINDOW]> =
                                    vec![0u16; WINDOW].try_into().unwrap();
                                let r = dec.run_tokens_fused_lin_start_bce(
                                    padded,
                                    s_ref[k],
                                    s_ref[k + 1],
                                    &mut tok,
                                    &mut ring,
                                    &mut phi,
                                );
                                let res = r.map(|()| {
                                    let fp_ring = if !tok.finished && tok.end_bitpos != s_ref[k + 1] {
                                        Some(std::mem::replace(
                                            &mut **ring,
                                            RingLinear::new(rewind),
                                        ))
                                    } else {
                                        None
                                    };
                                    ChunkWork { tok, phi, fp_ring }
                                });
                                **slots_ref[k].lock().unwrap() = Some(res);
                            }
                        });
                    }
                });
                drop(dec_slots);
                drop(ring_slots);
                drop(slots);
                pools.dec_pool.extend(active_decs);
                pools.ring_pool.extend(active_rings);
            }

            // 2b. Exact serial chaining, false-positive recovery, and WindowMap hand-off.
            let mut confirmed: Vec<ConfirmedChunk> = Vec::with_capacity(batch_n);
            let mut confirmed_end_bp = cur_bp;
            let mut fp_dec: Option<TokenDecoder> = None;
            let mut k = 0usize;
            let mut need_more_window = false;

            while k < batch_n {
                let mut cur = match p1_results[k].take().unwrap() {
                    Ok(c) => c,
                    Err(e) => {
                        if eof {
                            return Err(e);
                        }
                        need_more_window = true;
                        break;
                    }
                };
                let mut hit_window_limit = false;
                loop {
                    if cur.tok.finished {
                        member_end_bitpos = Some(cur.tok.end_bitpos);
                        confirmed_end_bp = cur.tok.end_bitpos;
                        cur.tok.finalize_cmds();
                        stats.tok_bytes += cur.tok.tok_bytes() as u64;
                        let win_snap = cur_win.clone();
                        let hist_snap = cur_hist;
                        confirmed.push(ConfirmedChunk {
                            tok: cur.tok,
                            window: win_snap,
                            hist_len: hist_snap,
                        });
                        stats.chunks_kept += 1;
                        break;
                    }

                    // Skip false-positive candidate starts strictly before cur.tok.end_bitpos.
                    let mut j = k + 1;
                    while j < s.len() - 1 && s[j] < cur.tok.end_bitpos {
                        if j < batch_n {
                            let _ = p1_results[j].take();
                        }
                        stats.fp_recoveries += 1;
                        j += 1;
                    }

                    if j < batch_n && cur.tok.end_bitpos == s[j] {
                        cur.tok.finalize_cmds();
                        stats.tok_bytes += cur.tok.tok_bytes() as u64;
                        let win_snap = cur_win.clone();
                        let hist_snap = cur_hist;
                        cur_hist = resolve_phi_valid(
                            &cur.phi,
                            &cur_win,
                            cur_hist,
                            cur.tok.out_len,
                            &mut next_win,
                        );
                        std::mem::swap(&mut cur_win, &mut next_win);
                        confirmed_end_bp = cur.tok.end_bitpos;
                        confirmed.push(ConfirmedChunk {
                            tok: cur.tok,
                            window: win_snap,
                            hist_len: hist_snap,
                        });
                        stats.chunks_kept += 1;
                        k = j;
                        break;
                    }

                    if j == batch_n && s[j] != u64::MAX && cur.tok.end_bitpos == s[j] {
                        cur.tok.finalize_cmds();
                        stats.tok_bytes += cur.tok.tok_bytes() as u64;
                        let win_snap = cur_win.clone();
                        let hist_snap = cur_hist;
                        cur_hist = resolve_phi_valid(
                            &cur.phi,
                            &cur_win,
                            cur_hist,
                            cur.tok.out_len,
                            &mut next_win,
                        );
                        std::mem::swap(&mut cur_win, &mut next_win);
                        confirmed_end_bp = cur.tok.end_bitpos;
                        confirmed.push(ConfirmedChunk {
                            tok: cur.tok,
                            window: win_snap,
                            hist_len: hist_snap,
                        });
                        stats.chunks_kept += 1;
                        k = batch_n;
                        break;
                    }

                    // If we are not at EOF and the next boundary is beyond the scanned window,
                    // pause here, commit confirmed chunks, shift forward, and refill.
                    if !eof && j >= s.len() - 1 {
                        hit_window_limit = true;
                        need_more_window = true;
                        break;
                    }

                    let stop_bp = if j < s.len() - 1 { s[j] } else { u64::MAX };
                    if !eof && stop_bp == u64::MAX {
                        hit_window_limit = true;
                        need_more_window = true;
                        break;
                    }

                    let prev_bp = cur.tok.end_bitpos;
                    let dec = fp_dec.get_or_insert_with(TokenDecoder::default);
                    let ring = cur.fp_ring.as_mut().ok_or("missing continuation ring")?;
                    match dec.run_tokens_fused_lin_continue_bce(
                        padded,
                        stop_bp,
                        &mut cur.tok,
                        ring,
                        &mut cur.phi,
                    ) {
                        Ok(()) => {
                            if !cur.tok.finished && cur.tok.end_bitpos <= prev_bp {
                                if eof {
                                    return Err("chunk chaining made no progress");
                                }
                                hit_window_limit = true;
                                need_more_window = true;
                                break;
                            }
                        }
                        Err(e) => {
                            if eof {
                                return Err(e);
                            }
                            hit_window_limit = true;
                            need_more_window = true;
                            break;
                        }
                    }
                }
                if member_end_bitpos.is_some() || hit_window_limit {
                    break;
                }
            }
            drop(p1_results);

            // 2c. Replay confirmed chunks in parallel + ordered write + incremental CRC-32.
            let num_conf = confirmed.len();
            if num_conf > 0 {
                let mut crcs = vec![0u32; num_conf];
                pools.prepare(num_conf, rewind);
                let mut out_bufs: Vec<Vec<u8>> = pools.out_pool.drain(..num_conf).collect();
                if threads == 1 || num_conf == 1 {
                    for m in 0..num_conf {
                        let len = confirmed[m].tok.out_len;
                        if out_bufs[m].len() < len {
                            out_bufs[m].resize(len, 0);
                        }
                        crcs[m] = replay_u8_fast_bce_direct_crc_stripe(
                            &confirmed[m].tok,
                            &confirmed[m].window,
                            confirmed[m].hist_len,
                            &mut out_bufs[m][..len],
                        )?;
                    }
                } else {
                    let next = AtomicUsize::new(0);
                    let err: Mutex<Option<Err>> = Mutex::new(None);
                    let buf_slots: Vec<Mutex<&mut Vec<u8>>> =
                        out_bufs.iter_mut().map(Mutex::new).collect();
                    let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
                    std::thread::scope(|sc| {
                        for _ in 0..threads.min(num_conf) {
                            sc.spawn(|| loop {
                                let m = next.fetch_add(1, Ordering::Relaxed);
                                if m >= num_conf {
                                    break;
                                }
                                if err.lock().unwrap().is_some() {
                                    break;
                                }
                                let len = confirmed[m].tok.out_len;
                                let mut dst = buf_slots[m].lock().unwrap();
                                if dst.len() < len {
                                    dst.resize(len, 0);
                                }
                                match replay_u8_fast_bce_direct_crc_stripe(
                                    &confirmed[m].tok,
                                    &confirmed[m].window,
                                    confirmed[m].hist_len,
                                    &mut dst[..len],
                                ) {
                                    Ok(c) => **crc_slots[m].lock().unwrap() = c,
                                    Err(e) => {
                                        let mut g = err.lock().unwrap();
                                        if g.is_none() {
                                            *g = Some(e);
                                        }
                                    }
                                }
                            });
                        }
                    });
                    drop(buf_slots);
                    drop(crc_slots);
                    if let Some(e) = err.into_inner().unwrap() {
                        pools.out_pool.extend(out_bufs);
                        return Err(e);
                    }
                }

                for m in 0..num_conf {
                    let len = confirmed[m].tok.out_len;
                    sink.write_all(&out_bufs[m][..len])
                        .map_err(|_| "sink write failed")?;
                    let chunk_h = crc32fast::Hasher::new_with_initial_len(crcs[m], len as u64);
                    member_crc.combine(&chunk_h);
                    member_out_bytes += len as u64;
                    out_bufs[m].clear();
                }
                pools.out_pool.extend(out_bufs);
            }

            // 2d. Advance sliding window past confirmed consumed bytes, or grow if stalled.
            if let Some(end_bp) = member_end_bitpos {
                let end_byte = (end_bp / 8) as usize;
                shift_consumed(&mut buf, &mut valid_len, end_byte);
                break;
            }
            if confirmed_end_bp > cur_bp {
                let consume = (confirmed_end_bp / 8) as usize;
                shift_consumed(&mut buf, &mut valid_len, consume);
                cur_bp = confirmed_end_bp % 8;
            } else if need_more_window && !eof {
                if valid_len < window_bytes {
                    fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
                } else if cur_byte > 0 {
                    shift_consumed(&mut buf, &mut valid_len, cur_byte);
                    cur_bp -= cur_byte as u64 * 8;
                } else if window_bytes < max_window_bytes {
                    window_bytes = (window_bytes * 2).min(max_window_bytes);
                    fill_window(&mut reader, &mut buf, &mut valid_len, window_bytes, &mut eof)?;
                } else {
                    return Err("stream stalled: chunk exceeds max streaming window");
                }
            } else if eof {
                return Err("unexpected EOF in gzip member");
            } else {
                return Err("streaming decoder made no progress");
            }
        }

        // 3. Verify 8-byte member trailer (refill if trailer straddles a window boundary).
        if valid_len < 8 && !eof {
            fill_window(&mut reader, &mut buf, &mut valid_len, 8.max(window_bytes), &mut eof)?;
        }
        let got_crc = member_crc.finalize();
        verify_trailer(&buf[..valid_len], 0, got_crc, member_out_bytes as u32)?;
        shift_consumed(&mut buf, &mut valid_len, 8);

        stats.members += 1;
        stats.out_bytes += member_out_bytes;
        stats.crc32_last = got_crc;
    }

    Ok(stats)
}
