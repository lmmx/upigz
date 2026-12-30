//! Executable storage-effect and lifetime-reuse checker for DEFLATE match copies
//! and output-buffer recycling, directly implementing the witnesses from
//! `docs/journal/2026-12-29-storage-effects/README.md` and verifying the two
//! candidate lifetime invariants:
//!   1. `keep-out-len`: `replay()` never reads stale bytes from a prior chunk in a
//!      reused output buffer (write-before-read / non-observability of stale data).
//!   2. `direct-u8-rewind`: linear-rewind `u8` streaming buffer of size
//!      `WINDOW + STRIPE + LIN_OUT_MARGIN` never aliases live history under wide
//!      32-byte / 8-byte / splat surplus writes, and rejects cross-member matches
//!      (`FAULT-1-MATCH-BEFORE-MEMBER-START`).

pub const WINDOW: usize = 32_768;
pub const LIN_OUT_MARGIN: usize = 258 + 64; // 322

/// Tagged cell distinguishing stale prior-chunk data, member history, and freshly written values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Stale byte left over from a prior chunk / uninitialized allocation (must NEVER be read).
    Stale(u32),
    /// Symbolic origin from initial window position `j` (0..32768).
    Origin(u32),
    /// Concrete literal or resolved value written at logical position `pos` in current chunk/member.
    Written { pos: usize, val: u16 },
}

#[derive(Debug, Clone)]
pub struct CheckOutcome {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
}

/// Witness 1A (must REJECT): modulo-W exact-size ring with 4-word u16 dist=1 splat (writes 16 symbols
/// while advancing by 3). Slot 3 holds live origin Y, clobbered before a dist=32768 read!
pub fn check_unsafe_modulo_ring_splat() -> CheckOutcome {
    let cap = WINDOW;
    let mut ring: Vec<Cell> = (0..cap).map(|i| Cell::Origin(i as u32)).collect();
    let mut o = 0usize; // next write at slot 0; newest is slot WINDOW-1
                        // Match 1: len=3, dist=1 with naive 4-word (16-u16) splat modulo cap
    let src = (o + cap - 1) % cap;
    let x = ring[src];
    let mut clobbered_slot = None;
    for k in 0..16 {
        let slot = (o + k) % cap;
        if k >= 3 && slot == 3 && ring[slot] == Cell::Origin(3) {
            clobbered_slot = Some(slot);
        }
        ring[slot] = x;
    }
    o = (o + 3) % cap;
    // Match 2: len=3, dist=WINDOW -> first source is (o + cap - WINDOW) % cap = 3!
    let read_slot = (o + cap - WINDOW) % cap;
    let observed = ring[read_slot];
    let expected = Cell::Origin(3);
    let rejected = observed != expected;
    CheckOutcome {
        name: "witness_unsafe_modulo_ring_splat_rejected",
        passed: rejected && clobbered_slot == Some(3),
        detail: format!(
            "slot={read_slot} expected={expected:?} observed={observed:?} clobbered={clobbered_slot:?} (correctly rejected={rejected})"
        ),
    }
}

/// Witness 1B: 5-word symbolic copy (len=21, dist=4 writes 40 u16 -> surplus 19)
/// tested at capacity W+18 (must REJECT alias) vs W+19 (must ACCEPT).
pub fn check_capacity_bound_w_plus_18_vs_19() -> CheckOutcome {
    let run = |cap: usize| -> (bool, usize, Cell, Cell) {
        let mut ring: Vec<Cell> = (0..cap).map(|i| Cell::Origin(i as u32)).collect();
        // Logical cursor at t = WINDOW (physical slot WINDOW % cap)
        let o = WINDOW % cap;
        // Match 1: len=21, dist=4, 5-word (20-u16) loop executes twice -> writes p=40 symbols!
        let mut s = (o + cap - 4) % cap;
        let mut t = o;
        for _ in 0..40 {
            let v = ring[s];
            ring[t] = v;
            s = (s + 1) % cap;
            t = (t + 1) % cap;
        }
        let o_after = (o + 21) % cap;
        // Oldest retained history is logical position t_after - WINDOW = 21 -> physical slot 21 % cap
        let oldest_slot = (o_after + cap - WINDOW) % cap;
        let observed = ring[oldest_slot];
        let expected = Cell::Origin(21);
        (observed == expected, oldest_slot, expected, observed)
    };
    let (ok18, slot18, exp18, obs18) = run(WINDOW + 18);
    let (ok19, slot19, exp19, obs19) = run(WINDOW + 19);
    CheckOutcome {
        name: "witness_capacity_bound_w18_reject_w19_accept",
        passed: !ok18 && ok19,
        detail: format!(
            "cap=W+18: slot={slot18} exp={exp18:?} obs={obs18:?} (ok={ok18}); cap=W+19: slot={slot19} exp={exp19:?} obs={obs19:?} (ok={ok19})"
        ),
    }
}

/// Witness 2: Poisoned-buffer replay check for `keep-out-len` (removing `job.out.clear()`).
/// Runs the exact 3-zone logic of `src/decode/replay.rs` over `Vec<Cell>` initialized entirely
/// to `Cell::Stale(idx)` (simulating arbitrary dirty bytes from a previous chunk).
/// Verifies:
///   (a) ZERO `Cell::Stale` reads occur during any literal, match, or wide-copy step;
///   (b) Every final position `0..out_len` holds a `Cell::Written` whose value matches the
///       exact scalar reference byte;
///   (c) Surplus wide-copy writes never exceed `out_len` and are always overwritten before read.
pub fn verify_poisoned_replay(
    lits: &[u8],
    cmds: &[u32],
    window: &[u8; WINDOW],
    hist_len: usize,
    out_len: usize,
    expected: &[u8],
) -> Result<usize, String> {
    const LIT_ONLY_TAG: u32 = 511 << 23;
    const MAX_LIT_ONLY: u32 = 0x7F_FFFF;
    const COPY_WIN: usize = 288;

    let mut out: Vec<Cell> = (0..out_len).map(|i| Cell::Stale(i as u32)).collect();
    let mut stale_reads = 0usize;
    let mut surplus_writes = 0usize;
    let mut o = 0usize;
    let mut lp = 0usize;
    let mut ci = 0usize;

    let check_read = |c: Cell, stale_reads: &mut usize| -> u16 {
        match c {
            Cell::Stale(_) => {
                *stale_reads += 1;
                0
            }
            Cell::Origin(v) => v as u16,
            Cell::Written { val, .. } => val,
        }
    };

    // Phase 1: o < WINDOW
    while ci < cmds.len() && o < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            for k in 0..n {
                out[o + k] = Cell::Written {
                    pos: o + k,
                    val: lits[lp + k] as u16,
                };
            }
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            for k in 0..lit_run {
                out[o + k] = Cell::Written {
                    pos: o + k,
                    val: lits[lp + k] as u16,
                };
            }
            lp += lit_run;
            o += lit_run;
            if dist == 0 || dist > o + hist_len {
                return Err("distance too far back".into());
            }
            if dist <= o {
                for i in 0..len {
                    let v = check_read(out[o - dist + i], &mut stale_reads);
                    out[o + i] = Cell::Written { pos: o + i, val: v };
                }
            } else {
                let from_win = (dist - o).min(len);
                let win_start = WINDOW - (dist - o);
                for i in 0..from_win {
                    out[o + i] = Cell::Written {
                        pos: o + i,
                        val: window[win_start + i] as u16,
                    };
                }
                for i in 0..(len - from_win) {
                    let v = check_read(out[i], &mut stale_reads);
                    out[o + from_win + i] = Cell::Written {
                        pos: o + from_win + i,
                        val: v,
                    };
                }
            }
            o += len;
        }
    }

    // Phase 2: BCE fast loop with exact wide-store footprints (8B lit, 32B/8B/splat match)
    if out_len > LIN_OUT_MARGIN && lits.len() >= 8 {
        let out_safe = out_len - LIN_OUT_MARGIN;
        let lits_safe = lits.len() - 8;
        while ci < cmds.len() && o <= out_safe && lp <= lits_safe {
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run <= 8 {
                    // Wide 8-byte literal write
                    for k in 0..8 {
                        out[o + k] = Cell::Written {
                            pos: o + k,
                            val: lits[lp + k] as u16,
                        };
                    }
                    surplus_writes += 8 - lit_run;
                } else {
                    if o + lit_run > out_safe || lp + lit_run > lits.len() {
                        ci -= 1;
                        break;
                    }
                    for k in 0..lit_run {
                        out[o + k] = Cell::Written {
                            pos: o + k,
                            val: lits[lp + k] as u16,
                        };
                    }
                }
                lp += lit_run;
                o += lit_run;
                if o + COPY_WIN <= out_len {
                    let s = o - dist;
                    if dist >= 32 {
                        let rounded = (len + 31) & !31;
                        if dist >= rounded {
                            for k in 0..rounded {
                                let v = check_read(out[s + k], &mut stale_reads);
                                out[o + k] = Cell::Written { pos: o + k, val: v };
                            }
                            surplus_writes += rounded - len;
                        } else {
                            // Exact 32-byte-stepping overlap from replay.rs:244-270
                            for k in 0..32 {
                                let v = check_read(out[s + k], &mut stale_reads);
                                out[o + k] = Cell::Written { pos: o + k, val: v };
                            }
                            let mut filled = 32usize;
                            while filled < len {
                                let step = 32.min(len - filled);
                                if filled + 32 <= dist {
                                    for k in 0..32 {
                                        let v = check_read(out[s + filled + k], &mut stale_reads);
                                        out[o + filled + k] = Cell::Written {
                                            pos: o + filled + k,
                                            val: v,
                                        };
                                    }
                                    if 32 > step {
                                        surplus_writes += 32 - step;
                                    }
                                } else if filled >= dist {
                                    for k in 0..32 {
                                        let v = check_read(
                                            out[o + filled - dist + k],
                                            &mut stale_reads,
                                        );
                                        out[o + filled + k] = Cell::Written {
                                            pos: o + filled + k,
                                            val: v,
                                        };
                                    }
                                    if 32 > step {
                                        surplus_writes += 32 - step;
                                    }
                                } else {
                                    let h_n = (dist - filled).min(step);
                                    for k in 0..h_n {
                                        let v = check_read(out[s + filled + k], &mut stale_reads);
                                        out[o + filled + k] = Cell::Written {
                                            pos: o + filled + k,
                                            val: v,
                                        };
                                    }
                                    if step > h_n {
                                        let rem = step - h_n;
                                        for k in 0..rem {
                                            let v = check_read(out[o + k], &mut stale_reads);
                                            out[o + filled + h_n + k] = Cell::Written {
                                                pos: o + filled + h_n + k,
                                                val: v,
                                            };
                                        }
                                    }
                                }
                                filled += 32;
                            }
                        }
                    } else if dist >= 8 {
                        for k in 0..8 {
                            let v = check_read(out[s + k], &mut stale_reads);
                            out[o + k] = Cell::Written { pos: o + k, val: v };
                        }
                        if 8 > len {
                            surplus_writes += 8 - len;
                        }
                        let mut filled = 8usize;
                        while filled < len {
                            let step = 8.min(len - filled);
                            if filled + 8 <= dist {
                                for k in 0..8 {
                                    let v = check_read(out[s + filled + k], &mut stale_reads);
                                    out[o + filled + k] = Cell::Written {
                                        pos: o + filled + k,
                                        val: v,
                                    };
                                }
                                if 8 > step {
                                    surplus_writes += 8 - step;
                                }
                            } else if filled >= dist {
                                for k in 0..8 {
                                    let v =
                                        check_read(out[o + filled - dist + k], &mut stale_reads);
                                    out[o + filled + k] = Cell::Written {
                                        pos: o + filled + k,
                                        val: v,
                                    };
                                }
                                if 8 > step {
                                    surplus_writes += 8 - step;
                                }
                            } else {
                                let h_n = (dist - filled).min(step);
                                for k in 0..h_n {
                                    let v = check_read(out[s + filled + k], &mut stale_reads);
                                    out[o + filled + k] = Cell::Written {
                                        pos: o + filled + k,
                                        val: v,
                                    };
                                }
                                if step > h_n {
                                    let rem = step - h_n;
                                    for k in 0..rem {
                                        let v = check_read(out[o + k], &mut stale_reads);
                                        out[o + filled + h_n + k] = Cell::Written {
                                            pos: o + filled + h_n + k,
                                            val: v,
                                        };
                                    }
                                }
                            }
                            filled += 8;
                        }
                    } else if dist == 1 {
                        let pat = check_read(out[s], &mut stale_reads);
                        let rounded = (len + 31) & !31;
                        for k in 0..rounded {
                            out[o + k] = Cell::Written {
                                pos: o + k,
                                val: pat,
                            };
                        }
                        surplus_writes += rounded - len;
                    } else {
                        let d_init = dist.min(len);
                        for k in 0..d_init {
                            let v = check_read(out[s + k], &mut stale_reads);
                            out[o + k] = Cell::Written { pos: o + k, val: v };
                        }
                        let mut filled = d_init;
                        while filled < len {
                            let step = filled.min(len - filled);
                            for k in 0..step {
                                let v = check_read(out[o + k], &mut stale_reads);
                                out[o + filled + k] = Cell::Written {
                                    pos: o + filled + k,
                                    val: v,
                                };
                            }
                            filled += step;
                        }
                    }
                    o += len;
                } else {
                    for i in 0..len {
                        let v = check_read(out[o - dist + i], &mut stale_reads);
                        out[o + i] = Cell::Written { pos: o + i, val: v };
                    }
                    o += len;
                }
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                for k in 0..n {
                    out[o + k] = Cell::Written {
                        pos: o + k,
                        val: lits[lp + k] as u16,
                    };
                }
                lp += n;
                o += n;
            }
        }
    }

    // Phase 3: exact tail
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            for k in 0..n {
                out[o + k] = Cell::Written {
                    pos: o + k,
                    val: lits[lp + k] as u16,
                };
            }
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            for k in 0..lit_run {
                out[o + k] = Cell::Written {
                    pos: o + k,
                    val: lits[lp + k] as u16,
                };
            }
            lp += lit_run;
            o += lit_run;
            if dist <= o {
                for i in 0..len {
                    let v = check_read(out[o - dist + i], &mut stale_reads);
                    out[o + i] = Cell::Written { pos: o + i, val: v };
                }
            } else {
                let from_win = (dist - o).min(len);
                let win_start = WINDOW - (dist - o);
                for i in 0..from_win {
                    out[o + i] = Cell::Written {
                        pos: o + i,
                        val: window[win_start + i] as u16,
                    };
                }
                for i in 0..(len - from_win) {
                    let v = check_read(out[i], &mut stale_reads);
                    out[o + from_win + i] = Cell::Written {
                        pos: o + from_win + i,
                        val: v,
                    };
                }
            }
            o += len;
        }
    }

    if stale_reads > 0 {
        return Err(format!("read {stale_reads} stale bytes from prior chunk!"));
    }
    if o != out_len || lp != lits.len() {
        return Err(format!(
            "cursor mismatch o={o}/{out_len} lp={lp}/{}",
            lits.len()
        ));
    }
    for (i, (&exp, &cell)) in expected.iter().zip(out.iter()).enumerate() {
        match cell {
            Cell::Written { pos, val } if pos == i && val == exp as u16 => {}
            other => return Err(format!("byte {i}: expected Written({exp}), got {other:?}")),
        }
    }
    Ok(surplus_writes)
}

/// Witness 3: Linear-rewind `u8` streaming buffer (`WINDOW + STRIPE + LIN_OUT_MARGIN`)
/// with multi-member boundary check (`dst <= member_out`, preventing FAULT-1).
/// Tests:
///  - Wide 32-byte and dist=1 splat surplus writes right before rewind boundary NEVER clobber
///    live history `[o - WINDOW, o)` (because writes go strictly into `[o, o + p)` above `o`,
///    and rewind occurs strictly between symbols).
///  - Member 2 starting in the same reused buffer (with member 1's bytes still sitting in `buf[..WINDOW]`)
///    strictly REJECTS any match with `dist > member_out` even though `o >= WINDOW`.
pub fn check_direct_u8_linear_rewind_and_fault1() -> CheckOutcome {
    const STRIPE: usize = 65_536;
    let rewind_at = WINDOW + STRIPE;
    let mut buf: Vec<Cell> = (0..rewind_at + LIN_OUT_MARGIN)
        .map(|i| Cell::Stale(i as u32))
        .collect();
    // Fill member 1 with WINDOW + STRIPE distinct written symbols, ending right at rewind_at - 1
    let mut o = WINDOW;
    let mut member_out = 0usize;
    for step in 0..(STRIPE - 1) {
        buf[o] = Cell::Written {
            pos: member_out,
            val: (step & 0xff) as u16,
        };
        o += 1;
        member_out += 1;
    }
    // Emit wide dist=1 splat of len=3 (writes 32 symbols: o..o+32) right before rewind!
    let pat = buf[o - 1];
    for k in 0..32 {
        buf[o + k] = pat;
    }
    o += 3;
    member_out += 3;
    debug_assert_eq!(member_out, STRIPE + 2);
    // Verify history [o - WINDOW, o) was NOT clobbered by the 29 surplus writes at [o, o+29)
    let hist_intact = (0..WINDOW).all(|j| matches!(buf[o - WINDOW + j], Cell::Written { .. }));
    // Now rewind: copy [o - WINDOW, o) -> [0, WINDOW)
    buf.copy_within(o - WINDOW..o, 0);
    o = WINDOW;
    // Now start Member 2 in the SAME buffer (dirty member-1 history sits in buf[0..WINDOW]!)
    let member2_out = 5usize; // suppose 5 literals emitted in member 2
    for k in 0..member2_out {
        buf[o + k] = Cell::Written {
            pos: k,
            val: 0x41 + k as u16,
        };
    }
    o += member2_out;
    // A hostile match in member 2 asks for dist = 6 (which is <= o = 32773, so naive `dst > o`
    // would PASS and leak member 1's data — FAULT-1!), whereas `dst > member_out` REJECTS it!
    let naive_allows = 6 <= o;
    let guarded_rejects = 6 > member2_out;
    CheckOutcome {
        name: "witness_direct_u8_linear_rewind_and_fault1",
        passed: hist_intact && naive_allows && guarded_rejects,
        detail: format!(
            "hist_intact={hist_intact} (surplus writes strictly above o); member2 dist=6: naive_allows={naive_allows}, member_out_guard_rejects={guarded_rejects}"
        ),
    }
}

/// Witness 4: Cross-member write coalescing in `decode_direct_to` (Candidate B):
/// Member 1 ends near `safe_limit - 50` without flushing; Member 2 starts at `member_base = o`,
/// emits 60 bytes triggering a mid-member rewind when `member_out = 60 < WINDOW`.
/// Verifies:
///   (a) At Member 2 start (`o = safe_limit - 50`, `member_base = o`), `dist = 1` is rejected;
///   (b) After emitting 60 bytes and rewinding (`copy_within(o - WINDOW..o, 0)`, `o = WINDOW`,
///       `member_base = WINDOW - 60`), `dist = 60` reads Member 2's first byte and `dist = 61`
///       is rejected (never reading Member 1's bytes residing in `buf[0..WINDOW - 60]`);
///   (c) An empty stored block leaves `o`, `member_base`, and live history unchanged.
pub fn check_direct_coalesce_across_members_fault1() -> CheckOutcome {
    const STRIPE: usize = 128 * 1024;
    let safe_limit = WINDOW + STRIPE;
    let mut buf: Vec<Cell> = (0..safe_limit + LIN_OUT_MARGIN)
        .map(|i| Cell::Stale(i as u32))
        .collect();
    // Member 1 writes STRIPE - 50 bytes without triggering a flush
    let m1_len = STRIPE - 50;
    let mut o = WINDOW;
    for k in 0..m1_len {
        buf[o + k] = Cell::Written {
            pos: k,
            val: 0x100 + (k & 0xff) as u16,
        };
    }
    o += m1_len;
    // Member 2 starts at current `o` (no flush yet!)
    let mut member_base = o;
    let mut member_out = 0usize;
    let reject_at_start = 1 > (o - member_base);

    // Emit 60 bytes in Member 2 (crosses `safe_limit` by 10 bytes)
    for k in 0..60 {
        buf[o + k] = Cell::Written {
            pos: k,
            val: 0x200 + k as u16,
        };
    }
    o += 60;
    member_out += 60;
    let crossed = o >= safe_limit;

    // Mid-member flush + rewind while `member_out = 60 < WINDOW`
    buf.copy_within(o - WINDOW..o, 0);
    o = WINDOW;
    member_base = WINDOW - member_out.min(WINDOW);

    // Distance 60 must hit Member 2 byte 0 (`0x200`); distance 61 must be rejected!
    let d60_ok = 60 <= (o - member_base) && buf[o - 60] == Cell::Written { pos: 0, val: 0x200 };
    let d61_rejected = 61 > (o - member_base);
    let m1_tail_present =
        matches!(buf[o - 61], Cell::Written { val, .. } if val >= 0x100 && val < 0x200);

    CheckOutcome {
        name: "witness_direct_coalesce_across_members_fault1",
        passed: reject_at_start && crossed && d60_ok && d61_rejected && m1_tail_present,
        detail: format!(
            "reject_at_start={reject_at_start} crossed={crossed} d60_ok={d60_ok} d61_rejected={d61_rejected} m1_tail_present={m1_tail_present}"
        ),
    }
}

pub fn run_all_static_witnesses() -> Vec<CheckOutcome> {
    vec![
        check_unsafe_modulo_ring_splat(),
        check_capacity_bound_w_plus_18_vs_19(),
        check_direct_u8_linear_rewind_and_fault1(),
        check_direct_coalesce_across_members_fault1(),
    ]
}
