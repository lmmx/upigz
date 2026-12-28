// Appended to fresh.rs in the disposable build only.
pub fn census(padded: &[u8], n: usize, k: usize) {
    let raw = &padded[..n];
    let body = upigz_integration_candidate::m3a::gzip::parse_header(raw, 0).unwrap();
    let starts = crate::finder::find_chunks(
        padded,
        body as u64 * 8,
        n - 8,
        n - 8,
        k,
        1,
        Repairs::default().stored_after,
    );
    let qualified = upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble(
        padded,
        body,
        n - 8,
        k,
        1,
    );
    let count = starts.len() - 1;
    let mut slots: Vec<_> = (0..count).map(|_| None).collect();
    let mut worker = None;
    pass1(
        padded,
        &starts,
        0,
        1,
        Repairs::default(),
        None,
        &mut worker,
        &mut slots,
    );
    let mut finishes = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        if let Some(Ok(c)) = slot {
            if c.tok.finished {
                finishes.push((
                    i,
                    c.tok.end_bitpos / 8,
                    plausible_end(raw, c.tok.end_bitpos),
                ));
            }
        }
    }
    let mut filtered: Vec<_> = (0..count).map(|_| None).collect();
    pass1(
        padded,
        &starts,
        0,
        1,
        Repairs::default(),
        Some(raw),
        &mut worker,
        &mut filtered,
    );
    let issued = filtered.iter().flatten().count();
    eprintln!(
        "same_starts={} finishes={finishes:?} issued={issued}/{count}",
        qualified == starts
    );
}
