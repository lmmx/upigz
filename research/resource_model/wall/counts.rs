// Read the existing independent semantic trace. No decoder patches or timing.
#![forbid(unsafe_code)]
#![allow(dead_code)]
#[path = "../src/model.rs"]
mod model;
#[path = "../src/schedule.rs"]
mod schedule;
#[path = "../src/storage_effects.rs"]
mod storage_effects;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let gz = std::fs::read(&args[1]).unwrap();
    let raw = std::fs::read(&args[2]).unwrap();
    let (normal, out) = model::analyze_published_0_1_0(&gz, 4, None, false).unwrap();
    assert!(raw == out);
    let long = gz.len() >= 6 << 20 && normal.members == 1;
    for t in [4, 20] {
        if t == 20 && !long {
            break;
        }
        let extra;
        let r = if t == 4 {
            &normal
        } else {
            let (small, bytes) = model::analyze_published_0_1_0(&gz, t, None, false).unwrap();
            assert!(raw == bytes);
            extra = small;
            &extra
        };
        for c in &r.chunks {
            println!("{} {} {} {} {} {} {} {} {} {} {} {} {} {}",
                r.chunk_size, r.members, c.stretch_id, c.stretch_found_chunks, c.out_len,
                c.literals, c.matches, c.match_bytes, c.stored_bytes, c.blocks_dyn,
                c.blocks_fix, c.blocks_sto, c.lit_sub_hits + c.dist_sub_hits,
                c.goon_continuations);
        }
    }
}
