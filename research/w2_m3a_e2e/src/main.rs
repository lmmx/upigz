#![forbid(unsafe_code)]
//! CLI binary for `w2_m3a_e2e`: `fresh`, `stream`, `verify`, `bench`.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;
use w2_m3a_e2e::finder::pad_input;
use w2_m3a_e2e::{
    decode_fresh_padded_stats, decode_fresh_with_rewind, decode_stream_padded,
    decode_stream_with_rewind, RewindSize,
};

struct NullSink(u64);
impl Write for NullSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn parse_rewind(s: &str) -> Result<RewindSize, String> {
    match s {
        "160k" | "160K" => Ok(RewindSize::R160K),
        "192k" | "192K" => Ok(RewindSize::R192K),
        _ => Err(format!("unknown rewind size '{s}' (expected 160k or 192k)")),
    }
}

fn sha256_cmd(path: &Path) -> Result<String, String> {
    let out = std::process::Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|e| format!("sha256sum failed: {e}"))?;
    if !out.status.success() {
        return Err("sha256sum exited non-zero".into());
    }
    let s = String::from_utf8_lossy(&out.stdout);
    Ok(s.split_whitespace().next().unwrap_or("").to_string())
}

fn sha256_bytes(bytes: &[u8]) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sha256sum spawn: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(bytes)
            .map_err(|e| format!("sha256sum write: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("sha256sum wait: {e}"))?;
    let s = String::from_utf8_lossy(&out.stdout);
    Ok(s.split_whitespace().next().unwrap_or("").to_string())
}

struct HashSink(std::process::Child, std::process::ChildStdin);
impl HashSink {
    fn new() -> Result<Self, String> {
        use std::process::{Command, Stdio};
        let mut child = Command::new("sha256sum")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("sha256sum spawn: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        Ok(Self(child, stdin))
    }
    fn finish(self) -> Result<String, String> {
        drop(self.1);
        let out = self
            .0
            .wait_with_output()
            .map_err(|e| format!("sha256sum wait: {e}"))?;
        let s = String::from_utf8_lossy(&out.stdout);
        Ok(s.split_whitespace().next().unwrap_or("").to_string())
    }
}
impl Write for HashSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.1.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.1.flush()
    }
}

/// Deterministic xorshift64 Fisher-Yates shuffle for paired A/B run ordering.
fn shuffle<T>(slice: &mut [T], seed: &mut u64) {
    for i in (1..slice.len()).rev() {
        let mut x = *seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *seed = x;
        let j = (x as usize) % (i + 1);
        slice.swap(i, j);
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

fn run_fresh_cli(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: fresh <in.gz> [-o out|-] [-t N] [-c chunk_kib] [--rewind 160k|192k]".into());
    }
    let path = &args[0];
    let mut out_path: Option<String> = None;
    let mut threads = 1usize;
    let mut chunk_kib = 256usize;
    let mut rewind = RewindSize::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                out_path = Some(args.get(i).ok_or("missing -o arg")?.clone());
            }
            "-t" => {
                i += 1;
                threads = args.get(i).ok_or("missing -t arg")?.parse().map_err(|e| format!("{e}"))?;
            }
            "-c" => {
                i += 1;
                chunk_kib = args.get(i).ok_or("missing -c arg")?.parse().map_err(|e| format!("{e}"))?;
            }
            "--rewind" => {
                i += 1;
                rewind = parse_rewind(args.get(i).ok_or("missing --rewind arg")?)?;
            }
            other => return Err(format!("unknown flag: {other}")),
        }
        i += 1;
    }
    let data = fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let out = decode_fresh_with_rewind(&data, threads, chunk_kib * 1024, rewind)
        .map_err(|e| e.to_string())?;
    match out_path.as_deref() {
        Some("-") | None => {
            let mut stdout = io::stdout().lock();
            stdout.write_all(&out).map_err(|e| format!("write stdout: {e}"))?;
        }
        Some(p) => {
            fs::write(p, &out).map_err(|e| format!("write {p}: {e}"))?;
        }
    }
    Ok(())
}

fn run_stream_cli(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("usage: stream <in.gz> [-o out|-] [-t N] [-c chunk_kib] [--cap C] [--rewind 160k|192k]".into());
    }
    let path = &args[0];
    let mut out_path: Option<String> = None;
    let mut threads = 1usize;
    let mut chunk_kib = 256usize;
    let mut cap = 0usize;
    let mut rewind = RewindSize::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                out_path = Some(args.get(i).ok_or("missing -o arg")?.clone());
            }
            "-t" => {
                i += 1;
                threads = args.get(i).ok_or("missing -t arg")?.parse().map_err(|e| format!("{e}"))?;
            }
            "-c" => {
                i += 1;
                chunk_kib = args.get(i).ok_or("missing -c arg")?.parse().map_err(|e| format!("{e}"))?;
            }
            "--cap" => {
                i += 1;
                cap = args.get(i).ok_or("missing --cap arg")?.parse().map_err(|e| format!("{e}"))?;
            }
            "--rewind" => {
                i += 1;
                rewind = parse_rewind(args.get(i).ok_or("missing --rewind arg")?)?;
            }
            other => return Err(format!("unknown flag: {other}")),
        }
        i += 1;
    }
    if cap == 0 {
        cap = (threads * 2).max(2);
    }
    let data = fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    match out_path.as_deref() {
        Some("-") | None => {
            let stdout = io::stdout().lock();
            decode_stream_with_rewind(&data, threads, chunk_kib * 1024, cap, rewind, stdout)
                .map_err(|e| e.to_string())?;
        }
        Some(p) => {
            let f = fs::File::create(p).map_err(|e| format!("create {p}: {e}"))?;
            decode_stream_with_rewind(&data, threads, chunk_kib * 1024, cap, rewind, f)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn run_verify_cli(args: &[String]) -> Result<(), String> {
    let dir = args
        .first()
        .map(String::as_str)
        .unwrap_or("/home/antigravity/upigz-corpora");
    let corpora = [
        ("wd-256.json.gz", "wd-256.json", 256 * 1024),
        ("wd-64.json.gz", "wd-64.json", 256 * 1024),
        ("source.tar.gz", "source.tar", 64 * 1024),
        ("binary.tar.gz", "binary.tar", 256 * 1024),
    ];
    for (gz, raw, chunk_bytes) in corpora {
        let gz_path = Path::new(dir).join(gz);
        let raw_path = Path::new(dir).join(raw);
        let want_sha = sha256_cmd(&raw_path)?;
        let data = fs::read(&gz_path).map_err(|e| format!("read {}: {e}", gz_path.display()))?;
        let padded = pad_input(&data);
        for rewind in [RewindSize::R160K, RewindSize::R192K] {
            for threads in [1usize, 2, 4] {
                let (out, fstats) = decode_fresh_padded_stats(
                    &padded,
                    data.len(),
                    threads,
                    chunk_bytes,
                    rewind,
                )
                .map_err(|e| format!("fresh {gz} t={threads} {}: {e}", rewind.label()))?;
                let got_fresh = sha256_bytes(&out)?;
                if got_fresh != want_sha {
                    return Err(format!(
                        "MISMATCH fresh {gz} t={threads} {}: got {got_fresh} want {want_sha}",
                        rewind.label()
                    ));
                }
                let mut hs = HashSink::new()?;
                let sstats = decode_stream_padded(
                    &padded,
                    data.len(),
                    threads,
                    chunk_bytes,
                    (threads * 2).max(2),
                    rewind,
                    &mut hs,
                )
                .map_err(|e| format!("stream {gz} t={threads} {}: {e}", rewind.label()))?;
                let got_stream = hs.finish()?;
                if got_stream != want_sha {
                    return Err(format!(
                        "MISMATCH stream {gz} t={threads} {}: got {got_stream} want {want_sha}",
                        rewind.label()
                    ));
                }
                println!(
                    "OK {gz:14} t={threads} rewind={} chunks={}/{} fp={} out={} tok_bpb={:.4} sha={}",
                    rewind.label(),
                    fstats.chunks_kept,
                    fstats.chunks_found,
                    sstats.fp_recoveries,
                    fstats.out_bytes,
                    fstats.tok_bytes as f64 / fstats.out_bytes.max(1) as f64,
                    &want_sha[..16]
                );
            }
        }
    }
    Ok(())
}

fn run_bench_cli(args: &[String]) -> Result<(), String> {
    let mut dir = "/home/antigravity/upigz-corpora".to_string();
    let mut iters = 7usize;
    let mut out_csv: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--corpora-dir" => {
                i += 1;
                dir = args.get(i).ok_or("missing --corpora-dir")?.clone();
            }
            "--iters" => {
                i += 1;
                iters = args.get(i).ok_or("missing --iters")?.parse().map_err(|e| format!("{e}"))?;
            }
            "--csv" => {
                i += 1;
                out_csv = Some(args.get(i).ok_or("missing --csv")?.clone());
            }
            other => return Err(format!("unknown flag: {other}")),
        }
        i += 1;
    }

    let corpora = [
        ("wd-256.json.gz", 256 * 1024),
        ("wd-64.json.gz", 256 * 1024),
        ("source.tar.gz", 64 * 1024),
        ("binary.tar.gz", 256 * 1024),
    ];
    let configs: &[(&str, RewindSize)] = &[
        ("fresh", RewindSize::R160K),
        ("fresh", RewindSize::R192K),
        ("stream", RewindSize::R160K),
        ("stream", RewindSize::R192K),
    ];

    let mut csv_lines = vec![
        "corpus,threads,chunk_kib,mode,rewind,iter,out_bytes,tok_bytes,chunks_kept,decode_ms,drop_ms,total_ms,decode_gbs,total_gbs".to_string(),
    ];
    let mut seed = 0x5EED_CAFE_u64;

    println!(
        "{:<15} {:>2} {:>6} {:>6} {:>10} {:>10} {:>9} {:>10} {:>9}",
        "corpus", "t", "mode", "rewind", "dec_ms", "drop_ms", "dec_GBs", "tot_GBs", "tok_B/B"
    );

    for (gz, chunk_bytes) in corpora {
        let gz_path = Path::new(&dir).join(gz);
        let data = fs::read(&gz_path).map_err(|e| format!("read {}: {e}", gz_path.display()))?;
        let padded = pad_input(&data);

        for threads in [1usize, 2, 4] {
            let cap = (threads * 2).max(2);
            // Warmup once per config (outside measured loop).
            for &(mode, rewind) in configs {
                if mode == "fresh" {
                    let (v, _) = decode_fresh_padded_stats(&padded, data.len(), threads, chunk_bytes, rewind)
                        .map_err(|e| e.to_string())?;
                    drop(v);
                } else {
                    let mut sink = NullSink(0);
                    let _ = decode_stream_padded(&padded, data.len(), threads, chunk_bytes, cap, rewind, &mut sink)
                        .map_err(|e| e.to_string())?;
                }
            }

            let mut samples: Vec<Vec<(f64, f64, f64, usize, usize, usize)>> =
                vec![Vec::new(); configs.len()];
            for iter in 0..iters {
                let mut order: Vec<usize> = (0..configs.len()).collect();
                shuffle(&mut order, &mut seed);
                for ci in order {
                    let (mode, rewind) = configs[ci];
                    if mode == "fresh" {
                        let t0 = Instant::now();
                        let (out, st) = decode_fresh_padded_stats(
                            &padded,
                            data.len(),
                            threads,
                            chunk_bytes,
                            rewind,
                        )
                        .map_err(|e| e.to_string())?;
                        let dec_s = t0.elapsed().as_secs_f64();
                        let t1 = Instant::now();
                        std::hint::black_box(&out);
                        drop(out);
                        let drop_s = t1.elapsed().as_secs_f64();
                        let tot_s = dec_s + drop_s;
                        let dec_gbs = st.out_bytes as f64 / 1e9 / dec_s;
                        let tot_gbs = st.out_bytes as f64 / 1e9 / tot_s;
                        samples[ci].push((
                            dec_s * 1e3,
                            drop_s * 1e3,
                            tot_s * 1e3,
                            st.out_bytes,
                            st.tok_bytes,
                            st.chunks_kept,
                        ));
                        csv_lines.push(format!(
                            "{gz},{threads},{},{mode},{},{iter},{},{},{},{:.4},{:.4},{:.4},{:.4},{:.4}",
                            chunk_bytes / 1024,
                            rewind.label(),
                            st.out_bytes,
                            st.tok_bytes,
                            st.chunks_kept,
                            dec_s * 1e3,
                            drop_s * 1e3,
                            tot_s * 1e3,
                            dec_gbs,
                            tot_gbs
                        ));
                    } else {
                        let mut sink = NullSink(0);
                        let t0 = Instant::now();
                        let st = decode_stream_padded(
                            &padded,
                            data.len(),
                            threads,
                            chunk_bytes,
                            cap,
                            rewind,
                            &mut sink,
                        )
                        .map_err(|e| e.to_string())?;
                        let dec_s = t0.elapsed().as_secs_f64();
                        let dec_gbs = st.out_bytes as f64 / 1e9 / dec_s;
                        samples[ci].push((
                            dec_s * 1e3,
                            0.0,
                            dec_s * 1e3,
                            st.out_bytes as usize,
                            st.tok_bytes as usize,
                            st.chunks_kept,
                        ));
                        csv_lines.push(format!(
                            "{gz},{threads},{},{mode},{},{iter},{},{},{},{:.4},0.0000,{:.4},{:.4},{:.4}",
                            chunk_bytes / 1024,
                            rewind.label(),
                            st.out_bytes,
                            st.tok_bytes,
                            st.chunks_kept,
                            dec_s * 1e3,
                            dec_s * 1e3,
                            dec_gbs,
                            dec_gbs
                        ));
                    }
                }
            }

            for (ci, &(mode, rewind)) in configs.iter().enumerate() {
                let dec_ms = median(samples[ci].iter().map(|x| x.0).collect());
                let drop_ms = median(samples[ci].iter().map(|x| x.1).collect());
                let tot_ms = median(samples[ci].iter().map(|x| x.2).collect());
                let out_b = samples[ci][0].3 as f64;
                let tok_b = samples[ci][0].4 as f64;
                let dec_gbs = out_b / 1e6 / dec_ms;
                let tot_gbs = out_b / 1e6 / tot_ms;
                println!(
                    "{:<15} {:>2} {:>6} {:>6} {:>10.3} {:>10.3} {:>9.3} {:>10.3} {:>9.4}",
                    gz,
                    threads,
                    mode,
                    rewind.label(),
                    dec_ms,
                    drop_ms,
                    dec_gbs,
                    tot_gbs,
                    tok_b / out_b.max(1.0)
                );
            }
        }
    }

    if let Some(p) = out_csv {
        if let Some(parent) = Path::new(&p).parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
            }
        }
        fs::write(&p, csv_lines.join("\n") + "\n").map_err(|e| format!("write {p}: {e}"))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("fresh") => run_fresh_cli(&args[1..]),
        Some("stream") => run_stream_cli(&args[1..]),
        Some("verify") => run_verify_cli(&args[1..]),
        Some("bench") => run_bench_cli(&args[1..]),
        _ => Err("usage: w2_m3a_e2e <fresh|stream|verify|bench> [args...]".into()),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
