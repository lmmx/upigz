//! Minimal Linux syscall wrappers for `getrusage`, `mmap`/`munmap`/`madvise(MADV_HUGEPAGE)`,
//! `smaps_rollup` `AnonHugePages` inspection, and `wait4` subprocess timing.

use std::ffi::c_void;
use std::fs;
use std::io;
use std::ptr;

pub const PROT_READ: i32 = 0x1;
pub const PROT_WRITE: i32 = 0x2;
pub const MAP_PRIVATE: i32 = 0x02;
pub const MAP_ANONYMOUS: i32 = 0x20;
pub const MAP_FAILED: *mut c_void = !0usize as *mut c_void;
pub const MADV_HUGEPAGE: i32 = 14;
pub const MADV_NOHUGEPAGE: i32 = 15;
pub const MADV_POPULATE_WRITE: i32 = 23;
pub const RUSAGE_SELF: i32 = 0;
pub const TWO_MIB: usize = 2 * 1024 * 1024;
pub const FOUR_KIB: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct TimeVal {
    pub tv_sec: i64,
    pub tv_usec: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct RUsage {
    pub ru_utime: TimeVal,
    pub ru_stime: TimeVal,
    pub ru_maxrss: i64,
    pub ru_ixrss: i64,
    pub ru_idrss: i64,
    pub ru_isrss: i64,
    pub ru_minflt: i64,
    pub ru_majflt: i64,
    pub ru_nswap: i64,
    pub ru_inblock: i64,
    pub ru_oublock: i64,
    pub ru_msgsnd: i64,
    pub ru_msgrcv: i64,
    pub ru_nsignals: i64,
    pub ru_nvcsw: i64,
    pub ru_nivcsw: i64,
}

extern "C" {
    fn getrusage(who: i32, usage: *mut RUsage) -> i32;
    fn mmap(
        addr: *mut c_void,
        length: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, length: usize) -> i32;
    fn madvise(addr: *mut c_void, length: usize, advice: i32) -> i32;
    fn wait4(pid: i32, status: *mut i32, options: i32, rusage: *mut RUsage) -> i32;
}

pub fn rusage_self() -> RUsage {
    let mut ru = RUsage::default();
    let rc = unsafe { getrusage(RUSAGE_SELF, &mut ru) };
    assert_eq!(rc, 0, "getrusage(RUSAGE_SELF) failed");
    ru
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RUsageDelta {
    pub user_ms: f64,
    pub sys_ms: f64,
    pub minflt: i64,
    pub majflt: i64,
    pub nvcsw: i64,
    pub nivcsw: i64,
    pub maxrss_kb: i64,
}

impl RUsage {
    pub fn delta_since(self, before: RUsage) -> RUsageDelta {
        let tv_ms = |a: TimeVal, b: TimeVal| -> f64 {
            ((a.tv_sec - b.tv_sec) as f64) * 1e3 + ((a.tv_usec - b.tv_usec) as f64) * 1e-3
        };
        RUsageDelta {
            user_ms: tv_ms(self.ru_utime, before.ru_utime),
            sys_ms: tv_ms(self.ru_stime, before.ru_stime),
            minflt: self.ru_minflt - before.ru_minflt,
            majflt: self.ru_majflt - before.ru_majflt,
            nvcsw: self.ru_nvcsw - before.ru_nvcsw,
            nivcsw: self.ru_nivcsw - before.ru_nivcsw,
            maxrss_kb: self.ru_maxrss,
        }
    }
}

/// Wait for a specific child process and return `(exit_status, RUsage)`.
pub fn wait4_child(pid: u32) -> io::Result<(i32, RUsage)> {
    let mut status: i32 = 0;
    let mut ru = RUsage::default();
    loop {
        let rc = unsafe { wait4(pid as i32, &mut status, 0, &mut ru) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        return Ok((status, ru));
    }
}

/// Read `AnonHugePages` (in KiB) from `/proc/self/smaps_rollup`.
pub fn anon_huge_pages_kb() -> i64 {
    let Ok(text) = fs::read_to_string("/proc/self/smaps_rollup") else {
        return -1;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("AnonHugePages:") {
            return rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(-1);
        }
    }
    -1
}

/// Read `Rss` (in KiB) from `/proc/self/smaps_rollup`.
pub fn smaps_rss_kb() -> i64 {
    let Ok(text) = fs::read_to_string("/proc/self/smaps_rollup") else {
        return -1;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Rss:") {
            return rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(-1);
        }
    }
    -1
}

/// Fresh anonymous `mmap` region with optional 2 MiB alignment and `madvise(MADV_HUGEPAGE)`.
///
/// Safety invariants:
/// - `map_ptr` is either valid for `map_len` bytes returned by `mmap`, freed once in `Drop`.
/// - `data_ptr` lies within `[map_ptr, map_ptr + map_len]` and is valid for `len` bytes.
pub struct MmapRegion {
    map_ptr: *mut u8,
    map_len: usize,
    data_ptr: *mut u8,
    len: usize,
    pub thp_aligned: bool,
    pub madvise_rc: i32,
}

unsafe impl Send for MmapRegion {}
unsafe impl Sync for MmapRegion {}

impl MmapRegion {
    /// Allocate a fresh anonymous region of `len` bytes.
    /// When `hugepage` is true, over-allocates by 2 MiB so `data_ptr` is strictly 2 MiB-aligned,
    /// then calls `madvise(data_ptr, aligned_len, MADV_HUGEPAGE)` on the 2 MiB-aligned span.
    pub fn alloc(len: usize, hugepage: bool, no_hugepage: bool) -> io::Result<Self> {
        let len_nonzero = len.max(1);
        let adv_len = (len_nonzero + TWO_MIB - 1) & !(TWO_MIB - 1);
        let map_len = if hugepage {
            adv_len + TWO_MIB
        } else {
            (len_nonzero + FOUR_KIB - 1) & !(FOUR_KIB - 1)
        };
        let raw = unsafe {
            mmap(
                ptr::null_mut(),
                map_len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if raw == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let map_ptr = raw.cast::<u8>();
        let data_ptr = if hugepage {
            let addr = map_ptr as usize;
            let aligned = (addr + TWO_MIB - 1) & !(TWO_MIB - 1);
            aligned as *mut u8
        } else {
            map_ptr
        };
        let mut madvise_rc = 0;
        let thp_aligned = (data_ptr as usize) % TWO_MIB == 0;
        if hugepage {
            debug_assert!((data_ptr as usize) + adv_len <= (map_ptr as usize) + map_len);
            madvise_rc = unsafe { madvise(data_ptr.cast::<c_void>(), adv_len, MADV_HUGEPAGE) };
        } else if no_hugepage {
            madvise_rc = unsafe { madvise(map_ptr.cast::<c_void>(), map_len, MADV_NOHUGEPAGE) };
        }
        Ok(Self {
            map_ptr,
            map_len,
            data_ptr,
            len,
            thp_aligned,
            madvise_rc,
        })
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.data_ptr, self.len) }
    }

    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.data_ptr, self.len) }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn data_addr(&self) -> usize {
        self.data_ptr as usize
    }

    #[inline]
    pub fn map_len(&self) -> usize {
        self.map_len
    }
}

impl Drop for MmapRegion {
    fn drop(&mut self) {
        if !self.map_ptr.is_null() && self.map_len > 0 {
            let rc = unsafe { munmap(self.map_ptr.cast::<c_void>(), self.map_len) };
            debug_assert_eq!(rc, 0, "munmap failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mmap_thp_alignment_and_rw() {
        let mut reg = MmapRegion::alloc(4 * TWO_MIB + 137, true, false).unwrap();
        assert!(reg.thp_aligned, "THP region must be 2 MiB aligned");
        assert_eq!(reg.madvise_rc, 0, "madvise(MADV_HUGEPAGE) must succeed");
        let s = reg.as_mut_slice();
        s[0] = 0xAB;
        s[s.len() - 1] = 0xCD;
        assert_eq!(reg.as_slice()[0], 0xAB);
        assert_eq!(reg.as_slice()[reg.len() - 1], 0xCD);
    }

    #[test]
    fn rusage_delta_monotonic() {
        let a = rusage_self();
        let mut v = vec![1u8; 4 * 1024 * 1024];
        v[0] = 2;
        std::hint::black_box(&v);
        let b = rusage_self();
        let d = b.delta_since(a);
        assert!(d.minflt >= 0);
        assert!(d.maxrss_kb >= a.ru_maxrss);
    }
}
