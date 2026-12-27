//! Built in a disposable tree by build_child.py. One call, with separate output release.
//! The Linux backing, hash, fast kernel and all the decoder crates are unmodified imports.
#[allow(dead_code)]
mod fast;
#[allow(dead_code)]
mod sha256;
#[allow(dead_code)]
mod sys;

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::Instant;
use upigz_integration_candidate::m0_e2e::{self, ResolveMode};
use upigz_integration_candidate::m3a::{pipeline, RewindSize};
use upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded;
use upigz_w6_retained::{pad_input, run_fresh, run_stream, select_path, Arm, Pools, SelectedPath};

struct Counters(Option<(File, BufReader<File>)>);

impl Counters {
    fn new() -> Self {
        Self(std::env::var_os("CFAR_CONTROL").map(|d| {
            let dir = PathBuf::from(d);
            let tx = File::options().write(true).open(dir.join("ctl")).unwrap();
            let rx = File::open(dir.join("ack")).unwrap();
            (tx, BufReader::new(rx))
        }))
    }

    fn send(&mut self, command: &str) {
        if let Some((tx, rx)) = &mut self.0 {
            writeln!(tx, "{command}").unwrap();
            let mut answer = String::new();
            rx.read_line(&mut answer).unwrap();
            assert_eq!(answer.trim_start_matches('\0').trim(), "ack");
        }
    }
}

enum Output {
    Heap(Vec<u8>),
    Huge(sys::MmapRegion),
}

impl Output {
    fn bytes(&mut self) -> &mut [u8] {
        match self {
            Self::Heap(v) => v,
            Self::Huge(m) => m.as_mut_slice(),
        }
    }
}

// Count bytes in warm and timed calls. Hash a separate streaming call with the same scratch.
#[derive(Default)]
struct Sink(usize, Option<sha256::Sha256>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len();
        if let Some(hash) = &mut self.1 {
            hash.update(buf);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, decoder, backing, t, cb, input, raw] = args.as_slice() else {
        panic!("expected DECODER BACKING THREADS CHUNK_BYTES INPUT RAW_BYTES");
    };
    let threads: usize = t.parse().unwrap();
    let chunk: usize = cb.parse().unwrap();
    let raw_bytes: usize = raw.parse().unwrap();
    let gz = std::fs::read(input).unwrap();
    let len = gz.len();
    let padded = pad_input(&gz);
    let master = decoder == "master_fast_u8";
    let arm = if master {
        assert_eq!((threads, backing.as_str()), (1, "stream"));
        None
    } else {
        Some(Arm::parse(decoder).expect("unknown decoder"))
    };
    if arm == Some(Arm::W6Retained) {
        assert_eq!(select_path(threads, len, chunk), SelectedPath::HighThread);
    }
    let mut counters = Counters::new();
    let (before, after, call_ns, drop_ns, hash);
    if backing == "stream" {
        let mut pools = Pools::default();
        let mut fast = fast::Decoder::default();
        let mut buffer = if master {
            vec![0u8; raw_bytes + (1 << 17)]
        } else {
            Vec::new()
        };
        let body = parse_header_bounded(&padded, 0, len).unwrap();
        let mut stream = |sink: &mut Sink| {
            if let Some(arm) = arm {
                run_stream(arm, &padded, len, threads, chunk, sink, &mut pools).unwrap();
            } else {
                let end = fast
                    .run::<u8>(&padded, body as u64 * 8, &mut buffer, 0, u64::MAX)
                    .unwrap();
                assert!(end.finished);
                assert_eq!(end.o, raw_bytes);
                let trailer = &gz[len - 8..];
                assert_eq!(
                    crc32fast::hash(&buffer[..end.o]).to_le_bytes(),
                    trailer[..4]
                );
                assert_eq!((end.o as u32).to_le_bytes(), trailer[4..]);
                sink.write_all(&buffer[..end.o]).unwrap();
            }
            assert_eq!(sink.0, raw_bytes);
        };
        for _ in 0..2 {
            stream(&mut Sink::default());
        }
        before = sys::rusage_self();
        counters.send("enable");
        let start = Instant::now();
        stream(&mut Sink::default());
        call_ns = start.elapsed().as_nanos();
        counters.send("disable");
        after = sys::rusage_self();
        drop_ns = 0;
        let mut check = Sink(0, Some(sha256::Sha256::new()));
        stream(&mut check);
        hash = check.1.unwrap().finalize_hex();
    } else {
        let arm = arm.unwrap();
        before = sys::rusage_self();
        counters.send("enable");
        let start = Instant::now();
        let mut out = match decoder.as_str() {
            "w3_m3a_lin_composed" | "w3_m0_branchless_composed" => {
                // W3's physical child includes allocation in the call, with a caller-owned slice.
                let mut out = match backing.as_str() {
                    "calloc_4k" => Output::Heap(vec![0; raw_bytes]),
                    "madv_hugepage" => {
                        Output::Huge(sys::MmapRegion::alloc_madv_hugepage(raw_bytes).unwrap())
                    }
                    _ => panic!("unknown backing"),
                };
                let n = if decoder == "w3_m3a_lin_composed" {
                    pipeline::decode_fresh_into_padded_composed_stats(
                        &padded,
                        len,
                        threads,
                        chunk,
                        RewindSize::R192K,
                        out.bytes(),
                    )
                    .unwrap()
                    .out_bytes as usize
                } else {
                    m0_e2e::decode_fresh_into_padded(
                        &padded,
                        len,
                        threads,
                        chunk,
                        ResolveMode::BranchlessComposed,
                        out.bytes(),
                    )
                    .unwrap()
                    .out_bytes as usize
                };
                assert_eq!(n, raw_bytes);
                out
            }
            _ => {
                assert_eq!(backing, "calloc_4k");
                let (v, n, _) = run_fresh(arm, &padded, len, threads, chunk).unwrap();
                assert_eq!((v.len(), n as usize), (raw_bytes, raw_bytes));
                Output::Heap(v)
            }
        };
        call_ns = start.elapsed().as_nanos();
        counters.send("disable");
        after = sys::rusage_self();
        hash = sha256::sha256_bytes(out.bytes());
        let drop_start = Instant::now();
        drop(out);
        drop_ns = drop_start.elapsed().as_nanos();
    }
    let minflt = after.ru_minflt - before.ru_minflt;
    let ctxsw = after.ru_nvcsw + after.ru_nivcsw - before.ru_nvcsw - before.ru_nivcsw;
    println!(
        r#"{{"decoder":"{decoder}","backing":"{backing}","threads":{threads},"chunk_bytes":{chunk},"raw_bytes":{raw_bytes},"raw_sha256":"{hash}","call_ns":{call_ns},"drop_ns":{drop_ns},"minflt":{minflt},"ctxsw":{ctxsw}}}"#
    );
}
