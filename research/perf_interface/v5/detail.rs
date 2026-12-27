//! Additional untimed counters for the actual 16-word and 32-byte copy tiers.
//! No sampling or clocks. Prefixes come from the checked W5/W6 command streams.
#![forbid(unsafe_code)]
use upigz_integration_candidate::m3a::tokens::{
    RewindSize, RingLinear, TokenDecoder, TokenStream, LIT_ONLY_TAG, MAX_LIT_ONLY, WINDOW,
};
use upigz_w6_retained::pad_input;
fn describe(t: &TokenStream, n: usize) {
    let (
        mut lt8,
        mut lt16,
        mut lt32,
        mut one,
        mut mid,
        mut far,
        mut ov,
        mut tail,
        mut scalar,
        mut late,
        mut short_lit,
        mut early,
    ) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    let (mut o, mut runs, mut matches, mut count, mut len_flips, mut dist_flips) =
        (0, 0, 0, 0, 0, 0);
    let mut last = None;
    for &cmd in &t.cmds {
        if o >= n {
            break;
        }
        if cmd >= LIT_ONLY_TAG {
            o += (cmd & MAX_LIT_ONLY) as usize;
            continue;
        }
        let r = (cmd >> 23) as usize;
        let d = (cmd as usize & 32767) + 1;
        let len = (((cmd >> 15) & 255) + 3) as usize;
        if o + r >= n {
            o += r;
            break;
        }
        if o < WINDOW {
            early += 1;
        }
        o += r;
        assert!(o + len <= n, "match crosses extinction");
        matches += 1;
        count += len;
        runs += usize::from(r > 0);
        short_lit += usize::from(r == 1 || r == 2);
        one += usize::from(d == 1);
        lt8 += usize::from(d < 8);
        lt16 += usize::from(d < 16);
        lt32 += usize::from(d < 32);
        mid += usize::from(len > 16);
        far += usize::from(len > 64);
        ov += if d < len { len } else { 0 };
        tail += len.saturating_sub(d);
        scalar += if (2..8).contains(&d) { len } else { 0 };
        late += usize::from(n - o < 322);
        if let Some((a, b)) = last {
            len_flips += usize::from(a != (len > 16));
            dist_flips += usize::from(b != (d < 32));
        }
        last = Some((len > 16, d < 32));
        o += len;
    }
    assert!(o >= n);
    println!("{n} {matches} {count} {runs} {lt8} {lt16} {lt32} {one} {mid} {far} {ov} {tail} {scalar} {late} {short_lit} {early} {len_flips} {dist_flips}");
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, file, table] = args.as_slice() else {
        panic!("FILE DESCRIPTORS")
    };
    let data = pad_input(&std::fs::read(file).unwrap());
    let mut dec = TokenDecoder::default();
    let mut t = TokenStream::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut phi = Box::new([0u16; WINDOW]);
    for line in std::fs::read_to_string(table).unwrap().lines() {
        let a: Vec<u64> = line
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        dec.run_tokens_fused_lin_start_bce(&data, a[0], a[1], &mut t, &mut ring, &mut phi)
            .unwrap();
        assert_eq!(t.end_bitpos, a[1]);
        t.finalize_cmds();
        assert_eq!(t.out_len, a[2] as usize);
        describe(&t, t.out_len);
        for &n in &a[3..] {
            describe(&t, n as usize);
        }
    }
}
