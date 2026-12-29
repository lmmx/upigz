#![forbid(unsafe_code)]
//! Safe `/proc/self/{stat,status}` readers for exact Linux minor page faults,
//! RSS/HWM, AnonHugePages, and context-switch deltas without `unsafe`.

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcSnap {
    pub minflt: u64,
    pub majflt: u64,
    pub utime_ticks: u64,
    pub stime_ticks: u64,
    pub vm_rss_kib: u64,
    pub vm_hwm_kib: u64,
    pub anon_huge_kib: u64,
    pub vol_ctxsw: u64,
    pub nonvol_ctxsw: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcDelta {
    pub minflt: u64,
    pub majflt: u64,
    pub utime_ticks: u64,
    pub stime_ticks: u64,
    pub rss_after_kib: u64,
    pub hwm_after_kib: u64,
    pub anon_huge_after_kib: u64,
    pub vol_ctxsw: u64,
    pub nonvol_ctxsw: u64,
}

pub fn read_proc_snap() -> ProcSnap {
    let mut s = ProcSnap::default();
    if let Ok(stat) = std::fs::read_to_string("/proc/self/stat") {
        // Skip past comm "(name)" which may contain spaces.
        if let Some(rp) = stat.rfind(')') {
            let fields: Vec<&str> = stat[rp + 2..].split_whitespace().collect();
            // Field 3 is fields[0]. So field 10 (minflt) is fields[7],
            // field 12 (majflt) is fields[9], field 14 (utime) is fields[11],
            // field 15 (stime) is fields[12].
            if fields.len() > 12 {
                s.minflt = fields[7].parse().unwrap_or(0);
                s.majflt = fields[9].parse().unwrap_or(0);
                s.utime_ticks = fields[11].parse().unwrap_or(0);
                s.stime_ticks = fields[12].parse().unwrap_or(0);
            }
        }
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                s.vm_rss_kib = parse_first_u64(rest);
            } else if let Some(rest) = line.strip_prefix("VmHWM:") {
                s.vm_hwm_kib = parse_first_u64(rest);
            } else if let Some(rest) = line.strip_prefix("AnonHugePages:") {
                s.anon_huge_kib = parse_first_u64(rest);
            } else if let Some(rest) = line.strip_prefix("voluntary_ctxt_switches:") {
                s.vol_ctxsw = parse_first_u64(rest);
            } else if let Some(rest) = line.strip_prefix("nonvoluntary_ctxt_switches:") {
                s.nonvol_ctxsw = parse_first_u64(rest);
            }
        }
    }
    s
}

fn parse_first_u64(s: &str) -> u64 {
    s.split_whitespace()
        .next()
        .and_then(|t| t.parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn delta_snap(before: ProcSnap, after: ProcSnap) -> ProcDelta {
    ProcDelta {
        minflt: after.minflt.saturating_sub(before.minflt),
        majflt: after.majflt.saturating_sub(before.majflt),
        utime_ticks: after.utime_ticks.saturating_sub(before.utime_ticks),
        stime_ticks: after.stime_ticks.saturating_sub(before.stime_ticks),
        rss_after_kib: after.vm_rss_kib,
        hwm_after_kib: after.vm_hwm_kib,
        anon_huge_after_kib: after.anon_huge_kib,
        vol_ctxsw: after.vol_ctxsw.saturating_sub(before.vol_ctxsw),
        nonvol_ctxsw: after.nonvol_ctxsw.saturating_sub(before.nonvol_ctxsw),
    }
}
