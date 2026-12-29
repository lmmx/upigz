// Added to disposable diagnostic builds only. One logging lock per completed
// span. Do not use instrumented builds for paired wall-time comparisons.
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
type Row = (
    &'static str,
    usize,
    u64,
    u64,
    std::thread::ThreadId,
    usize,
    usize,
);
static TIMES: Mutex<Vec<Row>> = Mutex::new(Vec::new());
static ZERO: OnceLock<Instant> = OnceLock::new();
pub fn now() -> u64 {
    ZERO.get_or_init(Instant::now).elapsed().as_nanos() as u64
}
pub fn log(label: &'static str, k: usize, start: u64, size: usize, info: usize) {
    let row = (
        label,
        k,
        start,
        now(),
        std::thread::current().id(),
        size,
        info,
    );
    TIMES.lock().unwrap().push(row);
}
pub fn dump() {
    for (label, k, begin, end, id, size, info) in TIMES.lock().unwrap().drain(..) {
        eprintln!("{label},{k},{begin},{end},{id:?},{size},{info}");
    }
}
