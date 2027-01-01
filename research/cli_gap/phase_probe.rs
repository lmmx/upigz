// Phase-by-phase breakdown of CLI cost vs memory-stream API on exact upigz 0.1.9.
// Modes:
//   phases FILE THREADS [forget|exit|drop]
//   read_breakdown FILE THREADS PIECE_KIB [prefault|fresh]
//   teardown_test SIZE_MIB THREADS [drop|forget|exit]
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::sync::Mutex;
use std::time::Instant;
use upigz::Decoder;

extern "C" {
    fn upigz_proc_cpu_ns() -> u64;
    fn upigz_proc_minflt() -> u64;
}

fn cpu_ns() -> u64 {
    unsafe { upigz_proc_cpu_ns() }
}
fn minflt() -> u64 {
    unsafe { upigz_proc_minflt() }
}

struct TtfbSink<W> {
    inner: W,
    t0: Instant,
    first_write_ns: Option<u64>,
    writes: u64,
    bytes: u64,
    write_ns: u64,
}

impl<W: Write> Write for TtfbSink<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let s = Instant::now();
        if self.first_write_ns.is_none() {
            self.first_write_ns = Some(self.t0.elapsed().as_nanos() as u64);
        }
        let n = self.inner.write(b)?;
        self.write_ns += s.elapsed().as_nanos() as u64;
        self.writes += 1;
        self.bytes += n as u64;
        Ok(n)
    }
    fn write_all(&mut self, b: &[u8]) -> io::Result<()> {
        let s = Instant::now();
        if self.first_write_ns.is_none() {
            self.first_write_ns = Some(self.t0.elapsed().as_nanos() as u64);
        }
        self.inner.write_all(b)?;
        self.write_ns += s.elapsed().as_nanos() as u64;
        self.writes += 1;
        self.bytes += b.len() as u64;
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args[1].as_str() {
        "phases" => {
            let path = &args[2];
            let threads: usize = args[3].parse().unwrap();
            let teardown = args.get(4).map(|s| s.as_str()).unwrap_or("drop");
            let t_all = Instant::now();
            let cpu_all0 = cpu_ns();
            let flt_all0 = minflt();

            let mut decoder = Decoder::new().threads(threads);

            let t_open0 = Instant::now();
            let cpu_open0 = cpu_ns();
            let flt_open0 = minflt();
            let input = decoder.open(path).unwrap();
            let open_ns = t_open0.elapsed().as_nanos() as u64;
            let open_cpu = cpu_ns().saturating_sub(cpu_open0);
            let open_flt = minflt().saturating_sub(flt_open0);

            use std::os::fd::AsFd;
            let fd = io::stdout().as_fd().try_clone_to_owned().unwrap();
            let out_file = File::from(fd);

            let t_dec0 = Instant::now();
            let cpu_dec0 = cpu_ns();
            let flt_dec0 = minflt();
            let mut sink = TtfbSink {
                inner: out_file,
                t0: t_dec0,
                first_write_ns: None,
                writes: 0,
                bytes: 0,
                write_ns: 0,
            };
            let n = decoder.decode_to(&input, &mut sink).unwrap();
            let dec_ns = t_dec0.elapsed().as_nanos() as u64;
            let dec_cpu = cpu_ns().saturating_sub(cpu_dec0);
            let dec_flt = minflt().saturating_sub(flt_dec0);
            let ttfb_from_dec = sink.first_write_ns.unwrap_or(0);
            let ttfb_from_all = open_ns + ttfb_from_dec;
            let write_ns = sink.write_ns;
            let writes = sink.writes;

            let t_drop_in0 = Instant::now();
            match teardown {
                "drop" => drop(input),
                "forget" | "exit" => std::mem::forget(input),
                _ => panic!("bad teardown mode"),
            }
            let drop_in_ns = t_drop_in0.elapsed().as_nanos() as u64;

            let t_drop_dec0 = Instant::now();
            match teardown {
                "drop" => drop(decoder),
                "forget" | "exit" => std::mem::forget(decoder),
                _ => unreachable!(),
            }
            let drop_dec_ns = t_drop_dec0.elapsed().as_nanos() as u64;

            let total_ns = t_all.elapsed().as_nanos() as u64;
            let total_cpu = cpu_ns().saturating_sub(cpu_all0);
            let total_flt = minflt().saturating_sub(flt_all0);

            eprintln!(
                "bytes={n} total_ms={:.3} open_ms={:.3} open_cpu_ms={:.3} open_flt={open_flt} \
                 dec_ms={:.3} dec_cpu_ms={:.3} dec_flt={dec_flt} ttfb_dec_ms={:.3} ttfb_all_ms={:.3} \
                 write_ms={:.3} writes={writes} drop_in_ms={:.3} drop_dec_ms={:.3} \
                 total_cpu_ms={:.3} total_flt={total_flt}",
                total_ns as f64 / 1e6,
                open_ns as f64 / 1e6,
                open_cpu as f64 / 1e6,
                dec_ns as f64 / 1e6,
                dec_cpu as f64 / 1e6,
                ttfb_from_dec as f64 / 1e6,
                ttfb_from_all as f64 / 1e6,
                write_ns as f64 / 1e6,
                drop_in_ns as f64 / 1e6,
                drop_dec_ns as f64 / 1e6,
                total_cpu as f64 / 1e6,
            );
            if teardown == "exit" {
                std::process::exit(0);
            }
        }
        "read_breakdown" => {
            let path = &args[2];
            let threads: usize = args[3].parse().unwrap();
            let piece_kib: usize = args[4].parse().unwrap();
            let mode = args.get(5).map(|s| s.as_str()).unwrap_or("fresh");
            let piece = piece_kib << 10;
            let file = File::open(path).unwrap();
            let size = file.metadata().unwrap().len() as usize;

            let mut buf = vec![0u8; size + 16];
            if mode == "prefault" {
                // Fault all pages before timing so we isolate pure pread copy_to_user cost
                for chunk in buf.chunks_mut(4096) {
                    chunk[0] = 1;
                }
            }
            let t0 = Instant::now();
            let cpu0 = cpu_ns();
            let flt0 = minflt();
            if threads <= 1 {
                for (k, p) in buf[..size].chunks_mut(piece).enumerate() {
                    file.read_exact_at(p, (k * piece) as u64).unwrap();
                }
            } else {
                let q = Mutex::new(buf[..size].chunks_mut(piece).enumerate());
                let work = || loop {
                    let next = { q.lock().unwrap().next() };
                    let Some((k, p)) = next else { break };
                    file.read_exact_at(p, (k * piece) as u64).unwrap();
                };
                std::thread::scope(|sc| {
                    for _ in 1..threads {
                        sc.spawn(work);
                    }
                    work();
                });
            }
            let wall = t0.elapsed().as_nanos() as u64;
            let cpu = cpu_ns().saturating_sub(cpu0);
            let flt = minflt().saturating_sub(flt0);
            std::hint::black_box(&buf);
            let td0 = Instant::now();
            drop(buf);
            let drop_ns = td0.elapsed().as_nanos() as u64;
            eprintln!(
                "mode={mode} threads={threads} piece_kib={piece_kib} size_mib={:.1} \
                 read_ms={:.3} cpu_ms={:.3} flt={flt} drop_ms={:.3}",
                size as f64 / (1024.0 * 1024.0),
                wall as f64 / 1e6,
                cpu as f64 / 1e6,
                drop_ns as f64 / 1e6,
            );
        }
        "thread_pool_cost" => {
            let threads: usize = args[2].parse().unwrap();
            let t0 = Instant::now();
            std::thread::scope(|sc| {
                for _ in 1..threads {
                    sc.spawn(|| {});
                }
            });
            let wall = t0.elapsed().as_nanos() as u64;
            eprintln!("threads={threads} spawn_join_ms={:.3}", wall as f64 / 1e6);
        }
        _ => panic!("unknown mode"),
    }
}
