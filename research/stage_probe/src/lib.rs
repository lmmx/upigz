//! One invocation per process. Only boundaries, never symbols, touch this recorder.
use perf_event::{Builder, Counter, Group};
use rustix::thread::{gettid, sched_getcpu};
use rustix::time::{clock_gettime, ClockId};
use std::cell::RefCell;
use std::env;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

type Stage = &'static str;

struct Config {
    dry: bool,
    coarse: bool,
    events: Vec<(u32, u64)>,
    target: String,
    delay: u64,
}

static CONFIG: OnceLock<Config> = OnceLock::new();
static FINISHED: Mutex<Vec<Log>> = Mutex::new(Vec::new());
static TICK: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static LOCAL: RefCell<Option<Log>> = const { RefCell::new(None) };
}

fn clock(id: ClockId) -> u64 {
    let t = clock_gettime(id);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

struct Pmu {
    group: Group,
    members: Vec<Counter>,
}

impl Pmu {
    fn new(events: &[(u32, u64)]) -> Result<Self, String> {
        let failure = |at: &str, e: io::Error| format!("{}_{}", at, e.raw_os_error().unwrap_or(-1));
        let mut group = Group::new().map_err(|e| failure("open", e))?;
        let mut members = vec![];
        for &(kind, config) in events {
            let mut b = Builder::new().observe_self().any_cpu().group(&mut group);
            b.exclude_kernel(true).exclude_hv(true);
            b.attrs_mut().type_ = kind;
            b.attrs_mut().config = config;
            let event = format!("member{}", members.len());
            members.push(b.build().map_err(|e| failure(&event, e))?);
        }
        group.enable().map_err(|e| failure("enable", e))?;
        Ok(Self { group, members })
    }

    fn snapshot(&mut self) -> io::Result<[u64; 6]> {
        let counts = self.group.read()?;
        let mut data = [0; 6];
        data[0] = counts.time_enabled();
        data[1] = counts.time_running();
        for (i, c) in self.members.iter().enumerate() {
            data[i + 2] = *counts
                .get(c)
                .ok_or_else(|| io::Error::other("missing id"))?;
        }
        Ok(data)
    }
}

struct Point {
    stage: Stage, // applies until the NEXT point
    wall: u64,
    cpu: u64,
    logical: usize,
    counters: Option<[u64; 6]>,
}

struct Log {
    config: &'static Config,
    tid: i32,
    role: Stage,
    points: Vec<Point>,
    pmu: Option<Pmu>,
    status: String,
    hits: usize,
}

impl Log {
    fn new(role: Stage) -> Self {
        let config = CONFIG.get().unwrap();
        let (pmu, status) = if config.events.is_empty() || config.dry {
            (None, "off".into())
        } else {
            match Pmu::new(&config.events) {
                Ok(group) => (Some(group), "ok".into()),
                Err(e) => (None, e),
            }
        };
        Self {
            config,
            tid: gettid().as_raw_nonzero().get(),
            role,
            points: Vec::with_capacity(if role == "caller" { 16384 } else { 1024 }),
            pmu,
            status,
            hits: 0,
        }
    }

    fn mark(&mut self, stage: Stage) {
        let counters = match self.pmu.as_mut().map(Pmu::snapshot) {
            Some(Err(e)) => {
                self.pmu = None;
                self.status = format!("read_{}", e.raw_os_error().unwrap_or(-1));
                None
            }
            Some(Ok(v)) => Some(v),
            None => None,
        };
        let (cpu, logical, wall) = if self.config.dry {
            (0, 0, TICK.fetch_add(1, Ordering::SeqCst))
        } else {
            (
                clock(ClockId::ThreadCPUTime),
                sched_getcpu(),
                clock(ClockId::Monotonic),
            )
        };
        self.points.push(Point {
            stage,
            wall,
            cpu,
            logical,
            counters,
        });
    }
}

fn start(role: Stage) {
    LOCAL.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        *slot = Some(Log::new(role));
    });
}

fn finish() {
    let mut log = LOCAL.take().unwrap();
    log.pmu = None;
    FINISHED.lock().unwrap().push(log);
}

/// Keep the immediately enclosing label. Guard drops also handle early returns.
#[must_use]
pub struct Scope(Stage);

impl Drop for Scope {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            set(self.0);
        }
    }
}

pub fn set(stage: Stage) {
    LOCAL.with_borrow_mut(|slot| slot.as_mut().unwrap().mark(stage));
}

pub fn enter(stage: Stage) -> Scope {
    LOCAL.with_borrow_mut(|slot| {
        let log = slot.as_mut().unwrap();
        if log.config.coarse && !matches!(stage, "finder" | "direct" | "pass1" | "replay") {
            return Scope("");
        }
        let previous = log.points.last().unwrap().stage;
        if log.config.target == stage {
            log.hits += 1;
            let stride = if matches!(stage, "checksum" | "delivery") {
                32
            } else {
                1
            };
            if (log.hits - 1) % stride == 0 {
                log.mark("dose");
                if !log.config.dry {
                    let start = clock(ClockId::Monotonic);
                    while clock(ClockId::Monotonic) - start < log.config.delay {
                        std::hint::spin_loop();
                    }
                }
            }
        }
        log.mark(stage);
        Scope(previous)
    })
}

pub fn helper(role: Stage, work: impl FnOnce()) {
    start(role);
    set("startup");
    set(if role == "finder" {
        "finder"
    } else {
        "schedule"
    });
    work();
    set("teardown");
    set("end");
    finish();
}

/// The output file and all formatting are outside the API clock.
pub fn call<T>(f: impl FnOnce() -> T, length: impl FnOnce(&T) -> u64) -> T {
    let config = CONFIG.get_or_init(|| {
        let events: Vec<_> = env::var("EVENTS")
            .unwrap()
            .split_whitespace()
            .map(|s| {
                let (kind, code) = s.split_once('/').unwrap();
                (kind.parse().unwrap(), code.parse().unwrap())
            })
            .collect();
        assert!(events.len() <= 4);
        Config {
            coarse: env::var("DETAIL").unwrap() == "coarse",
            dry: env::var("MODE").unwrap() == "check",
            events,
            target: env::var("TARGET_STAGE").unwrap(),
            delay: env::var("DELAY_NS").unwrap().parse().unwrap(),
        }
    });
    start("caller");
    let process = || {
        if config.dry {
            0
        } else {
            clock(ClockId::ProcessCPUTime)
        }
    };
    let before = process();
    set("startup");
    let value = f();
    set("end");
    let cpu = process() - before;
    finish();
    let mut out = BufWriter::new(File::create(env::var("TRACE").unwrap()).unwrap());
    writeln!(out, "call {} {} {}", config.dry as u8, length(&value), cpu).unwrap();
    for log in FINISHED.lock().unwrap().iter() {
        writeln!(out, "thread {} {} {}", log.tid, log.role, log.status).unwrap();
        for p in &log.points {
            write!(out, "{} {} {} {}", p.stage, p.wall, p.cpu, p.logical).unwrap();
            if let Some(data) = p.counters {
                for v in &data[..2 + config.events.len()] {
                    write!(out, " {v}").unwrap();
                }
            }
            writeln!(out).unwrap();
        }
    }
    out.flush().unwrap();
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_return_restores_parent_and_dry_run_opens_no_events() {
        CONFIG.get_or_init(|| Config {
            dry: true,
            coarse: false,
            events: vec![(0, 0)],
            target: "checksum".into(),
            delay: u64::MAX,
        });
        fn nested() -> Result<(), ()> {
            let _outer = enter("replay");
            let _inner = enter("checksum");
            Err(())?;
            Ok(())
        }
        helper("worker", || assert_eq!(nested(), Err(())));
        let logs = FINISHED.lock().unwrap();
        assert_eq!(logs[0].status, "off");
        assert_eq!(
            logs[0].points.iter().map(|p| p.stage).collect::<Vec<_>>(),
            [
                "startup", "schedule", "replay", "dose", "checksum", "replay", "schedule",
                "teardown", "end"
            ]
        );
        assert!(logs[0]
            .points
            .iter()
            .all(|p| p.cpu == 0 && p.counters.is_none()));
    }
}
