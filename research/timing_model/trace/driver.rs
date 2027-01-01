// One decode of one file by one contract, as bench/scaling/driver.rs calls it, then its timeline.
//   traced FILE THREADS fresh|stream|cli TRACE_OUT     (the decoded bytes of stream and cli go to stdout)
//   traced FILE CHUNK_KIB probe REPS
// Written to TRACE_OUT: "call ns, drop ns, load ns, main ns", then the events.
#![forbid(unsafe_code)]
use std::io::Write;
use upigz::decode::{probe, trace};
use upigz::{Decoder, Input};

fn main() {
    let t_main = trace::now();
    let args: Vec<_> = std::env::args().collect();
    let n: usize = args[2].parse().unwrap();
    if args[3] == "probe" {
        let mut bytes = std::fs::read(&args[1]).unwrap();
        let len = bytes.len();
        bytes.extend([0; 16]);
        print!("{}", probe::run(&bytes, len, n << 10, args[4].parse().unwrap()).unwrap());
        return;
    }
    let t_load = trace::now();
    let input = Input::open(&args[1]).unwrap();
    let load = trace::now() - t_load;
    let mut decoder = Decoder::new().threads(n);
    let t = trace::begin();
    let (size, call, dropped) = match args[3].as_str() {
        "fresh" => {
            let t0 = trace::now();
            let out = decoder.decode(&input).unwrap();
            let call = trace::now() - t0;
            trace::end(trace::CALL, 0, t, [0; 4]);
            let size = out.len();
            let t0 = trace::now();
            drop(out);
            (size as u64, call, trace::now() - t0)
        }
        "stream" => {
            let mut out = std::io::stdout().lock();
            let t0 = trace::now();
            let size = decoder.decode_to(&input, &mut out).unwrap();
            let call = trace::now() - t0;
            trace::end(trace::CALL, 0, t, [0; 4]);
            (size, call, 0)
        }
        "cli" => {
            // src/main.rs's own sink: the descriptor, without Stdout's line buffer
            use std::os::fd::AsFd;
            let fd = std::io::stdout().as_fd().try_clone_to_owned().unwrap();
            let mut out: Box<dyn Write> = Box::new(std::fs::File::from(fd));
            let t0 = trace::now();
            let size = decoder.decode_to(&input, &mut out).unwrap();
            let call = trace::now() - t0;
            trace::end(trace::CALL, 0, t, [0; 4]);
            (size, call, 0)
        }
        _ => panic!("fresh, stream, cli or probe"),
    };
    let t0 = trace::now();
    drop((input, decoder));
    let freed = trace::now() - t0;
    let main_ns = trace::now() - t_main;
    std::fs::write(&args[4], format!("{size} {call} {dropped} {load} {freed} {main_ns}\n{}", trace::dump())).unwrap();
}
