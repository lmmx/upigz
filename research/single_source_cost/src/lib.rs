#![forbid(unsafe_code)]

//! Single-source cost semantics prototype for `upigz` safe Rust token replay.
//!
//! Compares:
//! - `baseline_w6`: verbatim W6 `replay_prefix_bce_crc_stripe::<true, true>`
//! - `vocab`: single-source `ReplayOps` + `replay_tokens_generic` with `FastInterp`,
//!   `RefByteInterp`, `CountingInterp<Inner>`, and byte-free `replay_cost_only_abstract`
//! - `rejected`: explicitly retained rejected abstractions (`dyn ReplayOps`, unzoned
//!   single-loop generic, and runtime `Option<&mut ReplayCost>` toggle)

pub mod baseline_w6;
pub mod corpus;
pub mod l2_copy;
pub mod rejected;
pub mod tokens;
pub mod vocab;

#[cfg(test)]
mod tests {
    use crate::baseline_w6::replay_baseline_w6_l2_pad;
    use crate::corpus::standard_workloads;
    use crate::rejected::{
        replay_rejected_dyn, replay_rejected_runtime_toggle, replay_rejected_unzoned,
    };
    use crate::tokens::{pack_lit_only, pack_match_cmd, TokenStream, WINDOW};
    use crate::vocab::{
        replay_cost_only_abstract, replay_counted_fast, replay_counted_ref,
        replay_fast_single_source, replay_ref_bytes, static_token_distillate, ReplayCost,
    };

    #[test]
    fn all_interpreters_agree_on_standard_workloads() {
        let workloads = standard_workloads(256 * 1024);
        for w in &workloads {
            let n = w.expected_bytes.len();
            let mut out_base = vec![0u8; n];
            let mut out_fast = vec![0u8; n];
            let mut out_ref = vec![0u8; n];
            let mut out_cf = vec![0u8; n];
            let mut out_cr = vec![0u8; n];
            let mut out_dyn = vec![0u8; n];
            let mut out_unz = vec![0u8; n];
            let mut out_rt = vec![0u8; n];

            let crc_base =
                replay_baseline_w6_l2_pad(&w.tok, &w.window, w.hist_len, &mut out_base).unwrap();
            let crc_fast =
                replay_fast_single_source(&w.tok, &w.window, w.hist_len, &mut out_fast).unwrap();
            let crc_ref = replay_ref_bytes(&w.tok, &w.window, w.hist_len, &mut out_ref).unwrap();
            let (res_cf, cost_cf) =
                replay_counted_fast(&w.tok, &w.window, w.hist_len, &mut out_cf);
            let (res_cr, cost_cr) = replay_counted_ref(&w.tok, &w.window, w.hist_len, &mut out_cr);
            let (res_abs, cost_abs) = replay_cost_only_abstract(&w.tok, w.hist_len);
            let mut cost_only_interp = crate::vocab::CostOnlyInterp::new();
            let mut dummy_out = vec![0u8; n];
            crate::vocab::replay_tokens_generic::<crate::vocab::CostOnlyInterp, false>(
                &mut cost_only_interp,
                &w.tok,
                &w.window,
                w.hist_len,
                &mut dummy_out,
            )
            .unwrap();
            assert_eq!(cost_only_interp.cost, cost_abs);
            let crc_dyn =
                replay_rejected_dyn(&w.tok, &w.window, w.hist_len, &mut out_dyn).unwrap();
            let crc_unz =
                replay_rejected_unzoned(&w.tok, &w.window, w.hist_len, &mut out_unz).unwrap();
            let mut cost_rt = ReplayCost::default();
            let crc_rt = replay_rejected_runtime_toggle(
                &w.tok,
                &w.window,
                w.hist_len,
                &mut out_rt,
                Some(&mut cost_rt),
            )
            .unwrap();

            assert_eq!(crc_base, w.expected_crc, "baseline CRC mismatch on {}", w.name);
            assert_eq!(crc_fast, w.expected_crc, "fast CRC mismatch on {}", w.name);
            assert_eq!(crc_ref, w.expected_crc, "ref CRC mismatch on {}", w.name);
            assert_eq!(res_cf.unwrap(), w.expected_crc);
            assert_eq!(res_cr.unwrap(), w.expected_crc);
            assert_eq!(res_abs.unwrap(), n);
            assert_eq!(crc_dyn, w.expected_crc);
            assert_eq!(crc_unz, w.expected_crc);
            assert_eq!(crc_rt, w.expected_crc);

            assert_eq!(out_base, w.expected_bytes);
            assert_eq!(out_fast, w.expected_bytes);
            assert_eq!(out_ref, w.expected_bytes);
            assert_eq!(out_cf, w.expected_bytes);
            assert_eq!(out_cr, w.expected_bytes);
            assert_eq!(out_dyn, w.expected_bytes);
            assert_eq!(out_unz, w.expected_bytes);
            assert_eq!(out_rt, w.expected_bytes);

            let dist = static_token_distillate(&w.tok.cmds);
            assert_eq!(cost_cf, dist, "counted_fast != distillate on {}", w.name);
            assert_eq!(cost_cr, dist, "counted_ref != distillate on {}", w.name);
            assert_eq!(cost_abs, dist, "cost_only_abstract != distillate on {}", w.name);
            assert_eq!(cost_rt, dist, "runtime_toggle != distillate on {}", w.name);
            assert_eq!(cost_cf.output_bytes as usize, n);
            assert_eq!(cost_cf.lit_bytes + cost_cf.match_bytes, cost_cf.output_bytes);
            assert_eq!(cost_cf.token_cmds, cost_cf.match_copies + cost_cf.sentinel_cmds);
        }
    }

    #[test]
    fn edge_cases_short_empty_sentinels_and_all_l2_tiers() {
        let win = [0xABu8; WINDOW];

        // 1. Empty chunk
        let mut empty = TokenStream::new();
        empty.finalize_cmds();
        let mut out0 = [];
        assert_eq!(replay_baseline_w6_l2_pad(&empty, &win, 0, &mut out0), Ok(0));
        assert_eq!(replay_fast_single_source(&empty, &win, 0, &mut out0), Ok(0));
        assert_eq!(replay_counted_fast(&empty, &win, 0, &mut out0), (Ok(0), ReplayCost::default()));
        assert_eq!(replay_cost_only_abstract(&empty, 0), (Ok(0), ReplayCost::default()));

        // 2. Multi-sentinel literal runs (510 inline, 511 single sentinel, 1024 sentinel) + all L2 tiers
        let mut tok = TokenStream::new();
        // 40 KiB prefix to cross WINDOW = 32768 into Zone 2
        let seed: Vec<u8> = (0..40_000).map(|i| ((i * 131 + 17) & 0xFF) as u8).collect();
        tok.push_literals(&seed);
        // Exactly 510 literals inline before match
        tok.push_literals(&[0x42u8; 510]);
        // Tier 1: dist >= 32, len <= 32
        tok.push_match(17, 64).unwrap();
        // Tier 1 long: dist >= 32, len > 32 non-overlap
        tok.push_match(140, 200).unwrap();
        // Tier 1 overlap: dist >= 32, dist < len
        tok.push_match(100, 37).unwrap();
        // Tier 2: 8 <= dist < 32, len <= 8, len <= 16, len <= 32, and overlap
        tok.push_match(6, 12).unwrap();
        tok.push_match(13, 15).unwrap();
        tok.push_match(25, 29).unwrap();
        tok.push_match(45, 11).unwrap();
        // Tier 3: dist == 1 RLE (short and long)
        tok.push_match(5, 1).unwrap();
        tok.push_match(258, 1).unwrap();
        // Tier 4: 1 < dist < 8 overlap
        tok.push_match(50, 3).unwrap();
        tok.push_match(111, 7).unwrap();
        // Lit runs around the 8-byte boundary (0, 1, 7, 8, 9, 511)
        tok.push_match(10, 100).unwrap(); // lit_run = 0
        tok.push_literal(0x01);
        tok.push_match(10, 100).unwrap(); // lit_run = 1
        tok.push_literals(&[0x02; 8]);
        tok.push_match(10, 100).unwrap(); // lit_run = 8
        tok.push_literals(&[0x03; 9]);
        tok.push_match(10, 100).unwrap(); // lit_run = 9
        tok.push_literals(&[0x04; 511]);
        tok.push_match(10, 100).unwrap(); // triggers sentinel 511 + lit_run 0
        tok.finalize_cmds();

        let n = tok.prefix_len;
        let mut out_b = vec![0u8; n];
        let mut out_f = vec![0u8; n];
        let mut out_r = vec![0u8; n];
        let mut out_cf = vec![0u8; n];
        let crc_b = replay_baseline_w6_l2_pad(&tok, &win, 0, &mut out_b).unwrap();
        let crc_f = replay_fast_single_source(&tok, &win, 0, &mut out_f).unwrap();
        let crc_r = replay_ref_bytes(&tok, &win, 0, &mut out_r).unwrap();
        let (res_cf, cost_cf) = replay_counted_fast(&tok, &win, 0, &mut out_cf);
        let (res_abs, cost_abs) = replay_cost_only_abstract(&tok, 0);

        assert_eq!(crc_b, crc_f);
        assert_eq!(crc_b, crc_r);
        assert_eq!(res_cf.unwrap(), crc_b);
        assert_eq!(res_abs.unwrap(), n);
        assert_eq!(out_b, out_f);
        assert_eq!(out_b, out_r);
        assert_eq!(out_b, out_cf);
        assert_eq!(cost_cf, static_token_distillate(&tok.cmds));
        assert_eq!(cost_abs, cost_cf);
        assert!(cost_cf.sentinel_cmds >= 2);
        assert!(cost_cf.long_match_copies >= 4);
        assert!(cost_cf.overlap_match_copies >= 6);
    }

    #[test]
    fn failure_paths_and_prefix_cost_agreement() {
        let win = [0u8; WINDOW];

        // 1. Trailing unconsumed literals rejected
        let tok_trailing = TokenStream {
            lits: vec![65, 66, 67],
            lits_len: 3,
            cmds: vec![pack_lit_only(1).unwrap()],
            prefix_len: 1,
            pending_lit_run: 0,
            finalized: false,
        };
        let mut out1 = [0u8; 1];
        assert!(replay_baseline_w6_l2_pad(&tok_trailing, &win, 0, &mut out1).is_err());
        assert!(replay_fast_single_source(&tok_trailing, &win, 0, &mut out1).is_err());
        let (res_cf, cost_cf) = replay_counted_fast(&tok_trailing, &win, 0, &mut out1);
        let (res_abs, cost_abs) = replay_cost_only_abstract(&tok_trailing, 0);
        assert!(res_cf.is_err());
        assert!(res_abs.is_err());
        assert_eq!(cost_cf, cost_abs);
        assert_eq!(cost_cf.lit_bytes, 1);
        assert_eq!(cost_cf.sentinel_cmds, 1);

        // 2. Invalid back-reference distance after 2 valid literals:
        //    only the 2-literal prefix is ticked; later commands are NOT ticked!
        let tok_bad_dist = TokenStream {
            lits: vec![65, 66, 67],
            lits_len: 3,
            cmds: vec![
                pack_match_cmd(2, 5, 10).unwrap(), // dist=10 > o=2 (hist_len=0) -> fail!
                pack_lit_only(1).unwrap(),         // must NOT be ticked!
            ],
            prefix_len: 8,
            pending_lit_run: 0,
            finalized: false,
        };
        let mut out8 = [0u8; 8];
        let (res_cf2, cost_cf2) = replay_counted_fast(&tok_bad_dist, &win, 0, &mut out8);
        let (res_cr2, cost_cr2) = replay_counted_ref(&tok_bad_dist, &win, 0, &mut out8);
        let (res_abs2, cost_abs2) = replay_cost_only_abstract(&tok_bad_dist, 0);
        assert!(res_cf2.is_err());
        assert!(res_cr2.is_err());
        assert!(res_abs2.is_err());
        assert_eq!(cost_cf2, cost_cr2);
        assert_eq!(cost_cf2, cost_abs2);
        assert_eq!(cost_cf2.lit_bytes, 2);
        assert_eq!(cost_cf2.output_bytes, 2);
        assert_eq!(cost_cf2.match_copies, 0);
        assert_eq!(cost_cf2.token_cmds, 0);
    }
}
