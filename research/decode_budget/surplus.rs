//! Post-copy checks in the disposable diagnostic only. Never timed.
use std::cell::RefCell;
use std::ops::Not;

#[derive(Default, Debug)]
struct Counts {
    matches: u64,
    live: u64,
    surplus: u64,
    old_surplus_read_write_bytes: u64,
    new_surplus_read_write_bytes: u64,
    max_extra: usize,
}

thread_local! {
    static COUNTS: RefCell<[Counts; 3]> = RefCell::new(Default::default());
}

// The last old group copied a partial prefix and suffix when it straddled
// the original cursor. Splats were rounded but read a single element.
fn old_extra(len: usize, dist: usize, width: usize) -> usize {
    let w = if dist == 1 || dist >= width {
        width
    } else if width == 32 && dist >= 8 {
        8
    } else {
        return 0;
    };
    let last = (len - 1) / w * w;
    if dist > 1 && last < dist && dist < last + w {
        return 0;
    }
    last + w - len
}

pub(super) fn poison<T: Copy + Eq + Not<Output = T>>(
    buf: &mut [T],
    o: usize,
    len: usize,
    dist: usize,
    lane: usize,
) {
    let width = if lane == 0 { 16 } else { 32 };
    let touched = if dist >= width {
        len.next_multiple_of(64).min(288)
    } else if dist >= 8 {
        len.next_multiple_of(8)
    } else {
        len
    };
    for j in 0..touched {
        assert!(buf[o + j] == buf[o - dist + j % dist]);
    }
    for v in &mut buf[o + len..o + touched] {
        *v = !*v;
    }
    let bytes = std::mem::size_of::<T>() as u64;
    COUNTS.with(|counts| {
        let c = &mut counts.borrow_mut()[lane];
        c.matches += 1;
        c.live += len as u64;
        c.surplus += (touched - len) as u64;
        c.old_surplus_read_write_bytes +=
            old_extra(len, dist, width) as u64 * bytes * if dist == 1 { 1 } else { 2 };
        c.new_surplus_read_write_bytes += (touched - len) as u64 * bytes * 2;
        c.max_extra = c.max_extra.max(touched - len);
    });
}

pub(super) fn report() {
    COUNTS.with(|counts| {
        println!("lane,matches,live,surplus,old_surplus_rw_bytes,new_surplus_rw_bytes,max_extra");
        for (name, c) in ["ring", "replay", "striped"]
            .iter()
            .zip(counts.borrow().iter())
        {
            println!(
                "{name},{},{},{},{},{},{}",
                c.matches,
                c.live,
                c.surplus,
                c.old_surplus_read_write_bytes,
                c.new_surplus_read_write_bytes,
                c.max_extra
            );
        }
    });
}
