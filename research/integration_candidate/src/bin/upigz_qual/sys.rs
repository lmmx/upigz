//! Minimal Linux syscall wrappers for `upigz_qual` (adapted from `w2-fresh-memory/src/sys.rs`).
//!
//! Kept isolated inside the `upigz_qual` binary so `src/lib.rs` remains `#![forbid(unsafe_code)]`.
//!
//! Safety invariants (RULES B5):
//! - `getrusage(RUSAGE_SELF, &mut ru)` writes only to a valid stack `RUsage` of exact Linux C layout.
//! - `MmapRegion::map_ptr` is either returned by `mmap(..., MAP_FAILED)`-checked and owned uniquely
//!   until `Drop`, where `munmap(map_ptr, map_len)` is called exactly once with the original length.
//! - `MmapRegion::data_ptr` lies strictly within `[map_ptr, map_ptr + map_len)` and is valid for
//!   `len` readable/writable bytes; `as_slice` / `as_mut_slice` tie lifetimes to `&self` / `&mut self`.
//! - `madvise(data_ptr, adv_len, MADV_HUGEPAGE)` operates strictly on the 2 MiB-aligned span
//!   contained inside `[map_ptr, map_ptr + map_len]`.
//! - `alloc_hugetlb` requests `MAP_HUGETLB` explicitly and returns `Err` on failure (never silently
//!   falls back to 4 KiB anonymous memory).

use std::ffi::c_void;
use std::fs;
use std::io;
use std::ptr;

pub const PROT_READ: i32 = 0x1;
pub const PROT_WRITE: i32 = 0x2;
pub const MAP_PRIVATE: i32 = 0x02;
pub const MAP_ANONYMOUS: i32 = 0x20;
pub const MAP_HUGETLB: i32 = 0x40000;
pub const MAP_FAILED: *mut c_void = !0usize as *mut c_void;
pub const MADV_HUGEPAGE: i32 = 14;
pub const RUSAGE_SELF: i32 = 0;
pub const TWO_MIB: usize = 2 * 1024 * 1024;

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
}

pub fn rusage_self() -> RUsage {
    let mut ru = RUsage::default();
    // SAFETY: `ru` is a properly aligned, writable `#[repr(C)]` `RUsage` matching glibc/Linux ABI.
    let rc = unsafe { getrusage(RUSAGE_SELF, &mut ru) };
    assert_eq!(rc, 0, "getrusage(RUSAGE_SELF) failed");
    ru
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RUsageDelta {
    pub sys_ms: f64,
    pub minflt: i64,
    pub maxrss_kb: i64,
}

impl RUsage {
    pub fn delta_since(self, before: RUsage) -> RUsageDelta {
        let tv_ms = |a: TimeVal, b: TimeVal| -> f64 {
            ((a.tv_sec - b.tv_sec) as f64) * 1e3 + ((a.tv_usec - b.tv_usec) as f64) * 1e-3
        };
        RUsageDelta {
            sys_ms: tv_ms(self.ru_stime, before.ru_stime),
            minflt: self.ru_minflt - before.ru_minflt,
            maxrss_kb: self.ru_maxrss,
        }
    }
}

/// Read `AnonHugePages` (in KiB) from `/proc/self/smaps_rollup` (`-1` if unavailable).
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

/// Read `(HugePages_Free, hugepage_size_bytes)` from `/proc/meminfo`.
pub fn hugetlb_info() -> (u64, u64) {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return (0, TWO_MIB as u64);
    };
    let mut free = 0u64;
    let mut size_kb = (TWO_MIB / 1024) as u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("HugePages_Free:") {
            if let Some(v) = rest.split_whitespace().next().and_then(|s| s.parse().ok()) {
                free = v;
            }
        } else if let Some(rest) = line.strip_prefix("Hugepagesize:") {
            if let Some(v) = rest.split_whitespace().next().and_then(|s| s.parse().ok()) {
                size_kb = v;
            }
        }
    }
    (free, size_kb * 1024)
}

/// Fresh anonymous `mmap` region with explicit 4K / `MADV_HUGEPAGE` / `MAP_HUGETLB` backing.
pub struct MmapRegion {
    map_ptr: *mut u8,
    map_len: usize,
    data_ptr: *mut u8,
    len: usize,
    pub madvise_rc: i32,
}

// SAFETY: `MmapRegion` uniquely owns its virtual mapping; concurrent sharing follows `&self`/`&mut self`.
unsafe impl Send for MmapRegion {}
unsafe impl Sync for MmapRegion {}

impl MmapRegion {
    /// Allocate a 2 MiB-aligned anonymous mapping and call `madvise(MADV_HUGEPAGE)`.
    pub fn alloc_madv_hugepage(len: usize) -> io::Result<Self> {
        let len_nonzero = len.max(1);
        let adv_len = (len_nonzero + TWO_MIB - 1) & !(TWO_MIB - 1);
        let map_len = adv_len
            .checked_add(TWO_MIB)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "size overflow"))?;
        // SAFETY: `map_len > 0` and `fd = -1, offset = 0` for `MAP_ANONYMOUS`.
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
        let addr = map_ptr as usize;
        let aligned = (addr + TWO_MIB - 1) & !(TWO_MIB - 1);
        let data_ptr = aligned as *mut u8;
        debug_assert!((data_ptr as usize) + adv_len <= (map_ptr as usize) + map_len);
        // SAFETY: `[data_ptr, data_ptr + adv_len)` is 2 MiB-aligned and lies strictly inside
        // the newly mapped region `[map_ptr, map_ptr + map_len)`.
        let madvise_rc = unsafe { madvise(data_ptr.cast::<c_void>(), adv_len, MADV_HUGEPAGE) };
        if madvise_rc != 0 {
            let err = io::Error::last_os_error();
            // SAFETY: Clean up the owned mapping once on error before returning.
            unsafe {
                let _ = munmap(map_ptr.cast::<c_void>(), map_len);
            }
            return Err(io::Error::new(
                err.kind(),
                format!("madvise(MADV_HUGEPAGE) failed with rc={madvise_rc}: {err}"),
            ));
        }
        Ok(Self {
            map_ptr,
            map_len,
            data_ptr,
            len,
            madvise_rc,
        })
    }

    /// Allocate an explicit `MAP_HUGETLB` mapping. Fails loudly if HugeTLB pages are unavailable;
    /// never silently downgrades to 4 KiB pages.
    pub fn alloc_hugetlb(len: usize) -> io::Result<Self> {
        let (_, hp_size) = hugetlb_info();
        let align = (hp_size as usize).max(TWO_MIB);
        let len_nonzero = len.max(1);
        let map_len = (len_nonzero + align - 1) & !(align - 1);
        // SAFETY: Explicit `MAP_HUGETLB | MAP_PRIVATE | MAP_ANONYMOUS` with `map_len` rounded
        // up to the system hugepage size.
        let raw = unsafe {
            mmap(
                ptr::null_mut(),
                map_len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_HUGETLB,
                -1,
                0,
            )
        };
        if raw == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let map_ptr = raw.cast::<u8>();
        Ok(Self {
            map_ptr,
            map_len,
            data_ptr: map_ptr,
            len,
            madvise_rc: 0,
        })
    }

    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `data_ptr` is uniquely owned and valid for `len` initialized bytes (Linux
        // demand-zero anonymous mapping) inside `[map_ptr, map_ptr + map_len)`.
        unsafe { std::slice::from_raw_parts_mut(self.data_ptr, self.len) }
    }
}

impl Drop for MmapRegion {
    fn drop(&mut self) {
        if !self.map_ptr.is_null() && self.map_len > 0 {
            // SAFETY: Unmaps the exact region allocated by `mmap` once on drop.
            let rc = unsafe { munmap(self.map_ptr.cast::<c_void>(), self.map_len) };
            debug_assert_eq!(rc, 0, "munmap failed");
        }
    }
}
