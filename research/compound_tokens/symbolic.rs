//! Exercise the exact release and candidate symbolic group helpers in a private binary.
#![forbid(unsafe_code)]
#![allow(dead_code)]
type Err = &'static str;
const OOM: Err = "out of memory";
mod new;
mod old;
use new::{LIN_OUT_MARGIN, WINDOW};

fn main() {
    assert_eq!(old::LIN_OUT_MARGIN, LIN_OUT_MARGIN);
    let mut backing = vec![0u16; WINDOW + LIN_OUT_MARGIN + 32];
    for (i, value) in backing.iter_mut().enumerate() {
        *value = if i % 7 > 3 {
            256 + (i & (WINDOW - 1)) as u16
        } else {
            (i.wrapping_mul(61) ^ (i >> 7)) as u8 as u16
        };
    }
    let mut a = backing.clone();
    let mut b = backing.clone();
    let mut reference = backing.clone();
    let mut count = 0;
    for advance in [0, 1, 2, 3, 8, 32] {
        let o = WINDOW + advance;
        let end = o + 288;
        for dist in (1..=80).chain([
            95,
            96,
            97,
            127,
            128,
            129,
            255,
            256,
            257,
            258,
            259,
            511,
            2047,
            8191,
            WINDOW - 32,
            WINDOW - 16,
            WINDOW - 1,
            WINDOW,
        ]) {
            for len in 3..=258 {
                for i in 0..len {
                    reference[o + i] = reference[o + i - dist];
                }
                a[o..].fill(0xbeef);
                b[o..].fill(0xcafe);
                old::copy_groups::<_, 16>(&mut a[..WINDOW + LIN_OUT_MARGIN], o, len, dist);
                new::copy_groups::<_, 16>(&mut b[..WINDOW + LIN_OUT_MARGIN], o, len, dist);
                for (buf, poison) in [(&a, 0xbeef), (&b, 0xcafe)] {
                    assert_eq!(&buf[o..o + len], &reference[o..o + len]);
                    assert!(buf[end..].iter().all(|&v| v == poison));
                }
                count += 1;
            }
        }
        assert_eq!(&a[..o], &backing[..o]);
        assert_eq!(&b[..o], &backing[..o]);
        a[o..].copy_from_slice(&backing[o..]);
        b[o..].copy_from_slice(&backing[o..]);
        reference[o..].copy_from_slice(&backing[o..]);
    }
    println!("{count} verified symbolic matches, both heads vs scalar recurrence, poisoned suffix and margin");
}
