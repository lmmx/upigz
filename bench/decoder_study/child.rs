// Built inside the pinned #34 child crate, preserving its dependencies and profile.
#[allow(dead_code)]
#[path = "../../../../research/integration_candidate/src/bin/upigz_qual/sys.rs"]
mod sys;
use std::io::{self, Write};
use std::time::Instant;
use upigz_integration_candidate::m3a as w3;
use upigz_m3a_repaired as fixed;

fn cpu() -> i64 {
    let u = sys::rusage_self();
    (u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1000000 + u.ru_utime.tv_usec + u.ru_stime.tv_usec
}

fn reject<T>(why: &str) -> T {
    eprintln!("decode failed: {why}");
    std::process::exit(2)
}

struct Sink<'a>(Option<&'a mut std::fs::File>, usize);
impl Write for Sink<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if let Some(out) = &mut self.0 {
            out.write_all(data)?;
        }
        self.1 += data.len();
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, name, mode, threads, chunk, path, raw] = args.as_slice() else {
        panic!()
    };
    let t = threads.parse::<usize>().unwrap();
    let k = chunk.parse::<usize>().unwrap() * 1024;
    let expected = raw.parse::<usize>().unwrap();
    let input = std::fs::read(path).unwrap();
    let len = input.len();
    let data = fixed::pad_input(&input);
    drop(input);
    let ring = w3::RewindSize::R192K;
    let repaired = match name.as_str() {
        "repaired" => true,
        "w3" => false,
        _ => panic!(),
    };
    let mut a = fixed::Scratch::default();
    let mut b = w3::M3aStreamScratch::default();
    use std::os::fd::AsFd;
    let mut stdout = std::fs::File::from(io::stdout().as_fd().try_clone_to_owned().unwrap());
    let mut stream = |emit: bool| {
        let mut sink = Sink(emit.then_some(&mut stdout), 0);
        let (members, chunks) = if repaired {
            let s = fixed::decode_stream(
                &data,
                len,
                t,
                k,
                t + 2,
                &mut sink,
                &mut a,
                Default::default(),
            )
            .unwrap_or_else(reject);
            (s.members, s.chunks_kept)
        } else {
            let s = w3::decode_stream_padded_composed_with_scratch(
                &data,
                len,
                t,
                k,
                t + 2,
                ring,
                &mut sink,
                &mut b,
            )
            .unwrap_or_else(reject);
            (s.members, s.chunks_kept)
        };
        assert_eq!(members, 1);
        assert_eq!(sink.1, expected);
        chunks
    };
    if mode == "cli" {
        stream(true);
        return;
    }
    if mode == "reuse" {
        stream(false);
    }
    let before = cpu();
    let start = Instant::now();
    let (out, chunks) = match mode.as_str() {
        "fresh" if repaired => {
            let (v, s) =
                fixed::decode_fresh(&data, len, t, k, Default::default()).unwrap_or_else(reject);
            assert_eq!(s.members, 1);
            (Some(v), s.chunks_kept)
        }
        "fresh" => {
            let (v, s) = w3::decode_fresh_padded_composed_stats(&data, len, t, k, ring)
                .unwrap_or_else(reject);
            assert_eq!(s.members, 1);
            (Some(v), s.chunks_kept)
        }
        "stream" | "reuse" => (None, stream(false)),
        _ => panic!(),
    };
    let ns = start.elapsed().as_nanos();
    let used = cpu() - before;
    let mut release = 0;
    if let Some(v) = out {
        assert_eq!(v.len(), expected);
        stdout.write_all(&v).unwrap();
        let start = Instant::now();
        drop(v);
        release = start.elapsed().as_nanos();
    } else {
        stream(true);
    }
    eprintln!("{{\"ns\":{ns},\"cpu_us\":{used},\"release_ns\":{release},\"chunks\":{chunks},\"bytes\":{expected}}}");
}
