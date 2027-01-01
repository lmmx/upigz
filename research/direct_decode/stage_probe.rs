// Isolated stage timing probe for upigz 0.1.5 direct decoder on wd-256 and silesia.
// Measures:
// 1. Total decode_direct_to (with sink::io::sink())
// 2. Total decode_direct_vec (fresh Vec<u8>)
// 3. Isolated crc32fast::Hasher over 128 KiB L2-hot stripes (same pattern as decode_direct_to)
// 4. Isolated crc32fast::Hasher over 64 KiB L2-hot stripes (same pattern as decode_direct_vec)
// 5. Isolated crc32fast::Hasher over full cold buffer (libdeflate pattern)
// 6. Isolated 32 KiB rewind copy_within per 128 KiB stripe
// 7. Isolated dynamic_header_opt + build_opt table builds for all blocks in the corpus

use std::env;
use std::fs;
use std::io;
use std::time::Instant;
use upigz::{Decoder, Input};

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = &args[1];
    let raw = fs::read(path).unwrap();
    let input = Input::from(raw.as_slice());

    // Decode once to get reference bytes
    let mut dec = Decoder::new().threads(1);
    let ref_bytes = dec.decode(&input).unwrap();
    let n = ref_bytes.len();
    let ref_crc = crc32fast::hash(&ref_bytes);

    let reps = 5;
    let mut t_stream = Vec::new();
    let mut t_fresh = Vec::new();
    let mut t_crc_hot128 = Vec::new();
    let mut t_crc_hot64 = Vec::new();
    let mut t_crc_cold = Vec::new();
    let mut t_rewind = Vec::new();

    for _ in 0..reps {
        let t0 = Instant::now();
        let got = dec.decode_to(&input, io::sink()).unwrap();
        assert_eq!(got as usize, n);
        t_stream.push(t0.elapsed().as_secs_f64() * 1e3);

        let t0 = Instant::now();
        let out = dec.decode(&input).unwrap();
        assert_eq!(out.len(), n);
        t_fresh.push(t0.elapsed().as_secs_f64() * 1e3);
        drop(out);

        // Hot 128 KiB CRC (reuse single 160 KiB buffer in L2, like decode_direct_to)
        let mut buf = vec![0u8; 32768 + 131072 + 322];
        buf[32768..32768 + 131072].copy_from_slice(&ref_bytes[..131072]);
        let stripes = n / 131072;
        let rem = n % 131072;
        let t0 = Instant::now();
        let mut h = crc32fast::Hasher::new();
        for _ in 0..stripes {
            h.update(&buf[32768..32768 + 131072]);
        }
        if rem > 0 {
            h.update(&buf[32768..32768 + rem]);
        }
        let _c = std::hint::black_box(h.finalize());
        t_crc_hot128.push(t0.elapsed().as_secs_f64() * 1e3);

        // Hot 64 KiB CRC
        let stripes64 = n / 65536;
        let rem64 = n % 65536;
        let t0 = Instant::now();
        let mut h = crc32fast::Hasher::new();
        for _ in 0..stripes64 {
            h.update(&buf[32768..32768 + 65536]);
        }
        if rem64 > 0 {
            h.update(&buf[32768..32768 + rem64]);
        }
        let _c = std::hint::black_box(h.finalize());
        t_crc_hot64.push(t0.elapsed().as_secs_f64() * 1e3);

        // Cold full-buffer CRC
        let t0 = Instant::now();
        let c = crc32fast::hash(&ref_bytes);
        assert_eq!(c, ref_crc);
        t_crc_cold.push(t0.elapsed().as_secs_f64() * 1e3);

        // Isolated 32 KiB rewind per 128 KiB stripe
        let t0 = Instant::now();
        for _ in 0..stripes {
            buf.copy_within(131072..131072 + 32768, 0);
            std::hint::black_box(&buf[0]);
        }
        t_rewind.push(t0.elapsed().as_secs_f64() * 1e3);
    }

    let med = |v: &mut Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let ms_stream = med(&mut t_stream);
    let ms_fresh = med(&mut t_fresh);
    let ms_crc128 = med(&mut t_crc_hot128);
    let ms_crc64 = med(&mut t_crc_hot64);
    let ms_crccold = med(&mut t_crc_cold);
    let ms_rewind = med(&mut t_rewind);

    println!("=== STAGE BREAKDOWN: {} (decoded={} B) ===", path, n);
    println!("  decode_direct_to (stream):  {:7.2} ms ({:.3} GB/s)", ms_stream, n as f64 / (ms_stream * 1e6));
    println!("  decode_direct_vec (fresh):  {:7.2} ms ({:.3} GB/s)", ms_fresh, n as f64 / (ms_fresh * 1e6));
    println!("  crc32fast hot 128 KiB:      {:7.2} ms ({:5.1}% of stream)", ms_crc128, 100.0 * ms_crc128 / ms_stream);
    println!("  crc32fast hot  64 KiB:      {:7.2} ms ({:5.1}% of fresh)", ms_crc64, 100.0 * ms_crc64 / ms_fresh);
    println!("  crc32fast cold full buf:    {:7.2} ms", ms_crccold);
    println!("  rewind 32 KiB / 128 KiB:    {:7.2} ms ({:5.1}% of stream)", ms_rewind, 100.0 * ms_rewind / ms_stream);
    println!("  residual decode+tables:     {:7.2} ms ({:5.1}% of stream)", ms_stream - ms_crc128 - ms_rewind, 100.0 * (ms_stream - ms_crc128 - ms_rewind) / ms_stream);
}
