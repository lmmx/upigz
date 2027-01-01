//! A limit on address space: starting threads mustn't use it up, and take the process with them.
//!
//! On 64-bit glibc each new thread maps an arena of 64 MiB or more, so a few threads fill a limit that
//! is many times what the decode needs.
#![cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]

use std::process::Command;

use upigz::{Decoder, Input};

const CHILD: &str = "UPIGZ_TEST_UNDER_A_LIMIT";

fn raw() -> Vec<u8> {
    (0..400_000u32)
        .flat_map(|i| format!("{}\n", i.wrapping_mul(2_654_435_761)).into_bytes())
        .collect()
}

fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(miniz_oxide::deflate::compress_to_vec(raw, 6));
    gz.extend(crc32fast::hash(raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

/// Run this test again in a process of its own for each limit, where it decodes by both routes, twice
/// with one decoder, and then with two at once. Every limit leaves room for one thread to decode, so nothing may fail.
#[test]
fn a_decode_under_a_limit_on_address_space_succeeds() {
    if let Some(path) = std::env::var_os(CHILD) {
        let raw = raw();
        let input = Input::open(&path).unwrap();
        for threads in [20, 4] {
            let mut decoder = Decoder::new().threads(threads).chunk_size(16 << 10);
            for _ in 0..2 {
                let mut out = Vec::new();
                out.try_reserve_exact(raw.len()).unwrap();
                assert_eq!(
                    decoder.decode_to(&input, &mut out).unwrap(),
                    raw.len() as u64
                );
                assert!(out == raw, "{threads} threads, to a writer");
                out.clear();
                assert_eq!(
                    decoder.decode_file_to(&path, &mut out).unwrap(),
                    raw.len() as u64
                );
                assert!(out == raw, "{threads} threads, from a file");
                assert!(
                    decoder.decode(&input).unwrap() == raw,
                    "{threads} threads, fresh"
                );
            }
        }
        // Two decoders that start together mustn't both count the same room
        std::thread::scope(|sc| {
            let inp = &input;
            let raw_len = raw.len() as u64;
            let p = &path;
            for i in 0..2 {
                sc.spawn(move || {
                    let mut decoder = Decoder::new().threads(20).chunk_size(16 << 10);
                    for _ in 0..3 {
                        let n = if i == 0 {
                            decoder.decode_to(inp, std::io::sink()).unwrap()
                        } else {
                            decoder.decode_file_to(p, std::io::sink()).unwrap()
                        };
                        assert_eq!(n, raw_len);
                    }
                });
            }
        });
        return;
    }
    let gz = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("room.gz");
    std::fs::write(&gz, gzip(&raw())).unwrap();
    for mib in [160, 200, 260, 300, 340, 400, 500, 700, 1000, 2000, 4000] {
        for _ in 0..3 {
            let o = Command::new("sh")
                .args(["-c", "ulimit -v $0 && exec \"$@\""])
                .arg((mib << 10).to_string())
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "a_decode_under_a_limit_on_address_space_succeeds",
                ])
                .args(["--test-threads", "1", "--nocapture"])
                .env(CHILD, &gz)
                .output()
                .unwrap();
            assert!(
                o.status.success(),
                "{mib} MiB: {}\n{}",
                o.status,
                String::from_utf8_lossy(&o.stderr)
            );
        }
    }
}
