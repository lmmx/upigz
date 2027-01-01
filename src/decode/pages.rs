//! Group first touches of the interior of the fresh output. The OS can ignore the
//! advice. Neither the allocator nor the number of logical bytes is changed.

#[cfg(feature = "shared-touch")]
use std::sync::Once;

const PAGE: usize = 2 << 20;

#[derive(Default)]
pub(super) struct Pages {
    #[cfg(feature = "shared-touch")]
    first: usize,
    #[cfg(feature = "shared-touch")]
    gates: Vec<Once>,
}

impl Pages {
    pub(super) fn new(rem: &[u8]) -> Self {
        // Keep the allocator's partial end pages out. Use only the suffix that
        // this stretch can borrow and skip tiny stretches. The initial ISIZE
        // allocation is bounded by u32::MAX plus the decoder margin.
        let addr = rem.as_ptr() as usize;
        let skip = addr.wrapping_neg() & (PAGE - 1);
        let n = rem.len().saturating_sub(skip) / PAGE;
        if !(2..=2048).contains(&n) {
            return Self::default();
        }
        let interior = &rem[skip..skip + n * PAGE];
        kevy_madvise::advise_hugepage(interior.as_ptr(), interior.len());
        #[cfg(feature = "shared-touch")]
        {
            let mut gates = Vec::new();
            if gates.try_reserve_exact(n).is_err() {
                return Self::default();
            }
            gates.resize_with(n, Once::new);
            Self {
                first: interior.as_ptr() as usize / PAGE,
                gates,
            }
        }
        #[cfg(not(feature = "shared-touch"))]
        Self::default()
    }

    #[cfg(feature = "shared-touch")]
    pub(super) fn touch(&self, dst: &mut [u8]) {
        // A boundary can fall anywhere within a page. Competing writers
        // can both pay for zeroing before the kernel installs a mapping.
        // Elect the first arrival, never rely on another job being scheduled.
        // Each closure writes only a byte in its own initialized destination
        // before replay. No two gates are held at once, nor the pool lock.
        if self.gates.is_empty() {
            return;
        }
        let mut addr = dst.as_ptr() as usize;
        let mut i = 0;
        while i < dst.len() {
            if let Some(gate) = self.gates.get((addr / PAGE).wrapping_sub(self.first)) {
                gate.call_once(|| dst[i] = std::hint::black_box(0));
            }
            let step = PAGE - (addr & (PAGE - 1));
            i += step;
            addr = addr.wrapping_add(step);
        }
    }

    #[cfg(not(feature = "shared-touch"))]
    pub(super) fn touch(&self, _: &mut [u8]) {}
}
