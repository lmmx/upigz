// Included in decode/mod.rs in a scratch copy only. Serial, true block
// boundaries, no finder, scheduling or output I/O. Not public API timing.
pub fn probe() {
    use std::time::Instant;
    let file = std::env::args().nth(1).unwrap();
    let input = crate::Input::open(&file).unwrap();
    let mut buf = input.as_bytes().to_vec();
    buf.resize(input.len() + PAD, 0);
    let raw = std::fs::read(file.strip_suffix(".gz").unwrap()).unwrap();
    let mut dec = tokens::TokenDecoder::try_new().unwrap();
    let mut ring = tokens::RingLinear::try_new().unwrap();
    let mut phi = try_alloc_zeroed_box_u16::<WINDOW>().unwrap();
    let mut tok = TokenStream::default();
    let mut out = Vec::new();
    let mut win = [0; WINDOW];
    let mut next = [0; WINDOW];
    for iter in 0..=2 {
        let mut time = [0u128; 3];
        let mut bins = [0usize; 7];
        let mut offset = 0;
        let mut hist = 0;
        let mut bit = (gzip::parse_header(input.as_bytes(), 0).unwrap() * 8) as u64;
        loop {
            let t = Instant::now();
            dec.start(&buf, bit, bit + (8 << 20), &mut tok, &mut ring, &mut phi)
                .unwrap();
            tok.finalize_cmds().unwrap();
            time[0] += t.elapsed().as_nanos();
            let t = Instant::now();
            let h = resolve_phi_valid(&phi, &win, hist, tok.out_len, &mut next);
            time[1] += t.elapsed().as_nanos();
            out.resize(tok.out_len, 0);
            let t = Instant::now();
            let crc = replay::replay(&tok, &win, hist, &mut out).unwrap();
            time[2] += t.elapsed().as_nanos();
            std::hint::black_box(crc);
            if iter == 0 {
                assert_eq!(out, &raw[offset..offset + out.len()]);
                bins[0] += tok.lits.len();
                for &cmd in &tok.cmds {
                    if cmd < replay::LIT_ONLY_TAG {
                        let n = ((cmd >> 15) & 255) + 3;
                        let d = (cmd & 32767) + 1;
                        bins[1] += 1;
                        bins[2] += usize::from(n <= 16);
                        bins[3] += usize::from(n <= 32);
                        bins[4] += usize::from(n <= 64);
                        bins[5] += usize::from(d >= 32);
                        bins[6] += usize::from(d < 8);
                    }
                }
            }
            offset += tok.out_len;
            hist = h;
            std::mem::swap(&mut win, &mut next);
            bit = tok.end_bitpos;
            if tok.finished {
                break;
            }
        }
        assert_eq!(offset, raw.len());
        println!(
            "{iter},{},{},{},{}",
            time[0],
            time[1],
            time[2],
            bins.map(|x| x.to_string()).join(",")
        );
    }
}
