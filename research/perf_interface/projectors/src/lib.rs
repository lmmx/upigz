//! CFAR-style projectors over recorded memory-access logs (`dstl 1`, FORMAT.md). Each answers
//! one question about any log and knows nothing about the code that produced it.
pub mod asm;
pub mod branch;
pub mod cache;
pub mod calibrate;
pub mod compute;
pub mod core_model;
pub mod critpath;
pub mod footprint;
pub mod hazard;
pub mod latency;
pub mod log;

#[cfg(test)]
mod tests {
    use crate::cache::{self, Machine};
    use crate::compute::{self, ComputeOpts};
    use crate::critpath::{self, ChunkSpec, CritParams, DagSpec, FinderMode, OutputMode};
    use crate::latency;
    use crate::log::{Log, Rec, Region, NONE};

    fn sample_log() -> Log {
        Log {
            meta: vec![("instructions".into(), "s0 4000 s1 8000".into())],
            regions: vec![
                Region { id: 0, name: "a".into(), base: 0x1000_0000, bytes: 1 << 20 },
                Region { id: 1, name: "b".into(), base: 0x2000_0000, bytes: 1 << 20 },
            ],
            stages: vec!["s0".into(), "s1".into()],
            recs: vec![
                Rec { addr: 0x1000_0000, dep: NONE, size: 4, kind: 0, stage: 0 },
                Rec { addr: 0x1000_0400, dep: 0, size: 4, kind: 0, stage: 0 },
                Rec { addr: 0x2000_0000, dep: 1, size: 16, kind: 1, stage: 1 },
                Rec { addr: 0x2002_0000, dep: NONE, size: 16, kind: 1, stage: 1 },
                Rec { addr: 0x2002_0000, dep: NONE, size: 16, kind: 0, stage: 1 },
            ],
        }
    }

    #[test]
    fn generic_log_transforms() {
        let l = sample_log();
        let ds = l.drop_stage("s0");
        assert_eq!(ds.recs.len(), 3);
        assert_eq!(ds.recs[0].dep, NONE);

        let dr = l.drop_region("b");
        assert_eq!(dr.recs.len(), 2);
        assert_eq!(dr.recs[1].dep, 0);

        let rg = l.ring_region(Some("s1"), "b", 4096);
        assert_eq!(rg.recs[3].addr, 0x2000_0000);

        let ts = l.thin_stores("s1", 1, 2);
        assert_eq!(ts.recs.len(), 4);

        let tt = l.thin_stage("s0", 1, 2);
        assert_eq!(tt.recs.len(), 4);

        let bn = l.bin_stage("s0", 2);
        assert_eq!(bn.recs.len(), 5);
        assert!(bn.recs[0].addr <= bn.recs[1].addr);
    }

    #[test]
    fn generic_cache_options() {
        let l = sample_log();
        let m = Machine::i9_10900k();
        let mut o = cache::Options::default();
        o.bypass_store_regions = vec!["b".into()];
        let r = cache::run(&m, &[&l], &o);
        assert!(r.nt_stores >= 2);

        let mut o2 = cache::Options::default();
        o2.cores = 2;
        o2.stagger = true;
        o2.partition_l3 = true;
        o2.shared_regions = vec!["a".into()];
        o2.rotate_region = Some(("b".into(), 2));
        o2.passes = 2;
        let r2 = cache::run(&m, &[&l, &l], &o2);
        assert_eq!(r2.levels.len(), 2);

        let mut o3 = cache::Options::default();
        o3.cores = 2;
        o3.smt = 2;
        o3.interleave_quantum = 2;
        let r3 = cache::run(&m, &[&l, &l], &o3);
        assert_eq!(r3.levels.len(), 2);
    }

    #[test]
    fn generic_compute_projector() {
        let l = sample_log();
        let m = Machine::i9_10900k();
        let r = cache::run(&m, &[&l], &cache::Options::default());
        let p = latency::Params::of(&m);
        let lat = latency::project(&m, p, &l, &r.levels[0]);
        let mut co = ComputeOpts::default();
        let c0 = compute::project(&m, p, &l, &lat, &co);
        assert_eq!(c0.total_insns, 12_000);
        co.scale_insns.push(("s1".into(), 1, 2));
        let c1 = compute::project(&m, p, &l, &lat, &co);
        assert_eq!(c1.total_insns, 8_000);
        assert!(c1.t_issue_us < c0.t_issue_us);
    }

    fn sample_dag(n_chunks: usize, workers: usize, extra_coord: bool, cap: usize) -> DagSpec {
        let chunks = (0..n_chunks)
            .map(|id| ChunkSpec {
                id,
                gz_bytes: 1_048_576,
                raw_bytes: 6_710_886,
                finder_us: if id == 0 { 0.0 } else { 150.0 },
                pass1_us: 1200.0,
                win_us: 12.0,
                pass2_us: if id == 0 { 0.0 } else { 500.0 },
                crc_us: 90.0,
                win_coh_lines: 512,
                tok_coh_lines: 24_000,
                direct: id == 0,
                member_id: 0,
            })
            .collect();
        DagSpec {
            name: "sample".into(),
            workers,
            extra_coordinator: extra_coord,
            cap,
            finder_mode: FinderMode::Barrier,
            total_raw_bytes: n_chunks as u64 * 6_710_886,
            total_gz_bytes: n_chunks as u64 * 1_048_576,
            spawn_us: 20.0,
            chunks,
        }
    }

    #[test]
    fn critpath_bounds_and_modes() {
        let d_no_coord = sample_dag(8, 4, false, 6);
        let d_coord = sample_dag(8, 4, true, 6);
        let r_s = critpath::project(&d_no_coord, &CritParams::default());
        assert_eq!(r_s.total_threads, 4);
        assert!(r_s.mean_active_workers > 0.0 && r_s.mean_active_workers <= 4.0);
        assert!(r_s.peak_active_workers <= 4);
        assert_eq!(r_s.drop_munmap_us, 0.0);
        assert!((r_s.call_only_us - r_s.drop_included_us).abs() < 1e-6);

        let r_c = critpath::project(&d_coord, &CritParams::default());
        assert_eq!(r_c.total_threads, 5);
        assert!(r_c.mean_active_workers <= 5.0);

        let mut pf = CritParams::default();
        pf.mode = OutputMode::FreshCalloc4k;
        let r_f = critpath::project(&d_no_coord, &pf);
        assert!(r_f.alloc_touch_us > 0.0);
        assert!(r_f.drop_munmap_us > 0.0);
        assert!(r_f.drop_included_us > r_f.call_only_us);
        assert!(r_f.gbs_drop < r_f.gbs_call);

        // Parse round-trip check for `dag 1`
        let txt = "dag 1\nname t\nworkers 2\nextra_coordinator 0\ncap 4\nfinder_mode barrier\nspawn_us 15.0\nchunks\n0 100 500 0 100 10 0 20 0 0 1\n1 100 500 20 100 10 40 20 512 1000 0\nend\n";
        let parsed = DagSpec::parse(txt).unwrap();
        assert_eq!(parsed.chunks.len(), 2);
        let rp = critpath::project(&parsed, &CritParams::default());
        assert_eq!(rp.n_chunks, 2);
        assert!(rp.mean_active_workers <= 2.0);

        // Small stream (1 chunk) on 4 workers must have active <= 1.0
        let d_small = sample_dag(1, 4, false, 6);
        let r_sm = critpath::project(&d_small, &CritParams::default());
        assert!(r_sm.mean_active_workers <= 1.0 + 1e-6);
        assert_eq!(r_sm.peak_active_workers, 1);

        // Tight cap=1 must serialize more than cap=6
        let d_cap1 = sample_dag(8, 4, false, 1);
        let r_cap1 = critpath::project(&d_cap1, &CritParams::default());
        assert!(r_cap1.decode_wall_us > r_s.decode_wall_us);

        // THP mode carries explicit compaction caveat
        let mut p_thp = CritParams::default();
        p_thp.mode = OutputMode::FreshMadvHugepage;
        let r_thp = critpath::project(&d_no_coord, &p_thp);
        assert!(r_thp.thp_caveat.is_some());
    }
}
